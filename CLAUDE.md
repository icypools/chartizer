# Chartizer

A charting app on one Rust core (`core/`) with five native apps: Mac and iPhone (SwiftUI, `apps/apple`), Linux
(GTK 4 / libadwaita, `apps/linux`), Windows (WinUI 3, `apps/windows`) and Android (Compose, `apps/android`). The core
has the logic; each app is a native shell over it. What each platform has: `docs/parity.md`. Build the Mac app with
`./build.sh mac` (produces `dist/Chartizer.app`; for a test build set `CHARTIZER_DIST=<scratch dir>`, which
`./build.sh ios` takes too). The owner's installed copy is `/Applications/Chartizer.app`, put there by
`./build.sh mac --install` (builds in a temporary folder, refused while it runs, leaves no copy in the project): after
every update that reaches main, by default (the owner's standing rule: quit a running copy normally, never forced,
install, reopen it in the background: `open -g /Applications/Chartizer.app`, then `osascript -e 'tell application id "local.chartizer" to reopen'` for its window, never `open` alone, which brings it to the front and takes the keys the owner is typing elsewhere); never as a test step (`CHARTIZER_INSTALL_DIR=<scratch dir>` installs there instead of /Applications,
for testing the install itself); the Swift package is `apps/apple` (run its tests as
`CHARTIZER_DATA_DIR=$(mktemp -d) TZ=America/New_York swift test --package-path apps/apple`: without a data folder some
tests reach the real Keychain, which can put a password prompt on the owner's screen).
Building and cleaning: `./build.sh mac|ios|linux|windows|android [options]` and
`./clean.sh mac|ios|apple|linux|windows|android|core|all` (no argument: usage) run each app's own `build.sh` /
`clean.sh` in its folder (`apps/apple/build.sh`, `apps/apple/build-ios.sh`, `apps/apple/clean.sh`, `apps/linux/…`,
`apps/windows/…`, `apps/android/…`), which use the same commands as the app's CI workflow and say what is missing
on a machine without that platform's tools (`./build.sh linux --check` type-checks the Linux app on a Mac). The clean
scripts remove only regenerable output inside the repository (scripts/clean-lib.sh refuses anything outside it or
tracked by git) and print the space freed; CI's workflows call `./build.sh <app>` too, so keep the scripts and the
workflows in step.

## Layout

- `core/`: the Rust core (Cargo workspace, below). `apps/linux`, `apps/windows`, `apps/android`: the other shells,
  each painting the core's chart draw list with its own 2D API. Each app folder (`apps/apple` too) holds its
  `build.sh` and `clean.sh`; the root `build.sh` / `clean.sh` only dispatch to them.
- `apps/apple/Sources/ChartizerCore`: code shared by the Mac and iOS apps (data feeds, models, Store, charts, financials,
  options, curves, agent undo state). Must compile for both: platform differences go through `Platform.swift`
  or `#if os(macOS)`.
- `apps/apple/Sources/Chartizer`: the Mac app's shell (windows, menus, settings) and the MCP server (Control.swift
  runs the commands that act on the app's own windows, panels and sync; CoreControl.swift serves the core's tool list,
  has the core check every call and say who runs it, and runs the rest there: the data commands (`runData`, with bars
  and quotes through the core's router and the Store's routing, `state.route`), the chart's and the files' on the live
  chart's session (`runOnChart`: the Store's settings go in with the request, `Store.chartState`, what changed comes
  back through the Store's setters, `Store.take` and `takeFiles`, so saving stays the Store's) and the undo tools on
  the core's edit history (`runHistory`)). SwiftPM builds it
  as one module together with ChartizerCore, so nothing needs `public`.
- `core/chartizer-mcp`: the stdio bridge for MCP clients (Rust; `./build.sh mac` puts it in the app bundle as
  `Contents/MacOS/chartizer-mcp`; the Linux and Windows builds ship the same binary).
