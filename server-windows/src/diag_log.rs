use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::mpsc::{self, SyncSender};
use std::sync::OnceLock;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
    THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_LOWEST, THREAD_PRIORITY_TIME_CRITICAL,
};

use crate::config::AppConfig;

enum LogTarget {
    Diag,
    Spike,
    Flow,
}

static LOGGER_TX: OnceLock<SyncSender<(LogTarget, String)>> = OnceLock::new();

pub fn set_current_thread_low_priority() -> i32 {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        GetThreadPriority(GetCurrentThread())
    }
}

pub fn set_current_thread_lowest_priority() -> i32 {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
        GetThreadPriority(GetCurrentThread())
    }
}

pub fn set_current_thread_high_priority() -> i32 {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        GetThreadPriority(GetCurrentThread())
    }
}

pub fn set_current_thread_time_critical() -> i32 {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        GetThreadPriority(GetCurrentThread())
    }
}

pub fn timestamp_hms_ms() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = now.as_secs();
    let ms = now.subsec_millis();
    // Local-ish UTC-3 offset display (or UTC epoch hh:mm:ss.mmm)
    let secs_day = total_secs % 86_400;
    let h = secs_day / 3600;
    let m = (secs_day % 3600) / 60;
    let s = secs_day % 60;
    format!("{h:02}:{m:02}:{s:02}.{ms:03}Z")
}

fn sender() -> &'static SyncSender<(LogTarget, String)> {
    LOGGER_TX.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<(LogTarget, String)>(512);
        let _ = thread::Builder::new()
            .name("async-diag-logger".to_string())
            .spawn(move || {
                set_current_thread_lowest_priority();
                while let Ok((target, line)) = rx.recv() {
                    let Some(dir) = AppConfig::app_data_dir() else {
                        continue;
                    };
                    let _ = fs::create_dir_all(&dir);
                    let filename = match target {
                        LogTarget::Diag => "pc_diag.log",
                        LogTarget::Spike => "spikes.log",
                        LogTarget::Flow => "flow.log",
                    };
                    if let Ok(mut f) = OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(dir.join(filename))
                    {
                        let _ = writeln!(f, "{line}");
                    }
                }
            });
        tx
    })
}

/// Non-blocking log to `%APPDATA%\UsbWave\pc_diag.log` (never blocks audio/network threads).
pub fn log_diag(msg: String) {
    let _ = sender().try_send((LogTarget::Diag, format!("[{}] {msg}", timestamp_hms_ms())));
}

/// Non-blocking log to `%APPDATA%\UsbWave\spikes.log` (never blocks audio/network threads).
pub fn log_spike(msg: String) {
    let _ = sender().try_send((LogTarget::Spike, format!("[{}] {msg}", timestamp_hms_ms())));
}

/// Non-blocking log to `%APPDATA%\UsbWave\flow.log`.
pub fn log_flow_async(msg: String) {
    let _ = sender().try_send((LogTarget::Flow, format!("[{}] {msg}", timestamp_hms_ms())));
}
