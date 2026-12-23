# Chartizer for developers

Details that `CLAUDE.md` leaves out: debug hooks, measuring tools, how areas of the code are laid out, CI, and how
the Apple apps sit on the Rust core. The rules (definition of done, five platforms, MCP, test copies) are in
`CLAUDE.md`; what each platform has is in [parity.md](parity.md); the features in detail in [features.md](features.md);
the manual test pass in [qa.md](qa.md); open technical work in [follow-ups.md](follow-ups.md).

## Debug hooks and measuring

- Debug hooks for window captures: `CHARTIZER_SYMBOL`, `CHARTIZER_INTERVAL`, `CHARTIZER_LIST`, `CHARTIZER_SYMBOL_SEQ`, `CHARTIZER_POPOVER` (style, timezone, grid, ma or an indicator short name: those settings in a window of their own),
  `CHARTIZER_CURVE`, `CHARTIZER_DRAW_RANGES=n` (n overlapping date & price ranges on the latest bars), `CHARTIZER_THEME_EDIT=<custom theme id>` (the theme editor open in the style settings), `CHARTIZER_HOVER=x,y` (the chart's crosshair at that point), `CHARTIZER_DO=a,b` (iOS checks without touch: lists, collapse:SECTION, type:<chart type>, log, pct, invert, noauto, zoom:<points a bar>, undo, redo, reset, magnet, tool:<drawing tool>, cell:<k>, tf:<interval>, sync, layout:<name>, strategy:<preset>), `CHARTIZER_SELECT=line|volume` (selects what a click would: Mac and iPhone; Linux `CHARTIZER_CHART_MENU=line`, Windows `CHARTIZER_SELECT_SERIES`, Android extra `select_series`), `CHARTIZER_LEGEND_MENU=<n>` (Linux and Windows: the menu of the legend's n-th line), `CHARTIZER_WINDOW_SIZE=WxH` (Linux: the window's size at start, for narrow-window checks), `CHARTIZER_DISMISS_LOG=<file>` (Windows: a line per dialog opened, "hooked" when a click on its dimmed background will close it, "missed" when not), `CHARTIZER_CARD=earnings|dividend|upcoming` (the latest such bubble's card; Android extra `events=card` / `card-dividend`), `CHARTIZER_FAKE_FRESH=<broker id>[:stale]` (core: a made-up broker quote newer, or older, than Yahoo's for the freshest-quote rule; Android extra `fake_fresh`), `CHARTIZER_OFFLINE=1` (core: every request fails as with no network, the cache's last copy shows; Android extra `offline`), `CHARTIZER_FAKE_APPEARANCE=<file holding dark or light>` (stands in for the system's mode; post
  AppleInterfaceThemeChangedNotification to apply a change), `CHARTIZER_FAKE_EXT=<percent>` (an after-hours quote that
  far above the last close: the extended-hours price line on daily and longer charts; `CHARTIZER_EXT_LINE=1` on Linux and
  Windows, extra `ext_line` on Android), `CHARTIZER_WINDOW_STATE=shown|minimized|hidden` (a test copy shows itself, minimises its windows or
  hides the app `CHARTIZER_WINDOW_AFTER` seconds after launch, default 20: for checking that nothing is fetched,
  streamed or drawn while no chart can be seen, Platform.chartsShowing; `scripts/idle-wakeups.sh <app> [shown|minimized|hidden]`
  measures a copy's CPU and wake-ups a second and fails above a budget, not in CI; `scripts/resource-check.sh <app> [idle minutes]` measures a copy's launch time to the first chart frame (debug hook `CHARTIZER_PAINT_LOG=<file>`), memory after launch, after 20 symbols and after a wait, requests a minute left alone (debug hook `CHARTIZER_NET_LOG=<file>`: a line per request the core sends, on every platform; Android extra `net_log=1` writes files/net.log; the CI's quiet-when-idle captures count its lines shown vs minimised or in the background), the cache written and a live BTC-USD chart's CPU, each against a budget, not in CI; `scripts/size-budget.sh <app>` checks the app's size, in CI too). Test in a copy made by `scripts/test-copy.sh` (below) so the real settings aren't touched.
- Chart pixels and frame times (ChartCapture.swift): each chart can draw its canvas offscreen with the same `draw`; the MCP
  `screenshot` paints them over the window capture (the layer tree leaves the canvas blank). `CHARTIZER_CHART_PNG=<dir>`
  writes each chart's canvas as `chart-<n>.png` at every capture, `CHARTIZER_FRAME_BENCH=<n>` adds `chart-<n>.txt` (median
  `draw` time of n offscreen draws, and of the frames drawn on screen since the last capture, each with all the
  work its new data cost: the core session's recompute in the draw, ChartView's `recompute` before it).
  `scripts/chart-compare.sh <old app> <new app>` runs the same chart steps in two test copies and compares the pixels
  after each (exit 1 on a difference), then the frame times on live BTC-USD ticks: run it for every chart change (old app
  built from the commit before; build both into scratch folders with `CHARTIZER_DIST`); `CHART_COMPARE_ENV="CHARTIZER_HOVER=420,180"` runs every step with the crosshair. The chart is the core session's draw list (ChartDrawList.swift: ChartView mirrors its state into a `Session`, `DrawListPainter` paints the list, measuring text with the platform's fonts through `cz_set_text_measure`); ChartView hands the gestures to the session (pointer.rs) and draws the legend and menus from its `legendRows`, `legendMenu` and `chartMenu`.
