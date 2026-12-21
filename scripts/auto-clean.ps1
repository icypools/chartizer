# The Windows VM's side of scripts/auto-clean.sh: keeps build caches inside the VM from growing without limit, then
# TRIMs the disk so the VM's disk file on the Mac shrinks too (UTM passes discard through). Run daily by the scheduled
# task "Chartizer auto-clean" (scripts/auto-clean-install.sh windows sets it up), or by hand:
#   powershell -ExecutionPolicy Bypass -File auto-clean.ps1 [-DryRun]
# For each copy of the repository in the user's folder: untouched for 3 days, all its build output goes (core\target,
# the app's bin and obj); otherwise, once core\target passes 4 GB, the debug builds go. Also: temp files older than
# two days, downloaded Windows updates and, on Sundays, Windows' superseded components and their backups (DISM).
# Skipped while cargo, rustc or MSBuild runs.
# Writes to auto-clean.log beside it: a scheduled task has no shell, so `>>` in its command line doesn't redirect.
param([switch]$DryRun, [int]$StaleDays = 3, [int]$CapGB = 4)
$ErrorActionPreference = 'SilentlyContinue'
$LogFile = Join-Path $PSScriptRoot 'auto-clean.log'
function Log($m) { $l = "{0:yyyy-MM-dd HH:mm:ss} {1}" -f (Get-Date), $m; $l; Add-Content $LogFile $l }
function Drop($p) { if (Test-Path $p) { Log "removing $p"; if (-not $DryRun) { Remove-Item $p -Recurse -Force } } }
function SizeGB($p) { (Get-ChildItem $p -Recurse -Force -File | Measure-Object Length -Sum).Sum / 1GB }

$busy = Get-Process cargo, rustc, MSBuild
if ($busy) { Log "a build is running, skipped: $(($busy.Name | Sort-Object -Unique) -join ' ')"; exit 0 }

$home_ = if ($env:CHARTIZER_HOME) { $env:CHARTIZER_HOME } else { 'C:\Users\dev' }
foreach ($co in Get-ChildItem $home_ -Directory | Where-Object { Test-Path "$($_.FullName)\core\Cargo.toml" }) {
  $r = $co.FullName
  $outs = "$r\core\target", "$r\apps\windows\Chartizer\bin", "$r\apps\windows\Chartizer\obj" | Where-Object { Test-Path $_ }
  if (-not $outs) { continue }
  $cut = (Get-Date).AddDays(-$StaleDays)
  $recent = $outs | ForEach-Object { Get-ChildItem $_ -Force; Get-ChildItem $_ -Force -Directory | Get-ChildItem -Force } |
    Where-Object { $_.LastWriteTime -gt $cut } | Select-Object -First 1
  if (-not $recent) { Log "${r}: no build for $StaleDays days"; $outs | ForEach-Object { Drop $_ }; continue }
  if ((Test-Path "$r\core\target") -and (SizeGB "$r\core\target") -gt $CapGB) {
    Log "${r}: core\target is over $CapGB GB"
    Drop "$r\core\target\debug"
    Get-ChildItem "$r\core\target" -Directory | ForEach-Object { Drop "$($_.FullName)\debug" }
    Get-ChildItem "$r\apps\windows\Chartizer\bin" -Directory -Recurse -Filter Debug | ForEach-Object { Drop $_.FullName }
  }
}
Get-ChildItem $env:TEMP, 'C:\Windows\Temp' -Force | Where-Object { $_.LastWriteTime -lt (Get-Date).AddDays(-2) } |
  ForEach-Object { if (-not $DryRun) { Remove-Item $_.FullName -Recurse -Force } }
if (-not $DryRun) {
  Delete-DeliveryOptimizationCache -Force | Out-Null
  if ((Get-Date).DayOfWeek -eq 'Sunday') { Dism.exe /Online /Cleanup-Image /StartComponentCleanup /ResetBase /Quiet | Out-Null }
  Optimize-Volume -DriveLetter C -ReTrim
}
Log ("free space: {0:N1} GB" -f ((Get-PSDrive C).Free / 1GB))
