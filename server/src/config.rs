//! Shared user config for the terminal-side tools (CLI, daemon, tray).
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

fn default_voice() -> String { "af_heart".to_string() }
fn default_speed() -> f32 { 1.0 }
fn default_enabled() -> bool { true }
fn default_device() -> Device { Device::Cpu }

/// Which device the TTS engines should run ONNX inference on.
/// `cuda` only takes effect when the server is built with `--features cuda`;
/// otherwise it falls back to CPU with a warning.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    #[default]
    Cpu,
    Cuda,
}

impl Device {
    pub fn as_str(&self) -> &'static str {
        match self {
            Device::Cpu => "cpu",
            Device::Cuda => "cuda",
        }
    }
}

impl std::fmt::Display for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    #[serde(default = "default_voice")]
    pub voice_id: String,
    #[serde(default = "default_speed")]
    pub speed: f32,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default = "default_device")]
    pub device: Device,
}

impl Default for Config {
    fn default() -> Self {
        Config { voice_id: default_voice(), speed: default_speed(), enabled: true, device: Device::Cpu }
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
        Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
            eprintln!(
                "souffleur: warning: cannot parse {} ({e}); using defaults",
                config_path().display()
            );
            Config::default()
        }),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_defaults_to_cpu_when_missing() {
        let cfg: Config = toml::from_str("voice_id = \"af_heart\"\nspeed = 1.0\nenabled = true\n").unwrap();
        assert_eq!(cfg.device, Device::Cpu);
    }

    #[test]
    fn device_roundtrip() {
        for device in [Device::Cpu, Device::Cuda] {
            let cfg = Config { device, ..Config::default() };
            let text = toml::to_string(&cfg).unwrap();
            let back: Config = toml::from_str(&text).unwrap();
            assert_eq!(back.device, device);
        }
    }

    #[test]
    fn device_serializes_lowercase() {
        let text = toml::to_string(&Config { device: Device::Cuda, ..Config::default() }).unwrap();
        assert!(text.contains("device = \"cuda\""), "got: {text}");
    }
}
