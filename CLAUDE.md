# Chartizer

A charting app: one Rust core (`core/`) and five native apps over it, Mac and iPhone (SwiftUI, `apps/apple`), Linux
(GTK 4 / libadwaita, `apps/linux`), Windows (WinUI 3, `apps/windows`) and Android (Compose, `apps/android`).

- What the app does: `README.md`, `docs/features.md`. What each platform has: `docs/parity.md`.
- How the core and the apps fit together, debug hooks, measuring tools, CI: `docs/dev.md`. Building: `docs/build.md`. The
  test VMs: `docs/vms.md`. A full manual pass: `docs/qa.md`. Open technical work: `docs/follow-ups.md`.

| Folder | What |
|---|---|
| `core/chartizer-core` | all logic that needs no network |
| `core/chartizer-data` | the data feeds, live prices, brokers, caches |
| `core/chartizer-ffi` | what the apps call, the open windows, AI control |
| `core/chartizer-mcp`, `core/chartizer-raster` | the bridge for AI agents; a PNG painter for tests |
| `apps/apple/Sources/ChartizerCore`, `Chartizer`, `ChartizerMobile` | Swift for both, the Mac's shell, the iPhone's shell |

## Everything that isn't UI goes in the core

The owner's rule (2026-12-21, widened 2026-12-23): **logic, data, settings, caches and anything an app remembers live in
the Rust core, for new features and small fixes alike. No exceptions for size or hurry.** An app asks the core and draws
the answer.

- In the core, always: calculations; numbers, prices, dates and times as text; every word a person reads; menus, their
  items, order, what is shown and enabled; defaults, limits and checks of what was typed; sorting, filtering, searching;
  what a click, a drag or a key means; what to load, when, and what to do when it fails; files, sync, undo; bars,
  quotes, lists, open windows and everything else that outlives a view.
- In an app, only: the system's controls, layout, fonts, icons, animation; reading touch, mouse and keys and handing them
  on; windows, pickers, dialogs; the system's services (secure storage, access to a file the person picked, Apple's network
  session); the call to the core and the drawing.
- An app keeps no copy of what the core has, beyond the last answer it is drawing, and hands nothing back to the core
  that came from it. It keeps no list of what to save, reload or tell others: the core does that and says what changed.
- The test: would another app need the same lines, or could two apps answer differently? Then it isn't UI.
- Order of work: the core function and its tests, then the five apps' views. What is found in an app and doesn't belong
  there moves in the same change, and is raised with the owner at once when it is more than a few lines.
- What enforces it: `scripts/check-app-logic.py` flags signs of logic and of kept data in app code that
  `scripts/app-logic-allowed.txt` doesn't allow with a reason; `core/chartizer-ffi/tests/app_calls.rs` fails when an app
  asks for a call or a word the core doesn't have, or none asks for one it has. They see signs, not meaning. Never reword
  a line to slip past them, and never allow one because it is small.

## Keep it current, small and consistent

The owner's rules (2026-12-20 to 2026-12-23): prune, don't append.

- **README and docs in the same change**, for every feature and every fix that changes what is written there: the README's
  feature line when what the app does changed, the page in `docs/` for the detail. The README stays short.
- **Delete by default.** What a change makes obsolete goes in that change: the old code path, the helper nothing calls, the
  option nobody reads, the paragraph about how it used to be. No commented-out code, no "kept for now", no history in the
  docs (git has it). This holds for `docs/`, scripts and tests as much as for code.
