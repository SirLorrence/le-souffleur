// souffleur — terminal front for le souffleur: `config` (voice/speed) and `install`.
use std::env;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Command;

use dialoguer::theme::ColorfulTheme;
use dialoguer::{Confirm, MultiSelect, Select};
use souffleur_server::config;

const SPEEDS: [f32; 6] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
const PROVIDERS_URL: &str = "http://127.0.0.1:8000/tts/providers";

/// Command-line options for `souffleur install`. The default mode is a
/// non-interactive clean install (ollama-style): stop the running service,
/// install everything to ~/.local/bin, register the native host, restart
/// things, done. The old question-and-answer wizard lives behind --interactive.
struct InstallOpts {
    interactive: bool,
    /// Force the unattended clean install (ollama-style) even on a terminal.
    yes: bool,
    /// Speech models to download; None = don't download, Some(vec![]) = all languages.
    models: Option<Vec<String>>,
    /// None = auto: enable CUDA when nvidia-smi works.
    cuda: Option<bool>,
}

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
        Some("install") => {
            let mut opts = InstallOpts { interactive: false, yes: false, models: None, cuda: None };
            for arg in env::args().skip(2) {
                match arg.as_str() {
                    "-i" | "--interactive" => opts.interactive = true,
                    "--with-models" => opts.models = Some(Vec::new()),
                    s if s.starts_with("--with-models=") => {
                        let list: Vec<String> = s["--with-models=".len()..]
                            .split(',')
                            .map(|c| c.trim().to_lowercase())
                            .filter(|c| !c.is_empty())
                            .collect();
                        if list.is_empty() {
                            eprintln!("--with-models= needs at least one language code, e.g. --with-models=en,fr");
                            std::process::exit(2);
                        }
                        for c in &list {
                            if !ALL_LANGUAGES.iter().any(|(code, _)| code == c) {
                                eprintln!("unknown language code '{c}' (valid: {})", ALL_LANGUAGES.iter().map(|(c, _)| *c).collect::<Vec<_>>().join(", "));
                                std::process::exit(2);
                            }
                        }
                        opts.models = Some(list);
                    }
                    "-y" | "--yes" => opts.yes = true,
                    "--cuda" => opts.cuda = Some(true),
                    "--no-cuda" => opts.cuda = Some(false),
                    "-h" | "--help" => {
                        eprintln!("usage: souffleur install [--interactive] [--yes] [--with-models[=en,fr,...]] [--cuda|--no-cuda]");
                        eprintln!("  (default)      interactive wizard when run in a terminal; clean unattended install when not");
                        eprintln!("                  (or with --yes): stop the service, install binaries + CUDA provider,");
                        eprintln!("                  (re)start the service and tray, register the native messaging host");
                        eprintln!("  --interactive   ask what to install, choose languages, keep the old wizard flow");
                        eprintln!("  --with-models   also download the speech models (~430 MB; with a comma list like");
                        eprintln!("                  en,fr: only those languages, and set the display filter to them)");
                        std::process::exit(0);
                    }
                    other => {
                        eprintln!("unknown flag for install: {other}\nusage: souffleur install [--interactive] [--yes] [--with-models[=en,fr,...]] [--cuda|--no-cuda]");
                        std::process::exit(2);
                    }
                }
            }
            cmd_install(opts).await
        }
        _ => {
            eprintln!("usage: souffleur <install|config>");
            eprintln!("       souffleur install [--interactive] [--yes] [--with-models[=en,fr,...]] [--cuda|--no-cuda]");
            std::process::exit(2);
        }
    }
}

fn ask_yes(prompt: &str, default: bool) -> bool {
    Confirm::with_theme(&ColorfulTheme::default()).with_prompt(prompt).default(default).interact().unwrap_or(default)
}

fn nvidia_smi_ok() -> bool {
    Command::new("nvidia-smi").arg("-L").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Newest ort download-cache dir that holds the CUDA provider libraries.
/// ort puts them there (not in target/release); they are dlopened relative to the exe.
fn ort_provider_cache_dir() -> Option<PathBuf> {
    let arch = format!("{}-unknown-linux-gnu", std::env::consts::ARCH);
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(home().join(".cache/ort.pyke.io/dfbin").join(arch))
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("libonnxruntime_providers_cuda.so").exists())
        .collect();
    dirs.sort();
    dirs.pop()
}

