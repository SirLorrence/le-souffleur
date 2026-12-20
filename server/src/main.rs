use std::env;

use axum::{
    extract::State,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use axum::http::{header, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tower_http::services::ServeDir;

// Forces the bin to link the souffleur_server lib rlib so the package build script's
// `-l sonic -l pcaudio` (server/build.rs, espeak-rs-sys workaround) reaches this unit.
// cargo 1.99.1 only propagates those flags via rlib metadata to consumers of the lib;
// a sibling bin that never uses the lib would fail to link. T7.2 uses `config` for real.
use souffleur_server::config;

mod arxiv;
mod tts;

#[derive(Clone)]
struct AppState {
    client: reqwest::Client,
    elevenlabs_key: Option<String>,
}

#[derive(Serialize)]
struct Voice {
    id: &'static str,
    name: &'static str,
    lang: &'static str,
    engine: &'static str,
}

fn voices() -> Vec<Voice> {
    // Kokoro v1.0 is English-only. If English was deselected in the installer
    // the language filter hides it, so serve no voices here and keep the
    // `kokoro-server` provider entry marked unavailable below.
    if !tts::filter_allows("en") {
        return Vec::new();
    }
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
    let kokoro_filter = tts::filter_allows("en");
    let mut out = vec![Provider {
        id: "kokoro-server",
        label: "Kokoro (local server)",
        available: kokoro_filter,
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
    out.push(kitten_provider().await);
    Json(out)
}

/// The Kitten voice list, served from the local model cache.
async fn kitten_provider() -> Provider {
    let voices: Vec<ProviderVoice> = tts::kitten::voices()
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
    // Input precedence (text wins over html) is already resolved above.
    let extracted = tokio::task::spawn_blocking(move || {
        if let Some(t) = text {
            souffleur_extract::extract_text(&t)
        } else {
            souffleur_extract::extract_html(html.as_deref().unwrap_or(""), source_url.as_deref())
        }
    })
    .await;

    match extracted {
        Ok(Ok(json_str)) => match serde_json::from_str::<serde_json::Value>(&json_str) {
            Ok(value) => Json(value).into_response(),
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "detail": format!("Extraction JSON invalid: {e}") })),
            )
                .into_response(),
        },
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

#[derive(Deserialize)]
struct SynthBody {
    text: String,
    #[serde(default = "default_voice")]
    voice_id: String,
    #[serde(default = "default_speed")]
    speed: f32,
}

fn default_voice() -> String {
    "af_heart".to_string()
}

fn default_speed() -> f32 {
    1.0
}

async fn post_synthesize(Json(body): Json<SynthBody>) -> Response {
    rust_synthesize(&body.text, &body.voice_id, body.speed).await
}

/// Run the in-process Kokoro engine on a blocking thread and encode the result
/// as PCM 16-bit mono WAV.
async fn rust_synthesize(text: &str, voice_id: &str, speed: f32) -> Response {
    let text = text.to_string();
    let voice_id = voice_id.to_string();
    let result =
        tokio::task::spawn_blocking(move || tts::synthesize(&text, &voice_id, speed)).await;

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
    #[serde(default = "default_speed")]
    speed: f32,
}

async fn post_speak(Json(body): Json<SpeakBody>) -> Response {
    rust_synthesize(&body.text, &body.voice_id, body.speed).await
}

#[tokio::main]
async fn main() {
    let frontend_dir =
        env::var("SOUFFLEUR_FRONTEND").unwrap_or_else(|_| "../frontend".to_string());
    let port = env::var("SOUFFLEUR_PORT").unwrap_or_else(|_| "8000".to_string());
    let elevenlabs_key = env::var("ELEVENLABS_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty());

    let state = AppState { client: reqwest::Client::new(), elevenlabs_key };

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
