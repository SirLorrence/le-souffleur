//! Ephemeral runtime state shared by souffleur-speak (writer) and souffleur-tray (reader).
//! Lives in $XDG_RUNTIME_DIR (tmpfs); disappears on logout.
use std::fs;
use std::path::PathBuf;

pub fn state_path() -> PathBuf {
    match std::env::var("XDG_RUNTIME_DIR") {
        Ok(dir) if !dir.is_empty() => PathBuf::from(dir).join("souffleur-speak.state"),
        _ => PathBuf::from("/tmp/souffleur-speak.state"),
    }
}

pub fn write(s: &str) { let _ = fs::write(state_path(), s); }

pub fn read() -> Option<String> {
    fs::read_to_string(state_path()).ok().map(|s| s.trim().to_string())
}

pub fn clear() { let _ = fs::remove_file(state_path()); }