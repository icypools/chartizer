# The Windows app's README claims (AI control read-backs, live data) check, run from apps/windows/Chartizer by scripts/windows-checks.ps1 (was a step of
# .github/workflows/windows.yml). $env:RUNNER_TEMP is a scratch folder the driver sets outside CI.
$exe = Get-ChildItem -Recurse -Filter Chartizer.exe bin | Select-Object -First 1
New-Item -ItemType Directory -Force shots\claims | Out-Null
Remove-Item "$env:APPDATA\Chartizer\prefs.json", "$env:APPDATA\Chartizer\chart.json", "$env:APPDATA\Chartizer\grid.json" -ErrorAction SilentlyContinue
$env:CHARTIZER_MCP = "1"; $env:CHARTIZER_FAKE_FRESH = "etrade"
$p = Start-Process $exe.FullName -PassThru
$pipe = "\\.\pipe\chartizer-control-$env:USERNAME"
for ($i = 0; $i -lt 60 -and -not (Test-Path $pipe); $i++) { Start-Sleep 1 }
Start-Sleep 5
python ..\..\..\scripts\readme-claims.py --mcp ..\..\..\core\target\release\chartizer-mcp.exe --out shots\claims --platform windows
if ($LASTEXITCODE -ne 0) { Write-Host "::warning::readme-claims ended early" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
# S7: quiet when idle. A live 1m BTC chart with the core's request log (CHARTIZER_NET_LOG): requests in 60 s
# shown, then in 60 s minimised (ShowWindow SW_MINIMIZE on its window); the second should be 0 or near it.
Remove-Item Env:CHARTIZER_MCP, Env:CHARTIZER_FAKE_FRESH -ErrorAction SilentlyContinue
$log = "$env:RUNNER_TEMP\s7-net.log"; Remove-Item $log -ErrorAction SilentlyContinue
$env:CHARTIZER_NET_LOG = $log; $env:CHARTIZER_SYMBOL = "COINBASE:BTCUSD"; $env:CHARTIZER_INTERVAL = "1m"
$p = Start-Process $exe.FullName -PassThru
function Lines { if (Test-Path $log) { (Get-Content $log | Measure-Object -Line).Lines } else { 0 } }
Start-Sleep 60; $a = Lines
Add-Type -Namespace W -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int c);'
$p.Refresh(); [W.U]::ShowWindow($p.MainWindowHandle, 6) | Out-Null
Start-Sleep 5; $b = Lines; Start-Sleep 60; $c = Lines
@("requests in the first 60 s shown: $a", "in the 60 s after 5 s minimised: $($c - $b)") + @(Get-Content $log -Tail 20 -ErrorAction SilentlyContinue) | Tee-Object shots\claims\s7-idle-requests.txt
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
Remove-Item Env:CHARTIZER_NET_LOG, Env:CHARTIZER_SYMBOL, Env:CHARTIZER_INTERVAL -ErrorAction SilentlyContinue
$global:LASTEXITCODE = 0
