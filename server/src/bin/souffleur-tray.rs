// souffleur-tray — StatusNotifierItem widget: Voice ▸, Speed ▸, Preview voice, Read selection, Quit.
use ksni::menu::{RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Icon, MenuItem, Tray, TrayMethods};
use souffleur_server::{config, state};
use souffleur_server::config::Device;

#[derive(Clone, Copy, PartialEq, Debug)]
enum PlayState { Idle, Buffering, Speaking }

fn current_state() -> PlayState {
    match state::read().as_deref() {
        Some("buffering") => PlayState::Buffering,
        Some("speaking") => PlayState::Speaking,
        _ => PlayState::Idle,
    }
}

/// 24x24 ARGB (network order) filled circle — red while souffleur is disabled.
/// (The enabled state is carried by the amber state icons below.)
fn dot_icon() -> Icon {
    let (r, g, b) = (255u8, 69u8, 58u8);
    const S: i32 = 24;
    let c = (S as f32 - 1.0) / 2.0;
    let rad = 10.0f32;
    let mut data = Vec::with_capacity((S * S * 4) as usize);
    for y in 0..S {
        for x in 0..S {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            if dx * dx + dy * dy <= rad * rad {
                data.extend_from_slice(&[255, r, g, b]);
            } else {
                data.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    Icon { width: S, height: S, data }
}

/// ARGB32 (network order) state icons from assets/tray (Souffleur Amber pack).
fn state_icon(state: PlayState) -> Vec<Icon> {
    fn ic(bytes: &'static [u8], size: i32) -> Icon {
        Icon { width: size, height: size, data: bytes.to_vec() }
    }
    let (s22, s32): (&'static [u8], &'static [u8]) = match state {
        PlayState::Idle => (
            include_bytes!("../../assets/tray/le-souffleur-idle-22.argb"),
            include_bytes!("../../assets/tray/le-souffleur-idle-32.argb"),
        ),
        PlayState::Buffering => (
            include_bytes!("../../assets/tray/le-souffleur-buffering-22.argb"),
            include_bytes!("../../assets/tray/le-souffleur-buffering-32.argb"),
        ),
        PlayState::Speaking => (
            include_bytes!("../../assets/tray/le-souffleur-speaking-22.argb"),
            include_bytes!("../../assets/tray/le-souffleur-speaking-32.argb"),
        ),
    };
    vec![ic(s22, 22), ic(s32, 32)]
}

const SPEEDS: [f32; 6] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
/// Whether this build can drive the GPU. The same cargo features build every
/// binary in this package, so this also reflects how the server was built.
const GPU_AVAILABLE: bool = cfg!(feature = "cuda");
const PROVIDERS_URL: &str = "http://127.0.0.1:8000/tts/providers";
const PREVIEW_TEXT: &str = "Hello, I'm le souffleur. This is how I sound at this speed.";

/// (voice_id for /speak, label) from /tts/providers; four Kokoro presets as fallback.
async fn provider_voices() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    if let Ok(resp) = reqwest::get(PROVIDERS_URL).await {
        if let Ok(v) = resp.json::<serde_json::Value>().await {
            if let Some(arr) = v.as_array() {
                for p in arr {
                    let label = p.get("label").and_then(|x| x.as_str()).unwrap_or("?");
                    // Kitten voices must be sent with the `kitten:` prefix (see web app);
                    // /tts/providers lists them bare.
                    let prefix = if p.get("id").and_then(|x| x.as_str()) == Some("kitten") { "kitten:" } else { "" };
                    if let Some(vs) = p.get("voices").and_then(|x| x.as_array()) {
                        for vv in vs {
                            let id = vv.get("id").and_then(|x| x.as_str()).unwrap_or("");
                            let name = vv.get("name").and_then(|x| x.as_str()).unwrap_or(id);
                            if !id.is_empty() {
                                out.push((format!("{prefix}{id}"), format!("{label} — {name}")));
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

/// Spawn souffleur-speak and reap it on a background thread, so it never lingers as a zombie.
fn run_speak(args: &[&str]) {
    if let Ok(mut child) = std::process::Command::new("souffleur-speak").args(args).spawn() {
        std::thread::spawn(move || child.wait());
    }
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
        // The ksni pixmap speaks; no themed icon needed.
        String::new()
    }
    fn icon_pixmap(&self) -> Vec<Icon> {
        if !self.cfg.enabled {
            return vec![dot_icon()]; // disabled: status dot, not a state icon
        }
        state_icon(self.state)
    }
    fn title(&self) -> String {
        let base = match self.state {
            PlayState::Buffering => "le souffleur — buffering…",
            PlayState::Speaking => "le souffleur — speaking",
            PlayState::Idle => "le souffleur",
        };
        if self.cfg.enabled { base.to_string() } else { format!("{base} — off") }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let voice_index = self.voices.iter().position(|v| v.0 == self.cfg.voice_id).unwrap_or(0);
        let speed_index = SPEEDS.iter().position(|s| (s - self.cfg.speed).abs() < 0.01).unwrap_or(1);

        vec![
            StandardItem {
                label: if self.cfg.enabled {
                    "Enabled ✓ (click to disable)".into()
                } else {
                    "Disabled (click to enable)".into()
                },
                activate: Box::new(|this: &mut Self| {
                    this.cfg.enabled = !this.cfg.enabled;
                    let _ = config::save(&this.cfg);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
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
            // Device choice. Persisted in the config; the server rebuilds its
            // ONNX sessions on the next synthesis when the device changes.
            // GPU is locked unless this build has the `cuda` cargo feature.
            SubMenu {
                label: "Device".into(),
                submenu: vec![RadioGroup {
                    selected: if GPU_AVAILABLE && self.cfg.device == Device::Cuda { 1 } else { 0 },
                    select: Box::new(|this: &mut Self, current| {
                        if current == 1 && !GPU_AVAILABLE {
                            return; // locked out: build has no CUDA support
                        }
                        this.cfg.device = if current == 1 { Device::Cuda } else { Device::Cpu };
                        let _ = config::save(&this.cfg);
                    }),
                    options: vec![
                        RadioItem { label: "CPU".into(), ..Default::default() },
                        RadioItem {
                            label: if GPU_AVAILABLE {
                                "GPU (CUDA)".into()
                            } else {
                                "GPU (CUDA) — not in this build".into()
                            },
                            enabled: GPU_AVAILABLE,
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                }
                .into()],
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Preview voice".into(),
                activate: Box::new(|this: &mut Self| {
                    if this.cfg.enabled {
                        let speed = this.cfg.speed.to_string();
                        run_speak(&["--text", PREVIEW_TEXT, "--voice", &this.cfg.voice_id, "--speed", &speed]);
                    }
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Read selection".into(),
                activate: Box::new(|this: &mut Self| {
                    if this.cfg.enabled {
                        run_speak(&[]);
                    }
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
        let initial = config::load();
        let mut last_enabled = initial.enabled;
        let mut last_device = initial.device;
        let mut last_voice = initial.voice_id;
        let mut last_speed = initial.speed;
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let cur = current_state();
            let fresh = config::load();
            let en = fresh.enabled;
            let device = fresh.device;
            let voice = fresh.voice_id;
            let speed = fresh.speed;
            if cur != last || en != last_enabled || device != last_device
                || voice != last_voice || (speed - last_speed).abs() > 0.001
            {
                last = cur;
                last_enabled = en;
                last_device = device;
                last_voice = voice.clone();
                last_speed = speed;
                h.update(|t: &mut SouffleurTray| {
                    t.state = cur;
                    t.cfg.enabled = en;
                    t.cfg.device = device;
                    t.cfg.voice_id = voice;
                    t.cfg.speed = speed;
                })
                .await;
            }
        }
    });

    std::future::pending::<()>().await;
}