/// Install `src` as `dst` atomically: copy to a temp sibling, then rename(2).
/// Overwriting a running executable/dlopen'ed library in place fails with
/// ETXTBSY (or unmaps pages under the running process); rename does not.
fn install_binary(src: &Path, dst: &Path) -> std::io::Result<()> {
    let name = dst.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dst.with_file_name(format!(".{name}.tmp-{}", std::process::id()));
    let result = std::fs::copy(src, &tmp).and_then(|_| std::fs::rename(&tmp, dst));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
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

/// Languages the installer knows about (models + voice filter). The codes feed
/// the download whitelist, never raw user input.
const ALL_LANGUAGES: [(&str, &str); 16] = [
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

/// Bash script that downloads the speech models for `codes`. Kokoro is
/// English-only; Kitten's per-language voices are filtered by the selection.
/// Kokoro ships only for `en`; the Kitten base files are always needed.
fn model_download_script(codes: &[&str]) -> String {
    let include_kokoro = codes.contains(&"en");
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
    for &code in codes {
        script.push_str(&format!(
            "[ -f voices_{code}.npz ] || curl -L -o voices_{code}.npz \"$base/voices_{code}.npz\"\n"
        ));
    }
    script
}

/// Languages currently visible per the shared filter file (None = no filter = show all).
fn selected_languages() -> Option<Vec<String>> {
    let raw = std::fs::read_to_string(home().join(".cache/le-souffleur/languages")).ok()?;
    let langs: Vec<String> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    if langs.is_empty() { None } else { Some(langs) }
}

/// Write (or clear) the shared language filter file. A full selection removes
/// the filter so everything is shown.
fn write_language_filter(codes: &[&str]) {
    let cache = home().join(".cache/le-souffleur");
    let filter_path = cache.join("languages");
    if codes.len() == ALL_LANGUAGES.len() {
        let _ = std::fs::remove_file(&filter_path);
        return;
    }
    if std::fs::create_dir_all(&cache).is_err() {
        return;
    }
    let mut contents = String::from(
        "# le souffleur: languages to show; one code per line; delete this file to show everything\n",
    );
    for code in codes {
        contents.push_str(code);
        contents.push('\n');
    }
    let _ = std::fs::write(&filter_path, contents);
}

/// Files a default (English) install expects under ~/.cache/le-souffleur.
fn missing_models() -> Vec<String> {
    let cache = home().join(".cache/le-souffleur");
    let kitten = cache.join("kitten-tts-2-mini");
    let mut missing = Vec::new();
    for f in ["config.json", "vocab.json", "kitten_tts_2_mini.onnx", "g2p/cmu_misaki_us.json"] {
        if !kitten.join(f).is_file() {
            missing.push(format!("kitten-tts-2-mini/{f}"));
        }
    }
    if !kitten.join("voices_en.npz").is_file() {
        missing.push("kitten-tts-2-mini/voices_en.npz".to_string());
    }
    for f in ["kokoro-v1.0.onnx", "voices-v1.0.bin"] {
        if !cache.join(f).is_file() {
            missing.push(f.to_string());
        }
    }
    missing
}

/// cargo build of the whole workspace. With `cuda`, the server is rebuilt with
/// the cuda feature afterwards so the cuda-enabled binary wins the output path.
fn build_workspace(repo: &Path, cuda: bool) -> bool {
    if !sh("cargo", &["build", "--release"], Some(repo)) {
        return false;
    }
    if cuda {
        return sh("cargo", &["build", "--release", "-p", "souffleur-server", "--features", "cuda"], Some(repo));
    }
    true
}

/// Install `bins` from target/release into bin_dir. Returns the number of failures.
fn install_binaries(bin_dir: &Path, target_dir: &Path, bins: &[&str]) -> usize {
    std::fs::create_dir_all(bin_dir).ok();
    let mut failures = 0;
    for b in bins {
        let src = target_dir.join(b);
        let dst = bin_dir.join(b);
        if !src.exists() {
            eprintln!("  ! {} not found — was it built?", src.display());
            failures += 1;
            continue;
        }
        match install_binary(&src, &dst) {
            Ok(()) => println!("  installed {}", dst.display()),
            Err(e) => {
                eprintln!("  ! could not install {} -> {}: {e}", src.display(), dst.display());
                failures += 1;
            }
        }
    }
    failures
}

/// Copy the ORT CUDA provider libraries next to the installed binary (they are
/// dlopened relative to it). ort downloads them into its own cache — not
/// target/release — so look in both places. Returns the number of failures.
fn install_provider_libs(bin_dir: &Path, target_dir: &Path, cuda: bool) -> usize {
    if !cuda {
        println!("  note: CPU build — CUDA provider libs not installed (re-run with --cuda to enable)");
        return 0;
    }
    let ort_cache = ort_provider_cache_dir();
    let mut failures = 0;
    for lib in ["libonnxruntime_providers_shared.so", "libonnxruntime_providers_cuda.so"] {
        let from_target = target_dir.join(lib);
        let from_cache = ort_cache.as_ref().map(|d| d.join(lib));
        let src = if from_target.exists() {
            from_target
        } else if let Some(p) = from_cache.filter(|p| p.exists()) {
            p
        } else {
            eprintln!("  ! {lib} not found in {} or ort's cache — CUDA will not load", target_dir.display());
            failures += 1;
            continue;
        };
        let dst = bin_dir.join(lib);
        match install_binary(&src, &dst) {
            Ok(()) => println!("  installed {} (CUDA provider)", dst.display()),
            Err(e) => {
                eprintln!("  ! could not install {}: {e}", dst.display());
                failures += 1;
            }
        }
    }
    failures
}

/// Remove temp files a previous interrupted install may have left in bin_dir.
fn sweep_stale_tmp(bin_dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(bin_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') && name.contains(".tmp-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

fn write_tray_autostart(bin_dir: &Path) -> bool {
    let autostart = home().join(".config/autostart");
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName=le souffleur tray\nExec={}\nX-GNOME-Autostart-enabled=true\n",
        bin_dir.join("souffleur-tray").display()
    );
    match std::fs::create_dir_all(&autostart).and_then(|_| std::fs::write(autostart.join("souffleur-tray.desktop"), desktop)) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("  ! could not write tray autostart: {e}");
            false
        }
    }
}

fn write_systemd_unit(repo: &Path, bin_dir: &Path) -> std::io::Result<PathBuf> {
    let unit_dir = home().join(".config/systemd/user");
    std::fs::create_dir_all(&unit_dir)?;
    let unit = format!(
        "[Unit]\nDescription=le souffleur server (:8000)\nAfter=network.target\n\n[Service]\nWorkingDirectory=%h\nEnvironment=SOUFFLEUR_FRONTEND={f}\nExecStart={b}/souffleur-server\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n",
        b = bin_dir.display(),
        f = repo.join("frontend").display()
    );
    let path = unit_dir.join("souffleur-server.service");
    std::fs::write(&path, unit)?;
    Ok(path)
}

fn path_note(bin_dir: &Path) {
    if !env::var("PATH").unwrap_or_default().split(':').any(|p| p == bin_dir.to_string_lossy()) {
        println!("  note: {} is not on PATH — add it:  export PATH=\"$HOME/.local/bin:$PATH\"", bin_dir.display());
    }
}

/// Spawn `cmd` fully detached: new session, stdio to null. Returns the child on success.
fn spawn_detached(cmd: &mut Command) -> std::io::Result<std::process::Child> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // New session so the child is not SIGHUP'd when the installer's session ends.
        unsafe { cmd.pre_exec(|| { libc::setsid(); Ok(()) }) };
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
}

