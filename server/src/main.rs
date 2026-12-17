use std::env;

use axum::{
    extract::State,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use axum::http::{header, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tower_http::services::ServeDir;

mod arxiv;
mod extract;
mod segment;
mod tts;

#[derive(Clone)]
struct AppState {
    client: reqwest::Client,
    tts_url: String,
    elevenlabs_key: Option<String>,
    /// SOUFFLEUR_TTS_LEGACY=1: /synthesize always proxies to the Python
    /// sidecar (the A/B reference). Off by default since P2: Rust serves every
    /// voice id itself, `kitten:` ids included.
    legacy_tts: bool,
}

#[derive(Serialize)]
struct Voice {
    id: &'static str,
    name: &'static str,
    lang: &'static str,
    engine: &'static str,
}

fn voices() -> Vec<Voice> {
    vec![
        Voice { id: "af_heart", name: "Heart (US, female)", lang: "en-us", engine: "kokoro" },
        Voice { id: "af_bella", name: "Bella (US, female)", lang: "en-us", engine: "kokoro" },
        Voice { id: "am_michael", name: "Michael (US, male)", lang: "en-us", engine: "kokoro" },
        Voice { id: "bm_george", name: "George (UK, male)", lang: "en-gb", engine: "kokoro" },
    ]
}

async fn get_voices() -> Json<Vec<Voice>> {
    Json(voices())
}

#[derive(Serialize)]
struct ProviderVoice {
    id: String,
    name: String,
    lang: String,
}

#[derive(Serialize)]
struct Provider {
    id: &'static str,
    label: &'static str,
    available: bool,
    local: bool,
    voices: Vec<ProviderVoice>,
}

async fn get_providers(State(st): State<AppState>) -> Json<Vec<Provider>> {
    let mut out = vec![Provider {
        id: "kokoro-server",
        label: "Kokoro (local server)",
        available: true,
        local: true,
        voices: voices()
            .iter()
            .map(|v| ProviderVoice {
                id: v.id.to_string(),
                name: v.name.to_string(),
                lang: v.lang.to_string(),
            })
            .collect(),
    }];

    if let Some(key) = &st.elevenlabs_key {
        out.push(elevenlabs_provider(&st.client, key).await);
    }
    out.push(kitten_provider(&st.client, &st.tts_url).await);
    Json(out)
}

/// Live-probe for Kitten-TTS voices. Since P2 the list is served locally from
/// `~/.cache/le-souffleur/kitten-tts-2-mini/config.json`; the sidecar probe is
/// only a fallback (e.g. when the model cache is incomplete).
async fn kitten_provider(client: &reqwest::Client, tts_url: &str) -> Provider {
    let mut voices: Vec<ProviderVoice> = tts::kitten::voices()
        .map(|vs| {
            vs.iter()
                .map(|v| ProviderVoice {
                    id: v.id.clone(),
                    name: v.name.clone(),
                    lang: v.lang.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    if voices.is_empty() {
        if let Ok(resp) = client.get(format!("{}/kitten/voices", tts_url)).send().await {
            if resp.status().is_success() {
                if let Ok(v) = resp.json::<serde_json::Value>().await {
                    if let Some(arr) = v.as_array() {
                        voices = arr
                            .iter()
                            .filter_map(|x| {
                                Some(ProviderVoice {
                                    id: x.get("id")?.as_str()?.to_string(),
                                    name: x.get("name")?.as_str()?.to_string(),
                                    lang: x.get("lang")?.as_str()?.to_string(),
                                })
                            })
                            .collect();
                    }
                }
            }
        }
    }
    Provider {
        id: "kitten",
        label: "Kitten-TTS 2 (local)",
        available: !voices.is_empty(),
        local: true,
        voices,
    }
}

async fn elevenlabs_provider(client: &reqwest::Client, key: &str) -> Provider {
    let mut p = Provider {
        id: "elevenlabs",
        label: "ElevenLabs (cloud)",
        available: false,
        local: false,
        voices: vec![],
    };
    if let Ok(resp) = client
        .get("https://api.elevenlabs.io/v1/voices")
        .header("xi-api-key", key)
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(v) = resp.json::<serde_json::Value>().await {
                if let Some(arr) = v.get("voices").and_then(|x| x.as_array()) {
                    p.voices = arr
                        .iter()
                        .filter_map(|x| {
                            Some(ProviderVoice {
                                id: x.get("voice_id")?.as_str()?.to_string(),
                                name: x.get("name")?.as_str()?.to_string(),
                                lang: String::new(),
                            })
                        })
                        .collect();
                    p.available = !p.voices.is_empty();
                }
            }
        }
    }
    p
}

/// The Kitten voice list, served from the local model cache (P2).
async fn get_kitten_voices() -> Response {
    match tts::kitten::voices() {
        Ok(vs) => Json(vs).into_response(),
        Err(e) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "detail": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct ExtractBody {
    url: Option<String>,
    text: Option<String>,
    html: Option<String>,
    source_url: Option<String>,
}

async fn post_extract(State(st): State<AppState>, Json(body): Json<ExtractBody>) -> Response {
    // SOUFFLEUR_TTS_LEGACY=1 keeps the A/B: /extract proxies to the Python
    // sidecar. Since P3 the Rust engine serves it in-process.
    if st.legacy_tts {
        return proxy_extract(&st, body).await;
    }

    // Same input precedence as before: text, then html, then url.
    let text = body.text.filter(|t| !t.trim().is_empty());
    let (html, source_url) = if text.is_none() {
        if let Some(html) = body.html.filter(|h| !h.trim().is_empty()) {
            (Some(html), body.source_url)
        } else if let Some(url) = body.url.filter(|u| !u.trim().is_empty()) {
            // URL fetch (with the arXiv handling) stays in Rust.
            match arxiv::fetch_html(&st.client, &url).await {
                Ok(html) => (Some(html), Some(url)),
                Err(msg) => {
                    return (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        Json(json!({ "detail": msg })),
                    )
                        .into_response()
                }
            }
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    if text.is_none() && html.is_none() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "detail": "Provide url, text, or html" })),
        )
            .into_response();
    }

    // Readability + segmentation is CPU-bound; keep it off the async runtime.
    let extracted = tokio::task::spawn_blocking(move || {
        extract::extract(text.as_deref(), html.as_deref(), source_url.as_deref())
    })
    .await;

    match extracted {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(detail)) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "detail": detail })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "detail": format!("Extraction task failed: {e}") })),
        )
            .into_response(),
    }
}

