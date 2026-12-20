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

/// Partial update of the user's `voice_id` / `speed` from the HTTP API.
/// Anything not present in the patch is left untouched.
#[derive(Deserialize, Default)]
pub struct ConfigPatch {
    pub voice_id: Option<String>,
    pub speed: Option<f32>,
}

/// Merge a patch into `cfg`, validating as we go. Returns the updated config.
/// Voice ids are trimmed, must be non-empty and at most 200 chars (the engines
/// resolve them at synthesis time; an unknown id is not an error here). Speed
/// must be finite and within [0.25, 4.0].
pub fn apply_patch(cfg: &mut Config, patch: ConfigPatch) -> Result<(), String> {
    if let Some(v) = patch.voice_id {
        let v = v.trim().to_string();
        if v.is_empty() {
            return Err("voice_id must not be empty".into());
        }
        if v.len() > 200 {
            return Err("voice_id is too long (max 200 chars)".into());
        }
        cfg.voice_id = v;
    }
    if let Some(s) = patch.speed {
        if !s.is_finite() || !(0.25..=4.0).contains(&s) {
            return Err("speed must be a finite number between 0.25 and 4.0".into());
        }
        cfg.speed = s;
    }
    Ok(())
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
    fn apply_patch_updates_only_given_fields() {
        let mut cfg = Config::default();
        apply_patch(&mut cfg, ConfigPatch { voice_id: Some("  kitten:eleanor-en ".into()), speed: None }).unwrap();
        assert_eq!(cfg.voice_id, "kitten:eleanor-en");
        assert_eq!(cfg.speed, 1.0);
        apply_patch(&mut cfg, ConfigPatch { voice_id: None, speed: Some(1.5) }).unwrap();
        assert_eq!(cfg.voice_id, "kitten:eleanor-en");
        assert_eq!(cfg.speed, 1.5);
    }

    #[test]
    fn apply_patch_rejects_bad_input() {
        let mut cfg = Config::default();
        assert!(apply_patch(&mut cfg, ConfigPatch { voice_id: Some("   ".into()), speed: None }).is_err());
        assert!(apply_patch(&mut cfg, ConfigPatch { voice_id: Some("x".repeat(201)), speed: None }).is_err());
        assert!(apply_patch(&mut cfg, ConfigPatch { voice_id: None, speed: Some(0.0) }).is_err());
        assert!(apply_patch(&mut cfg, ConfigPatch { voice_id: None, speed: Some(f32::NAN) }).is_err());
        assert!(apply_patch(&mut cfg, ConfigPatch { voice_id: None, speed: Some(f32::INFINITY) }).is_err());
        assert!(apply_patch(&mut cfg, ConfigPatch { voice_id: None, speed: Some(4.01) }).is_err());
        assert_eq!(cfg.voice_id, "af_heart"); // untouched on error
        assert_eq!(cfg.speed, 1.0);
    }

    #[test]
    fn device_serializes_lowercase() {
        let text = toml::to_string(&Config { device: Device::Cuda, ..Config::default() }).unwrap();
        assert!(text.contains("device = \"cuda\""), "got: {text}");
    }
}
