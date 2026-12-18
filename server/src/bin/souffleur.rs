// souffleur — terminal front for le souffleur: `config` (voice/speed) and `install`.
use std::env;
use std::path::Path;
use std::process::Command;

use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, MultiSelect, Select};
use souffleur_server::config;

const SPEEDS: [f32; 6] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
const PROVIDERS_URL: &str = "http://127.0.0.1:8000/tts/providers";

/// (voice_id for /speak, label) from /tts/providers; four Kokoro presets as fallback.
async fn provider_voices() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    if let Ok(resp) = reqwest::get(PROVIDERS_URL).await {
        if let Ok(v) = resp.json::<serde_json::Value>().await {
            if let Some(arr) = v.as_array() {
                for p in arr {
                    let label = p.get("label").and_then(|x| x.as_str()).unwrap_or("?");
                    if let Some(vs) = p.get("voices").and_then(|x| x.as_array()) {
                        for vv in vs {
                            let id = vv.get("id").and_then(|x| x.as_str()).unwrap_or("");
                            let name = vv.get("name").and_then(|x| x.as_str()).unwrap_or(id);
                            if !id.is_empty() {
                                out.push((id.to_string(), format!("{label} — {name}")));
                            }
                        }
                    }
                }
            }
        }
    }
    if out.is_empty() {
        out = vec![
            ("af_heart".into(), "Kokoro — Heart (US, female)".into()),
            ("af_bella".into(), "Kokoro — Bella (US, female)".into()),
            ("am_michael".into(), "Kokoro — Michael (US, male)".into()),
            ("bm_george".into(), "Kokoro — George (UK, male)".into()),
        ];
    }
    out
}

fn pick_config(theme: &ColorfulTheme, voices: &[(String, String)]) -> config::Config {
    let mut cfg = config::load();

    let labels: Vec<&str> = voices.iter().map(|v| v.1.as_str()).collect();
    let voice_idx = voices.iter().position(|v| v.0 == cfg.voice_id).unwrap_or(0);
    let vi = Select::with_theme(theme)
        .with_prompt("Voice")
        .items(&labels)
        .default(voice_idx)
        .interact()
        .unwrap_or(voice_idx);
    cfg.voice_id = voices[vi].0.clone();

    let speed_labels: Vec<String> = SPEEDS.iter().map(|s| format!("{s:.2}x")).collect();
    let speed_idx = SPEEDS.iter().position(|s| (s - cfg.speed).abs() < 0.01).unwrap_or(1);
    let si = Select::with_theme(theme)
        .with_prompt("Speed")
        .items(&speed_labels)
        .default(speed_idx)
        .interact()
        .unwrap_or(speed_idx);
    cfg.speed = SPEEDS[si];

    cfg
}

async fn cmd_config() {
    let theme = ColorfulTheme::default();
    let voices = provider_voices().await;
    let cfg = pick_config(&theme, &voices);
    match config::save(&cfg) {
        Ok(()) => println!("saved -> {}  ({} · {:.2}x)", config::config_path().display(), cfg.voice_id, cfg.speed),
        Err(e) => eprintln!("could not save config: {e}"),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    match env::args().nth(1).as_deref() {
        Some("config") => cmd_config().await,
        Some("install") => cmd_install().await,
        _ => {
            eprintln!("usage: souffleur <install|config>");
            std::process::exit(2);
        }
    }
}

fn ask_yes(prompt: &str) -> bool {
    Confirm::with_theme(&ColorfulTheme::default()).with_prompt(prompt).default(true).interact().unwrap_or(false)
}

fn sh(program: &str, args: &[&str], cwd: Option<&Path>) -> bool {
    let mut c = Command::new(program);
    c.args(args);
    if let Some(d) = cwd { c.current_dir(d); }
    match c.status() {
        Ok(s) => s.success(),
        Err(e) => { eprintln!("  ! {program}: {e}"); false }
    }
}

fn home() -> std::path::PathBuf {
    std::path::PathBuf::from(env::var("HOME").unwrap_or_else(|_| "/tmp".into()))
}

async fn cmd_install() {
    println!("\nle souffleur — installer\n");
}