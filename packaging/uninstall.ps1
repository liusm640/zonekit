#Requires -Version 5.1
# ZoneKit uninstaller: stops the app, removes scheduled tasks and the install dir.
$ErrorActionPreference = 'SilentlyContinue'
foreach ($t in 'ZoneKit','ZoneKit-Watch') {
    Stop-ScheduledTask -TaskName $t
    Unregister-ScheduledTask -TaskName $t -Confirm:$false
}
Get-Process zonekit | Stop-Process -Force
Remove-Item (Join-Path $env:LOCALAPPDATA 'zonekit') -Recurse -Force
Write-Host "ZoneKit removed"
