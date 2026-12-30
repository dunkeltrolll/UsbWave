# Configuracao UNICA (execute uma vez como Administrador) para permitir que o UsbWave
# ative/desative o adaptador USB Remote NDIS/NCM do celular sem pedir UAC a cada abertura.
# Usa netsh (sem WMI/CIM) para nao travar caso o servico WMI do Windows falhe.

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Write-Host "Execute este script como Administrador (clique direito -> Executar como Administrador)." -ForegroundColor Red
    exit 1
}

$enableCmd = 'powershell.exe -NoProfile -WindowStyle Hidden -Command "netsh interface show interface | Select-String -Pattern ''Disabled|Desabilitado'' | ForEach-Object { $p = ($_.Line.Trim() -split ''\s+''); if ($p.Length -ge 4) { $n = ($p[3..($p.Length-1)] -join '' ''); if ($n -match ''Ethernet|NDIS|USB'') { netsh interface set interface name=\"$n\" admin=enabled } } }"'
$disableCmd = 'powershell.exe -NoProfile -WindowStyle Hidden -Command "ipconfig /all | Out-String | ForEach-Object { if ($_ -match ''(?m)^(?:Adaptador Ethernet|Ethernet adapter)\s+([^:\r\n]+):[\s\S]*?(?:Remote NDIS|SAMSUNG Mobile USB|USB.*NCM|Android.*NDIS)'') { $n = $Matches[1].Trim(); netsh interface set interface name=\"$n\" admin=disabled } }"'

schtasks /Create /F /TN "UsbWave_EnableRNDIS"  /SC ONCE /ST 00:00 /RL HIGHEST /RU SYSTEM /TR $enableCmd
schtasks /Create /F /TN "UsbWave_DisableRNDIS" /SC ONCE /ST 00:00 /RL HIGHEST /RU SYSTEM /TR $disableCmd

Write-Host "Tarefas agendadas criadas com sucesso! O UsbWave agora pode ativar/desativar o adaptador USB sem UAC e sem depender de WMI." -ForegroundColor Green
