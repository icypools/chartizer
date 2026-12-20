# The Windows app's AI control (MCP) check, run from apps/windows/Chartizer by scripts/windows-checks.ps1 (was a step of
# .github/workflows/windows.yml). $env:RUNNER_TEMP is a scratch folder the driver sets outside CI.
# The app with AI control on (demo data), driven through chartizer-mcp.exe over its named pipe.
$exe = Get-ChildItem -Recurse -Filter Chartizer.exe bin | Select-Object -First 1
$env:CHARTIZER_DEMO = "1"; $env:CHARTIZER_MCP = "1"
$p = Start-Process $exe.FullName -PassThru
$pipe = "\\.\pipe\chartizer-control-$env:USERNAME"
for ($i = 0; $i -lt 60 -and -not (Test-Path $pipe); $i++) { Start-Sleep 1 }
if (-not (Test-Path $pipe)) { Write-Host "::error::no pipe $pipe"; exit 1 }
Start-Sleep 3
function Call($id, $name, $a) { '{"jsonrpc":"2.0","id":' + $id + ',"method":"tools/call","params":{"name":"' + $name + '","arguments":' + $a + '}}' }
$lines = @(
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}',
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}',
  (Call 3 'set_symbol' '{"symbol":"AAPL"}'), (Call 4 'add_indicator' '{"name":"RSI"}'), (Call 5 'get_state' '{}'),
  (Call 6 'undo' '{}'), (Call 7 'get_state' '{}'), (Call 8 'screenshot' '{}'),
  (Call 9 'get_timeframes' '{}'), (Call 10 'sync_status' '{}'), (Call 11 'set_grid' '{"rows":1,"cols":2}'),
  (Call 12 'set_pane_interval' '{"chart":2,"timeframe":"1h"}'), (Call 13 'set_shared_timeframe' '{"timeframe":"W"}'),
  (Call 14 'clear_pane_interval' '{}'), (Call 15 'set_pane_symbol' '{"chart":2,"symbol":"MSFT"}'), (Call 16 'show_watchlist' '{"shown":false}'),
  (Call 17 'list_tabs' '{}'), (Call 18 'new_window' '{}'), (Call 19 'list_windows' '{}'), (Call 20 'show_event_card' '{"type":"next_earnings"}'),
  (Call 21 'open_panel' '{"panel":"search","query":"spy"}'), (Call 22 'close_tab' '{"window":3}'),
  (Call 23 'set_chart_style' '{"style":{"thickness":0.3,"areaOpacity":0.4}}'), (Call 24 'get_state' '{}'),
  (Call 25 'collapse_section' '{"name":"Stocks","collapsed":true}'),
  (Call 26 'set_preferences' '{"drawing_tools_folded":true}'),
  (Call 27 'list_index_feeds' '{"symbol":"NAS100"}'), (Call 28 'set_index_feed' '{"symbol":"NAS100","feed":"cash"}'),
  (Call 29 'get_perp_stats' '{"symbol":"HYPERLIQUID:BTCUSD.P"}'),
  (Call 30 'select_chart' '{"chart":1,"window":2}'), (Call 31 'close_window' '{"window":2}'), (Call 32 'list_windows' '{}'),
  (Call 33 'new_tab' '{"symbol":"MSFT"}'), (Call 34 'list_tabs' '{}'), (Call 35 'close_tab' '{"window":2}'), (Call 36 'list_tabs' '{}'),
  (Call 37 'set_grid' '{"rows":1,"cols":3}'), (Call 38 'undo' '{}'), (Call 39 'list_windows' '{}'),
  (Call 40 'new_window' '{}'), (Call 41 'undo' '{}'), (Call 42 'list_windows' '{}'))
