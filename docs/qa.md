# QA checklist

A full pass over the app before a release or after large changes, on the Mac and in the iOS Simulator (iPhone and
iPad), and on Linux, Windows and Android from their CI builds and screenshots (or a local build), for every row of
`docs/parity.md` that is ✓ there. On the Mac use a test copy with its own bundle id (see CLAUDE.md), never the real
settings. Record each pass in the log at
the bottom with what failed and the commit that fixed it.

Priority when something fails: crashes > wrong data > broken interactions > layout > polish.

## 0. Health

- [ ] No new reports in `~/Library/Logs/DiagnosticReports/Chartizer-*.ips` (Mac and simulator apps)
- [ ] `CHARTIZER_DATA_DIR=$(mktemp -d) TZ=America/New_York swift test --package-path apps/apple` passes (without
  the data folder some tests reach the real Keychain); `cargo test --workspace` in `core/` passes; `scripts/check-dod.sh` prints "Definition of done: OK"
- [ ] `CHARTIZER_VALIDATE=1`: no bad candles, out-of-order times or unexplained spikes on any feed / timeframe
- [ ] CPU near zero when idle (markets closed), memory stable after switching 30 symbols
- [ ] First run (empty support folder): shipped defaults, `Store.firstRunReport` identical on Mac and iOS
- [ ] Restore: quit and relaunch keeps symbol, timeframe, layout, windows, tabs, zoom

## 1. Data, every asset class

For each: quote, change, extended hours, chart on 1m / 1h / D / W / M, name and exchange under the symbol, logo or flag.

- [ ] US stock (AAPL), ETF (SPY), foreign stock (7203.T, SAP.DE), ADR
- [ ] Index (SPX, NDX), broker index (NAS100, US500) with each source (perp, futures, cash)
- [ ] Futures: continuous (ES1!, CL1!, GC1!, ZN1!), dated (ESZ6), aliases (GOLD, USOIL)
- [ ] Crypto spot (COINBASE:BTCUSD, KRAKEN:ETHUSD), perps (HYPERLIQUID:…USD.P, OKX …USDT.P), market cap (CRYPTOCAP:TOTAL)
- [ ] FX (EURUSD), yields (US10Y, DE10Y), economic series (FRED), DVOL
- [ ] Spreads and formulas (SPY/QQQ, ES1!-NQ1!)
- [ ] Prices match the source within its delay (Yahoo, exchange page); D / EOD badges where data is delayed
- [ ] Offline: no network gives a clear message, no crash, recovers when back

## 2. Chart

- [ ] Types: candles, bars, line, area, baseline, Heikin-Ashi
- [ ] Every timeframe incl. starred chips; custom intervals
- [ ] Zoom (scroll, pinch), pan, saved zoom per chart, zoom past history
- [ ] Log, %, invert, auto scale, ETH; price axis drag and double-click to fit
- [ ] Compare: add, hide, remove; % mode bases
- [ ] Moving averages (8 types), every indicator in the library: add, edit inputs, move pane, remove
- [ ] Volume profiles (visible range, fixed); net volume
- [ ] Events: earnings, dividends, splits bubbles and cards
- [ ] Drawings: every tool, magnet, select, drag handles, Delete, lock, clear; range labels don't overlap
- [ ] Visual order, selection and Delete of lines / volume / profiles
- [ ] Time zone for the time axis (exchange, UTC, local, other)
- [ ] Crosshair legend values match the bar

## 3. Workspace

- [ ] Watchlists: create, rename, delete, sections (add, rename, collapse, reorder), move symbols, tab strip, flash
- [ ] Search: stocks, futures, crypto, FX; + adds, compare button compares; keyboard (arrows, Return, ⌥Return, ⌘Return)
- [ ] Layouts: save, load, rename, delete
- [ ] Grid 1–3 stacked, 2×2, 3×2; per-cell symbol and timeframe; sync toggles
- [ ] Tabs and windows (Mac): new, close, restore
- [ ] Undo / redo of every change (menu, ⌘Z, iOS buttons, MCP undo)

## 4. Panels

- [ ] Financials: overview, EPS, estimates (quarterly / annual), dividends (quarterly, annual, adjusted / as paid), statements
- [ ] Options: expiries, strikes ±N / all, columns, greeks, strategies (each preset), legs, payoff zoom, save / load
- [ ] Futures curve: contracts, overlays
- [ ] Portfolios: create (empty, from a watchlist, from a sector basket), edit holdings, rebalance, dividends, chart, delete
- [ ] Screener: each built-in screen runs; each universe (US stocks, ETFs, S&P 500, Nasdaq 100, a sector basket, a
  watchlist); hourly / daily / weekly / quarterly / yearly; add and remove filters, sort; save, rename, delete; a match charts; matches to
  a watchlist
- [ ] Panel symbol switcher (Financials, Options, Curve)

## 5. Look

- [ ] Every built-in theme, light and dark; custom themes: create, edit, duplicate, export, import, delete
- [ ] Match system appearance and switch live
- [ ] Small and large windows (Mac); iPhone portrait / landscape; iPad portrait / landscape / split
- [ ] Liquid Glass toolbars and panels; text never clipped or wrapped mid-word