- **Say and do a thing once.** Before adding a function or a paragraph, look for the one that covers it and change that.
- **One way for each kind of thing** (asking the core, keeping something in memory, a request, a file, a window's state),
  the same in every module and app. What is used now is open to change: a better way (faster, less work, fewer mistakes)
  replaces every use of the old one in the same piece of work. Never one that is clumsier or slower.
- **Fetched, not built in** (2026-12-23): what the world decides and can change (contracts, members, markets, trading
  hours, delays, rates) is fetched by the core when it is needed. Only what no source says stays in the code, such as names.
- **Small apps:** weigh what a change adds to the download. No new dependency, asset or runtime where a little code or the
  system's own does; no size saved at the cost of speed or an easy install. A size budget is raised only on purpose, with
  the reason in the commit (`scripts/size-budget.sh`).
- **A review before main.** Before each fast-forward, read the diff `main..dev` and the code and docs around it for
  duplicates, unneeded code, logic or data in an app, two ways of doing one thing, and outdated or repeated docs; after a
  large batch, the whole repository. Fix what it finds, then say what was reviewed in a `Review: …` line of a commit.

## Definition of done

1. **Core:** everything that isn't UI is in `core/`, with tests.
2. **AI control:** anything a person can do or read in the app, an agent can too, with a tool in the core's registry
   (`core/chartizer-ffi/src/control.rs`) and in `docs/mcp.md`; what changes something is undoable (`mutates: true`). Never:
   keys, sign-ins, the AI-control switch, clearing the cache.
3. **Five platforms in the same change**, touch-adapted on the phones, native on each desktop, checked in the running
   apps. A platform is left out only for a reason in `docs/parity.md` (`n/a`); a gap found later is `open` there, with an
   entry in the owner's words. The table has the row and the date it was verified.
4. **Settings:** one shipped default in the core (prefs.rs), the change saved on the device, "Reset to Defaults" covers it.
5. **Commit:** one logical commit, pushed, its message with the lines the hooks want (`scripts/install-hooks.sh`, once per
   clone):
   - `Parity: …` when it changes some apps' UI but not all five: where else it lands, or the exception.
   - `Logic: …` when it adds ten lines or more to the apps: the core functions behind them, or what they draw.
   - `Docs: none, <reason>` when it changes the core or an app but neither the README nor `docs/`.
   - `Review: …` in one of the commits of every push to main.

   `scripts/check-dod.sh` runs in the hooks and in CI.

## Branches and CI

- All work is on `dev` (worktree `.worktrees/dev`), tested on the owner's Mac and pushed for backup; nothing runs there.
- `main` is fast-forwarded from `dev` at most a couple of times a day, after the review and `scripts/validate-local.sh` on
  the committed tree, which checks only the apps the changes touch and all five when the core changes (the owner's rule,
  2026-12-26: never more than that). The pre-push hook refuses main without either. That push is the one CI run; if it
  goes red, fix forward on `dev`.
- A check that must happen before main is run by `scripts/validate-local.sh` or a hook, never only written down (the
  owner's rule, 2026-12-31).
- After each update of main, install it on the owner's Mac: `./build.sh mac --install` (refused while the app runs: ask the
  owner to quit it), then `open -g /Applications/Chartizer.app` and
  `osascript -e 'tell application id "local.chartizer" to reopen'`. Never `open` alone: it takes the keys the owner is
  typing elsewhere.

## On the owner's Mac

- Never launch or touch the installed app (`local.chartizer`) in a test. Test copies go through `scripts/test-copy.sh`
  only: `start <name> [app] [-- KEY=VALUE …]` runs a built app hidden, with its own bundle id, data folder and keychain file, and
  prints its pid and control socket; `run` does it in the foreground; `stop <name>` and `clean` remove every trace. Stop
  what you start.
- Swift tests: `CHARTIZER_DATA_DIR=$(mktemp -d) TZ=America/New_York swift test --package-path apps/apple`. Without the data
  folder some reach the real Keychain, which can put a password prompt on the owner's screen.
- `CHARTIZER_DIST=<dir>` builds elsewhere than `dist/`; `CHARTIZER_INSTALL_DIR=<dir>` tests the install itself;
  `CHARTIZER_SYNC_DIR=<dir>` syncs through a scratch folder.
- Nothing about the owner (watchlists, layouts, keys, emails, paths) goes into the repository.

## Swift

- `apps/apple/Sources/ChartizerCore` compiles for the Mac and iOS: differences go through `Platform.swift` or `#if os(macOS)`.
- Use `@StateVar` (alias of SwiftUI's `State`) for view state.
- Liquid Glass helpers are in Platform.swift, each with a material fallback before macOS 26 / iOS 26.