- `apps/apple/Sources/ChartizerMobile`: the iOS app's shell (tab bar: watchlists, chart, search, settings). Project in
  `apps/apple/ios/project.yml` (XcodeGen); `./build.sh ios` builds an unsigned .ipa, `./build.sh ios sim` a simulator app.
  Debug hooks: `CHARTIZER_TAB=chart|search|settings`, `CHARTIZER_SHEET=options|financials|curve|indicators|style|portfolio|ma|study`, `CHARTIZER_SETTINGS_PAGE=<section>`, `CHARTIZER_OPTIONS_PAGE=strategy`, `CHARTIZER_SCROLL=bottom`, `CHARTIZER_UITEST=<file>` (state probe for UI tests), `CHARTIZER_FAKE_TICKS=1` (pass them with
  `SIMCTL_CHILD_` in front to `xcrun simctl launch`). iOS has no MCP server.

## All logic goes in the core

The owner's rule (2026-12-21, made explicit 2026-12-22): **every piece of logic lives in the Rust core (`core/`), for new
features and small fixes alike. No exceptions for size or hurry.** An app asks the core and draws the answer.

- In the core, always: calculations; numbers, prices, dates and times as text; every word a person reads; menus, their
  items, order, what is shown and what is enabled; defaults, limits and checks of what was typed; sorting, filtering,
  searching, grouping; what a click, a drag or a key means; what to load, when, how often, and what to do when it fails;
  file formats, sync, undo; what a symbol, a study or a timeframe is and which features it has; state that outlives a view.
- In an app, only: the system's own controls, layout, fonts, icons, animation and colors on the screen; reading touch,
  mouse and keys and handing them to the core; windows, pickers, dialogs, notifications; the system's services (secure
  storage, file access, Apple's network transport, the clock's 12 or 24 hours); the call to the core and the drawing.
- The test: would another app need the same lines, or could two apps answer differently? Then it is logic.
- Order of work for a feature: the core function and its tests first, then the five apps' views. A fix that would be
  made in more than one app is a core change. Existing logic found in an app moves in the same change.
- What enforces it: `scripts/check-app-logic.py` flags the signs of logic in app code (text, formatting, requests,
  calculations, prices, dates, sorting, lists, rules, defaults) that `scripts/app-logic-allowed.txt` doesn't allow with a
  reason; `core/chartizer-ffi/tests/app_calls.rs` fails when an app asks for something the core doesn't have; the commit
  hook wants a `Logic: …` line when a commit adds ten lines or more to the apps. The check sees signs, not meaning:
  passing it doesn't make logic in an app right. Never reword a line to slip past it, and never allow one because it is small.

## Rules

