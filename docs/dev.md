# Chartizer for developers

How the core and the apps fit together, debug hooks, measuring tools and CI. The rules are in `CLAUDE.md`, what each
platform has in [parity.md](parity.md), the features in [features.md](features.md), the manual test pass in
[qa.md](qa.md), open technical work in [follow-ups.md](follow-ups.md).

## The core and the apps

- **Calls.** Everything goes through one JSON call, `{"fn": …}` → answer (`cz_call`, core/chartizer-ffi/src/lib.rs;
  Linux: `chartizer_ffi::call`), plus the functions about a chart, which take its number (`cz_chart_command`,
  `cz_chart_draw`). `open` comes first: the data folder, the cache folder and what kind of app it is.
- **Reading an answer.** Through the app's few helpers (`text`, `on`, a number, a list: RustCore.swift, Native.kt, Linux's
  widgets.rs, MainWindow.Widgets.cs), which give "", no, 0 or an empty list for what isn't there. As it is only where
  something missing means something else.
- **Files and settings.** The core reads, keeps, writes and syncs the person's files (docs.rs, docs_call.rs). An app
  never sees a file's text, only answers made from it, and never says which of them a step changed.
- **Windows and charts.** windows.rs has the open windows, their grids and charts, with bars, live prices, loads and
  saving. An app opens a window by its id, draws `windowView`, and sends steps: `windowDo`, chart commands, a menu's
  items (`windowMenu`, `windowRun`), the mouse and touch as they are (`windowPointer`), a pressed key (`shortcut`, which
  answers the item to run). Where legends, bubbles and tools may stand is `windowFrames`, `legendInset` and `keepouts`.
- **Changes.** An app waits in `wait` on a thread of its own; the answer names what reads otherwise now (`charts`,
  `rows`, `files`, `pages`, `logos`, …) and the app asks again for what it shows. Nothing in an app polls. A step's own
  answer names them too (`turned`), so that Mac, iPhone and Android show at once what was just set.
- **Pages.** Settings, themes, options, screener, portfolios, financials, the curve and search answer at once with what
  is known and are told when more came (pages.rs). A step on one (`optionsDo`, `screenerDo`, `portfolioDo`, `listRun`)
  does what it means for the chart, the lists and the files too (effects.rs).
- **Who holds what on Linux.** Handlers hold a tab's or a panel's state and its widgets weakly (`glib::clone!`); the open
  tabs (windows.rs) and `main.rs keep` own them, so a closed one leaves memory.
- **Who holds what on Windows.** XAML frees a closed window with all in it only while nothing it can't see into points
  back at it: the window's own events, the watchlist's rows and the canvas (let go of in MainWindow.Windows.cs `Gone`), an
  item put into a list's `Items`, or a `Tag`. Such an item carries an id and no handler of the window's; the list handles
  its clicks and menus.
- **Words** are one table (words.rs), each window's under its name (`options.chain`); an app asks with `W` / `w`.
- **AI control and undo** are the core's: it listens (serve.rs), and runs the commands on the open windows (agent.rs,
  control.rs). `wait` asks an app only for what needs its own windows ("asks", by what they `do`: a screenshot, a panel or Settings opened, the open one closed).
- **What an app lends the core:** Apple's network session (transport.rs; elsewhere the core has its own), the secure
  store for secrets, pictures' decoding, text measuring, iCloud's file coordination, the browser for sign-ins.
- **Apple's build.** `scripts/build-rust-core.sh` builds `apps/apple/build/rust/ChartizerFFI.xcframework` (rustup and
  the Apple targets needed; unchanged slices are skipped); `./build.sh mac` and the Xcode project run it.

One way for each kind of thing in the core (what is used now; a better one replaces it everywhere at once): kept in
memory for a while: `Memo` (memo.rs: age, limit, one shared fetch at a time); a value made on first use: a `LazyLock`
static; a chart's bars: shelf.rs, whose `sources_changed` is called by whatever changes where prices come from; a feed's
file: `cache::keep` / `cache::kept`; a request: net.rs `send` (`get_json` for JSON), which reuses open connections for
30 s; a broker's: http.rs `access` and `token_send`, its bars broker/mod.rs `bar`; a live socket: socket.rs; work beside
the caller: `pages::run`; a setting: `docs::pref` / `docs::setting` to read it, `docs_call::set_prefs` / `set_settings`
to set it, its key and what ships in prefs.rs `KEYS`; a time as a date: timezones.rs `at`, `utc`, `ny`, and `day_zone` for the day a daily bar is of; numbers as text:
format.rs (`NONE` where there is none); colors: `theme::palette`; JSON written into the person's files: swift_json.rs
(the form the first Mac versions wrote).

## Areas of the core

- **Cache** (cache.rs, logos.rs): under the cache folder, 200 MB at most, the least recently used out first. Keep only
  what is shown, compactly, and add a new kind to `cache::ENTRIES`. Logos are checked again after a week, with the
  `ETag` and `Last-Modified` the source sent (`net::send_stamped`).
- **Damaged files** (userfile.rs): the newest per file is kept aside for 30 days; Settings → Data Sources has the line
  and its Remove. Not in AI control, never synced.
- **Loads** (load.rs): the new name shows at once without bars, then each part as it comes. While `Session::loading` the
  chart shows no last price and takes no tick. When bars are due again: `pace::bars_due`.