fn program_on_path(name: &str) -> bool {
    if name.contains('/') {
        return Path::new(name).is_file();
    }
    env::var_os("PATH").map(|paths| {
        env::split_paths(&paths).any(|dir| {
            let p = dir.join(name);
            if !p.is_file() {
                return false;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                return p.metadata().map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false);
            }
            #[cfg(not(unix))]
            return true;
        })
    }).unwrap_or(false)
}

/// Open `url` in a Chromium-family browser (chrome:// URLs only work there).
/// xdg-open gives up on chrome:// when no well-known browser name is on PATH,
/// so probe the usual spots ourselves. Returns false if nothing was launched.
fn open_in_browser(url: &str) -> bool {
    let mut candidates: Vec<Vec<String>> = Vec::new();
    if let Ok(b) = env::var("BROWSER") {
        let mut parts: Vec<String> = b.split_whitespace().map(str::to_string).collect();
        if !parts.is_empty() {
            parts.push(url.to_string());
            candidates.push(parts);
        }
    }
    for b in ["brave", "brave-browser", "google-chrome", "google-chrome-stable", "chromium", "chromium-browser"] {
        candidates.push(vec![b.to_string(), url.to_string()]);
    }
    for b in ["/opt/brave-bin/brave", "/opt/google/chrome/google-chrome"] {
        candidates.push(vec![b.to_string(), url.to_string()]);
    }
    for app in ["com.brave.Browser", "com.google.Chrome", "org.chromium.Chromium"] {
        let installed = Command::new("flatpak")
            .args(["info", app])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if installed {
            candidates.push(vec!["flatpak".to_string(), "run".to_string(), app.to_string(), url.to_string()]);
        }
    }
    for c in candidates {
        if !program_on_path(&c[0]) {
            continue;
        }
        let mut cmd = Command::new(&c[0]);
        cmd.args(&c[1..]);
        match spawn_detached(&mut cmd) {
            Ok(_) => {
                println!("  opened {url} in {}", c[0]);
                return true;
            }
            Err(_) => continue,
        }
    }
    false
}