- Keep every app small, on every platform (the owner's rule, 2026-12-22): weigh what a change adds to the download and
  the installed size. No new dependency, bundled asset or runtime where a little code or the system's own does, unused
  code and dependency features left out of release builds, and no size saved at the cost of speed or an easy install.
  A size budget is raised only on purpose, with the reason in the commit (`scripts/size-budget.sh`).
- Every setting gets one shipped default in the Rust core
  (`core/chartizer-core/src/prefs.rs`: `shipped`, and `KEYS` / `default_of` for prefs.json keys: add a new key there). What the user changes is saved locally in
  `~/Library/Application Support/Chartizer/` (settings.json, prefs.json, layouts.json, watchlists.json). Nothing
  user-specific (watchlists, layouts, keys, emails, paths) goes into the repository.
- Offer a way back to the default ("Reset to defaults") for anything configurable.
- Use `@StateVar` (alias of SwiftUI `State`) for view state.
- Linked against the macOS 26+ SDK (apps/apple/build.sh records it with vtool), a copy launched in the background (`open -g`)
  opens no window until it gets a reopen event: `osascript -e 'tell application id "<bundle id>" to reopen'`.
- Test copies go through `scripts/test-copy.sh` only: `start <name> [app] [-- KEY=VALUE …]` copies the built app
  (default `dist/Chartizer.app`, never the installed one; it builds nothing) to `.test-copies/<name>/` (gitignored) with bundle id
  `local.chartizer.tc-<name>`, launches it hidden and prints its pid and control socket (drive it with
  `CHARTIZER_SOCKET=<socket> …/chartizer-mcp`); `run <name> [app] [-- KEY=VALUE …]` runs one in the foreground (for
  output such as `CHARTIZER_VALIDATE`) and cleans up; `stop <name>` quits it and removes its folder and everything
  macOS made for that bundle id under `~/Library`; `clean` stops them all. Stop every copy you start before you finish.
  Never launch a copy by hand with `open -n …` and `CHARTIZER_HIDDEN=1` alone: that still writes settings, caches and
  URL storage under `~/Library/*/<bundle id>`. Never launch or touch the installed app (`local.chartizer`).
- `CHARTIZER_DATA_DIR=<dir>` (set by the script) moves everything the app writes into `<dir>`: the support folder
  (`Platform.supportDir`: watchlists, layouts, prefs.json, settings, portfolios, strategies, themes, sync state,
  control.sock), the caches (`Platform.cacheDir` = `<dir>/Caches` unless `CHARTIZER_CACHE_DIR`) and the app's own
  preferences (`Platform.defaults`), keychain items (`<dir>/keychain.json`, never the real keychain); URL loading in a test copy (`URLCache.shared`) is memory only.
  Requests are the core's (`RustData`), never `URLSession.shared`. Without these env vars the installed app's paths
  are unchanged (PlatformPathsTests).
- `CHARTIZER_HIDDEN=1` (set by the script) keeps a copy off the owner's screen: no Dock icon, never activated, windows
  below the desktop picture with mouse events ignored; `screencapture -l <window id>` and the MCP `screenshot` still
  capture them.
- Liquid Glass helpers live in Platform.swift (`glassCapsule`, `glassPanel`, `GlassGroup`, `glassButton`,
  `glassProminentButton`, `extendsUnderSidebar`), each with a material fallback before macOS 26 / iOS 26.
- `CHARTIZER_SYNC_DIR=/tmp/x` points iCloud sync at a scratch folder (two test copies, or a copy and the simulator,
  can then sync with each other without touching iCloud Drive).

## Keep it current and small

The owner's rule (2026-12-20): "Every time you change a feature, the README should be adjusted accordingly, otherwise
it falls out of date", and "don't bias towards appending without deleting", for the code as much as the text.

- A change to a feature updates the README in the same commit: its feature line when what the app does changed, and
  the page in `docs/` that has the detail. The README stays short (what the app is, the feature list, how to build,
  links); detail lives in `docs/`: `features.md`, `build.md`, `data-sources.md`, `sync-and-files.md`, `mcp.md`,
  `dev.md`, `parity.md`.
- Replace, don't append. When a change makes text or code obsolete, delete it in that change: the old code path, the
  helper nothing calls any more, the option nobody reads, the paragraph about how it used to work. No commented-out
  code, no "kept for now" copies (git has the history).
- Say a thing once. Before adding a paragraph or a function, look for the one that already covers it and change that.

## Every feature is exposed via MCP

- Each new feature ships with matching `chartizer-mcp` tools, in the same commit or the next one: anything a user can
  do or read in the app, an agent can too. The tool (name, description, parameters, `mutates`) goes in the core's
  registry (core/chartizer-ffi/src/control.rs or control/shared.rs; every platform serves it); on the Mac the command
  runs in `AppCommands.all` (Control.swift) only when it acts on the app's own windows or panels. ControlToolsTests checks
  the Mac serves the recorded list and that every tool has a runner.
- Commands that change state go through the undo snapshot (`mutates: true`); extend `ShellSnapshot` (AgentState.swift)
  when a feature adds state that neither it nor the chart's `chartState` covers. The steps (bursts, redo, depths) and
  the snapshots are the core's edit history (`history`); a snapshot goes back through `Store.take` like a command's
  change.
- Document new tools in `docs/mcp.md` (the README only says what AI control is and links there).

## Five platforms

Every user-facing feature or behaviour change lands on all five platforms (Mac, iPhone, Linux, Windows, Android) in
the same change: the logic in the Rust core (`core/`), the UI on each shell (touch-adapted on the phones, native on
each desktop). Not "planned", not "the core covers it": each shell shows it. A platform may be left out only for a
reason recorded in `docs/parity.md` as `n/a` (e.g. AI control: Mac, Linux and Windows only; the owner decided the
iPhone and Android have no AI control, "no new way into the phone"). A gap found later is an `open` cell with an
entry under "Open items" in the owner's words, not an exception.

## Definition of done

A feature or fix counts as done only when all five hold:

1. **Core:** all of its logic is in `core/`, with tests; the apps only draw and connect ("All logic goes in the core").
2. **MCP:** matching `chartizer-mcp` tools exist (the core's registry, served by the Mac, Linux and Windows), state changes go through undo, and `docs/mcp.md`
   lists them.
3. **Five-platform parity:** it works on the Mac, the iPhone, Linux, Windows and Android (or the platform is `n/a`
   with its reason in docs/parity.md), checked in the running apps: the iPhone in the Simulator (screenshot or
   `scripts/ios-smoke.sh`), Linux, Windows and Android in their CI screenshots or tests. `docs/parity.md` gets the row
   (Feature | Mac | iPhone | Linux | Windows | Android | Verified | Notes) with the date it was verified. First-run
   defaults are identical on Mac and iPhone (`Store.firstRunReport`); the other shells take theirs from the core.
4. **Settings:** any new setting has its shipped default in the core (prefs.rs), the user's change is saved locally, and
   "Reset to defaults" covers it.
5. **Commit:** one logical commit, pushed. Its message ends with a `Parity: …` line saying where the change landed and, when it
   adds code to the apps, a `Logic: …` line naming the core functions behind it (or what the lines draw, when none).

`scripts/check-dod.sh` checks the parity table (eight columns; every platform cell `✓`, `open` with an "Open: <n>"
item, or `n/a` with an "n/a: <reason>"), flags MCP tools missing from `docs/mcp.md` and runs the app-logic check; the hooks, `scripts/validate-local.sh`
and CI (`rules.yml`) run it. Run `scripts/install-hooks.sh`
once per clone: the commit-msg hook refuses a commit that changes the UI of some shells but not all five
(`apps/apple/Sources/Chartizer` other than the MCP server, `apps/apple/Sources/ChartizerCore` for Mac and iPhone, `apps/apple/Sources/ChartizerMobile`,
`apps/linux`, `apps/windows`, `apps/android`) without a `Parity: …` line; when it touches one shell only, that line
must name the other platforms or a docs/parity.md exception changed in the same commit. Core, docs, CI and script
changes (the apps' `build.sh` / `clean.sh` included) need no line. The commit and push hooks run check-dod. `scripts/ios-ui-tests.sh` runs the gesture UI tests
(apps/apple/ios/UITests: long-press menus, layouts, drawing, pinch zoom, axis stretch, payoff zoom, broker help, tick flash) on a
throwaway simulator; `SHOTS=<dir>` keeps their screenshots. `scripts/ios-smoke.sh` installs the iOS app on a fresh
throwaway simulator, checks its first-run state against the shipped defaults (debug hook `CHARTIZER_SELFTEST=1`) and
opens each tab.


## The Rust core and the shells

More for developers (debug hooks, measuring tools, the cache, options, CI's captures, how the Apple apps sit on the
core, saved files): `docs/dev.md`. Features in detail: `docs/features.md`. Manual test pass: `docs/qa.md`.

- `core/`: the Rust core (Cargo workspace). `chartizer-core` is the platform-neutral logic, checked with golden
  files in `core/golden` (fixed reference answers;
  exact on Apple, within 1e-9 elsewhere). `chartizer-data` the market data feeds, `chartizer-ffi` the C ABI
  (`chartizer_ffi`, flags as ints, strings freed with `cz_free`), `chartizer-raster` a PNG painter for the draw list.
- `apps/linux` (GTK 4 / libadwaita, Rust), `apps/windows` (WinUI 3 / Mica, C# over the C ABI), `apps/android`
  (Compose / Material 3, Kotlin over JNA). Each paints the core's chart draw list with its own 2D API.
- Branches and CI (the owner's rule, 2026-12-16): all work happens on the `dev` branch (worktree `.worktrees/dev`),
  tested locally (cargo, the Swift tests, the iPhone gesture tests, `./build.sh linux --check`, the Android and
  Windows builds where the tools exist, test copies) and pushed for backup; no workflow runs there. The workflows
  trigger on `main` and by hand only. `main` is fast-forwarded from `dev` at most a couple of times a day, after
  `scripts/validate-local.sh` passes (Mac, iOS simulator, the Linux and Windows VMs of `docs/vms.md`, Android when
  its SDK is there: builds, tests, AI control, screenshots, README claims; evidence in `validate-out/`) and
  `scripts/ios-ui-tests.sh`; that push is the one CI run, and if it goes red, fix forward on `dev`. On a push CI
  builds the x86_64 Linux and Windows apps and their downloads, the Android app with its emulator shots, and runs the
  core's tests on Linux and Windows; the Mac and iOS jobs and the Linux and Windows checks run there by hand only
  (details: `docs/dev.md`, CI).
