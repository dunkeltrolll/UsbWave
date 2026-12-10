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
    pub fn is_up(&self) -> bool {
        self.status.eq_ignore_ascii_case("Up")
    }

    pub fn is_disabled(&self) -> bool {
        self.status.eq_ignore_ascii_case("Disabled")
    }
}

fn run_ps(script: &str) -> Result<String, String> {
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Falha ao executar PowerShell: {e}"))?;

    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        Err(if !stderr.is_empty() { stderr } else { stdout })
    }
}

/// Finds a Samsung / Android USB Remote NDIS or NCM network adapter on Windows
/// and retrieves its IPv4 default gateway (phone's USB tethering IP).
pub fn find_usb_tether_adapter() -> Option<UsbNetAdapter> {
    let script = r#"
$a = Get-NetAdapter -ErrorAction SilentlyContinue | Where-Object {
    $_.InterfaceDescription -match 'Remote NDIS|USB.*NCM|SAMSUNG Mobile USB|Android.*NDIS'
} | Select-Object -First 1
if ($a) {
    $gw = ''
    try {
        $cfg = Get-NetIPConfiguration -InterfaceIndex $a.ifIndex -ErrorAction SilentlyContinue
        if ($cfg -and $cfg.IPv4DefaultGateway) {
            $gw = $cfg.IPv4DefaultGateway.NextHop
        }
    } catch {}
    Write-Output "$($a.Name)|$($a.InterfaceDescription)|$($a.Status)|$gw"
}
"#;
    let out = run_ps(script).ok()?;
    let line = out.lines().find(|l| !l.trim().is_empty())?;
    let parts: Vec<&str> = line.split('|').collect();
    if parts.len() < 3 {
        return None;
    }
    let gw = parts
        .get(3)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Some(UsbNetAdapter {
        name: parts[0].trim().to_string(),
        description: parts[1].trim().to_string(),
        status: parts[2].trim().to_string(),
        gateway_ip: gw,
    })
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
/// falls back to direct `Enable-NetAdapter` if already elevated.
pub fn enable_adapter(name: &str) -> Result<String, String> {
    if try_run_scheduled_task(TASK_ENABLE_RNDIS) {
        return Ok(format!("Ativado via tarefa agendada ({TASK_ENABLE_RNDIS})"));
    }
    let escaped = name.replace('\'', "''");
    let script = format!("Enable-NetAdapter -Name '{escaped}' -Confirm:$false");
    match run_ps(&script) {
        Ok(_) => Ok(format!("Ativado diretamente ({name})")),
        Err(e) => Err(format!(
            "Sem permissão para ativar '{name}' (execute setup-adapter-privilege.ps1 uma vez como Administrador): {e}"
        )),
    }
}

/// Disables the USB RNDIS/NCM adapter (called on disconnect/exit ONLY if this app enabled it).
pub fn disable_adapter(name: &str) -> Result<String, String> {
    if try_run_scheduled_task(TASK_DISABLE_RNDIS) {
        return Ok(format!("Desativado via tarefa agendada ({TASK_DISABLE_RNDIS})"));
    }
    let escaped = name.replace('\'', "''");
    let script = format!("Disable-NetAdapter -Name '{escaped}' -Confirm:$false");
    run_ps(&script).map(|_| format!("Desativado diretamente ({name})"))
}
