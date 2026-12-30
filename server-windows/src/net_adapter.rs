use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const TASK_ENABLE_RNDIS: &str = "UsbWave_EnableRNDIS";
pub const TASK_DISABLE_RNDIS: &str = "UsbWave_DisableRNDIS";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbNetAdapter {
    pub name: String,
    pub description: String,
    pub status: String,
    pub gateway_ip: Option<String>,
}

impl UsbNetAdapter {
    #[allow(dead_code)]
    pub fn is_up(&self) -> bool {
        self.status.eq_ignore_ascii_case("Up")
    }

    pub fn is_disabled(&self) -> bool {
        self.status.eq_ignore_ascii_case("Disabled")
    }
}

fn is_usb_tether_desc(desc: &str) -> bool {
    let l = desc.to_ascii_lowercase();
    l.contains("remote ndis")
        || l.contains("samsung mobile usb")
        || (l.contains("usb") && l.contains("ncm"))
        || (l.contains("android") && l.contains("ndis"))
}

fn extract_ipv4(s: &str) -> Option<String> {
    for tok in s.split(|c: char| !c.is_ascii_digit() && c != '.') {
        let parts: Vec<&str> = tok.split('.').collect();
        if parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.parse::<u8>().is_ok()) {
            return Some(tok.to_string());
        }
    }
    None
}

/// Fast WMI-free detection via `ipconfig /all` (<30 ms, immune to WMI/CIM hangs like 0x800106d9).
fn find_via_ipconfig() -> Option<UsbNetAdapter> {
    let out = Command::new("ipconfig")
        .arg("/all")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);

    let mut cur_name = String::new();
    let mut cur_desc = String::new();
    let mut cur_gw: Option<String> = None;
    let mut cur_disconnected = false;
    let mut in_gateway_block = false;

    let flush = |name: &str, desc: &str, gw: &Option<String>, disc: bool| -> Option<UsbNetAdapter> {
        if !desc.is_empty() && is_usb_tether_desc(desc) {
            return Some(UsbNetAdapter {
                name: name.to_string(),
                description: desc.to_string(),
                status: if disc { "Disconnected" } else { "Up" }.to_string(),
                gateway_ip: gw.clone(),
            });
        }
        None
    };

    for raw_line in text.lines() {
        let line = raw_line.trim_end();
        if line.is_empty() {
            continue;
        }
        // New adapter section starts at column 0 and ends with ':'
        if !line.starts_with(' ') && !line.starts_with('\t') && line.ends_with(':') {
            if let Some(found) = flush(&cur_name, &cur_desc, &cur_gw, cur_disconnected) {
                return Some(found);
            }
            cur_desc.clear();
            cur_gw = None;
            cur_disconnected = false;
            in_gateway_block = false;

            // Extract adapter name after prefix (e.g. "Adaptador Ethernet Ethernet 2:" -> "Ethernet 2")
            let header = line.trim_end_matches(':').trim();
            cur_name = header
                .strip_prefix("Adaptador Ethernet ")
                .or_else(|| header.strip_prefix("Ethernet adapter "))
                .or_else(|| header.strip_prefix("Ethernet-Adapter "))
                .or_else(|| header.strip_prefix("Carte Ethernet "))
                .or_else(|| header.strip_prefix("Adaptador de Ethernet "))
                .unwrap_or(header)
                .trim()
                .to_string();
            continue;
        }

        let trimmed = line.trim();
        if let Some((key, val)) = trimmed.split_once(':') {
            let k = key.to_ascii_lowercase();
            let v = val.trim();
            in_gateway_block = false;

            if k.contains("descri") || k.contains("beschreib") || k.contains("описан") {
                cur_desc = v.to_string();
            } else if k.contains("gateway") || k.contains("puerta de enlace") || k.contains("passerelle") || k.contains("шлюз") {
                in_gateway_block = true;
                if let Some(ip) = extract_ipv4(v) {
                    cur_gw = Some(ip);
                }
            } else if k.contains("media state") || k.contains("estado da m") || k.contains("estado de los medios") {
                let vl = v.to_ascii_lowercase();
                if vl.contains("disconnected") || vl.contains("desconect") {
                    cur_disconnected = true;
                }
            }
        } else if in_gateway_block && cur_gw.is_none() {
            if let Some(ip) = extract_ipv4(trimmed) {
                cur_gw = Some(ip);
            }
        }
    }

    flush(&cur_name, &cur_desc, &cur_gw, cur_disconnected)
}

/// Checks for disabled Ethernet interfaces via `netsh` (WMI-free, <30 ms) if `ipconfig` saw none.
fn find_disabled_via_netsh() -> Option<UsbNetAdapter> {
    let out = Command::new("netsh")
        .args(["interface", "show", "interface"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines().skip(3) {
        let lower = line.to_ascii_lowercase();
        if (lower.contains("disabled") || lower.contains("desabilitado"))
            && (lower.contains("ethernet") || lower.contains("ndis") || lower.contains("usb"))
        {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 4 {
                let name = parts[3..].join(" ");
                return Some(UsbNetAdapter {
                    name,
                    description: "USB/Ethernet (Disabled)".to_string(),
                    status: "Disabled".to_string(),
                    gateway_ip: None,
                });
            }
        }
    }
    None
}

/// Finds a Samsung / Android USB Remote NDIS or NCM network adapter on Windows
/// without using WMI/CIM (`Get-NetAdapter`), so it finishes in <30 ms and never hangs.
pub fn find_usb_tether_adapter() -> Option<UsbNetAdapter> {
    find_via_ipconfig().or_else(find_disabled_via_netsh)
}

fn try_run_scheduled_task(task_name: &str) -> bool {
    if let Ok(out) = Command::new("schtasks")
        .args(["/Run", "/TN", task_name])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        return out.status.success();
    }
    false
}

/// Enables the USB RNDIS/NCM adapter.
/// First tries the one-time privileged Scheduled Task (no UAC prompt);
/// falls back to `netsh interface set interface` (WMI-free) if already elevated.
pub fn enable_adapter(name: &str) -> Result<String, String> {
    if try_run_scheduled_task(TASK_ENABLE_RNDIS) {
        return Ok(format!("Ativado via tarefa agendada ({TASK_ENABLE_RNDIS})"));
    }
    let out = Command::new("netsh")
        .args(["interface", "set", "interface", name, "admin=enabled"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Falha ao executar netsh: {e}"))?;
    if out.status.success() {
        Ok(format!("Ativado diretamente ({name})"))
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(format!(
            "Sem permissão para ativar '{name}' (execute setup-adapter-privilege.ps1 uma vez como Administrador): {err}"
        ))
    }
}

/// Disables the USB RNDIS/NCM adapter (called on disconnect/exit ONLY if this app enabled it).
pub fn disable_adapter(name: &str) -> Result<String, String> {
    if try_run_scheduled_task(TASK_DISABLE_RNDIS) {
        return Ok(format!("Desativado via tarefa agendada ({TASK_DISABLE_RNDIS})"));
    }
    let out = Command::new("netsh")
        .args(["interface", "set", "interface", name, "admin=disabled"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Falha ao executar netsh: {e}"))?;
    if out.status.success() {
        Ok(format!("Desativado diretamente ({name})"))
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(err)
    }
}