/// Legacy A/B path: forward the sidecar's payload ({text} or {html, source_url}).
async fn proxy_extract(st: &AppState, body: ExtractBody) -> Response {
    let payload: Value = if let Some(text) = body.text.filter(|t| !t.trim().is_empty()) {
        json!({ "text": text })
    } else if let Some(html) = body.html.filter(|h| !h.trim().is_empty()) {
        json!({ "html": html, "source_url": body.source_url.unwrap_or_default() })
    } else if let Some(url) = body.url.filter(|u| !u.trim().is_empty()) {
        match arxiv::fetch_html(&st.client, &url).await {
            Ok(html) => json!({ "html": html, "source_url": url }),
            Err(msg) => {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(json!({ "detail": msg })),
                )
                    .into_response()
            }
        }
    } else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "detail": "Provide url, text, or html" })),
        )
            .into_response();
    };

    match st
        .client
        .post(format!("{}/extract", st.tts_url))
        .json(&payload)
        .send()
        .await
    {
        Ok(resp) => {
            let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let bytes = resp.bytes().await.unwrap_or_default();
            (status, [(header::CONTENT_TYPE, "application/json")], bytes).into_response()
        }
        Err(_) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "detail": "Extraction service unavailable" })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct SynthBody {
    text: String,
    #[serde(default = "default_voice")]
    voice_id: String,
}

fn default_voice() -> String {
    "af_heart".to_string()
}

async fn post_synthesize(State(st): State<AppState>, Json(body): Json<SynthBody>) -> Response {
    // P2: the Rust engine serves every voice id, `kitten:` ids included.
    // SOUFFLEUR_TTS_LEGACY=1 forces the sidecar for everything (A/B reference).
    if !st.legacy_tts {
        return rust_synthesize(&body.text, &body.voice_id).await;
    }

    match st
        .client
        .post(format!("{}/synthesize", st.tts_url))
        .json(&json!({ "text": body.text, "voice_id": body.voice_id }))
        .send()
        .await
    {
        Ok(resp) => {
            let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let bytes = resp.bytes().await.unwrap_or_default();
            (status, [(header::CONTENT_TYPE, "audio/wav")], bytes).into_response()
        }
        Err(_) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "detail": "TTS service unavailable" })),
        )
            .into_response(),
    }
}

