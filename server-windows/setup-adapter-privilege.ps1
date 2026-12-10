# Configuracao UNICA (execute uma vez como Administrador) para permitir que o AudioShare USB
# ative/desative o adaptador USB Remote NDIS/NCM do celular sem pedir UAC a cada abertura.

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Write-Host "Execute este script como Administrador (clique direito -> Executar como Administrador)." -ForegroundColor Red
    exit 1
}

$enableCmd = 'powershell.exe -NoProfile -WindowStyle Hidden -Command "Get-NetAdapter | Where-Object { $_.InterfaceDescription -match ''Remote NDIS|USB.*NCM|SAMSUNG Mobile USB|Android.*NDIS'' } | Enable-NetAdapter -Confirm:$false"'
$disableCmd = 'powershell.exe -NoProfile -WindowStyle Hidden -Command "Get-NetAdapter | Where-Object { $_.InterfaceDescription -match ''Remote NDIS|USB.*NCM|SAMSUNG Mobile USB|Android.*NDIS'' } | Disable-NetAdapter -Confirm:$false"'

schtasks /Create /F /TN "UsbWave_EnableRNDIS"  /SC ONCE /ST 00:00 /RL HIGHEST /RU SYSTEM /TR $enableCmd
schtasks /Create /F /TN "UsbWave_DisableRNDIS" /SC ONCE /ST 00:00 /RL HIGHEST /RU SYSTEM /TR $disableCmd

Write-Host "Tarefas agendadas criadas com sucesso! O AudioShare USB agora pode ativar/desativar o adaptador USB sem UAC." -ForegroundColor Green