## 6. Settings and sync

- [ ] Every settings page; each setting saved, and covered by Reset to defaults
- [ ] Data sources: broker order, enable / disable, setup help; a sign-in that ended (the Reconnect bar,
  then the red "not connected" mark on the source label)
- [ ] Sync (scratch folder): Mac ↔ iPhone both ways, and a Linux / Windows / Android device on the same folder; export / import

## 7. AI control (Mac, Linux, Windows)

- [ ] Every tool runs with valid input and returns a clear error on bad input (`scripts/control-compare.py` on the
  Mac; the CI step "AI control (MCP)" on Linux and Windows)
- [ ] State-changing tools are undoable
- [ ] docs/mcp.md lists every tool

## 8. Behaviour on every platform

The owner's ask (2026-12-20): "I want everything to be checked", not only the look: how each screen closes, reacts to
the pointer and the keyboard, resizes and shows nothing or an error. The Mac is the reference. A cell gets the date
it was click-tested in the running app (the VMs of `docs/vms.md`, the Simulator, the emulator); `–` is not tested
yet, `n/a` doesn't apply there. A failure goes in the log below and its cell stays `–` until the fix is tested.

| Behaviour | Mac | iPhone | Linux | Windows | Android |
|---|---|---|---|---|---|
| Popovers and menus close on a click outside and on Esc | – | 2026-12-21 | 2026-12-20 | 2026-12-20 | – |
| Panels and settings (Financials, Options, Portfolio, Screener, Curve, Chart style, Settings) close on a click outside and on Esc; questions and name prompts stay until answered | – | 2026-12-21 (sheets: swipe down) | 2026-12-20 | 2026-12-20 | – |
| Panels open inside the window and fit a small one | – | – | 2026-12-20 | – | – |
| Toolbar at 1400, 1100, 900 px and the narrowest window: nothing cut off, what doesn't fit is in a menu | – | n/a | 2026-12-20 | 2026-12-20 | n/a |
| Watchlist columns (Symbol, Last, Chg%) never cut off, at every window width | – | 2026-12-21 | – | 2026-12-20 | – |
| Grid: each size (2 to 16 charts), then back to one: legend, scale pill, zone corner and source pill on the active chart | – | – | 2026-12-20 | – | – |
| Hover: toolbar buttons, watchlist rows, legend rows (eye, move, settings, remove), drawings, axes | – | n/a | – | – | n/a |
| Focus: symbol search by click, Ctrl/⌘+K and typing; Esc or a choice goes back to the symbol | – | – | 2026-12-20 | 2026-12-20 | – |
| Keyboard shortcuts (the Mac's menu keys, Ctrl for ⌘ elsewhere) | – | n/a | – | – | n/a |
| Right-click / long-press menus: chart, legend row, watchlist row, section, tab, drawing | – | watchlist row 2026-12-21 | chart 2026-12-20 | chart 2026-12-20 | chart 2026-12-20 |
| Tick flash: the price only, in a pill (watchlist and the top quote) | – | 2026-12-21 | 2026-12-20 | 2026-12-20 | watchlist 2026-12-21 |
| Empty states: empty watchlist, no financials, no option chain, no curve, no portfolio, no screener matches | – | no financials 2026-12-21 | no financials 2026-12-20 | – | – |
| Error states: offline, a broker's sign-in ended, an unknown symbol | – | offline 2026-12-21 | offline, unknown 2026-12-20 | offline 2026-12-20 | – |
| HiDPI / Retina scale: text sharp, nothing overlaps, the first window a sensible size | – | – | 2026-12-20 | 2026-12-20 | – |

## Log

| Date | Platforms | Found | Fixed in |
|---|---|---|---|
| 2026-12-13 | Mac, iOS | FX daily candles closed at the day's open (Yahoo) | 246488e |
| 2026-12-13 | Mac, iOS | GOLD, USOIL and other `=F` / `^` aliases got the wrong asset class (broker routing) | 246488e |
| 2026-12-13 | Mac | `CHARTIZER_VALIDATE` run took over the running copy's MCP socket | 850c5ed |
| 2026-12-13 | iPhone | Dividends header crowded; futures search names kept their contract month | 850c5ed, 3854e59 |
| 2026-12-13 | Mac, iOS | Undo of save/rename/delete layout left the layout list changed | 21518a1 |
| 2026-12-13 | MCP | Unknown tool parameters ignored silently (`create_watchlist` with symbols made an empty list) | aca5c55 |
| 2026-12-13 | Mac, iOS | Built-in Default layout always marked "(changed)" (moving averages got new ids on each read) | gesture-test commit |
| 2026-12-13 | iPhone | Broker setup help popover ran off the left edge of the screen | gesture-test commit |
| 2026-12-20 | Linux | Panels opened as full-size windows of their own, not inside the window | 0d96673 |
| 2026-12-20 | Linux | Toolbar cut off in a narrow window | 0d96673 |
| 2026-12-20 | Linux | Scale pill and zone corner at the old cell's place after 16 charts → one | 7340144 |
| 2026-12-20 | Windows | Data source took the toolbar; timeframes folded before panel buttons; Chg% cut off | c001880 |
| 2026-12-20 | Linux, Windows | Dialogs ignored a click outside them | 3ee1cbb |
| 2026-12-20 | Linux, Windows | Chart menu lacked "Anchor VWAP here" and "Move price chart up / down"; the legend stayed over a pane moved above the price chart | 3ee1cbb |
| 2026-12-20 | Linux | Crypto and index source picker in the toolbar, not the chart's source pill | 3ee1cbb |
| 2026-12-20 | Windows | First window two thirds of the intended size at 150 % scaling (sized in pixels), not centred | 2351c78 |
| 2026-12-20 | Windows | Saved zoom creeps in after a window resize followed by a chart change (the window always reopened at the default size, the candle width at the larger one): the main window's size and place are kept | 2351c78 |
| 2026-12-20 | Linux | Settings, Indicators / Moving averages and flag colors ignored a click beside them (only the panels closed) | 807b435 |
| 2026-12-20 | Linux | Screener button cut off at the toolbar's end (Ubuntu's window buttons wider than the room kept for them) | 807b435 |
| 2026-12-20 | Windows, Android | Futures curve offered on every symbol, Financials and Options on symbols without them | 807b435 |
| 2026-12-20 | All | SPX and SPX500 (NDX and NAS100 …) as two rows of one index; search never offered the index names | 807b435 |
| 2026-12-20 | All | Stock indices shown by broker codes (SPX500, NAS100) instead of their names; ^VIX and VIX (DX-Y.NYB and DXY …) as two rows | 5b617aa |
| 2026-12-20 | All | One coin on several exchanges as identical "BTCUSD" rows; an index perpetual added as its own row showed only "XYZ100USD.P" | ade2044, 70613c7 |
| 2026-12-20 | All | "Add one source as its own watchlist row" for the cash index added plain SPX, which folded into the index's own row | b541522 |
| 2026-12-21 | All | "Add one source as its own watchlist row" was in index names' source menus only, not a coin's | 3f65b97 |
| 2026-12-21 | iPhone | Chart menu showed the chart type and its settings as two items with no text; a row's menu lacked "Add section above…" | 6ecee6f |
| 2026-12-21 | Linux, Windows, Android | A watchlist row's menu lacked "Compare with current chart" | 6ecee6f |
| 2026-12-21 | Mac, iPhone | A chart whose bars failed (offline) said "Type a symbol to start": the next quote refresh cleared the load error | c012700 |
| 2026-12-21 | iPhone, Android | Watchlist change in a filled green / red box, not the Mac's plain green / red text (only the price flashes, in its pill) | f757945 |
| 2026-12-21 | all | Watchlist after-hours line ran "post 728.41 +0.19%" under the price (wrapping on the iPhone); now "post 728.41" under the price and its % under the day's %. Android's price and change were at the list's small caption size, now body size | 84583cb |
| 2026-12-21 | Linux, Windows, Android | Opening Portfolios saved a sample "Sixty forty" portfolio (the Mac saves nothing until you do); every app showed a portfolio row by its symbol ("SIXTY_FORTY"), now by its name | 25148a8 |
| 2026-12-21 | all | Built-in names in sentence case ("Iron condor", "My theme"): now Title Case ("Iron Condor", "My Theme") | 7c17978 |
| 2026-12-21 | all | A new chart opened with 8 moving averages; now candles and volume only (the set comes with "Moving Averages") | 7aab87d |
| 2026-12-21 | all | "Moving Averages" added eight lines; now one 50 SMA in the theme's orange | 9c22eaa |
| 2026-12-21 | all | Labels, menus and headers in sentence case ("Moving averages…", "Earnings & dividends", "Rename list…"): now Title Case on every app and in the labels the core sends; the indicator picker listed the averages twice and said "added" on some rows and "on · click to remove" on another | 3705f0f |
| 2026-12-20 | Android | Drawing strip taller than an upright phone's chart: remove-all out of reach | fe62f16 |
| 2026-12-20 | Windows | Esc in symbol search only closed the suggestions, leaving the typed text; toolbar icon buttons had no name for screen readers | 12113c6 |
| 2026-12-21 | all | Labels holding a value, and option lists from the core, stayed in sentence case ("Right margin: 6 bars", "Match system", "Bars in view", "AAPL options", "New portfolio", "High contrast (colorblind)"): now Title Case | c060ca7 |
| 2026-12-21 | all | Futures curve names in sentence case ("WTI crude oil futures curve"); on the iPhone, a tap on "Save as My Default" in an indicator sheet could also fire "Reset" in the same row | 07543f2 |
| 2026-12-21 | Linux | The empty chart named an icon Adwaita lacks (validation check); the FRED claim failed by design without a key on Linux and Windows | 195fe53 |
| 2026-12-21 | all | A move that rounds to nothing showed "-0.00%" in red; each app formatted quotes itself | 775c091 |
| 2026-12-21 | iPhone | Starring timeframes, folding groups and Add Timeframe sat behind "Edit Timeframes…" at the bottom of a long menu, its button scrolled out of sight; desktops showed the current timeframe on the picker, the Mac and phones as a chip | 3dc8475 |
| 2026-12-21 | all | A watchlist row's menu and a section header's differed on every platform (iPhone "No section (top)", "Remove Section, Keep Tickers"; Linux and Windows "Remove from Watchlist", "New Section Above…", Flag after Contract; Android "Move to STOCKS" items, no Portfolios-row menu on Linux); futures contracts "Front month" | 17726ad |
| 2026-12-21 | all | The watchlists menu and a list tab's menu differed (Mac no Rename, iPhone "Rename Watchlist" with the name, Linux / Windows / Android "New List…", "Move List Up / Down", "Delete List"); deleting a list asked first only on Linux, Windows and Android; iPhone tabs all showed the first tab's menu (the strip was a List row); Android tabs had no menu | d10590e |
| 2026-12-21 | Android | A list tab's menu stayed open behind its Delete question; menu labels without an icon didn't line up with those with one; a timeframe picked from the sheet sat off-screen at the end of the chips | 2ba5e1d |
| 2026-12-21 | all | The chart's menu differed (Mac and iPhone "Visual order:", "Arrange All, Front to Back" on iPhone; Linux and Windows "Remove volume", Windows no Remove All Compares, Mac no Remove for what's under the pointer; Android "Anchor VWAP at crosshair", Arrange in a sheet only): now the core's (menus.rs `chart`, session "chartMenu") in Title Case everywhere; Android shows it in the overflow menu at the crosshair; a phone long-press without a crosshair targets the price | 86c9352 |
| 2026-12-21 | all | A legend line's menu was the Mac's and iPhone's only ("Move pane up", "Remove moving averages", sentence case); Linux and Windows legend lines didn't react to clicks; Android's selection bar had Visual order and Remove only. Hiding from Windows or Android left the chart drawn as before until something else redrew it (the core recomputed only for the event bubbles): now the core's menu (menus.rs `legend`) everywhere, a click on a legend line selects it, and hiding redraws at once | 7f7402a |
| 2026-12-21 | all | The Layouts menu differed: "Save" vs "Save Layout", "Include Symbol" vs "Include Symbol and Compares", Revert Changes only on the Mac and iPhone, and Delete went ahead without asking on Linux, Windows and Android. On both phones an item that asks first ("Delete…") asked nothing outside the watchlist screen. Now the core's menu (menus.rs `layouts`) everywhere, its delete asks first, and the phones host the question at the app's root | 4ff7733 |
| 2026-12-21 | all | Chart types were listed in sentence case on every platform ("Hollow candles", "Line with markers", "HLC area"). Each app built its own type menu. The iPhone had Chart Style twice. Windows screen readers read each watchlist row as "Chartizer.Row". Now the core's menu (menus.rs `chart_type`) with Title Case names everywhere, Style Settings… inside it, and Windows rows read as the symbol and its quote | 64c38d0 |
| 2026-12-21 | iPhone, Android | The phones' chart menus differed: "Compare With…" vs "Compare…", "Charts" (4 layouts, with Time Range) vs "Charts…" (a sheet offering up to 16 charts on a phone, without Time Range), and Layout as a submenu vs a separate menu. Android's chart actions showed under the overflow's submenus when one was opened. Now one core list (menus.rs `phone_chart`) on both, with submenus that take over the whole menu on Android. Time Range shows only where it works (the Apple apps) | 5e953a8 |
| 2026-12-21 | Linux, Windows, Android | Following the time range between charts worked only on the Mac and iPhone; Linux and Windows titled the toggles "All Charts Follow: Symbol, Timeframe, Crosshair", the Mac "Sync between charts: Symbol, Same Timeframe…", the phones "Same Symbol…". Now one core list on all five ("Sync Between Charts": Same Symbol, Same Timeframe, Crosshair, Time Range, each with a tooltip) and the core's range math (the Mac and iPhone use it too). Noticed: in demo mode on Windows and Android every grid chart gets the same bars (Linux seeds by cell) | f9afd4d |
| 2026-12-21 | all | The source menus (a coin's exchanges, an index name's sources) were written five times, in sentence case ("Add one source as its own watchlist row", "Default: …, longest history"); Linux's index menu had a title line the others don't. Now one core list (menus.rs `crypto_feed`, `index_feed`, with titled sections) on all five, Title Case. Noticed: on Android the crypto source is a separate "Feed" chip under the legend that reads "Feed" until opened, while the other four make the source label itself the menu | 536dd3d |
| 2026-12-21 | Android | The source picker was a separate chip under the legend that read "Feed" until opened (an index name had a second chip). Now the source label at the chart's bottom left is the menu (▾), with a perpetual's funding line under it, as on the other four; in a grid the active chart's label sits under the legend | e7af50d |
| 2026-12-21 | all | Settings' rows were each shell's own text: "System / Light / Dark" on Android, "Show Futures Names" without "in the Watchlist", Windows' labels in sentence case with their help in brackets, the Mac's footer saying "Automatic" for "Match System"; Linux, Windows and Android reset everything without asking. Now the General, Appearance and Chart pages are the core's rows (settings_ui.rs) on all five, Reset to Defaults… asks the core's question everywhere, and the Extended Hours switch the Mac keeps on the chart (ETH) left the other three's settings | 206557a |
| 2026-12-21 | all | The indicator picker was the Mac's (search, sections, a click adds one more) on Apple only; Linux, Windows and Android had a flat on/off list, one of each at most. Its tags were lowercase ("price chart", "bubbles", "added"; the owner's report). Now menus.rs `indicator_picker` (and the session's "indicatorPicker") gives every row, section, Title Case tag and the "On the Chart: …" line on all five. Sweep: "Since start" → "Since Start" (Linux, Windows, Android), "start / now" and "close only" Title Case on the Mac | e61d4be |
| 2026-12-21 | all | Portfolio editor's "Now": the Mac had a table (each holding's Start / Now / P&L, then Value), Linux, Windows and Android a grid of raw numbers (Value 31380.19, Since Start 25.52…) and "now 58.2% · P&L +7922.73" under each holding. Now portfolios.rs `view` gives the table's rows and value line and all five draw it; the per-holding captions show the currency only, as on the Mac. "Long · Short · Cash" (one `weight_summary`, was two copies) and "Base Currency" Title Case; a short's weight now "−7.6 %" with the real minus. Linux debug hook CHARTIZER_SCROLL=bottom for the editor | 3c586eb |
| 2026-12-21 | all | Indicator settings: the Mac's page (Inputs with "default 14", Source, Average, Offset, Style: lines, Levels, Level fill, Decimals) was Swift's; Linux, Windows and Android each had their own rows and words ("Moving average", "Precision" with "3 decimals", "Show Levels" / "Shade Between Levels", a Color row apart from the lines) and none of the Mac's edit rules (first line's color is the indicator's, percentages 1–100, levels or fill back at the default dropped). Now study_ui.rs gives the page and turns a row's edit into updateStudy, records.rs `update` / indicators.rs `validate` hold the rules, and all five draw it ("studyPage" / "studyEdit" on a session, "studyUi" / "studyUiEdit" for the Apple apps' saved Study). Input names and "Volume-Weighted (VWMA)" in Title Case; "1 bar" | 7d57890 |
| 2026-12-21 | all | Moving Averages editor: the Mac's rows and rules were Swift's; Linux, Windows and Android had their own words and no "Save as My Default" for the set, no show/hide per line, "Reset to Defaults" only to the shipped set, and Add put in an SMA 20 in #2962FF every time (the Mac: an EMA at twice the longest length, at most 500, in the first unused palette color); "Moving Averages" from their picker ignored a saved set. Now averages_ui.rs gives the page and the edit and add rules, the session answers averagesPage / averagesEdit / averageAdd / averageRemove / saveAveragesDefault / resetAverages {to}, the saved set is prefs "indicator.movingAverages" on every platform and used when the picker adds the averages; Swift's MovingAverage.validated is gone | 4be7205 |
| 2026-12-21 | all | Themes: the editor's color names and groups were sentence case ("Up candle body", "Point of control", "Volume profile", "Moving average 1") and each shell had its own words ("Light variant" / "Light", "Delete this theme?" / "Delete Sunset?", "Theme" / "Theme actions"); the Mac and iPhone kept their own copy of the color list, had no Reset Colors… and dropped the theme's `base` when saving it, so Reset Colors on Linux, Windows or Android afterwards went back to Paper. Now theme.rs gives the words (`ui_words`) and groups in Title Case, every shell reads them, Swift keeps `base` and resets through the core ("themeReset") | 23a8897 |
| 2026-12-21 | Mac, Linux | Symbol search: typing "ANT" and pressing Return opened DGS3MO. The instant list had a watchlist match first (its name contains "Constant"), and when the full results came in with ANT on top the Mac's highlight followed DGS3MO down the list. Now Return opens the top row unless the arrow keys moved the pick for this query (search.rs `pick_after_update`, "searchPick"); Linux keeps an arrow pick the same way. The iPhone, Windows and Android already open the top row | 98751e6 |
| 2026-12-21 | all | Screener: every app had its own words ("Lowest first", "No matches." / "Nothing matches", "Save as new" / "Save As…", "Delete the screen …?"), and the filter names were sentence case ("Average volume (3 months)"). Now screener.rs gives them (`WORDS`, `FIELDS`, `BAR_TIMEFRAMES`) in Title Case. Linux: the sort order, the Max boxes and Add to Watchlist were cut off at the right in a small window; Android: a long sort name crushed the "Highest First" chip to one letter a line | f956409 |
| 2026-12-21 | all | Legend: Linux and Windows had no buttons on the lines and no line for an indicator in its own pane; Android had no lines at all; compared symbols could not be hidden there. Now the core gives the lines and their buttons and every app shows them. Found on the way: Linux, the drawing tools covered the legend in a small window; Linux and Windows, the dividend line pushed the compare's line away as the pointer reached it; iPhone, a compare just hidden still offered "Hide" (the menu was built before the core knew) | 32c066b |
| 2026-12-21 | all | Data Sources, Cache, FRED, Sync and AI Control pages: each app had its own words, headings and broker labels were sentence case, "Free Sources" was on the Mac and iPhone only, "Serves: …" on the other three only, and the Mac and iPhone had no Test Connection though Webull's two-step approval needs it. Now settings_ui.rs (`data_words`, `sync_words`, `ai_words`, `sync_status`) and `BrokerId::texts` give the words, the Mac and iPhone draw every broker form from the core's fields, and Test Connection runs the core's `test_with`. VoiceOver read the setup button as "Gear Shape"; it has a name now. Seen on Linux, Android and iPhone; Windows builds, its pages not looked at yet; Test Connection not tried with a live account | 0663f6a |
| 2026-12-21 | all | Title Case, names the app makes: a saved "Sixty forty" portfolio was still in the list (Linux, Windows and Android saved that sample on first open until 25148a8, which stopped saving it but left the copies). portfolios.rs now reads the untouched sample as "Sixty Forty"; a name the person typed stays as typed. A duplicate is "Growth Copy" (portfolios, layouts, screens), an unnamed watchlist "New List"; Linux's Save Layout As starts with the copy's name as the others do. Seen on Linux with the saved file; core tests | 50cad43 |
| 2026-12-21 | all | Screener, Add to Watchlist: each app built the new list's name, skipped repeats and counted by itself. Now one list edit in watchlist.rs (`add_matches`, "addMatches") and its message ("screenerAddText"). Clicked through on Linux and Windows ("Added 4 to Top Gainers"); Android and iPhone build, not clicked | 50cad43 |
| 2026-12-21 | all | Financials: each app built its own rows, tooltips, legends and words, labels were sentence case, only the Mac remembered the tab. Now fin_view.rs (`page`, `words`) gives them. Windows: a chart in a dialog drew once and ignored later changes (Financials' period arrows and hover, the futures curve's hover; the options payoff had the same control), now OpsChart paints an image; hover and the arrows clicked through, the payoff seen drawn (not hovered). Linux: values under the bars drifted left of them, the last by half a bar's slot; now under each bar. iPhone with AAPL: overview charts side by side with their labels on top of each other, ten statement columns wrapping inside each number, figures cut off; now stacked, scrolling sideways, three across. The core skips axis labels that would overlap (`label_step`). Futures curve labels in Title Case. All five tabs seen on every app, the Mac's drawn offscreen (screen locked: its hover and arrows not tried); Linux's hover tried, Android's not | ef983c0 |
| 2026-12-22 | all | Options: from the code, Linux, Windows and Android had no Add Leg menu, − / + quantity, typed price or IV, breakevens, Reload or futures strategies, Linux and Windows no "all strikes", and each merged legs by itself. Now options_view.rs (`edit`, `words`, `strategy_view`) does it for them, and the Mac and iPhone read the same words and figures. Compiled everywhere, core and Swift tests pass; not yet seen in the running apps | ddf412d |
| 2026-12-22 | Mac, iPhone | Broker sign-in: the Mac and iPhone had their own connect and sign-in steps beside the ones the other three use. Now one (`connect`, `begin_oauth`, `finish_oauth` through `brokerHubConnect`, `brokerHubBeginOAuth`, `brokerHubFinishOAuth`), and ETrade.swift and the Swift clients are gone. The 21 recorded sign-ins replay through it in the core tests; not tried with a live account | 3164577 |
| 2026-12-22 | all | Reported on MU: after the close the daily chart ended on Friday while 1h and 4h showed Monday. After hours and overnight Yahoo sends the running day, week and month with an open, high, low and volume but no close, and `parse_yahoo_bars` skipped the row. Its close is now the regular price when that traded in the row's own period (`open_close`). Test in yahoo.rs (regular hours, after the close, D / W / M); live: MU, SPY, AAPL, NBIS, VOD.L, ES=F, ^GSPC all end on Dec 21 | f416762 |
| 2026-12-22 | all | Legend, bubbles and cards, from the code: Linux, Windows and Android had plain first lines, no indicator rows on a grid's other charts, and E / D cards with fewer numbers. The Mac had its own copies of the legend, hit tests, volume profiles and net volume, so its net volume pane drew the chart's own volume under a legend naming every venue, and bubble clicks used an older layout. A visible-range VWAP started at bar 0 everywhere. Now legend_rows.rs (`head`, "legendLines"), fin_view.rs (`event_card`), `extrasRequest` / `takeExtras` and `cz_mirror_frame` serve all of them. Compiled everywhere, core and Swift tests pass; not yet seen in the running apps | 316f8d0 |
| 2026-12-22 | all | Indicator settings: Volume Profile, VWAP and Net Dollar Volume pages were drawn by hand in each app with their own names and gaps (Linux and Android had no Placement or venue list as on the Mac, Android offered fixed-period options on the visible-range profile). Now rows from study_ui.rs (`profile_rows`, `vwap_rows`, `net_volume_rows`) for all five. Custom themes on the Mac and iPhone are made, copied, imported and deleted by theme.rs ("themeEdit"). Typed dates have one parser (date_presets.rs `parse`). First entries of the shared words table (words.rs). Core and Swift tests pass, all apps compile; not yet seen in the running apps | d5670b1 |
| 2026-12-22 | all | Chart style settings: each app laid out the same rows with its own labels, ranges and defaults (Android showed 8% shading when none was saved, Windows and Linux kept their own reset). Now style_ui.rs (`page`, `edit`) gives rows, ranges, text and Reset. Core and Swift tests pass, all apps compile; not yet seen in the running apps | 25bcb88 |
| 2026-12-22 | all | The labels, tooltips and prompts the apps worded themselves (about 230) come from words.rs (`W`/`w`, XAML `{local:Word}`); also in the core now: what a new screen starts from (Windows and Android began empty), quick dates, time zone names and search ("jst"), tool clicks, market-cap names, the close-only rule, indicator limits, a selected line's name. Core and Swift tests pass, all apps compile; the running-app check follows | 35fad49 |
| 2026-12-22 | all | The one check of all five running apps against the Mac after the core move (every panel, menu and settings page captured), then only the items that differed. Fixed: Mac and iPhone screener without its labels (it read the shared words, not its own), Windows' screener errors and options Close button the same way; "inv" on Linux's scale; "Start" and "Dividends (Total Return)" in the portfolio editor, with Start above Holdings; drawing tools and timeframes in Title Case (drawings.rs `title`, model.rs `long_name`, which the Mac now reads too); Linux color swatches stretched; Android's chart named no symbol or price (ChartHeader.kt; a tap searches) and its search list opened scrolled past the best match; iPhone options showed one clipped expiry; Screener missing from Linux's shortcuts. Core and Swift tests pass | b86d19a |
| 2026-12-22 | all | Reported on the watchlist: GFS showed 39.38 for a 39.50 close, and "post" for some stocks while others said "night". CNBC also gives 39.38: the close less the 0.12 dividend going ex the next day. The "post" prices (EEM 57.11, CDNS 323.00) are not among Yahoo's after-hours minutes, and E*TRADE's extended trades were labelled by day only, so an overnight one read "post". Now fresh.rs `settle` keeps the exchange's close and labels a late trade by its time, for every broker. Tests with made-up answers of the same shape; not yet seen with a live E*TRADE account | 51d00ca |
| 2026-12-22 | all | A code review by an agent without context (19 possible bugs, 29 duplicates): the bugs fixed, and one shared version of each duplicate (watchlist and layout edits, the three-step load, the futures curve's picture, screener hints, about 20 more words). Undo on Windows and Android covers layouts, portfolios, strategies and prefs.json, as on the Mac. The check of what changed found older bugs, now fixed: on the Mac, undo after switching charts of a grid copied one chart over another; on Windows, an agent's `undo_edit` did the same; `save_layout` on Linux and Windows dropped the grid; undoing the first saved layout gave the shells empty text. Core and Swift tests pass; Mac, Linux and Windows driven through AI control, iPhone pages looked at, Android's pages captured | b472dce |
| 2026-12-22 | all | Sync through any service, run by the core (sync.rs `sync_shared`): a folder, or the one file "Chartizer Sync.json" where a phone's cloud app offers no folders. Tried both ways on a Mac test copy and the iPhone simulator; the Linux, Windows and Android pages looked at. Speed (an optimization review by an agent without context): a click on the legend's arrow or a section header no longer waits for a double-click, a ticker switch doesn't wait for events, earnings or disk writes, the top bar changes with the chart, averages computed once. Size: Android 117 → 14.5 MB (R8, release build, stripped), Windows 189 → 99 MB (trimmed; starts in about 1.1 s, was 2.1 s), iPhone 21 → 10.9 MB, Linux 21.7 → 13.4 MB, Mac 12.6 → 12.1 MB, each with a budget in size-budget.sh. The watchlist beside the chart on tablets and open foldables. Found and fixed on the way: chart commands failed on the Mac when the chart had no bars (unknown symbol, offline); Android's search text was cut off at the bottom. The trimmed Windows app driven with 37 commands and its panels looked at; the Android feature shots pass on the release build | 07f1d87a |
| 2026-12-22 | all | The last items of the list. The extended-hours tag sits inside the price axis on two lines; the axis names its currency or unit; won without decimals, labels shortened only where they don't fit; a scroll past the newest candle sets the right margin of every chart; a Mac watchlist ticker without a second line is centered; Settings pages open at their top. The axis looked at in all five running apps with SK hynix (1,182,000); the margin dragged on Windows, Android and iPhone, not by hand on Mac and Linux; the Settings page measured at its top in a background Mac copy, which doesn't get the keyboard focus that is the likely cause of the jump. Found on the way: Mac and iPhone wrote EST and UTC+9 for ET and KST and offered ETH for every symbol (both now the core's rules); build-rust-core.sh went on with the old library after a failed build | 394f9dd0 |
| 2026-12-22 | all | Full validation of 394f9dd0: Mac, iPhone, Linux, Windows and Android pass (81 of 81 README claims on Mac and Linux), and the iPhone gesture tests. The Linux script had hidden a failed AI control check (`checks \|\| …` turns off `set -e` in bash): `get_zoom` right after a timeframe change gave the default zoom, as the saved one was applied only at the next draw; now at once. Read from the code on the way: a zoom by hand is saved about 0.6 s later, so a timeframe change before that lost it; the core now carries an unsaved zoom over (session.rs `unsaved_width`, core test, not tried by hand). The script now fails when a check does | 0261c362 |
| 2026-12-22 | iPhone, Android | The iPhone Duo's sizes (closed 466 × 678, open 669 × 951 points, from Xcode's device profile), as a fixed frame in a throwaway build on the iPad mini simulator, since the installed iOS 27.2 runtime has no Duo: one panel closed (upright and on its side), the watchlist beside the chart open, and opening while running keeps the chart. Not checked: the hinge half open, the real device's corners and camera. Fixed: GOOGL cut to "GOO…" in the open list on the iPhone; Android cut names without "…". A sync test compared paths with / on Windows (GitHub's Rust core job) | fa3a4e5f |
| 2026-12-22 | Mac, iPhone, iPad | Mac: the "E*TRADE not connected" pill landed at the bottom of Data Sources again from the second opening on (reported on the installed app, reproduced in a test copy). Now at the top on the first and later openings, with Settings already open, and reopened without the pill; typing in a field keeps its place. The scrolled right margin saves in one chart and in either chart of a grid (real scroll events). iPhone, iPad: Apple's app-resizability guide: launch screen, orientations and full-screen key were already right; dividend figures and the futures curve's tiles follow the window's width, iPads get finger-sized event markers. Not checked: a Duo half open or a vertical bar (no Duo in this iOS runtime) | 6f79e7f4 |
| 2026-12-22 | all | Options chain loading, live prices, symbol names, delay badges, source picks and menu, and symbol search are the core's on the Mac and iPhone too, and the Swift they replaced is gone (2,240 lines of app code, 6,770 of tests that compared it with the core). Every source's bars and quotes, financials, options, the futures curve, search and Bitcoin's live trades through the app's own networking (LiveTests). An index name shown from its perpetual has around-the-clock sessions on Linux, Windows and Android as on the Mac, and its badge follows the source picked. Not checked in the running apps yet: the one check after all moves | 14e18924 |
| 2026-12-22 | all | One chart loader in the core for every app: bars, compares, events and extras of any chart, one shared cache, an older copy while a slow source answers, the live price in the first paint, due bars reloaded on every chart of a grid. Core, Swift and live data tests; symbol, compare, timeframe and a two-chart grid in a running Mac copy; the Linux and Android apps compile. Windows not built yet | 53e3bf5e |
| 2026-12-22 | all | One window engine in the core for every app: chart grids, what the charts follow, shared and own timeframes, saved layouts and their menu, the grid panel (now with custom rows × columns and the shared timeframe on Linux and Windows too), AI control's window commands and undoing them. Core and Swift tests; Mac, iPhone, Linux and Android compile. Not seen running; Windows not built yet | 8e6e6722 |
| 2026-12-22 | all | One pointer engine in the core for every app: panning, wheel and pinch zoom, the price axes, resizing panes, placing, selecting and dragging drawings, clicks on lines and bubbles, and the saved zoom and price scale. The Mac's and iPhone's own chart geometry is deleted, and the core calls only it used. Core and Swift tests; Mac, iPhone, Linux and Android compile. Not seen running; Windows not built yet | 36cb3383 |
| 2026-12-22 | all | One options window in the core for every app: chain, columns and strikes, strategy builder, saved strategies, payoff chart and its gestures, AI control on the same state; a window of its own per app window. Core and Swift tests; Mac, iPhone, Linux and Android compile. Not seen running; Windows not built yet | b8330352 |
| 2026-12-22 | all | One screener window in the core for every app: the screen being edited, what opens next, saving under a name, sorting by a column, runs and their count line, adding matches to a watchlist. Core tests; the apps are built and checked together at the end of the core move | c13e86b2 |
| 2026-12-22 | all | One Portfolios window in the core for every app: the draft with Save and Revert, new ones from a watchlist or basket, the currencies, Open Chart with the index and Net Dollar Volume, and what a rename or edit changes in the watchlists, layouts and charts. AI control's portfolio tools are one set too. A calendar beside Linux's date fields. Fixed on the way: the new screener window would have stayed empty on the Mac and iPhone. Core tests; the apps are built and checked together at the end of the core move | 0546b21f |
| 2026-12-22 | all | Saved settings, data source picks and the futures curve window in the core for every app: one reading and writing of prefs.json, one reset (it keeps watchlists, their flags and AI control, and forgets every other preference on every app), every open window follows a change, a source pick is one call, the curve's shown lines are saved in prefs.json. Core tests; the apps are built and checked together at the end of the core move | b4dd64b0 |
| 2026-12-22 | all | The watchlist panel and symbol search in the core for every app: rows, menus and what each item does, the empty list's text, search results with + into a section or another list, the pause before asking online, what Return opens. New on some apps: right-click below the rows (Linux, Windows), + into another list (Linux, Windows, Android), formulas as a result (Android). Core tests; the apps are built and checked together at the end of the core move | this commit |