- **Options** (options_desk.rs): the chain (a connected broker's, else Yahoo's or Deribit's: option_chain.rs), the
  strategy builder and the payoff; the math is in options.rs and options_view.rs.
- **Screener** (screener.rs in both crates, screener_desk.rs): a market screen asks Yahoo with the filters it knows
  (250 rows a page, 2,000 at most) and checks the rest itself, those on price history for the first 300 candidates; a
  watchlist or basket screen quotes its symbols; a basket's come from members.rs.
- **What the world decides** (contracts.rs, hours.rs, exchanges.rs, crypto.rs `LISTS`, members.rs, listings.rs,
  router.rs `learn_sessions`): the data crate fetches it when it is first needed and notes it in the core (`note_…` in
  futures.rs, exchanges.rs, symbols.rs, names.rs), which answers without it until then. A list a whole day holds for is
  a `DayList`.
- **App icon:** apps/shared/icon-1024.png. `python apps/shared/make_icon.py --install` draws it and writes every platform's
  sizes and formats, which are committed: a build would need an image tool to make them.
- **Themes:** the built-in ones are core/golden/themes.json; edit them there.

Tests: the core's results are checked against `core/golden` (fixed reference answers, not regenerated);
`core/chartizer-ffi/tests/app_calls.rs` checks what the apps ask for against what the core has. The Swift tests cover
what is Swift's; `CHARTIZER_LIVE=1 … --filter LiveTests` runs the feeds over Apple's networking. Live checks in the core
are ignored tests: `cargo test -p chartizer-data --test stream_link -- --ignored` (also `contracts`,
`members`, `hyperliquid`, `index_asia`, `screener_live`).

## Debug hooks

Environment variables, `CHARTIZER_` in front; on Android intent extras in small letters. Use them with a test copy
(`scripts/test-copy.sh`), never the installed app. The code that reads one says what it takes.

| Read by | Hooks |
|---|---|
| The core, everywhere | `SYMBOL`, `INTERVAL`, `STUDIES`, `SETTINGS`, `PREFS`, `GRID` (RxC) with `GRID_SIZES`, `WATCHLIST_OPS`, `THEME_DEMO`: what the first window starts with. `DEMO_EXT`, `DEMO_FALLBACK`: made-up prices. `FAKE_ENDED` (a broker): its sign-in ended. `FIN_TAB`, `FIN_ANNUAL`, `CURVE_OVERLAYS`: how those two open. `OFFLINE`: every request fails. `NET_LOG` (a file): a line per request. `MCP`: AI control on. `DATA_DIR`, `SYNC_DIR`, `SOCKET` |
| Mac and iPhone (Hooks.swift, App.swift, ChartView.swift) | `DO` (steps after launch), `SHEET`, `TAB`, `SETTINGS_PAGE`, `OPTIONS_PAGE`, `THEME_EDIT`, `CARD`, `SELECT`, `HOVER`, `COMPARE`, `QUERY`, `FAKE_TICKS`, `WINDOW_STATE` with `WINDOW_AFTER`, `PUSH_EVERY`, `UITEST` and `SELFTEST` (state written to a file), `VALIDATE`, `PAINT_LOG` |
| Linux and Windows (hooks.rs, MainWindow.Hooks.cs) | `DEMO`, `DARK`, `SCREENSHOT`, `READY`, `POPUP`, `HOVER`, `CHART_MENU`, `COMPARE`, `EVENTS`, `SCALE`, `SEARCH`, `FLASH`, `DRAW_DEMO`, `PANEL_SWITCH`, `OPTIONS_PRESET`, `OPTIONS_COLUMNS`, `OPTIONS_SAVE`, `DATE_PRESETS`; Linux: `NEW_WINDOW`; Windows: `KEYS`, `EXT`, `OPTIONS_SAVED` |
| Android (Hooks.kt) | the same ideas: `popup`, `events`, `hover`, `search`, `select_series`, … |

A hook stays only while a script or a test sets it.

## Measuring tools

- `scripts/mac-gestures.py [app]`: the mouse and the keys on the Mac's chart (zoom, crosshair, drags, axes, Delete, Esc), as
  real events in a test copy. Run it before every install after a change to how the chart is drawn or takes them.
- `cargo test --release -p chartizer-core --test frame_bench -- --ignored --nocapture`: what a frame costs in the core.
- `scripts/test-copy.sh run v -- CHARTIZER_VALIDATE=1`: every feed and timeframe checked for gaps, bad candles and
  spikes; `CHARTIZER_VALIDATE="SYMBOL|tf|time"` prints the bars around a time.
- `scripts/resource-check.sh mac|ios|linux|windows|android`: launch time, memory and CPU while left alone, against each
  platform's budgets, and on the Mac requests and wake-ups too. Not in CI.
- `scripts/size-budget.sh <app>`: the app's size, in CI too.

## CI

`scripts/validate-local.sh` runs before a push to main, which the pre-push hook refuses until it has passed. It checks
only the apps whose files differ from origin/main, all five when the core does, and not again what passed and wasn't
touched since (`--dry-run` says which; names such as `mac` or `android` choose by hand): the definition of done, the
core's, Swift's and the Linux app's tests, each app's build and size budget, its screenshots, the mouse on the Mac, the
gestures on the iPhone, launch time, memory and CPU (`scripts/resource-check.sh`), and on the desktops the running app
through AI control on live data (`scripts/app-check.py`: a PASS / FAIL line for each check, SKIP where the source it
needs is down, which doesn't hold up a push). Only a full run on a committed tree counts for main, not `--quick`. Linux
and Windows run in the VMs of [vms.md](vms.md). Evidence is in `validate-out/`.

A push to main builds the x86_64 Linux and Windows apps with their downloads and the Android app with its emulator
shots, and runs the core's tests on Linux and Windows. By hand (Actions, "Run workflow"): `apple.yml`, and `linux.yml` /
`windows.yml` with "checks" ticked for the same check scripts on x86_64.
