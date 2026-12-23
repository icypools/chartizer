# Pictures of what the Windows app lays out itself, to be looked at; run from apps/windows/Chartizer by
# scripts/windows-checks.ps1. $env:RUNNER_TEMP is a scratch folder the driver sets outside CI.
$exe = Get-Item bin\app\Chartizer.exe
Write-Host "app: $($exe.FullName)"
Get-ChildItem $exe.Directory -Include *.pri,*.xbf,chartizer_ffi.dll,Microsoft.Graphics.Canvas.dll,Microsoft.WindowsAppRuntime.Bootstrap.dll -Recurse | ForEach-Object { Write-Host "  $($_.Name) $($_.Length)" }
New-Item -ItemType Directory -Force shots | Out-Null
function Shot($name, $vars) {
  foreach ($k in $vars.Keys) { Set-Item "env:$k" $vars[$k] }
  $env:CHARTIZER_SCREENSHOT = "$PWD\shots\$name.png"
  $p = Start-Process $exe.FullName -PassThru
  if (-not $p.WaitForExit(90000)) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $bmp.Save("$PWD\shots\$name.desktop.png")
    $p.Kill()
  }
  Write-Host "$name exit code: $($p.ExitCode)"
  if ($p.ExitCode -ne 0) { Write-Host "::error::$name exited with $($p.ExitCode)"; $script:failed = $true }
  foreach ($k in $vars.Keys) { Remove-Item "env:$k" }
}
Shot "spy-weekly" @{ CHARTIZER_SYMBOL = "SPY"; CHARTIZER_INTERVAL = "W"; CHARTIZER_HOVER = "700,300" }
Shot "btc-daily-studies" @{ CHARTIZER_SYMBOL = "COINBASE:BTCUSD"; CHARTIZER_INTERVAL = "D"; CHARTIZER_STUDIES = "BB,RSI,MACD" }
Shot "drawings" @{ CHARTIZER_DEMO = "1"; CHARTIZER_DRAW_DEMO = "1"; CHARTIZER_HOVER = "900,300" }
Shot "compare" @{ CHARTIZER_SYMBOL = "SPY"; CHARTIZER_INTERVAL = "D"; CHARTIZER_COMPARE = "QQQ,IWM,NVDA/AMD" }
Shot "grid-dragged" @{ CHARTIZER_GRID = "2x2"; CHARTIZER_GRID_SIZES = "0.65,0.35;0.3,0.7;0.6,0.4"; CHARTIZER_INTERVAL = "D"; CHARTIZER_HOVER = "250,200" }
Remove-Item "$env:APPDATA\Chartizer\grid.json" -ErrorAction SilentlyContinue
Shot "theme-custom-dark" @{ CHARTIZER_DEMO = "1"; CHARTIZER_THEME_DEMO = "1"; CHARTIZER_STUDIES = "BB,RSI"; CHARTIZER_PREFS = '{"appearance":"dark"}' }
# A watchlist row's tick flash, held lit; the scale capsule with the chart inverted and the price axis stretched.
Shot "tick-flash" @{ CHARTIZER_DEMO = "1"; CHARTIZER_FLASH = "QQQ" }
Shot "scale-inverted" @{ CHARTIZER_DEMO = "1"; CHARTIZER_SCALE = "invert,stretch" }
# Ticker logos (live, through the core's logo cache), D / EOD badges and flags in the watchlist; panel titles.
$logos = '[{"op":"newList","name":"Logos","id":"B0000000-0000-4000-8000-000000000003"},{"op":"add","symbol":"AAPL"},{"op":"add","symbol":"MSFT"},{"op":"add","symbol":"COINBASE:BTCUSD"},{"op":"add","symbol":"US10Y"},{"op":"add","symbol":"DAX"},{"op":"add","symbol":"CL1!"},{"op":"add","symbol":"GC1!"},{"op":"add","symbol":"VIX"},{"op":"add","symbol":"NVDA/AMD"},{"op":"add","symbol":"7203.T"},{"op":"add","symbol":"FRED:UNRATE"}]'
Shot "watchlist-logos" @{ CHARTIZER_SYMBOL = "AAPL"; CHARTIZER_INTERVAL = "D"; CHARTIZER_WATCHLIST_OPS = $logos; CHARTIZER_EXT = "MSFT:439.10:post" }
Remove-Item "$env:APPDATA\Chartizer\watchlists.json" -ErrorAction SilentlyContinue
# The lists as a tab strip, and a collapsed section (Semis) in the shown list.
$tabs = '[{"op":"newList","name":"Swing trades","id":"B0000000-0000-4000-8000-000000000001"},{"op":"addSection","name":"Semis"},{"op":"add","symbol":"NVDA","section":"SEMIS"},{"op":"add","symbol":"AMD"},{"op":"addSection","name":"Energy"},{"op":"add","symbol":"XOM"},{"op":"newList","name":"Crypto","id":"B0000000-0000-4000-8000-000000000004"},{"op":"add","symbol":"COINBASE:BTCUSD"},{"op":"select","id":"B0000000-0000-4000-8000-000000000001"}]'
'{"watchlist.collapsed":["B0000000-0000-4000-8000-000000000001|SEMIS"]}' | Set-Content "$env:APPDATA\Chartizer\prefs.json"
Shot "watchlist-tabs-collapsed" @{ CHARTIZER_DEMO = "1"; CHARTIZER_WATCHLIST_OPS = $tabs }
Remove-Item "$env:APPDATA\Chartizer\watchlists.json", "$env:APPDATA\Chartizer\prefs.json" -ErrorAction SilentlyContinue
# Menus and flyouts are popups outside a XAML capture: take those from the desktop, once the app has written
# CHARTIZER_READY (its data loaded, its debug hooks done: Ci.cs; 60 s at most) instead of after a fixed time.
# What the app's windows, menus and dialogs hold, as a screen reader hears it: a VM without an open display draws them
# blank (docs/vms.md).
function Spoken($id) {
  Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
  $ui = [System.Windows.Automation.AutomationElement]
  $own = New-Object System.Windows.Automation.PropertyCondition $ui::ProcessIdProperty, $id
  foreach ($w in $ui::RootElement.FindAll('Children', $own)) {
    foreach ($e in $w.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition)) {
      $c = $e.Current; $r = $c.BoundingRectangle
      if ($c.Name -and -not $r.IsEmpty) { "$($c.ControlType.ProgrammaticName -replace '.*\.')`t$($c.Name)`t$([int]$r.X),$([int]$r.Y) $([int]$r.Width)x$([int]$r.Height)$(if (-not $c.IsEnabled) { ' disabled' })" }
    }
  }
}
function Desktop($name, $vars, $wait = 0) {
  Remove-Item env:CHARTIZER_SCREENSHOT -ErrorAction SilentlyContinue
  foreach ($k in $vars.Keys) { Set-Item "env:$k" $vars[$k] }
  $ready = "$env:RUNNER_TEMP\ready-$name"
  Remove-Item $ready -ErrorAction SilentlyContinue
  $env:CHARTIZER_READY = $ready
  $clock = [System.Diagnostics.Stopwatch]::StartNew()
  $p = Start-Process $exe.FullName -PassThru
  while (-not (Test-Path $ready) -and $clock.Elapsed.TotalSeconds -lt 60 -and -not $p.HasExited) { Start-Sleep -Milliseconds 100 }
  if (Test-Path $ready) { Write-Host "$name ready after $([int]$clock.Elapsed.TotalSeconds) s" } else { Write-Host "::warning::$name not ready after $([int]$clock.Elapsed.TotalSeconds) s" }
  Remove-Item env:CHARTIZER_READY
  if ($wait -gt 0) { Start-Sleep $wait }
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save("$PWD\shots\$name.png")
  Spoken $p.Id | Set-Content "$PWD\shots\$name.txt"
  if (-not $p.HasExited) { $p.Kill() }
  foreach ($k in $vars.Keys) { Remove-Item "env:$k" }
}
Desktop "index-feed-menu" @{ CHARTIZER_SYMBOL = "NAS100"; CHARTIZER_INTERVAL = "1h"; CHARTIZER_POPUP = "feed" }
# A click in the RSI pane selects RSI; its menu offers Remove RSI.
Desktop "pane-menu" @{ CHARTIZER_DEMO = "1"; CHARTIZER_STUDIES = "RSI"; CHARTIZER_CHART_MENU = "scanpane" }
# The chart's own menu: Visual Order, Arrange All.
Desktop "chart-menu-arrange" @{ CHARTIZER_DEMO = "1"; CHARTIZER_STUDIES = "VWAP"; CHARTIZER_CHART_MENU = "scan" }
# Keyboard: typing over the chart starts a symbol search; Ctrl+/ opens the indicators.
Shot "keys-type-search" @{ CHARTIZER_DEMO = "1"; CHARTIZER_KEYS = "search" }
Desktop "keys-indicators" @{ CHARTIZER_DEMO = "1"; CHARTIZER_KEYS = "indicators" }
# More drawing tools with the tool in use checked.
Desktop "draw-more-checked" @{ CHARTIZER_DEMO = "1"; CHARTIZER_KEYS = "drawmenu" }
# A second window (Ctrl+N): a copy of the active chart, beside the main window; saved in grid.json.
Desktop "new-window" @{ CHARTIZER_DEMO = "1"; CHARTIZER_SYMBOL = "NVDA"; CHARTIZER_KEYS = "newwindow" }
$gj = Get-Content "$env:APPDATA\Chartizer\grid.json" -Raw | ConvertFrom-Json
if (@($gj.windows).Count -ne 2) { Write-Host "::error::new window not saved: $(Get-Content "$env:APPDATA\Chartizer\grid.json" -Raw)"; $script:failed = $true }
Remove-Item "$env:APPDATA\Chartizer\grid.json" -ErrorAction SilentlyContinue
# A window tab (Ctrl+T) on NVDA: the tab strip under the title bar, the new tab in front.
Desktop "new-tab" @{ CHARTIZER_DEMO = "1"; CHARTIZER_KEYS = "newtab" }
$gj = Get-Content "$env:APPDATA\Chartizer\grid.json" -Raw | ConvertFrom-Json
if (@($gj.windows | Where-Object { $_.tabGroup }).Count -ne 2) { Write-Host "::error::tab group not saved: $(Get-Content "$env:APPDATA\Chartizer\grid.json" -Raw)"; $script:failed = $true }
Remove-Item "$env:APPDATA\Chartizer\grid.json" -ErrorAction SilentlyContinue
# The drawing-tools strip folded to one button.
Shot "tools-folded" @{ CHARTIZER_DEMO = "1"; CHARTIZER_PREFS = '{"draw.railCollapsed":true}' }
$ops = '[{"op":"newList","name":"Swing trades","id":"B0000000-0000-4000-8000-000000000001"},{"op":"addSection","name":"Semis"},{"op":"add","symbol":"NVDA","section":"SEMIS"},{"op":"add","symbol":"AMD"},{"op":"add","symbol":"TSM"},{"op":"addSection","name":"Energy"},{"op":"add","symbol":"XOM"},{"op":"add","symbol":"USOIL"}]'
Desktop "watchlist-lists" @{ CHARTIZER_DEMO = "1"; CHARTIZER_WATCHLIST_OPS = $ops; CHARTIZER_POPUP = "lists" }
Desktop "watchlist-row-menu" @{ CHARTIZER_DEMO = "1"; CHARTIZER_WATCHLIST_OPS = $ops; CHARTIZER_POPUP = "row:3" }
Desktop "watchlist-add" @{ CHARTIZER_DEMO = "1"; CHARTIZER_WATCHLIST_OPS = $ops; CHARTIZER_POPUP = "add" }
$set = '{"studies":[{"id":"A","kind":"Bollinger Bands","params":[20,2],"colorHex":"#7E57C2"},{"id":"B","kind":"RSI","params":[9],"colorHex":"#E91E63","style":{"source":"hl2"}}],"movingAverages":[{"id":"1","kind":"EMA","length":21,"colorHex":"#FF9800"},{"id":"2","kind":"HMA","length":55,"colorHex":"#00897B","width":2},{"id":"3","kind":"SMA","length":200,"colorHex":"#212121"}]}'
Desktop "settings-studies" @{ CHARTIZER_DEMO = "1"; CHARTIZER_SETTINGS = $set; CHARTIZER_POPUP = "studies" }
Desktop "settings-averages" @{ CHARTIZER_DEMO = "1"; CHARTIZER_SETTINGS = $set; CHARTIZER_POPUP = "averages" }
# VWAP anchored to the month with ±1σ / ±2σ bands and the inner band filled: its settings.
$vw = '{"studies":[{"id":"V","kind":"VWAP","params":[1,2,3],"colorHex":"#2962FF","vw":{"anchor":"M","bands":[true,true,false],"fill":true}}]}'
Desktop "settings-vwap" @{ CHARTIZER_DEMO = "1"; CHARTIZER_INTERVAL = "1h"; CHARTIZER_SETTINGS = $vw; CHARTIZER_POPUP = "studies" }
# VWAP from a date, with the quick-dates menu open.
$vwd = '{"studies":[{"id":"V","kind":"VWAP","params":[1,2,3],"colorHex":"#2962FF","vw":{"anchor":"t:1764000000","bands":[true,false,false],"fill":false}}]}'
Desktop "date-presets" @{ CHARTIZER_DEMO = "1"; CHARTIZER_INTERVAL = "1h"; CHARTIZER_SETTINGS = $vwd; CHARTIZER_POPUP = "studies"; CHARTIZER_DATE_PRESETS = "1" }
Desktop "search-toyota" @{ CHARTIZER_DEMO = "1"; CHARTIZER_SEARCH = "toyota"; CHARTIZER_POPUP = "none" }
Desktop "grid-flyout" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "grid" }
# Starred timeframes as chips (custom stars, not saved) and the full picker open.
Desktop "timeframes-custom" @{ CHARTIZER_DEMO = "1"; CHARTIZER_INTERVAL = "1h"; CHARTIZER_PREFS = '{"tf.favorites":["1m","2h","D","W"]}'; CHARTIZER_POPUP = "timeframes" }
'{"layouts":[{"id":"C0000000-0000-4000-8000-000000000001","name":"Swing","interval":"D","chartStyle":{"type":"Candles"},"studies":[],"movingAverages":[],"hidden":[],"logScale":false,"percentScale":false,"inverted":false,"autoScale":true,"extendedHours":true}],"current":"C0000000-0000-4000-8000-000000000001","includeSymbol":false}' | Set-Content "$env:APPDATA\Chartizer\layouts.json"
Desktop "layouts-menu" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "layouts" }
Remove-Item "$env:APPDATA\Chartizer\layouts.json" -ErrorAction SilentlyContinue
Desktop "events-card" @{ CHARTIZER_DEMO = "1"; CHARTIZER_EVENTS = "card" }
Desktop "prefs" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "prefs" }
Desktop "chart-style" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "style"; CHARTIZER_PREFS = '{"chart.extHoursColor":"#2962FF","chart.extHoursOpacity":30}' }
Desktop "theme-editor" @{ CHARTIZER_DEMO = "1"; CHARTIZER_THEME_DEMO = "1"; CHARTIZER_POPUP = "theme-edit" }
Desktop "financials-eps" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "financials" }
Desktop "financials-overview" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "financials"; CHARTIZER_FIN_TAB = "overview" }
Desktop "financials-annual-dark" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "financials"; CHARTIZER_FIN_ANNUAL = "1"; CHARTIZER_DARK = "1" }
Desktop "financials-estimates" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "financials"; CHARTIZER_FIN_TAB = "estimates" }
Desktop "financials-dividends" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "financials"; CHARTIZER_FIN_TAB = "dividends" }
Desktop "financials-statements" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "financials"; CHARTIZER_FIN_TAB = "statements" }
Desktop "curve-crude" @{ CHARTIZER_DEMO = "1"; CHARTIZER_SYMBOL = "CL1!"; CHARTIZER_POPUP = "curve"; CHARTIZER_CURVE_OVERLAYS = "1M,1Y" }
Desktop "options-chain" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "options" }
# Columns: greeks picked (prefs.json options.columns), the picker open.
'{"options.columns":["iv","delta","gamma","theta","vega","bid","ask"]}' | Set-Content "$env:APPDATA\Chartizer\prefs.json"
Desktop "options-columns" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "options"; CHARTIZER_OPTIONS_COLUMNS = "1" }
Remove-Item "$env:APPDATA\Chartizer\prefs.json" -ErrorAction SilentlyContinue
# An agent builds a strategy: the Options dialog shows it; saved, then listed in the Saved menu.
Desktop "options-agent-built" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "options-agent"; CHARTIZER_OPTIONS_PRESET = "Bull Call Spread"; CHARTIZER_OPTIONS_SAVE = "Test spread" }
Desktop "options-saved-menu" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "options"; CHARTIZER_OPTIONS_SAVED = "1" }
if (-not ((Get-Content "$env:APPDATA\Chartizer\strategies.json" -Raw) -match 'Test spread')) { Write-Host "::error::strategy not saved"; $script:failed = $true }
Remove-Item "$env:APPDATA\Chartizer\strategies.json" -ErrorAction SilentlyContinue
# A panel's title switches the symbol: the switcher open over Financials.
Desktop "panel-switcher" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "financials"; CHARTIZER_PANEL_SWITCH = "1" }
Desktop "options-condor-dark" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "options"; CHARTIZER_OPTIONS_PRESET = "Iron Condor"; CHARTIZER_DARK = "1" }
Desktop "portfolios" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "portfolios" }
Desktop "compare-flyout" @{ CHARTIZER_DEMO = "1"; CHARTIZER_COMPARE = "QQQ,AAPL/MSFT"; CHARTIZER_POPUP = "compare" }
# Settings sync through a folder: on for this run (not saved), synced once with a temp folder.
Desktop "sync-settings" @{ CHARTIZER_DEMO = "1"; CHARTIZER_SYNC = "1"; CHARTIZER_SYNC_DIR = "$env:RUNNER_TEMP\czsync"; CHARTIZER_POPUP = "sync" }
# Settings > Data sources: the brokers, nothing connected (demo mode never reads the Credential Manager).
Desktop "data-sources" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "data-sources" }
# A broker's sign-in that ended (made up): the Reconnect bar, and its row.
Desktop "signin-ended-prompt" @{ CHARTIZER_DEMO = "1"; CHARTIZER_FAKE_ENDED = "etrade" }
Desktop "signin-ended-settings" @{ CHARTIZER_DEMO = "1"; CHARTIZER_FAKE_ENDED = "etrade"; CHARTIZER_POPUP = "data-sources" }
# A damaged watchlists.json is kept aside: the line in Settings.
New-Item -ItemType Directory -Force "$env:APPDATA\Chartizer" | Out-Null
'{"version":1,"watchlists":[{"id":' | Set-Content "$env:APPDATA\Chartizer\watchlists.json"
Desktop "damaged-file" @{ CHARTIZER_DEMO = "1"; CHARTIZER_POPUP = "sync" }
Remove-Item "$env:APPDATA\Chartizer\watchlists*.json" -ErrorAction SilentlyContinue
Get-ChildItem shots
$crashes = Get-ChildItem shots -Filter *.crash.txt
if ($script:failed) { exit 1 }
if ($crashes) { $crashes | ForEach-Object { Write-Host "::error::$($_.Name)"; Get-Content $_.FullName | Select-Object -First 8 }; exit 1 }
Get-WinEvent -FilterHashtable @{LogName='Application'; Level=2} -MaxEvents 6 -ErrorAction SilentlyContinue | Format-List TimeCreated, ProviderName, Message | Out-String -Width 300 | Write-Host
