use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const ANDROID_PACKAGE: &str = "com.audioshare.usb";
pub const ANDROID_SERVICE: &str = "com.audioshare.usb/.AudioStreamService";
pub const ANDROID_ACTIVITY: &str = "com.audioshare.usb/.MainActivity";
pub const EXPECTED_APK_VERSION_CODE: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub state: String,
    pub model: String,
}

impl AdbDevice {
    #[allow(dead_code)]
    pub fn display_name(&self) -> String {
        if self.model.is_empty() {
            self.serial.clone()
        } else {
            format!("{} ({})", self.model.replace('_', " "), self.serial)
        }
    }

    pub fn is_ready(&self) -> bool {
        self.state == "device"
    }
}

/// Locates `adb.exe`:
/// 1. In system PATH
/// 2. Next to the executable (`./platform-tools/adb.exe` or `./adb.exe`)
/// 3. In `%ANDROID_HOME%`, `%ANDROID_SDK_ROOT%`, or `%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe`
pub fn find_adb() -> Option<PathBuf> {
    // 1. Check PATH
    if let Ok(out) = Command::new("where")
        .arg("adb.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if let Some(first) = stdout.lines().next() {
                let p = PathBuf::from(first.trim());
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }

    // 2. Check next to executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidates = [
                dir.join("platform-tools").join("adb.exe"),
                dir.join("adb.exe"),
            ];
            for c in candidates {
                if c.exists() {
                    return Some(c);
                }
            }
        }
    }

    // 3. Check standard Android SDK paths
    let mut sdk_roots = Vec::new();
    if let Ok(v) = std::env::var("ANDROID_HOME") {
        sdk_roots.push(PathBuf::from(v));
    }
    if let Ok(v) = std::env::var("ANDROID_SDK_ROOT") {
        sdk_roots.push(PathBuf::from(v));
    }
    if let Ok(v) = std::env::var("LOCALAPPDATA") {
        sdk_roots.push(PathBuf::from(v).join("Android").join("Sdk"));
    }

    for root in sdk_roots {
        let p = root.join("platform-tools").join("adb.exe");
        if p.exists() {
            return Some(p);
        }
    }

    None
}

/// Searches for the companion Android APK in common locations relative to the exe or repo.
pub fn find_apk() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("UsbWave.apk"));
            candidates.push(dir.join("audioshare-usb.apk"));
            candidates.push(dir.join("app-debug.apk"));
            candidates.push(dir.join("app-release.apk"));
            // When running from server-windows/target/release or target/debug in the monorepo
            if let Some(repo_root) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
                candidates.push(
                    repo_root
                        .join("client-android")
                        .join("app")
                        .join("build")
                        .join("outputs")
                        .join("apk")
                        .join("debug")
                        .join("app-debug.apk"),
                );
                candidates.push(
                    repo_root
                        .join("client-android")
                        .join("app")
                        .join("build")
                        .join("outputs")
                        .join("apk")
                        .join("release")
                        .join("app-release.apk"),
                );
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("UsbWave.apk"));
        candidates.push(cwd.join("audioshare-usb.apk"));
        candidates.push(cwd.join("app-debug.apk"));
        candidates.push(
            cwd.join("client-android")
                .join("app")
                .join("build")
                .join("outputs")
                .join("apk")
                .join("debug")
                .join("app-debug.apk"),
        );
        candidates.push(
            cwd.join("..")
                .join("client-android")
                .join("app")
                .join("build")
                .join("outputs")
                .join("apk")
                .join("debug")
                .join("app-debug.apk"),
        );
    }

    candidates.into_iter().find(|p| p.exists())
}

fn run_adb(adb_path: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new(adb_path)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Falha ao executar adb: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if output.status.success() {
        Ok(stdout)
    } else {
        let msg = if !stderr.is_empty() { stderr } else { stdout };
        Err(msg)
    }
}

pub fn list_devices(adb_path: &Path) -> Result<Vec<AdbDevice>, String> {
    let stdout = run_adb(adb_path, &["devices", "-l"])?;
    let mut devices = Vec::new();
    for line in stdout.lines().skip(1) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('*') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let Some(state) = parts.next() else {
            continue;
        };
        let mut model = String::new();
        for token in parts {
            if let Some(m) = token.strip_prefix("model:") {
                model = m.to_string();
                break;
            }
        }
        devices.push(AdbDevice {
            serial: serial.to_string(),
            state: state.to_string(),
            model,
        });
    }
    Ok(devices)
}

