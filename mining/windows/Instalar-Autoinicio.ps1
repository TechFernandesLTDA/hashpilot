<#
  Autoinício do HashPilot no logon do usuário, sem janela de UAC.
  Rode UMA vez como administrador:

    powershell -NoProfile -ExecutionPolicy Bypass -File mining\windows\Instalar-Autoinicio.ps1

  Cria duas tarefas agendadas:
    - "HashPilot Rig": no logon, com privilégios mais altos (o serviço e o
      gpu-agent exigem admin para nvidia-smi -lgc/-pl). Roda Iniciar-Rig.ps1.
    - "HashPilot Painel": no logon, sem elevação. Abre o atalho do painel.
  Logon e não inicialização do sistema: o rig usa %LOCALAPPDATA% e o mise do
  perfil do usuário. Para remover: -Remover.
#>
param([switch]$Remover)
$ErrorActionPreference = 'Stop'

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) { throw 'Rode como administrador (uma vez só).' }

$user = "$env:USERDOMAIN\$env:USERNAME"
$rigTask = 'HashPilot Rig'
$panelTask = 'HashPilot Painel'

if ($Remover) {
  foreach ($t in $rigTask, $panelTask) { Unregister-ScheduledTask -TaskName $t -Confirm:$false -ErrorAction SilentlyContinue }
  Write-Host 'Tarefas de autoinício removidas.'
  return
}

$iniciar = Join-Path $PSScriptRoot 'Iniciar-Rig.ps1'
if (-not (Test-Path $iniciar)) { throw "Não achei $iniciar" }

$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
  -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -StartWhenAvailable

# Rig: elevado, 2 min após o logon (rede, driver NVIDIA e WSL já de pé).
$rigTrigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$rigTrigger.Delay = 'PT2M'
$rigAction = New-ScheduledTaskAction -Execute "$env:WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe" `
  -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$iniciar`"" `
  -WorkingDirectory $PSScriptRoot
$rigPrincipal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
Register-ScheduledTask -TaskName $rigTask -Action $rigAction -Trigger $rigTrigger `
  -Principal $rigPrincipal -Settings $settings -Force | Out-Null
Write-Host "Tarefa '$rigTask' registrada (logon + 2 min, privilégios mais altos)."

# Painel: sem elevação, pelo atalho do Menu Iniciar (acompanha a versão instalada).
$lnk = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\HashPilot\HashPilot.lnk'
if (Test-Path $lnk) {
  $panelTrigger = New-ScheduledTaskTrigger -AtLogOn -User $user
  $panelTrigger.Delay = 'PT3M'
  $panelAction = New-ScheduledTaskAction -Execute "$env:WINDIR\explorer.exe" -Argument "`"$lnk`""
  $panelPrincipal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
  Register-ScheduledTask -TaskName $panelTask -Action $panelAction -Trigger $panelTrigger `
    -Principal $panelPrincipal -Settings $settings -Force | Out-Null
  Write-Host "Tarefa '$panelTask' registrada (logon + 3 min)."
} else {
  Write-Warning "Atalho do painel não encontrado ($lnk); só o rig terá autoinício."
}