- AI-control answers: `scripts/control-compare.py both <socket a> <socket b> <dir>` drives two test copies (old and new
  build, started at the same time) through the same ~270 calls (every command, bad and missing arguments, errors) and
  compares the answers (numbers within 2 % for live data; run-to-run ids masked); `record` / `compare` keep one run.
- Data check: `scripts/test-copy.sh run v -- CHARTIZER_VALIDATE=1` prints bar counts, spacing, flat bars,
  bad candles, out-of-order times and spikes for every feed and timeframe (Validate.swift);
  `CHARTIZER_VALIDATE="SYMBOL|tf|time"` prints the bars around a time. Every series goes through `bars::clean`.

## Areas of the code

- A window's charts (core/chartizer-core/src/window.rs): the grid's shape, the active chart, sync, the shared timeframe
  and the charts with their own, saved layouts, the grid panel, AI control's window commands. An app keeps the window as
  JSON, sends each edit (`cz_window` on its charts; the Mac and iPhone the charts' setups, `Store.editWindow`) and then
  loads and saves what the answer says. On the Mac and iPhone the live chart (Store state) is the active cell of
  `liveWindow`; other cells render from `CellFeed`. Undoing window commands: control/window_steps.rs.
- Loading a chart (core/chartizer-ffi/src/load.rs): `loadPlan` switches the chart at once (the new name, no bars or the
  ones kept of it, `loading`), then `loadFetch` and `loadTake` for each part as it comes (the bars, the price,
  compares, events) while there is `"more"`; the Apple apps, which keep their charts' data in Swift, get the same parts
  from `chartLoad` (ChartLoad.swift), the first before the change of symbol returns, so name and chart change in one
  frame. While `Session::loading` the chart shows no last price and takes no tick; `awaits_bars` (what `get_state` says)
  is also true while the session has a new name and the last chart's bars. Bars go
  through `shelf.rs` (chartizer-data), the one in-memory cache; whatever changes where prices come from calls its
  `sources_changed`. When bars are due again is `pace::bars_due`.
- Cache (core/chartizer-data/src/cache.rs, logos.rs): everything the feeds keep goes under `net::cache_dir()`
  (Platform.cacheDir on Apple; Android and Windows pass theirs with `cryptoFeedsLoad`), written with `cache::write`
  (a 200 MB cap, least recently used out, checked on writes) and marked used with `cache::touch`. Keep only what the
  UI shows, compactly (SEC: the parsed series, `CIK….series.json`; financials: `to_json` in `fin/`; events and
  dividends in `events/`), and add a new entry to `cache::ENTRIES`. `financials_cached` / `dividends_cached` /
  `finView` with `"cached": true` give the last copy at once for the window to show while it refreshes. Logos: the
  core fetches and re-checks (a week, If-Modified-Since or hash), the shell downsamples. Settings → Data Sources → Cache
  ("cacheStatus", "cacheClear") on every platform; AI control reads the size (`get_cache_status`) and can't clear it.
- Damaged user files kept aside (userfile.rs): only the newest per file, deleted after 30 days and crash-left
  `.<name>.tmp` files cleaned at start (the first read in a folder); Settings → Data Sources → Cache shows "N damaged
  files kept aside" with Remove (confirmed) on every platform (`userFilesAside`, `userFilesAsideRemove`); not in AI
  control (removing is destructive), not touched by Clear cache, never synced.
- Options: the window's whole state is the core's `OptionsDesk` (options_desk.rs), one per app window ("desk"): the
  chain (a connected broker's first, else Yahoo v7 with crumb or Deribit's book summary, option_chain.rs), its columns
  and strikes, the strategy builder, the saved strategies, the payoff chart and its gestures. A shell sends each step
  with `optionsDo`, draws the answer, saves the files it names, and runs `optionsLoad` in the background when it says
  `load`; `optionsWords` has the words and the ready-made strategies. The math is options.rs and options_view.rs. Debug
  hook `CHARTIZER_OPTIONS=SYMBOL`.
- Screener (core/chartizer-core/src/screener.rs: fields, filters, screens, the built-in ones, the saved ones in
  prefs.json "screener.screens"; core/chartizer-data/src/screener.rs: the run). A market screen posts the filters
  Yahoo's screener knows to it (250 rows a page, up to 2,000), then checks the rest on the quote rows and, for the
  filters on price history, on a year of daily bars for the first 300 candidates (cached 10 minutes); a watchlist
  or basket screen quotes the list's symbols (baskets.rs: the S&P 500 with each stock's sector fund and the
  Nasdaq-100, in baskets.txt, rewritten from Wikipedia's tables by `scripts/update-baskets.py`). A screen's
  `timeframe` (1h, 1d, 1w, 1q, 1y) picks the bars for the fields in `TIMEFRAMED`: three months of hours, five years of
  weeks, or quarters and years from every month of history instead of the year of days, which performance always uses. The window itself is screener_desk.rs, one desk per app window: the apps send each step
  (`screenerDo`), save the files the answer names, draw the answer, and when it says `load` run `screenerRun` in the
  background and ask again. `screenerWords` has the labels.
  Debug hooks: `CHARTIZER_SCREENER=<screen name>` (Mac: the Screener open on that screen; Linux and Windows with
  `CHARTIZER_POPUP=screener`; iPhone `CHARTIZER_SHEET=screener`; Android extras `popup=screener`, `screener=<name>`);
  with `CHARTIZER_DEMO` the run answers twelve made-up rows. Linux `CHARTIZER_POPUP=portfolios CHARTIZER_SCROLL=bottom`: the
  portfolio editor scrolled to its Now table (Android extra `popup=portfolio-edit`). `CHARTIZER_TYPE=<text>:<ms a key>:<seconds>` (Mac test copy) types
  the text over the chart that long after launch and writes what the search field holds to `<data dir>/typed.txt`
  (fast typing must lose no letter). `CHARTIZER_PRESS_QUIT=<seconds>` (Mac) presses ⌘Q that
  long after launch: with a sheet open the app must still quit (the key monitor in AppDelegate). The live check is
  `cargo test -p chartizer-data --test screener_live -- --ignored --nocapture`.

## CI

- Local first: `scripts/validate-local.sh [mac] [ios] [linux] [windows] [android] [--quick]` runs, before a push to
  main, what CI ran on every push before: on the Mac the cargo and Swift tests, the definition of done, the Mac app,
  each app's size budget (`scripts/size-budget.sh`) and README claims (`scripts/mac-claims.sh`), the iOS app and smoke test; in the Ubuntu and Windows
  VMs (`docs/vms.md`, ARM64) each app's build and checks (`scripts/linux-checks.sh`, `scripts/windows-checks.ps1`:
  AI control, screenshots, README claims); Android's build and emulator shots when the SDK is installed. Evidence in
  `validate-out/`.