/// Run the in-process Kokoro engine on a blocking thread and encode the result
/// as PCM 16-bit mono WAV.
async fn rust_synthesize(text: &str, voice_id: &str) -> Response {
    let text = text.to_string();
    let voice_id = voice_id.to_string();
    let result =
        tokio::task::spawn_blocking(move || tts::synthesize(&text, &voice_id)).await;

    match result {
        Ok(Ok((samples, sample_rate))) => match tts::wav::encode_pcm16(&samples, sample_rate) {
            Ok(bytes) => (StatusCode::OK, [(header::CONTENT_TYPE, "audio/wav")], bytes)
                .into_response(),
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "detail": format!("WAV encoding failed: {e}") })),
            )
                .into_response(),
        },
        Ok(Err(e)) => {
            let status = match e {
                tts::TtsError::Engine(_) => StatusCode::BAD_GATEWAY,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            (status, Json(json!({ "detail": e.to_string() }))).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "detail": format!("TTS task failed: {e}") })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct ElevenLabsBody {
    text: String,
    voice_id: String,
}

async fn post_elevenlabs(State(st): State<AppState>, Json(body): Json<ElevenLabsBody>) -> Response {
    let Some(key) = st.elevenlabs_key.clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "detail": "ELEVENLABS_API_KEY not set" })),
        )
            .into_response();
    };
    let model = env::var("ELEVENLABS_MODEL_ID")
        .unwrap_or_else(|_| "eleven_multilingual_v2".to_string());
    let url = format!(
        "https://api.elevenlabs.io/v1/text-to-speech/{}/with-timestamps",
        body.voice_id
    );
    match st
        .client
        .post(&url)
        .header("xi-api-key", key)
        .json(&json!({ "text": body.text, "model_id": model }))
        .send()
        .await
    {
        Ok(resp) => {
            let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let bytes = resp.bytes().await.unwrap_or_default();
            (status, [(header::CONTENT_TYPE, "application/json")], bytes).into_response()
        }
        Err(_) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "detail": "ElevenLabs unreachable" })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct SpeakBody {
    text: String,
    #[serde(default = "default_voice")]
    voice_id: String,
}

async fn post_speak(State(st): State<AppState>, Json(body): Json<SpeakBody>) -> Response {
    // P2: `kitten:` ids are served in-process; anything else keeps the
    // sidecar's /synthesize_text route (unless legacy mode, where /synthesize
    // already proxies everything).
    if !st.legacy_tts && body.voice_id.starts_with("kitten:") {
        return rust_synthesize(&body.text, &body.voice_id).await;
    }
    match st
        .client
        .post(format!("{}/synthesize_text", st.tts_url))
        .json(&json!({ "text": body.text, "voice_id": body.voice_id }))
        .send()
        .await
    {
        Ok(resp) => {
            let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let bytes = resp.bytes().await.unwrap_or_default();
            (status, [(header::CONTENT_TYPE, "audio/wav")], bytes).into_response()
        }
        Err(_) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "detail": "TTS service unavailable" })),
        )
            .into_response(),
    }
}

#[tokio::main]
async fn main() {
    let tts_url =
        env::var("SOUFFLEUR_TTS_URL").unwrap_or_else(|_| "http://127.0.0.1:8001".to_string());
    let frontend_dir =
        env::var("SOUFFLEUR_FRONTEND").unwrap_or_else(|_| "../frontend".to_string());
    let port = env::var("SOUFFLEUR_PORT").unwrap_or_else(|_| "8000".to_string());
    let elevenlabs_key = env::var("ELEVENLABS_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty());
    let legacy_tts = env::var("SOUFFLEUR_TTS_LEGACY")
        .map(|v| v.trim() == "1")
        .unwrap_or(false);

    let state = AppState { client: reqwest::Client::new(), tts_url, elevenlabs_key, legacy_tts };

    let app = Router::new()
        .route("/voices", get(get_voices))
        .route("/kitten/voices", get(get_kitten_voices))
        .route("/tts/providers", get(get_providers))
        .route("/tts/elevenlabs", post(post_elevenlabs))
        .route("/extract", post(post_extract))
        .route("/synthesize", post(post_synthesize))
        .route("/speak", post(post_speak))
        .fallback_service(ServeDir::new(&frontend_dir).append_index_html_on_directories(true))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}"))
        .await
        .unwrap();
    println!("le souffleur on http://localhost:{port}");
    axum::serve(listener, app).await.unwrap();
}
