// souffleur-tray — StatusNotifierItem widget: Voice ▸, Speed ▸, Read selection, Quit.
use ksni::menu::{RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{MenuItem, Tray, TrayMethods};
use souffleur_server::{config, state};

#[derive(Clone, Copy, PartialEq, Debug)]
enum PlayState { Idle, Buffering, Speaking }

fn current_state() -> PlayState {
    match state::read().as_deref() {
        Some("buffering") => PlayState::Buffering,
        Some("speaking") => PlayState::Speaking,
        _ => PlayState::Idle,
    }
}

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

struct SouffleurTray {
    cfg: config::Config,
    voices: Vec<(String, String)>,
    state: PlayState,
}

impl Tray for SouffleurTray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String { "souffleur-tray".into() }
    fn icon_name(&self) -> String {
        match self.state {
            PlayState::Buffering => "view-refresh".into(),
            _ => "audio-volume-high-symbolic".into(),
        }
    }
    fn title(&self) -> String {
        match self.state {
            PlayState::Buffering => "le souffleur — buffering…".into(),
            PlayState::Speaking => "le souffleur — speaking".into(),
            PlayState::Idle => "le souffleur".into(),
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let voice_index = self.voices.iter().position(|v| v.0 == self.cfg.voice_id).unwrap_or(0);
        let speed_index = SPEEDS.iter().position(|s| (s - self.cfg.speed).abs() < 0.01).unwrap_or(1);

        vec![
            SubMenu {
                label: "Voice".into(),
                submenu: vec![RadioGroup {
                    selected: voice_index,
                    select: Box::new(|this: &mut Self, current| {
                        if let Some(v) = this.voices.get(current) {
                            this.cfg.voice_id = v.0.clone();
                            let _ = config::save(&this.cfg);
                        }
                    }),
                    options: self
                        .voices
                        .iter()
                        .map(|v| RadioItem { label: v.1.clone(), ..Default::default() })
                        .collect(),
                    ..Default::default()
                }
                .into()],
                ..Default::default()
            }
            .into(),
            SubMenu {
                label: "Speed".into(),
                submenu: vec![RadioGroup {
                    selected: speed_index,
                    select: Box::new(|this: &mut Self, current| {
                        this.cfg.speed = SPEEDS[current];
                        let _ = config::save(&this.cfg);
                    }),
                    options: SPEEDS
                        .iter()
                        .map(|s| RadioItem { label: format!("{s:.2}x"), ..Default::default() })
                        .collect(),
                    ..Default::default()
                }
                .into()],
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Read selection".into(),
                activate: Box::new(|_| {
                    let _ = std::process::Command::new("souffleur-speak").spawn();
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
        ]
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let voices = provider_voices().await;
    let tray = SouffleurTray { cfg: config::load(), voices, state: current_state() };
    let handle = tray
        .spawn()
        .await
        .expect("no StatusNotifierWatcher found (is a tray running?)");

    let h = handle.clone();
    tokio::spawn(async move {
        let mut last = current_state();
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let cur = current_state();
            if cur != last {
                last = cur;
                h.update(|t: &mut SouffleurTray| t.state = cur).await;
            }
        }
    });

    std::future::pending::<()>().await;
}
