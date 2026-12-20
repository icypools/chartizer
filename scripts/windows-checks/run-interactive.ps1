# Runs scripts/windows-checks.ps1 in the signed-in user's desktop session (a scheduled task, interactive), waits for it
# and prints its log: over SSH a process has no desktop, so the app's windows and the screen captures need this. Used by
# scripts/validate-local.sh on the Windows VM (whose dev account signs in automatically).
#   powershell -File scripts\windows-checks\run-interactive.ps1 [shots|claims|mcp|all]
param([string]$What = 'all')
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$log = Join-Path $root 'windows-checks.log'
$done = Join-Path $root 'windows-checks.exit'
Remove-Item $log, $done -ErrorAction SilentlyContinue
$cmd = "Set-Location '$root'; pwsh -NoProfile -ExecutionPolicy Bypass -File scripts\windows-checks.ps1 $What *> '$log'; `$LASTEXITCODE | Set-Content '$done'"
$action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -Command `"$cmd`""
$principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Hours 2) -AllowStartIfOnBatteries
Register-ScheduledTask -TaskName ChartizerChecks -Action $action -Principal $principal -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName ChartizerChecks
$shown = 0
while (-not (Test-Path $done)) {
  Start-Sleep 5
  if (Test-Path $log) { $lines = @(Get-Content $log); if ($lines.Count -gt $shown) { $lines[$shown..($lines.Count - 1)] | Write-Host; $shown = $lines.Count } }
  if ((Get-ScheduledTask -TaskName ChartizerChecks).State -ne 'Running' -and -not (Test-Path $done)) { Start-Sleep 3; if (-not (Test-Path $done)) { Write-Host 'error: the checks task ended without a result'; break } }
}
if (Test-Path $log) { $lines = @(Get-Content $log); if ($lines.Count -gt $shown) { $lines[$shown..($lines.Count - 1)] | Write-Host } }
Unregister-ScheduledTask -TaskName ChartizerChecks -Confirm:$false
$code = if (Test-Path $done) { [int](Get-Content $done) } else { 1 }
Remove-Item $log, $done -ErrorAction SilentlyContinue
exit $code