/// Kill any running tray and start a fresh, fully detached one from bin_dir
/// (new session, stdio to null — survives the installer's session ending).
/// No-op without a graphical session.
fn restart_tray(bin_dir: &Path) {
    if env::var_os("WAYLAND_DISPLAY").is_none() && env::var_os("DISPLAY").is_none() {
        println!("  no graphical session — tray not started (autostart written)");
        return;
    }
    let was_running = Command::new("pkill")
        .arg("-x")
        .arg("souffleur-tray")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let mut tray_cmd = Command::new(bin_dir.join("souffleur-tray"));
    let spawned = spawn_detached(&mut tray_cmd);
    match spawned {
        Ok(_) => println!("  tray {}", if was_running { "restarted" } else { "started" }),
        Err(e) => eprintln!("  ! could not start tray: {e}"),
    }
}

/// ollama-style clean install: no questions asked. Stops the service, installs
/// every binary (atomically, over running processes), (re)enables and restarts
/// the systemd user service, restarts the tray, re-registers the native host.
/// Keeps your config and downloaded models.
async fn install_clean(opts: &InstallOpts) {
    let repo = env::current_dir().expect("run from the repo root");
    let target_dir = repo.join("target").join("release");
    let bin_dir = home().join(".local/bin");
    let cuda = opts.cuda.unwrap_or_else(nvidia_smi_ok);

    println!("\nle souffleur — clean install\n");
    println!(
        "  build: {}",
        if cuda { "CUDA enabled (nvidia-smi detected — use --no-cuda to opt out)" } else { "CPU (pass --cuda to enable the CUDA provider)" }
    );

    // Build first: if this fails, the running installation is left untouched.
    if !build_workspace(&repo, cuda) {
        eprintln!("\n  build failed — nothing was installed.");
        std::process::exit(1);
    }

    let was_active = Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", "souffleur-server.service"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if was_active {
        println!("  stopping souffleur-server");
        sh("systemctl", &["--user", "stop", "souffleur-server.service"], None);
    }

    sweep_stale_tmp(&bin_dir);
    let mut failures = install_binaries(&bin_dir, &target_dir, &["souffleur", "souffleur-server", "souffleur-speak", "souffleur-tray", "souffleur-native-host"]);
    failures += install_provider_libs(&bin_dir, &target_dir, cuda);

    // config: keep existing, create a default one on first install
    let cfg_path = config::config_path();
    if cfg_path.exists() {
        let cfg = config::load();
        println!("  config kept: {} ({} · {:.2}x · {})", cfg_path.display(), cfg.voice_id, cfg.speed, cfg.device);
    } else if config::save(&config::Config::default()).is_ok() {
        println!("  config created: {} (defaults)", cfg_path.display());
    } else {
        eprintln!("  ! could not write default config at {}", cfg_path.display());
        failures += 1;
    }

    // systemd user service
    match write_systemd_unit(&repo, &bin_dir) {
        Ok(p) => println!("  systemd unit: {}", p.display()),
        Err(e) => {
            eprintln!("  ! could not write systemd unit: {e}");
            failures += 1;
        }
    }
    sh("systemctl", &["--user", "daemon-reload"], None);
    if sh("systemctl", &["--user", "enable", "--now", "souffleur-server.service"], None) {
        println!("  service enabled and running: souffleur-server.service");
    } else {
        eprintln!("  ! could not enable the service — start it manually with: souffleur-server");
    }

    // tray: autostart + fresh instance
    write_tray_autostart(&bin_dir);
    restart_tray(&bin_dir);

    // browser extension + native messaging host
    if !sh("bash", &["extension/build.sh"], Some(&repo)) {
        eprintln!("  ! extension build failed — browser extension not rebuilt");
    }
    if !install_native_host(&bin_dir) {
        eprintln!("  ! native host registration failed — the extension will fall back to browser Kokoro.");
    }

    path_note(&bin_dir);

    if let Some(selection) = &opts.models {
        let codes: Vec<&str> = if selection.is_empty() {
            ALL_LANGUAGES.iter().map(|(c, _)| *c).collect()
        } else {
            selection.iter().map(String::as_str).collect()
        };
        if sh("bash", &["-c", &model_download_script(&codes)], None) {
            write_language_filter(&codes);
            println!("  models downloaded ({})", codes.join(", "));
        } else {
            eprintln!("  ! model download failed");
            failures += 1;
        }
    } else {
        let missing = missing_models();
        if !missing.is_empty() {
            println!("  note: speech models missing: {}", missing.join(", "));
            println!("        run `souffleur install --with-models` (all languages) or `--with-models=en,fr` to fetch them");
        }
    }

    println!("\nDone.");
    println!("  server    → http://localhost:8000  (systemctl --user status souffleur-server)");
    println!("  tray      → souffleur-tray (relaunched; autostart on login)");
    println!("  extension → {} (chrome://extensions → Load unpacked)", repo.join("extension").display());
    println!("  voice     → souffleur config");
    if failures > 0 {
        eprintln!("\n  completed with {failures} error(s) — see lines marked '!' above");
        std::process::exit(1);
    }
}

