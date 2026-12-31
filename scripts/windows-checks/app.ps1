# The app driven through AI control on live data (scripts/app-check.py), run from apps/windows/Chartizer by
# scripts/windows-checks.ps1. Where Python isn't installed (the VM), the Mac runs the check over SSH
# (scripts/validate-local.sh) and this waits for its checks.txt.
$exe = Get-Item bin\app\Chartizer.exe
$said = "shots\app\checks.txt"
Remove-Item "$env:APPDATA\Chartizer\*.json" -ErrorAction SilentlyContinue
$env:CHARTIZER_MCP = "1"
$log = "$PWD\shots\net.log"; New-Item -Force $log | Out-Null; $env:CHARTIZER_NET_LOG = $log
$p = Start-Process $exe.FullName -PassThru
# (Without Python, Windows has a python.exe that only points at its Store.)
if ("$(python --version 2>$null)" -like 'Python*') {
  $pipe = "\\.\pipe\chartizer-control-$env:USERNAME"
  for ($i = 0; $i -lt 60 -and -not (Test-Path $pipe); $i++) { Start-Sleep 1 }
  Start-Sleep 5
  python ..\..\..\scripts\app-check.py shots\app ..\..\..\core\target\release\chartizer-mcp.exe
}
for ($i = 0; $i -lt 1200 -and -not (Test-Path $said); $i++) { Start-Sleep 1 }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
if (-not (Test-Path $said)) { Write-Host "::error::the app check gave no result"; exit 1 }
# Quiet when nobody can see it: the requests of a live 1m bitcoin chart (CHARTIZER_NET_LOG) in a minute shown, then in a
# minute minimized.
Remove-Item Env:CHARTIZER_MCP
Clear-Content $log
$env:CHARTIZER_SYMBOL = "COINBASE:BTCUSD"; $env:CHARTIZER_INTERVAL = "1m"
$p = Start-Process $exe.FullName -PassThru
function Lines { (Get-Content $log | Measure-Object -Line).Lines }
Start-Sleep 60; $a = Lines
Add-Type -Namespace W -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int c);'
$p.Refresh(); [W.U]::ShowWindow($p.MainWindowHandle, 6) | Out-Null
Start-Sleep 5; $b = Lines; Start-Sleep 60; $c = Lines
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
$word = if ($a -gt 0 -and $c - $b -le 2) { "PASS" } else { "FAIL" }
"$word quiet when minimized: $a requests in a minute shown, $($c - $b) minimized" | Add-Content $said
Get-Content $said | Write-Host
exit [int][bool](Select-String -Path $said -Pattern '^FAIL' -Quiet)
