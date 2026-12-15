#Requires -Version 5.1
<#
.SYNOPSIS
  ZoneKit installer (per-user, no admin required for the files; scheduling a
  task needs an elevated PowerShell).
.DESCRIPTION
  Copies zonekit.exe / zonekit.ico / config.toml into %LOCALAPPDATA%\zonekit,
  registers two scheduled tasks (ZoneKit: AtLogOn --watchdog, ZoneKit-Watch:
  every minute) and starts it.
#>
param([switch]$NoStart, [switch]$NoWatch, [switch]$KeepConfig, [switch]$Elevated)
$ErrorActionPreference = 'Stop'
$src = Split-Path -Parent $MyInvocation.MyCommand.Path
$dst = Join-Path $env:LOCALAPPDATA 'zonekit'
New-Item -ItemType Directory -Force -Path $dst | Out-Null
Copy-Item (Join-Path $src 'zonekit.exe') $dst -Force
if (Test-Path (Join-Path $src 'zonekit.ico')) { Copy-Item (Join-Path $src 'zonekit.ico') $dst -Force }
$cfgDst = Join-Path $dst 'config.toml'
if (-not $KeepConfig -or -not (Test-Path $cfgDst)) {
    if (Test-Path (Join-Path $src 'config.toml')) { Copy-Item (Join-Path $src 'config.toml') $dst -Force }
}
$exe = Join-Path $dst 'zonekit.exe'
$user = "$env:COMPUTERNAME\$env:USERNAME"
$rl = if ($Elevated) { 'Highest' } else { 'Limited' }

Get-Process zonekit -ErrorAction SilentlyContinue | Stop-Process -Force
foreach ($t in 'ZoneKit','ZoneKit-Watch') {
    Unregister-ScheduledTask -TaskName $t -Confirm:$false -ErrorAction SilentlyContinue
}
$action = New-ScheduledTaskAction -Execute $exe -Argument '--watchdog'
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName 'ZoneKit' -Action $action -Trigger $trigger -Settings $settings -RunLevel $rl -Force | Out-Null
if (-not $NoWatch) {
    $wt = New-ScheduledTaskTrigger -Once -At (Get-Date) -RepetitionInterval (New-TimeSpan -Minutes 1)
    Register-ScheduledTask -TaskName 'ZoneKit-Watch' -Action $action -Trigger $wt -Settings $settings -RunLevel $rl -Force | Out-Null
}
if (-not $NoStart) {
    Start-ScheduledTask -TaskName 'ZoneKit'
    Start-Sleep -Seconds 2
}
Write-Host "ZoneKit installed to $dst"
