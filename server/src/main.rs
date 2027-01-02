use base64::Engine as _;
use std::env;

use axum::{
    extract::State,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use axum::http::{header, HeaderMap, HeaderName, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tower_http::services::ServeDir;

// Forces the bin to link the souffleur_server lib rlib so the package build script's
// `-l sonic -l pcaudio` (server/build.rs, espeak-rs-sys workaround) reaches this unit.
// cargo 1.99.1 only propagates those flags via rlib metadata to consumers of the lib;
// a sibling bin that never uses the lib would fail to link. The function-item binding
// below counts as a real use: it keeps the rlib (and its native link flags) linked.
use souffleur_server::config;

mod arxiv;
mod tts;

#[derive(Clone)]
struct AppState {
    client: reqwest::Client,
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

/// Shared user preferences (voice + speed), stored in
/// ~/.config/souffleur/config.toml — the same file the tray widget and the
/// CLI edit. The extension reads and writes these so all three stay in sync.
fn config_json(cfg: &config::Config) -> serde_json::Value {
    json!({
        "voice_id": cfg.voice_id,
        "speed": cfg.speed,
        "enabled": cfg.enabled,
        "device": cfg.device.as_str(),
    })
}

async fn get_config() -> Json<serde_json::Value> {
    Json(config_json(&config::load()))
}

// Serialize read-modify-write so concurrent POSTs can't lose a field. The
// critical section is tiny (one small file); a std Mutex is fine here.
static CONFIG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

async fn post_config(Json(body): Json<config::ConfigPatch>) -> Response {
    let _guard = CONFIG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cfg = config::load();
    match config::apply_patch(&mut cfg, body) {
        Ok(()) => {}
        Err(msg) => {
            return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "detail": msg }))).into_response()
        }
    }
    match config::save(&cfg) {
        Ok(()) => Json(config_json(&cfg)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "detail": format!("Could not save config: {e}") })),
        )
            .into_response(),
    }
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

async fn get_providers() -> Json<Vec<Provider>> {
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
    /// Requested audio format: `"flac"` for FLAC, or any other value (also
    /// missing or empty) for WAV.
    #[serde(default)]
    format: Option<String>,
}

fn default_voice() -> String {
    "af_heart".to_string()
}

fn default_speed() -> f32 {
    1.0
}

async fn post_synthesize(Json(body): Json<SynthBody>) -> Response {
    // /synthesize always returns raw PCM 16-bit mono WAV (pre-FLAC behavior);
    // only /synthesize-timing honors `format`.
    rust_synthesize(&body.text, &body.voice_id, body.speed).await
}

/// The value for the `X-Souffleur-Timings` header: the timings as a JSON
/// array of `{"start", "end"}` objects, or an empty string when the engine
/// supplied no timings.
fn timing_header(timings: &Option<Vec<(f64, f64)>>) -> String {
    match timings {
        Some(ts) => serde_json::to_string(
            &ts.iter()
                .map(|(start, end)| json!({ "start": start, "end": end }))
                .collect::<Vec<_>>(),
        )
        .unwrap_or_default(),
        None => String::new(),
    }
}

