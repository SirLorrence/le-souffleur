// souffleur — terminal front for le souffleur: `config` (voice/speed) and `install`.
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, MultiSelect, Select};
use souffleur_server::config;

const SPEEDS: [f32; 6] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
const PROVIDERS_URL: &str = "http://127.0.0.1:8000/tts/providers";

// Native messaging host registration for the browser extension. The extension's
// manifest.json carries a pinned "key", so its ID is stable across installs:
const NATIVE_HOST_NAME: &str = "com.souffleur.host";
const EXTENSION_ID: &str = "nhakcjciojedgddmcopgmbcnbefnmfoi";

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

/// Manifest body for the native messaging host (stable ID via the extension's pinned key).
fn native_host_manifest(host_path: &Path) -> serde_json::Value {
    serde_json::json!({
        "name": NATIVE_HOST_NAME,
        "description": "le souffleur native host — lets the browser extension start the local server",
        "path": host_path.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{EXTENSION_ID}/")]
    })
}

fn install_native_host(bin_dir: &Path) -> bool {
    install_native_host_into(&home(), bin_dir)
}

/// Directories each browser flavor reads native-messaging manifests from.
/// Flatpak variants live under ~/.var/app/<app-id>/... and are only used
/// when the app's config dir already exists (i.e. the flatpak is installed).
fn native_host_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![
        home.join(".config/google-chrome/NativeMessagingHosts"),
        home.join(".config/chromium/NativeMessagingHosts"),
        home.join(".config/BraveSoftware/Brave-Browser/NativeMessagingHosts"),
    ];
    let flatpak = [
        ("com.google.Chrome", "config/google-chrome/NativeMessagingHosts"),
        ("org.chromium.Chromium", "config/chromium/NativeMessagingHosts"),
        ("com.brave.Browser", "config/BraveSoftware/Brave-Browser/NativeMessagingHosts"),
    ];
    for (app, rel) in flatpak {
        let base = home.join(".var/app").join(app);
        if base.is_dir() {
            dirs.push(base.join(rel));
        }
    }
    dirs
}

fn install_native_host_into(home: &Path, bin_dir: &Path) -> bool {
    let host_path = bin_dir.join("souffleur-native-host");
    let body = serde_json::to_string_pretty(&native_host_manifest(&host_path)).expect("static manifest serializes");
    let mut wrote = false;
    for dir in native_host_dirs(home) {
        match std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(dir.join(format!("{NATIVE_HOST_NAME}.json")), &body))
        {
            Ok(()) => {
                println!("  registered native host: {}", dir.join(format!("{NATIVE_HOST_NAME}.json")).display());
                wrote = true;
            }
            Err(e) => eprintln!("  ! could not write {}: {e}", dir.display()),
        }
    }
    wrote
}

