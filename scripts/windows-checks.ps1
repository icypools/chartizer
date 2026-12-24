# The Windows app's checks: the app driven through AI control (scripts/app-check.py), and pictures of what it lays out
# itself, to be looked at. Run on Windows after ./build.sh windows, from the repository root, in PowerShell 7 (pwsh):
#   pwsh scripts/windows-checks.ps1 [app|shots|all]     (default all)
# Pictures and checks.txt land in apps/windows/Chartizer/shots\. The account's own settings in %APPDATA%\Chartizer are put aside
# meanwhile and back at the end: close the app first.
# scripts/validate-local.sh runs this in the Windows VM; CI runs it only when started by hand (windows.yml, "checks").
param([ValidateSet('app', 'shots', 'all')][string]$What = 'all')
$root = Split-Path $PSScriptRoot -Parent
$exe = Get-Item "$root\apps\windows\Chartizer\bin\app\Chartizer.exe" -ErrorAction SilentlyContinue
if (-not $exe) { Write-Host "error: build first: ./build.sh windows"; exit 1 }
if (-not $env:RUNNER_TEMP) {
  $env:RUNNER_TEMP = Join-Path ([IO.Path]::GetTempPath()) "chartizer-checks-$PID"
  New-Item -ItemType Directory -Force $env:RUNNER_TEMP | Out-Null
  $cleanup = $true
}
# Where the app writes a fault it met (App.xaml.cs): none may be there after a step.
$faults = Join-Path ([IO.Path]::GetTempPath()) "chartizer-crash.txt"
Remove-Item $faults -ErrorAction SilentlyContinue
$steps = if ($What -eq 'all') { 'app', 'shots' } else { @($What) }
$status = 0
# (A screen gone to sleep shows windows blank: it stays on, and a nudge of the pointer wakes it.)
$screen = Add-Type -PassThru -Name Screen -Namespace Checks -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint f); [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);'
[void]$screen::SetThreadExecutionState(2147483651); $screen::mouse_event(1, 1, 1, 0, [UIntPtr]::Zero)
$data = "$env:APPDATA\Chartizer"; $own = "$env:RUNNER_TEMP\own-settings"
if (Test-Path $data) { Copy-Item $data $own -Recurse }
Push-Location "$root\apps\windows\Chartizer"
foreach ($s in $steps) {
  Write-Host "== $s"
  # As a GitHub Actions pwsh step runs it: stop on the first error, exit with the last native exit code.
  $f = "$PSScriptRoot\windows-checks\$s.ps1"
  & pwsh -NoProfile -ExecutionPolicy Bypass -Command "`$ErrorActionPreference = 'stop'; . '$f'; if ((Test-Path -LiteralPath variable:\LASTEXITCODE)) { exit `$LASTEXITCODE }"
  if ($LASTEXITCODE -ne 0) { Write-Host "::error::$s failed ($LASTEXITCODE)"; $status = 1 }
  if (Test-Path $faults) { Write-Host "::error::the app met a fault in $s"; Get-Content $faults -TotalCount 40; Remove-Item $faults; $status = 1 }
}
Pop-Location
Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
if (Test-Path $own) { Move-Item $own $data }
if ($cleanup) { Remove-Item -Recurse -Force $env:RUNNER_TEMP -ErrorAction SilentlyContinue }
if ($status -eq 0) { Write-Host "Windows checks passed: apps/windows/Chartizer/shots" } else { Write-Host "Windows checks FAILED (apps/windows/Chartizer/shots has what ran)" }
exit $status