async fn cmd_install(opts: InstallOpts) {
    // Terminal in front of the user → wizard; otherwise (scripts, CI, pipes)
    // → unattended clean install. --yes forces the latter, --interactive the former.
    let interactive = opts.interactive || (!opts.yes && std::io::stdin().is_terminal());
    if interactive {
        if !std::io::stdin().is_terminal() {
            eprintln!("--interactive needs a terminal; run without it for the clean install.");
            std::process::exit(2);
        }
        return install_interactive(&opts).await;
    }
    install_clean(&opts).await;
}

/// The original wizard: asks before every step.
async fn install_interactive(opts: &InstallOpts) {
    let theme = ColorfulTheme::default();
    let repo = env::current_dir().expect("run from the repo root");
    let target_dir = repo.join("target").join("release");
    let bin_dir = home().join(".local/bin");
    let cuda = opts.cuda.unwrap_or_else(nvidia_smi_ok);

    println!("\nle souffleur — installer\n");
    println!(
        "  build: {}",
        if cuda { "CUDA enabled (nvidia-smi detected — use --no-cuda to opt out)" } else { "CPU (pass --cuda to enable the CUDA provider)" }
    );

    let options = [
        "Server — souffleur-server on :8000 (Rust: extraction + Kokoro + Kitten)",
        "Daemon — souffleur-speak (read the selection)",
        "Tray widget — souffleur-tray (voice, speed & device menu)",
        "Browser extension — build + load-unpacked instructions",
        "Native messaging host — lets the browser extension start the server when it's not running",
    ];
    let picked: Vec<usize> = match MultiSelect::with_theme(&theme)
        .with_prompt("Install what?  (space toggles, enter confirms)")
        .items(&options)
        .defaults(&[true, true, true, true, true])
        .interact()
    {
        Ok(p) => p,
        Err(e) => {
            eprintln!("  ! could not read selection: {e}");
            std::process::exit(2);
        }
    };

    // ---- 1. build
    if picked.contains(&0) || picked.contains(&1) || picked.contains(&2) || picked.contains(&4) {
        if !build_workspace(&repo, cuda) {
            eprintln!("\n  build failed — nothing was installed.");
            std::process::exit(1);
        }
    }

    // ---- 2. binaries -> ~/.local/bin
    let mut bins: Vec<&str> = vec!["souffleur"];
    if picked.contains(&0) { bins.push("souffleur-server"); }
    if picked.contains(&1) { bins.push("souffleur-speak"); }
    if picked.contains(&2) { bins.push("souffleur-tray"); }
    if picked.contains(&4) { bins.push("souffleur-native-host"); }
    install_binaries(&bin_dir, &target_dir, &bins);
    install_provider_libs(&bin_dir, &target_dir, cuda);
    path_note(&bin_dir);

    // ---- 3. voice + speed (voices from /tts/providers; fallback = 4 Kokoro presets)
    let voices = provider_voices().await;
    let cfg = pick_config(&theme, &voices);
    config::save(&cfg).ok();
    println!("  config -> {}  ({} · {:.2}x)", config::config_path().display(), cfg.voice_id, cfg.speed);

    // ---- 4. models (optional)
    if picked.contains(&0)
        && ask_yes("Download the speech models now? (Kokoro ~340 MB + Kitten ~90 MB → ~/.cache/le-souffleur)", true)
    {
        // Which languages? The selection governs both engines: unselected
        // languages are hidden from every voice list and their engines refuse
        // to synthesize them. English also gates the Kokoro model.
        let labels: Vec<String> = ALL_LANGUAGES.iter().map(|(code, name)| format!("{code} — {name}")).collect();
        // Default to whatever the current filter shows (all 16 if no filter).
        let current = selected_languages();
        let all_selected: Vec<bool> = ALL_LANGUAGES
            .iter()
            .map(|(code, _)| current.as_ref().map(|s| s.iter().any(|l| l == code)).unwrap_or(true))
            .collect();
        let picked_langs = dialoguer::MultiSelect::with_theme(&theme)
            .with_prompt("Which languages? (space toggles, enter confirms — unselected languages are hidden everywhere; English also gates the Kokoro model)")
            .items(&labels)
            .defaults(&all_selected)
            .interact()
            .unwrap_or_else(|_| (0..ALL_LANGUAGES.len()).collect());
        let picked_langs: Vec<usize> = picked_langs.into_iter().filter(|&i| i < ALL_LANGUAGES.len()).collect();

        if picked_langs.is_empty() {
            println!("  ! at least one language is required to download models; downloading nothing and writing no filter.");
        } else {
            let codes: Vec<&str> = picked_langs.iter().map(|&i| ALL_LANGUAGES[i].0).collect();
            let include_kokoro = codes.contains(&"en");
            sh("bash", &["-c", &model_download_script(&codes)], None);

            // Write (or clear) the shared filter file.
            write_language_filter(&codes);

            if include_kokoro {
                println!("  Languages limited to: {} (Kokoro included)", codes.join(" "));
            } else {
                println!("  Languages limited to: {} (Kokoro skipped — requires English)", codes.join(" "));
            }
            println!("  Already-downloaded voice files for other languages are kept; re-run the installer with all 16 languages selected to remove the filter.");
        }
    }

    // ---- 5. autostart (one systemd user unit for the server; tray autostart)
    if picked.contains(&0) && ask_yes("Start the local proxy automatically at login? (systemd user service)", true) {
        match write_systemd_unit(&repo, &bin_dir) {
            Ok(p) => println!("  systemd unit: {}", p.display()),
            Err(e) => eprintln!("  ! could not write systemd unit: {e}"),
        }
        sh("systemctl", &["--user", "daemon-reload"], None);
        sh("systemctl", &["--user", "enable", "--now", "souffleur-server.service"], None);
        // If the service was already running, restart it so it picks up the new binary.
        let was_active = Command::new("systemctl")
            .args(["--user", "is-active", "--quiet", "souffleur-server.service"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if was_active {
            sh("systemctl", &["--user", "restart", "souffleur-server.service"], None);
            println!("  service restarted to pick up the new binary");
        }
    }
    if picked.contains(&2) {
        write_tray_autostart(&bin_dir);
        if ask_yes("Start the tray widget now?", true) {
            restart_tray(&bin_dir);
        }
    }

    // ---- 6. extension
    if picked.contains(&3) {
        sh("bash", &["extension/build.sh"], Some(&repo));
        let ext = repo.join("extension");
        println!("  extension built at {}", ext.display());
        println!("  Chrome -> chrome://extensions -> Developer mode -> Load unpacked -> that folder");
        if ask_yes("Open chrome://extensions now?", true) {
            if !open_in_browser("chrome://extensions") {
                println!("  ! no Chromium-family browser found — open chrome://extensions manually");
            }
        }
    }

    // ---- 7. native messaging host (lets the extension start the server on demand)
    if picked.contains(&4) && !install_native_host(&bin_dir) {
        println!("  ! native host registration failed — the extension will fall back to browser Kokoro.");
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
