//! Shared user config for the terminal-side tools (CLI, daemon, tray).
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

fn default_voice() -> String { "af_heart".to_string() }
fn default_speed() -> f32 { 1.0 }
fn default_enabled() -> bool { true }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    #[serde(default = "default_voice")]
    pub voice_id: String,
    #[serde(default = "default_speed")]
    pub speed: f32,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { voice_id: default_voice(), speed: default_speed(), enabled: true }
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            PathBuf::from(home).join(".config")
        });
    base.join("souffleur").join("config.toml")
}

pub fn load() -> Config {
    match fs::read_to_string(config_path()) {
        Ok(s) => toml::from_str(&s).unwrap_or_default(),
        Err(_) => Config::default(),
    }
}

pub fn save(cfg: &Config) -> std::io::Result<()> {
    let p = config_path();
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&p, toml::to_string(cfg).unwrap_or_default())
}
