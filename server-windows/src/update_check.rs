use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

use crate::diag_log;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub latest_tag: String,
    pub release_url: String,
}

fn parse_semver(tag: &str) -> Option<(u32, u32, u32)> {
    let clean = tag.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts
        .next()
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Some((major, minor, patch))
}

fn is_newer(latest_tag: &str, current: &str) -> bool {
    match (parse_semver(latest_tag), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Performs a single lightweight, telemetry-free check against GitHub Releases API
/// on a low-priority background thread using Windows' built-in `curl.exe`.
pub fn spawn_check(slot: Arc<Mutex<Option<UpdateInfo>>>) {
    let _ = thread::Builder::new()
        .name("update-checker".to_string())
        .spawn(move || {
            diag_log::set_current_thread_lowest_priority();
            let out = Command::new("curl.exe")
                .args([
                    "-sS",
                    "--max-time",
                    "4",
                    "-H",
                    "Accept: application/vnd.github+json",
                    "-H",
                    "User-Agent: UsbWave",
                    "https://api.github.com/repos/dunkeltrolll/UsbWave/releases/latest",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output();

            let Ok(output) = out else {
                return;
            };
            if !output.status.success() {
                return;
            }
            let Ok(val) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
                return;
            };
            let Some(tag) = val.get("tag_name").and_then(|v| v.as_str()) else {
                return;
            };
            let url = val
                .get("html_url")
                .and_then(|v| v.as_str())
                .unwrap_or("https://github.com/dunkeltrolll/UsbWave/releases/latest")
                .to_string();

            if is_newer(tag, CURRENT_VERSION) {
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(UpdateInfo {
                        latest_tag: tag.to_string(),
                        release_url: url,
                    });
                }
            }
        });
}
