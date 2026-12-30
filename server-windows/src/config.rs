use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::i18n::Lang;
use crate::protocol::{
    DEFAULT_PORT, DEFAULT_TARGET_BUFFER_MS, MAX_TARGET_BUFFER_MS, MIN_TARGET_BUFFER_MS,
};

fn default_target_buffer_ms() -> u16 {
    DEFAULT_TARGET_BUFFER_MS
}

fn default_tether_ip() -> String {
    "192.168.42.129".to_string()
}

fn default_auto_adapt() -> bool {
    true
}

fn default_gain_pct() -> u16 {
    100
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TransportMode {
    AdbReverse,
    UsbTethering,
    #[default]
    UsbTetheringUdp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub auto_connect: bool,
    pub last_device_serial: Option<String>,
    pub port: u16,
    #[serde(default = "default_target_buffer_ms")]
    pub target_buffer_ms: u16,
    #[serde(default = "default_auto_adapt")]
    pub auto_adapt: bool,
    #[serde(default)]
    pub transport_mode: TransportMode,
    #[serde(default = "default_tether_ip")]
    pub tether_ip: String,
    #[serde(default)]
    pub language: Option<Lang>,
    /// Optional friendly name of Windows render device to capture via WASAPI loopback (`None` = default).
    #[serde(default)]
    pub capture_device: Option<String>,
    /// Stream gain percentage (0..=150, default 100%).
    #[serde(default = "default_gain_pct")]
    pub gain_pct: u16,
    /// Pause PCM transmission during prolonged silence (keep-alive every 500 ms) to save phone battery.
    #[serde(default = "default_true")]
    pub silence_power_save: bool,
    /// Check GitHub Releases once on startup for newer versions (no telemetry).
    #[serde(default = "default_true")]
    pub check_updates: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            auto_connect: false,
            last_device_serial: None,
            port: DEFAULT_PORT,
            target_buffer_ms: DEFAULT_TARGET_BUFFER_MS,
            auto_adapt: true,
            transport_mode: TransportMode::UsbTetheringUdp,
            tether_ip: default_tether_ip(),
            language: None,
            capture_device: None,
            gain_pct: 100,
            silence_power_save: true,
            check_updates: true,
        }
    }
}

impl AppConfig {
    pub fn app_data_dir() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA").map(PathBuf::from)?;
        Some(base.join("UsbWave"))
    }

    fn config_path() -> Option<PathBuf> {
        Some(Self::app_data_dir()?.join("config.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };

        match fs::read_to_string(&path) {
            Ok(data) => {
                let clean = data.trim_start_matches('\u{feff}');
                let mut cfg: Self = serde_json::from_str(clean).unwrap_or_default();
                cfg.target_buffer_ms = cfg
                    .target_buffer_ms
                    .clamp(MIN_TARGET_BUFFER_MS, MAX_TARGET_BUFFER_MS);
                cfg.gain_pct = cfg.gain_pct.min(150);
                cfg
            }
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(&path, json);
        }
    }
}