- CI on a push to main: the x86_64 Linux and Windows builds and their downloads (AppImage, tarball, zip), the Android
  app and its emulator shots, the core's cargo tests on Linux and Windows. By hand (Actions, "Run workflow"):
  `apple.yml` (Swift tests, both Apple apps, the iOS smoke test; the gesture tests also nightly), and `linux.yml` /
  `windows.yml` with "checks" ticked, which run the same check scripts on x86_64. Before that cut (2026-12-20)
  `.github/workflows/{core,linux,windows,android}.yml` built each app and took screenshots (debug hooks
  `CHARTIZER_SCREENSHOT`, `CHARTIZER_DEMO`, `CHARTIZER_SYMBOL`, `CHARTIZER_INTERVAL`, `CHARTIZER_STUDIES`,
  `CHARTIZER_HOVER`, `CHARTIZER_DARK`, `CHARTIZER_GRID=RxC` with `CHARTIZER_GRID_SIZES=0.7,0.3;0.4,0.6` (row shares, then
  each row's cell shares); Android takes them as intent extras, plus `pan=<points>`, `cell_tf=<k>:<interval>` (grid chart k
  live with its own timeframe), `popup=draw-tools` (drawing tools, magnet on, more tools open) and `options:<preset>|presets=1`
  (the Strategies menu open)) and uploaded downloadable builds on every push; the screenshot hooks are the same in the check scripts. `scripts/readme-claims.py` drives a running app through
  `chartizer-mcp` (Mac test copies, Linux, Windows) and writes a PASS / FAIL line per README feature claim with what the
  app answered, plus screenshots named after the claim; `scripts/mac-window-shots.sh <pid> <prefix>` captures a copy's
  windows (panels the MCP screenshot doesn't take).

## The Apple apps on the Rust core

- Mac and iOS run on the same Rust core, which is required (`apps/apple/Sources/ChartizerCore/RustCore.swift`, RustCorePure.swift):
  `scripts/build-rust-core.sh` builds `apps/apple/build/rust/ChartizerFFI.xcframework` (static, needs rustup + the Apple targets;
  skips slices whose sources didn't change), `./build.sh mac` and the Xcode project's "Rust core" build phase run it,
  apps/apple/Package.swift stops with a message when it is missing. Nothing the core knows has a Swift copy: Swift
  keeps the views, thin wrappers, and what needs Apple's own services (URLSession, the websockets, the Keychain,
  which is handed to the core on load and written back when the core changes a credential, the browser for sign-ins,
  iCloud Drive).
- A mouse or finger on any app's chart goes to the core's session as it is (`pointerDown`, `pointerMove`, `pointerUp`,
  `pinch`, `wheel`, `click`, `doubleClick`: pointer.rs), which decides what it does and answers what changed.
- The apps' calls are JSON through `cz_swift_call` (swift_call.rs, swift_pure.rs, …); a chart's bars and draw list cross
  as plain memory (swift_chart.rs), and a symbol's short name is a direct call whose answers Swift keeps (swift_fast.rs).
  The apps reference only those, so the linker drops the rest of the C ABI.
- The core's results are tested in the core (`core/golden`: fixed reference answers, not regenerated). The Swift tests
  cover what is Swift's: files on disk, sync folders, the control server, and that Swift's enums and defaults agree
  with the core's. `CHARTIZER_LIVE=1 … --filter LiveTests` runs every feed over the app's own networking.
- Saved files (watchlists, layouts, portfolios, strategies, custom themes) and the sync merge are modelled in the core:
  Swift reads / writes the bytes and keeps typed mirrors (FileModels.swift, core/chartizer-ffi/src/swift_files.rs);
  `chartizer_core::swift_json` writes Foundation's exact JSON.
  The built-in themes are the core's (core/golden/themes.json): edit them there.
  The Portfolios window is the core's too (portfolio_desk.rs), one desk per app window like the screener's: the apps
  send each step (`portfolioDo`), save the file it names and run `portfolioRun` in the background when it says `load`.
  A saved file goes through `portfoliosChanged`, which says what follows: the watchlists' edit, the layouts, and what
  the charts reload or rename (the session's `portfolio`).
  The watchlist panel and symbol search are list_ui.rs: `listView` (the rows that show), `listMenu` and `listRun` (a
  menu and what its item does: a list edit, a name to ask for first, a symbol to show, a panel to open), `searchView`
  and `searchChoice` (what Return opens). The apps draw the answer and apply the steps.
  prefs.json too: the core knows every key, its type and default (prefs.rs), reads and writes the file
  (swift_prefs.rs); `LocalPrefs` keeps the dictionary and file I/O.
  settings.json is read and written by ui_state.rs (Swift's decoder's rules; Swift builds `Store.UIState` from the
  core's normalized text), with the first-run report and indicator templates.
  The other platforms save it as chart.json in the Mac's encoding (`sync::overlay`).
  The saved indicator defaults ("Save as my default", prefs.json "indicator.defaults") are read into each session with
  the prefs (`Prefs::indicator_defaults`, not written back by `merge_into`): new indicators start from them
  (`Session::new_study`); the Linux, Windows and Android shells run `studyDefault` / `saveStudyDefault` / `resetStudy`
  and write the key the answer gives themselves. CI captures seed one with `CHARTIZER_PREFS` (Linux, Windows) or the
  `raw_prefs` extra (Android).