/// Run the in-process engines on a blocking thread and return raw
/// PCM 16-bit mono WAV bytes. Used by `/synthesize` and `/speak`, whose
/// consumers (pw-play, the web app's legacy fallback) expect raw WAV.
async fn rust_synthesize(text: &str, voice_id: &str, speed: f32) -> Response {
    let text = text.to_string();
    let voice_id = voice_id.to_string();
    let result =
        tokio::task::spawn_blocking(move || tts::synthesize_timed(&text, &voice_id, speed)).await;

    match result {
        Ok(Ok((samples, sample_rate, _timings))) => {
            let bytes = souffleur_shared::wav::encode_pcm16(&samples, sample_rate);
            (StatusCode::OK, [(header::CONTENT_TYPE, "audio/wav")], bytes).into_response()
        }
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

/// Encode the captured PCM into the requested format.
///
/// `format` is `Some("flac")` for FLAC audio, otherwise PCM 16-bit mono WAV.
/// For WAV the audio comes back as base64 in a JSON body; for FLAC the raw
/// bytes are the body and the timings travel in a header.
fn encode_audio(
    samples: &[f32],
    sample_rate: u32,
    timings: Option<&[(f64, f64)]>,
    format: Option<&str>,
) -> Response {
    let is_flac = format.map_or(false, |f| f.eq_ignore_ascii_case("flac"));
    if is_flac {
        match tts::flac::encode_flac(samples, sample_rate) {
            Ok(bytes) => {
                let timings_owned = timings.map(|ts| ts.to_vec());
                let timings_header = timing_header(&timings_owned);
                let mut headers = HeaderMap::new();
                headers.insert(
                    header::CONTENT_TYPE,
                    header::HeaderValue::from_static("audio/flac"),
                );
                headers.insert(
                    HeaderName::try_from("x-souffleur-timings")
                        .unwrap_or(header::CONTENT_TYPE),
                    header::HeaderValue::from_bytes(timings_header.as_bytes())
                        .unwrap_or_else(|_| header::HeaderValue::from_static("")),
                );
                (StatusCode::OK, headers, bytes).into_response()
            },
            Err(msg) => (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "detail": msg })),
            )
                .into_response(),
        }
    } else {
        let bytes = souffleur_shared::wav::encode_pcm16(samples, sample_rate);
        let audio = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let timings_json = timings
            .map(|ts| {
                serde_json::Value::Array(
                    ts.iter()
                        .map(|(start, end)| json!({ "start": start, "end": end }))
                        .collect(),
                )
            })
            .unwrap_or(serde_json::Value::Null);
        (StatusCode::OK, Json(json!({ "audio": audio, "timings": timings_json }))).into_response()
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

/// Like `/synthesize`, but returns the WAV as base64 JSON together with
/// per-word timings: `{"audio": "<base64 wav>", "timings": [{"start", "end"}]}`.
/// Kitten reports real per-word timings derived from the model's per-token
/// durations; Kokoro reports a syllable-weighted schedule. `timings` is null
/// only when alignment is impossible, and the client then falls back to its
/// proportional schedule.
async fn post_synthesize_timing(Json(body): Json<SynthBody>) -> Response {
    let text = body.text;
    let voice_id = body.voice_id;
    let speed = body.speed;
    let format = body.format;
    let result =
        tokio::task::spawn_blocking(move || tts::synthesize_timed(&text, &voice_id, speed)).await;

    match result {
        Ok(Ok((samples, sample_rate, timings))) => {
            encode_audio(&samples, sample_rate, timings.as_deref(), format.as_deref())
        }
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

#[tokio::main]
async fn main() {
    // Function-item binding: counts as a use of the lib, keeping the rlib (and its
    // rlib-propagated native link flags, see above) linked without a runtime call.
    let _keep_lib_linked = config::config_path;
    let frontend_dir =
        env::var("SOUFFLEUR_FRONTEND").unwrap_or_else(|_| "../frontend".to_string());
    let port = env::var("SOUFFLEUR_PORT").unwrap_or_else(|_| "8000".to_string());

    let state = AppState { client: reqwest::Client::new() };

    let app = Router::new()
        .route("/voices", get(get_voices))
        .route("/config", get(get_config).post(post_config))
        .route("/kitten/voices", get(get_kitten_voices))
        .route("/tts/providers", get(get_providers))
        .route("/extract", post(post_extract))
        .route("/synthesize", post(post_synthesize))
        .route("/synthesize-timing", post(post_synthesize_timing))
        .route("/speak", post(post_speak))
        .fallback_service(ServeDir::new(&frontend_dir).append_index_html_on_directories(true))
        .with_state(state);

    // Bind dual-stack [::] so both 127.0.0.1 and ::1 answer; `localhost`
    // resolves to ::1 first on hosts where IPv6 loopback is up, and an
    // IPv4-only socket made browsers that try ::1 first report the service
    // as down. Fall back to IPv4-only when IPv6 is unavailable.
    let listener = match tokio::net::TcpListener::bind(format!("[::]:{port}")).await {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind(format!("0.0.0.0:{port}"))
            .await
            .unwrap(),
    };
    println!("le souffleur on http://localhost:{port}");
    axum::serve(listener, app).await.unwrap();
}