async fn cmd_install() {
    let theme = ColorfulTheme::default();
    let repo = env::current_dir().expect("run from the repo root");
    let target_dir = repo.join("target").join("release");
    let bin_dir = home().join(".local/bin");

    println!("\nle souffleur — installer\n");

    let options = [
        "Server — souffleur-server on :8000 (Rust: extraction + Kokoro + Kitten)",
        "Daemon — souffleur-speak (read the selection)",
        "Tray widget — souffleur-tray (voice, speed & device menu)",
        "Browser extension — build + load-unpacked instructions",
        "Native messaging host — lets the browser extension start the server when it's not running",
    ];
    let picked = MultiSelect::with_theme(&theme)
        .with_prompt("Install what?  (space toggles, enter confirms)")
        .items(&options)
        .defaults(&[true, true, true, true, true])
        .interact()
        .unwrap_or_default();

    // ---- 1. build the Rust workspace package (all bins that exist)
    if picked.contains(&0) || picked.contains(&1) || picked.contains(&2) || picked.contains(&4) {
        sh("cargo", &["build", "--release"], Some(&repo));
    }

    // ---- 2. binaries -> ~/.local/bin
    std::fs::create_dir_all(&bin_dir).ok();
    let mut bins: Vec<&str> = vec!["souffleur"];
    if picked.contains(&0) { bins.push("souffleur-server"); }
    if picked.contains(&1) { bins.push("souffleur-speak"); }
    if picked.contains(&2) { bins.push("souffleur-tray"); }
    if picked.contains(&4) { bins.push("souffleur-native-host"); }
    for b in &bins {
        let src = target_dir.join(b);
        let dst = bin_dir.join(b);
        if src.exists() && std::fs::copy(&src, &dst).is_ok() {
            println!("  installed {}", dst.display());
        }
    }
    // ORT's CUDA provider ships as side-loaded shared libraries that must sit
    // next to the executable (they are dlopened via an exe-relative path).
    // Without them a cuda-enabled build silently falls back to CPU. Copy them
    // when the build produced them (only `--features cuda` builds do).
    for lib in ["libonnxruntime_providers_shared.so", "libonnxruntime_providers_cuda.so"] {
        let src = target_dir.join(lib);
        let dst = bin_dir.join(lib);
        if src.exists() && std::fs::copy(&src, &dst).is_ok() {
            println!("  installed {} (CUDA provider)", dst.display());
        } else if lib.contains("cuda") {
            println!("  note: {lib} not in {target_dir:?} — CUDA stays disabled (build with `--features cuda`)");
        }
    }
    if !env::var("PATH").unwrap_or_default().split(':').any(|p| p == bin_dir.to_string_lossy()) {
        println!("  note: {} is not on PATH — add it:  export PATH=\"$HOME/.local/bin:$PATH\"", bin_dir.display());
    }

    // ---- 3. voice + speed (voices from /tts/providers; fallback = 4 Kokoro presets)
    let voices = provider_voices().await;
    let cfg = pick_config(&theme, &voices);
    config::save(&cfg).ok();
    println!("  config -> {}  ({} · {:.2}x)", config::config_path().display(), cfg.voice_id, cfg.speed);

    // ---- 4. models (optional)
    if picked.contains(&0) {
        if ask_yes("Download the speech models now? (Kokoro ~340 MB + Kitten ~90 MB → ~/.cache/le-souffleur)") {
            // Which languages does the user want? The selection governs both
            // engines (see server/src/tts/mod.rs): unselected languages are
            // hidden from every voice list and their engines refuse to
            // synthesize them. English also gates the Kokoro model (it is
            // English-only), so deselecting English skips/hides Kokoro too.
            // The codes come only from this whitelist, never from raw input.
            const LANGUAGES: [(&str, &str); 16] = [
                ("en", "English (Kitten + Kokoro)"),
                ("de", "German"),
                ("es", "Spanish"),
                ("it", "Italian"),
                ("pt", "Portuguese"),
                ("ru", "Russian"),
                ("hi", "Hindi"),
                ("da", "Danish"),
                ("fi", "Finnish"),
                ("ja", "Japanese"),
                ("ko", "Korean"),
                ("nl", "Dutch"),
                ("sv", "Swedish"),
                ("sw", "Swahili"),
                ("tr", "Turkish"),
                ("fr", "French"),
            ];
            let labels: Vec<String> = LANGUAGES.iter().map(|(code, name)| format!("{code} — {name}")).collect();
            // Default: all selected.
            let all_selected: Vec<bool> = vec![true; LANGUAGES.len()];
            let picked_langs = dialoguer::MultiSelect::with_theme(&theme)
                .with_prompt("Which languages? (space toggles, enter confirms — unselected languages are hidden everywhere; English also gates the Kokoro model)")
                .items(&labels)
                .defaults(&all_selected)
                .interact()
                .unwrap_or_else(|_| (0..LANGUAGES.len()).collect());
            let picked_langs: Vec<usize> = picked_langs.into_iter().filter(|&i| i < LANGUAGES.len()).collect();

            if picked_langs.is_empty() {
                println!(
                    "  ! at least one language is required to download models; downloading nothing and writing no filter."
                );
            } else {
                let codes: Vec<&str> = picked_langs.iter().map(|&i| LANGUAGES[i].0).collect();
                let include_kokoro = codes.contains(&"en");

                // Build the bash download script from the whitelist table only.
                // Kokoro (English-only) is the only engine gated by the `en`
                // selection: it is skipped when en is deselected. The Kitten
                // base files are needed for every language, so they always go
                // in; only the per-language voices_<lang>.npz are filtered.
                let mut script = String::from("set -e\n");
                script.push_str("mkdir -p \"$HOME/.cache/le-souffleur/kitten-tts-2-mini/g2p\"\n");
                script.push_str("cd \"$HOME/.cache/le-souffleur\"\n");
                script.push_str("base=https://huggingface.co/KittenML/kitten-tts-2-mini/resolve/main\n");
                if include_kokoro {
                    script.push_str("[ -f kokoro-v1.0.onnx ] || curl -LO https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.onnx\n");
                    script.push_str("[ -f voices-v1.0.bin ] || curl -LO https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin\n");
                } else {
                    script.push_str("# English deselected: skipping Kokoro (English-only), ~340 MB\n");
                }
                script.push_str("cd kitten-tts-2-mini\n");
                script.push_str("for f in config.json vocab.json kitten_tts_2_mini.onnx g2p/cmu_misaki_us.json; do [ -f \"$f\" ] || curl -L -o \"$f\" \"$base/$f\"; done\n");
                for &code in &codes {
                    script.push_str(&format!(
                        "[ -f voices_{code}.npz ] || curl -L -o voices_{code}.npz \"$base/voices_{code}.npz\"\n"
                    ));
                }
                sh("bash", &["-c", &script], None);

                // Write (or clear) the shared filter file.
                let cache = home().join(".cache/le-souffleur");
                let filter_path = cache.join("languages");
                if codes.len() == LANGUAGES.len() {
                    // Full selection: no filter, show everything.
                    let _ = std::fs::remove_file(&filter_path);
                } else {
                    std::fs::create_dir_all(&cache).ok();
                    let mut contents = String::from(
                        "# le souffleur: languages to show; one code per line; delete this file to show everything\n",
                    );
                    for code in &codes {
                        contents.push_str(code);
                        contents.push('\n');
                    }
                    let _ = std::fs::write(&filter_path, contents);
                }

                // Summary.
                if include_kokoro {
                    println!("  Languages limited to: {} (Kokoro included)", codes.join(" "));
                } else {
                    println!("  Languages limited to: {} (Kokoro skipped — requires English)", codes.join(" "));
                }
                println!(
                    "  Already-downloaded voice files for other languages are kept; re-run the installer with all 16 languages selected to remove the filter."
                );
            }
        }
    }

    // ---- 5. autostart (one systemd user unit for the server; tray autostart)
    if picked.contains(&0) {
        if ask_yes("Start the local proxy automatically at login? (systemd user service)") {
            let unit_dir = home().join(".config/systemd/user");
            std::fs::create_dir_all(&unit_dir).ok();
            let unit = format!(
                "[Unit]\nDescription=le souffleur server (:8000)\nAfter=network.target\n\n[Service]\nWorkingDirectory=%h\nEnvironment=SOUFFLEUR_FRONTEND={f}\nExecStart={b}/souffleur-server\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n",
                b = bin_dir.display(), f = repo.join("frontend").display()
            );
            std::fs::write(unit_dir.join("souffleur-server.service"), unit).ok();
            sh("systemctl", &["--user", "daemon-reload"], None);
            sh("systemctl", &["--user", "enable", "--now", "souffleur-server.service"], None);
        }
    }
    if picked.contains(&2) {
        let autostart = home().join(".config/autostart");
        std::fs::create_dir_all(&autostart).ok();
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName=le souffleur tray\nExec={}\nX-GNOME-Autostart-enabled=true\n",
            bin_dir.join("souffleur-tray").display()
        );
        std::fs::write(autostart.join("souffleur-tray.desktop"), desktop).ok();
        if ask_yes("Start the tray widget now?") {
            let _ = Command::new(bin_dir.join("souffleur-tray")).spawn();
        }
    }

    // ---- 6. extension
    if picked.contains(&3) {
        sh("bash", &["extension/build.sh"], Some(&repo));
        let ext = repo.join("extension");
        println!("  extension built at {}", ext.display());
        println!("  Chrome -> chrome://extensions -> Developer mode -> Load unpacked -> that folder");
        if ask_yes("Open chrome://extensions now?") {
            sh("xdg-open", &["chrome://extensions"], None);
        }
    }

    // ---- 7. native messaging host (lets the extension start the server on demand)
    if picked.contains(&4) {
        if !install_native_host(&bin_dir) {
            println!("  ! native host registration failed — the extension will fall back to browser Kokoro.");
        }
    }

    println!("\nDone. Commands:");
    println!("  souffleur config     voice & speed (interactive)");
    println!("  souffleur-speak      read the current selection");
    println!("  souffleur-tray       tray widget (voice, speed, device)");
    println!("  hotkey: COSMIC Settings -> Keyboard -> Custom Shortcuts -> Command: souffleur-speak -> Super+Alt+S\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_host_manifest_has_pinned_origin_and_path() {
        let m = native_host_manifest(Path::new("/home/u/.local/bin/souffleur-native-host"));
        assert_eq!(m["name"], "com.souffleur.host");
        assert_eq!(m["type"], "stdio");
        assert_eq!(m["path"], "/home/u/.local/bin/souffleur-native-host");
        assert_eq!(
            m["allowed_origins"][0],
            format!("chrome-extension://{EXTENSION_ID}/")
        );
    }

    #[test]
    fn install_writes_manifest_for_chrome_and_chromium() {
        let tmp = std::env::temp_dir().join(format!("souffleur-test-{}-nativehost", std::process::id()));
        let home = tmp.join("home");
        let bin = tmp.join("bin");
        assert!(install_native_host_into(&home, &bin));
        for rel in [
            ".config/google-chrome/NativeMessagingHosts",
            ".config/chromium/NativeMessagingHosts",
            ".config/BraveSoftware/Brave-Browser/NativeMessagingHosts",
        ] {
            let p = home.join(rel).join("com.souffleur.host.json");
            let body = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("manifest written at {}: {e}", p.display()));
            let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(parsed["name"], "com.souffleur.host");
            assert_eq!(parsed["path"], bin.join("souffleur-native-host").to_string_lossy().as_ref());
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn install_adds_flatpak_dirs_only_when_present() {
        let tmp = std::env::temp_dir().join(format!("souffleur-test-{}-flatpak", std::process::id()));
        let home = tmp.join("home");
        // Pretend the Chrome flatpak is installed.
        std::fs::create_dir_all(home.join(".var/app/com.google.Chrome/config")).unwrap();
        let dirs = native_host_dirs(&home);
        assert!(dirs.iter().any(|d| d.ends_with(".var/app/com.google.Chrome/config/google-chrome/NativeMessagingHosts")));
        assert!(!dirs.iter().any(|d| d.to_string_lossy().contains("com.brave.Browser")));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