$out = $lines | & ..\..\..\core\target\release\chartizer-mcp.exe
# show_event_card, both answers on a known chart (demo AAPL daily: earnings and dividend bubbles in view; the grid is
# left as it is, grid.json is checked below). A date
# no bubble is near is a plain error listing the bubbles in view; the first one listed then opens.
$init = '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}'
$null = @($init, (Call 2 'select_chart' '{"chart":1,"window":1}'), (Call 4 'set_symbol' '{"symbol":"AAPL"}'), (Call 5 'set_timeframe' '{"timeframe":"D"}')) | & ..\..\..\core\target\release\chartizer-mcp.exe
Start-Sleep 3
$ev1 = @($init, (Call 6 'show_event_card' '{"type":"dividend","date":"1990-01-02"}')) | & ..\..\..\core\target\release\chartizer-mcp.exe | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.id -eq 6 }
$evText = $ev1.result.content[0].text
$ev2 = $null
if ($ev1.result.isError -and $evText -match 'in view: (earnings|dividend) (\d{4}-\d\d-\d\d)') {
  $spot = '{"type":"' + $Matches[1] + '","date":"' + $Matches[2] + '"}'
  $ev2 = @($init, (Call 7 'show_event_card' $spot), (Call 8 'show_event_card' '{"hide":true}')) | & ..\..\..\core\target\release\chartizer-mcp.exe | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.id -eq 7 }
}
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
$r = @{}; foreach ($l in $out) { $m = $l | ConvertFrom-Json; $r[[int]$m.id] = $m }
function Text($id) { $r[$id].result.content[0].text | ConvertFrom-Json }
$fail = @()
if ($r[1].result.serverInfo.name -ne "chartizer") { $fail += "initialize" }
if ($r[2].result.tools.Count -lt 60) { $fail += "tools/list: $($r[2].result.tools.Count)" }
foreach ($i in 3..11) { if ($r[$i].result.isError) { $fail += "call $i : $($r[$i].result.content[0].text)" } }
if (@((Text 9).favorites).Count -lt 1) { $fail += "get_timeframes: $($r[9].result.content[0].text)" }
if ((Text 11).charts -ne 2) { $fail += "set_grid: $($r[11].result.content[0].text)" }
if ((Text 5).symbol -ne "AAPL" -or @((Text 5).indicators).Count -ne 1) { $fail += "state after add: $($r[5].result.content[0].text)" }
if (@((Text 7).indicators).Count -ne 0) { $fail += "undo: $($r[7].result.content[0].text)" }
if ($r[8].result.content[0].type -ne "image") { $fail += "screenshot" }
# Window and grid commands (the shell's; one window, no tabs).
if (-not $ev1.result.isError -or $evText -notmatch 'in view: ') { $fail += "show_event_card far from any bubble should list those in view: $evText" }
elseif (-not $ev2 -or $ev2.result.isError) { $fail += "show_event_card on a bubble in view: $($ev2.result.content[0].text)" }
foreach ($i in 12..17 + 19 + 21) { if ($r[$i].result.isError) { $fail += "call $i : $($r[$i].result.content[0].text)" } }
$g = Text 12; if ($g.charts[1].timeframe -ne "1h" -or -not $g.charts[1].own_timeframe) { $fail += "set_pane_interval: $($r[12].result.content[0].text)" }
$g = Text 13; if ($g.shared_timeframe -ne "W" -or $g.charts[0].timeframe -ne "W" -or $g.charts[1].timeframe -ne "1h") { $fail += "set_shared_timeframe: $($r[13].result.content[0].text)" }
$g = Text 14; if ($g.charts[1].timeframe -ne "W" -or $g.charts[1].own_timeframe) { $fail += "clear_pane_interval: $($r[14].result.content[0].text)" }
if ((Text 15).charts[1].symbol -ne "MSFT") { $fail += "set_pane_symbol: $($r[15].result.content[0].text)" }
if ((Text 16).watchlist_shown -ne $false) { $fail += "show_watchlist: $($r[16].result.content[0].text)" }
# Several windows: new_window opens window 2 (a copy of the active chart), close_window closes it.
if ($r[18].result.isError -or (Text 18).window -ne 2) { $fail += "new_window: $($r[18].result.content[0].text)" }
if (@(Text 19).Count -ne 2 -or (Text 19)[1].window -ne 2) { $fail += "list_windows: $($r[19].result.content[0].text)" }
if (-not $r[22].result.isError -or $r[22].result.content[0].text -notlike "*there are 2*") { $fail += "close_tab: $($r[22].result.content[0].text)" }
if ($r[30].result.isError) { $fail += "select_chart window 2: $($r[30].result.content[0].text)" }
if ($r[31].result.isError -or (Text 31).windows -ne 1) { $fail += "close_window: $($r[31].result.content[0].text)" }
if (@(Text 32).Count -ne 1) { $fail += "list_windows after close: $($r[32].result.content[0].text)" }
# Window tabs: new_tab opens window 2 as a tab of window 1's group; close_tab closes it.
if ($r[33].result.isError -or (Text 33).window -ne 2) { $fail += "new_tab: $($r[33].result.content[0].text)" }
$tg = @(Text 34); if ($tg.Count -ne 1 -or @($tg[0].tabs).Count -ne 2 -or $tg[0].showing -ne 2) { $fail += "list_tabs: $($r[34].result.content[0].text)" }
if ($r[35].result.isError -or (Text 35).windows -ne 1) { $fail += "close_tab: $($r[35].result.content[0].text)" }
if (@(Text 36).Count -ne 1 -or @((Text 36)[0].tabs).Count -ne 1) { $fail += "list_tabs after close: $($r[36].result.content[0].text)" }
# The agent's undo of window and grid commands: a grid of three goes back to two, a new window closes.
if ($r[37].result.isError -or (Text 37).charts -ne 3) { $fail += "set_grid 3: $($r[37].result.content[0].text)" }
if ($r[38].result.isError) { $fail += "undo grid: $($r[38].result.content[0].text)" }
if (@((Text 39)[0].charts).Count -ne 2) { $fail += "grid after undo: $($r[39].result.content[0].text)" }
if ($r[40].result.isError -or $r[41].result.isError) { $fail += "new_window / undo: $($r[40].result.content[0].text) $($r[41].result.content[0].text)" }
if (@(Text 42).Count -ne 1) { $fail += "windows after undo: $($r[42].result.content[0].text)" }
$st = (Text 24).chart_style; if ($r[23].result.isError -or $st.thickness -ne 0.3 -or $st.areaOpacity -ne 0.4) { $fail += "set_chart_style: $($r[24].result.content[0].text)" }
if ($r[25].result.isError) { $fail += "collapse_section: $($r[25].result.content[0].text)" }
if ($r[26].result.isError) { $fail += "set_preferences: $($r[26].result.content[0].text)" }
elseif (-not ((Get-Content "$env:APPDATA\Chartizer\prefs.json" -Raw) -match '"draw.railCollapsed": true')) { $fail += "drawing_tools_folded not saved in prefs.json" }
foreach ($id in 27, 28, 29) { if ($r[$id].result.isError) { $fail += "call $id`: $($r[$id].result.content[0].text)" } }
if ((Text 29).line -notlike "funding*") { $fail += "get_perp_stats: no line" }
# grid.json: the list of windows, the main window's grid (two charts) in it.
$gj = Get-Content "$env:APPDATA\Chartizer\grid.json" -Raw | ConvertFrom-Json
if (@($gj.windows).Count -lt 1 -or $gj.windows[0].id -ne "main" -or @($gj.windows[0].cells).Count -ne 2) { $fail += "grid.json windows: $(Get-Content "$env:APPDATA\Chartizer\grid.json" -Raw)" }
if ($fail) { $fail | ForEach-Object { Write-Host "::error::$_" }; exit 1 }
Write-Host "MCP OK: $($r[2].result.tools.Count) tools"
