// souffleur-speak — read the current selection (or clipboard) through the local server.
// Press the hotkey while it is speaking: it stops.  Flags: --clip --text T --voice ID --speed N --server URL

use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use souffleur_server::{config, state};

fn pidfile() -> PathBuf {
    match env::var("XDG_RUNTIME_DIR") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir).join("souffleur-speak.pid"),
        _ => PathBuf::from("/tmp/souffleur-speak.pid"),
    }
}

fn active_pid() -> Option<u32> {
    let raw = fs::read_to_string(pidfile()).ok()?;
    let pid: u32 = raw.trim().parse().ok()?;
    if PathBuf::from(format!("/proc/{pid}")).exists() { Some(pid) } else { None }
}

fn cleanup() {
    let _ = fs::remove_file(pidfile());
    state::clear();
}

fn read_selection(clip: bool) -> Option<String> {
    let args: &[&str] = if clip {
        &["--no-newline", "--type", "text"]
    } else {
        &["--primary", "--no-newline", "--type", "text"]
    };
    let out = Command::new("wl-paste").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

#[tokio::main]
async fn main() {
    // Second press = stop.
    if let Some(pid) = active_pid() {
        let _ = Command::new("kill").arg(pid.to_string()).status();
        cleanup();
        return;
    }

    let cfg = config::load();
    if !cfg.enabled {
        eprintln!("le souffleur: disabled (enable it from the tray)");
        std::process::exit(0);
    }
    let mut clip = false;
    let mut given_text: Option<String> = None;
    let mut voice = cfg.voice_id.clone();
    let mut speed = cfg.speed;
    let mut server = String::from("http://127.0.0.1:8000");
    let mut args = env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--clip" => clip = true,
            "--text" => given_text = args.next(),
            "--voice" => voice = args.next().unwrap_or(voice),
            "--speed" => speed = args.next().and_then(|v| v.parse().ok()).unwrap_or(speed),
            "--server" => server = args.next().unwrap_or(server),
            _ => {}
        }
    }

    let Some(text) = given_text.or_else(|| read_selection(clip)) else {
        eprintln!("le souffleur: nothing selected (is wl-clipboard installed?)");
        std::process::exit(1);
    };

    let _ = fs::write(pidfile(), std::process::id().to_string());
    state::write("buffering");

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{server}/speak"))
        .json(&serde_json::json!({ "text": text, "voice_id": voice, "speed": speed }))
        .send()
        .await;

    let bytes = match resp {
        Ok(r) if r.status().is_success() => r.bytes().await.unwrap_or_default(),
        Ok(r) => {
            eprintln!("le souffleur: server said {}", r.status());
            cleanup();
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("le souffleur: server unreachable at {server} ({e})");
            cleanup();
            std::process::exit(1);
        }
    };

    state::write("speaking");
    let mut child = match Command::new("pw-play").arg("-").stdin(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("le souffleur: cannot run pw-play ({e})");
            cleanup();
            std::process::exit(1);
        }
    };
    if let Some(stdin) = child.stdin.as_mut() {
        let _ = stdin.write_all(&bytes);
    }
    let _ = child.wait();
    cleanup();
}