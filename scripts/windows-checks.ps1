# The Windows app's checks, the ones CI ran on every push before (.github/workflows/windows.yml): the screenshots, the
# README claims, AI control through the MCP bridge. Run on Windows after ./build.sh windows, from the repository root,
# in PowerShell 7 (pwsh):
#   pwsh scripts/windows-checks.ps1 [shots|claims|mcp|all]     (default all)
# Shots and claims land in apps/windows/Chartizer/shots\. The checks write the app's settings in %APPDATA%\Chartizer and
# remove them again: run them as a user whose settings don't matter (the Windows VM's dev account, a CI runner).
# scripts/validate-local.sh runs this in the Windows VM; CI runs it only when started by hand (windows.yml, "checks").
param([ValidateSet('shots', 'claims', 'mcp', 'all')][string]$What = 'all')
$root = Split-Path $PSScriptRoot -Parent
$exe = Get-Item "$root\apps\windows\Chartizer\bin\app\Chartizer.exe" -ErrorAction SilentlyContinue
if (-not $exe) { Write-Host "error: build first: ./build.sh windows"; exit 1 }
if (-not $env:RUNNER_TEMP) {
  $env:RUNNER_TEMP = Join-Path ([IO.Path]::GetTempPath()) "chartizer-checks-$PID"
  New-Item -ItemType Directory -Force $env:RUNNER_TEMP | Out-Null
  $cleanup = $true
}
$steps = if ($What -eq 'all') { 'shots', 'claims', 'mcp' } else { @($What) }
$status = 0
# (A screen gone to sleep shows windows blank: it stays on, and a nudge of the pointer wakes it.)
$screen = Add-Type -PassThru -Name Screen -Namespace Checks -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint f); [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);'
[void]$screen::SetThreadExecutionState(2147483651); $screen::mouse_event(1, 1, 1, 0, [UIntPtr]::Zero)
Push-Location "$root\apps\windows\Chartizer"
foreach ($s in $steps) {
  Write-Host "== $s"
  # As a GitHub Actions pwsh step runs it: stop on the first error, exit with the last native exit code.
  $f = "$PSScriptRoot\windows-checks\$s.ps1"
  & pwsh -NoProfile -ExecutionPolicy Bypass -Command "`$ErrorActionPreference = 'stop'; . '$f'; if ((Test-Path -LiteralPath variable:\LASTEXITCODE)) { exit `$LASTEXITCODE }"
  if ($LASTEXITCODE -ne 0) { Write-Host "::error::$s failed ($LASTEXITCODE)"; $status = 1 }
}
Pop-Location
if ($cleanup) { Remove-Item -Recurse -Force $env:RUNNER_TEMP -ErrorAction SilentlyContinue }
if ($status -eq 0) { Write-Host "Windows checks passed: apps/windows/Chartizer/shots" } else { Write-Host "Windows checks FAILED (apps/windows/Chartizer/shots has what ran)" }
exit $status