pub fn setup_reverse(adb_path: &Path, serial: &str, port: u16) -> Result<(), String> {
    let spec = format!("tcp:{port}");
    run_adb(adb_path, &["-s", serial, "reverse", &spec, &spec])?;
    Ok(())
}

pub fn remove_reverse(adb_path: &Path, serial: &str, port: u16) {
    let spec = format!("tcp:{port}");
    let _ = run_adb(adb_path, &["-s", serial, "reverse", "--remove", &spec]);
}

pub fn is_app_installed(adb_path: &Path, serial: &str) -> bool {
    match run_adb(
        adb_path,
        &["-s", serial, "shell", "pm", "list", "packages", ANDROID_PACKAGE],
    ) {
        Ok(out) => out.lines().any(|l| l.trim() == format!("package:{ANDROID_PACKAGE}")),
        Err(_) => false,
    }
}

pub fn installed_apk_version_code(adb_path: &Path, serial: &str) -> Option<u32> {
    let out = run_adb(
        adb_path,
        &["-s", serial, "shell", "dumpsys", "package", ANDROID_PACKAGE],
    )
    .ok()?;
    for line in out.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("versionCode=") {
            if let Some(num_str) = rest.split_whitespace().next() {
                if let Ok(v) = num_str.parse::<u32>() {
                    return Some(v);
                }
            }
        }
    }
    None
}

pub fn install_apk_if_needed(adb_path: &Path, serial: &str) -> Result<bool, String> {
    let installed = is_app_installed(adb_path, serial);
    if installed {
        let current_ver = installed_apk_version_code(adb_path, serial).unwrap_or(0);
        if current_ver >= EXPECTED_APK_VERSION_CODE {
            return Ok(false);
        }
        // Installed APK is older than expected: update automatically if local APK is available
        if let Some(apk) = find_apk() {
            let apk_str = apk.to_string_lossy().to_string();
            let _ = run_adb(adb_path, &["-s", serial, "install", "-r", &apk_str]);
            return Ok(true);
        }
        return Ok(false);
    }
    let Some(apk) = find_apk() else {
        return Err(
            "App Android não instalado e APK não encontrado (compile client-android ou coloque UsbWave.apk na pasta do servidor)."
                .to_string(),
        );
    };
    let apk_str = apk.to_string_lossy().to_string();
    run_adb(adb_path, &["-s", serial, "install", "-r", &apk_str])?;
    Ok(true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioRouteKind {
    Speaker,
    Wired,
    UsbHeadset,
    Bluetooth,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioRouteInfo {
    pub kind: AudioRouteKind,
    pub raw_label: String,
    pub is_bluetooth: bool,
}

impl Default for AudioRouteInfo {
    fn default() -> Self {
        Self {
            kind: AudioRouteKind::Unknown,
            raw_label: String::new(),
            is_bluetooth: false,
        }
    }
}

/// Attempts to enable USB Tethering (RNDIS/NCM) via ADB without root.
/// Returns a log list of `(command, succeeded, output)` for every attempted command.
pub fn try_enable_usb_tethering_adb(adb_path: &Path, serial: &str) -> Vec<(String, bool, String)> {
    let commands: &[(&str, &[&str])] = &[
        (
            "svc usb setFunctions rndis",
            &["-s", serial, "shell", "svc", "usb", "setFunctions", "rndis"],
        ),
        (
            "svc usb setFunctions ncm",
            &["-s", serial, "shell", "svc", "usb", "setFunctions", "ncm"],
        ),
        (
            "cmd connectivity tether",
            &["-s", serial, "shell", "cmd", "connectivity", "tether"],
        ),
    ];

    let mut results = Vec::new();
    for (label, args) in commands {
        match run_adb(adb_path, args) {
            Ok(out) => {
                let lower = out.to_lowercase();
                let denied = lower.contains("securityexception")
                    || lower.contains("permission")
                    || lower.contains("unknown command")
                    || lower.contains("no shell command")
                    || lower.contains("error");
                results.push((label.to_string(), !denied, out));
            }
            Err(err) => {
                results.push((label.to_string(), false, err));
            }
        }
    }
    results
}

/// Detects the active STREAM_MUSIC audio output route on Android via `dumpsys audio`.
pub fn detect_audio_route(adb_path: &Path, serial: &str) -> AudioRouteInfo {
    let Ok(out) = run_adb(adb_path, &["-s", serial, "shell", "dumpsys", "audio"]) else {
        return AudioRouteInfo::default();
    };
    let mut in_music = false;
    for line in out.lines() {
        let t = line.trim();
        if t.starts_with("- STREAM_MUSIC:") {
            in_music = true;
            continue;
        }
        if in_music && t.starts_with("- STREAM_") {
            break;
        }
        if in_music && t.starts_with("Devices:") {
            let lower = t.to_lowercase();
            if lower.contains("bt_a2dp") || lower.contains("ble_headset") || lower.contains("bt_sco")
            {
                return AudioRouteInfo {
                    kind: AudioRouteKind::Bluetooth,
                    raw_label: "Bluetooth A2DP".to_string(),
                    is_bluetooth: true,
                };
            } else if lower.contains("usb_headset") || lower.contains("usb_device") {
                return AudioRouteInfo {
                    kind: AudioRouteKind::UsbHeadset,
                    raw_label: String::new(),
                    is_bluetooth: false,
                };
            } else if lower.contains("headset") || lower.contains("headphone") {
                return AudioRouteInfo {
                    kind: AudioRouteKind::Wired,
                    raw_label: String::new(),
                    is_bluetooth: false,
                };
            } else if lower.contains("speaker") {
                return AudioRouteInfo {
                    kind: AudioRouteKind::Speaker,
                    raw_label: String::new(),
                    is_bluetooth: false,
                };
            }
            return AudioRouteInfo {
                kind: AudioRouteKind::Unknown,
                raw_label: t.trim_start_matches("Devices:").trim().to_string(),
                is_bluetooth: false,
            };
        }
    }
    AudioRouteInfo::default()
}

/// Detects the phone's USB Tethering (RNDIS/NCM) IPv4 address via `adb shell ip -4 addr show`.
pub fn detect_tether_ip(adb_path: &Path, serial: &str) -> Option<String> {
    let out = run_adb(adb_path, &["-s", serial, "shell", "ip", "-4", "addr", "show"]).ok()?;
    let mut in_usb_iface = false;
    for line in out.lines() {
        let trimmed = line.trim();
        if !line.starts_with(' ') && !line.starts_with('\t') {
            in_usb_iface = trimmed.contains("rndis")
                || trimmed.contains("ncm")
                || trimmed.contains("usb0")
                || trimmed.contains("usb1");
        } else if in_usb_iface && trimmed.starts_with("inet ") {
            if let Some(cidr) = trimmed.split_whitespace().nth(1) {
                if let Some(ip) = cidr.split('/').next() {
                    return Some(ip.to_string());
                }
            }
        }
    }
    None
}

pub fn start_android_client(
    adb_path: &Path,
    serial: &str,
    port: u16,
    android_mode: i32,
) -> Result<(), String> {
    let port_str = port.to_string();
    let mode_str = android_mode.to_string();
    let svc_res = run_adb(
        adb_path,
        &[
            "-s",
            serial,
            "shell",
            "am",
            "start-foreground-service",
            "-n",
            ANDROID_SERVICE,
            "--ei",
            "port",
            &port_str,
            "--ei",
            "mode",
            &mode_str,
        ],
    );

    if svc_res.is_ok() {
        return Ok(());
    }

    run_adb(
        adb_path,
        &[
            "-s",
            serial,
            "shell",
            "am",
            "start",
            "-n",
            ANDROID_ACTIVITY,
            "--ei",
            "port",
            &port_str,
            "--ei",
            "mode",
            &mode_str,
        ],
    )?;
    Ok(())
}

pub fn stop_android_client(adb_path: &Path, serial: &str) {
    let _ = run_adb(
        adb_path,
        &[
            "-s",
            serial,
            "shell",
            "am",
            "start-foreground-service",
            "-n",
            ANDROID_SERVICE,
            "-a",
            "com.audioshare.usb.ACTION_STOP",
        ],
    );
}
