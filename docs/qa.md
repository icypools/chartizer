# QA checklist

A full pass over the app before a release or after large changes: every row of [parity.md](parity.md) on every platform
that has it. `scripts/validate-local.sh` does most of it; the rest is by hand, on the Mac in a
test copy (CLAUDE.md), on the others in the Simulator, the VMs ([vms.md](vms.md)) and the emulator.

Priority when something fails: crashes > wrong data > broken interactions > layout > polish.

## 0. Health

- [ ] No new reports in `~/Library/Logs/DiagnosticReports/Chartizer-*.ips` (Mac and simulator apps)
- [ ] `CHARTIZER_DATA_DIR=$(mktemp -d) TZ=America/New_York swift test --package-path apps/apple` passes (without
  the data folder some tests reach the real Keychain); `cargo test --workspace` in `core/` passes; `scripts/check-dod.sh` prints "Definition of done: OK"
- [ ] `scripts/mac-gestures.py [app]` prints "Mac gestures: OK": the mouse and the keys on the Mac app's
  chart (hover, scroll, drag, clicks, Delete, Esc), and the chart drawn with every step of it. Before every install, not only here: a screenshot or AI control draws the chart
  anew, so neither shows a chart that stands still. A pinch on the Mac's trackpad is by hand
- [ ] `CHARTIZER_VALIDATE=1`: no bad candles, out-of-order times or unexplained spikes on any feed / timeframe
- [ ] Memory stable after switching 30 symbols (`scripts/resource-check.sh` does it on the Mac)
- [ ] First run (empty support folder): the shipped defaults, the same on every platform (`scripts/ios-smoke.sh` on the iPhone)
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
- [ ] Time zone for the time axis (exchange, UTC, local, other), 24-hour and AM/PM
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

- [ ] `scripts/app-check.py` passes, what it skipped was only a source that is down, and its pictures are right (part of
  `scripts/validate-local.sh`)
- [ ] State-changing tools are undoable
- [ ] docs/mcp.md lists every tool

## 8. Behaviour on every platform

How each screen closes, reacts to the pointer and the keyboard, resizes and shows nothing or an error. The Mac is the
reference. A cell has the date it was last click-tested in the running app; `–` is not tested yet, `n/a` doesn't apply.

| Behaviour | Mac | iPhone | Linux | Windows | Android |
|---|---|---|---|---|---|
| Popovers and menus close on a click outside and on Esc | – | 2026-12-21 | 2026-12-20 | 2026-12-20 | – |
| Panels and settings (Financials, Options, Portfolio, Screener, Curve, Chart style, Settings) close on a click outside and on Esc; questions and name prompts stay until answered | – | 2026-12-21 (sheets: swipe down) | 2026-12-20 | 2026-12-20 | – |
| Panels open inside the window and fit a small one | – | – | 2026-12-20 | – | – |
| Toolbar at 1400, 1100, 900 px and the narrowest window: nothing cut off, what doesn't fit is in a menu | 2026-12-24 | n/a | 2026-12-24 | 2026-12-24 | n/a |
| Watchlist columns (Symbol, Last, Chg%) never cut off, at every window width | – | 2026-12-21 | – | 2026-12-24 | – |
| Grid: each size (2 to 16 charts), then back to one: legend, scale pill, zone corner and source pill on the active chart | – | – | 2026-12-20 | – | – |
| Hover: toolbar buttons, watchlist rows, legend rows (eye, move, settings, remove), drawings, axes | – | n/a | legend rows 2026-12-24 | legend rows 2026-12-24 | n/a |
| Focus: symbol search by click, Ctrl/⌘+K and typing; Esc or a choice goes back to the symbol | – | – | 2026-12-20 | 2026-12-20 | – |
| Backspace and Delete remove what is selected on the chart, by its line or its legend, after a click in the watchlist too | 2026-12-25 | n/a | 2026-12-25 | 2026-12-25 | n/a |
| Keyboard shortcuts (the Mac's menu keys, Ctrl for ⌘ elsewhere) | – | n/a | – | – | n/a |
| Right-click / long-press menus: chart, legend row, watchlist row, section, tab, drawing | – | watchlist row 2026-12-21 | chart 2026-12-20 | chart 2026-12-20 | chart 2026-12-20, watchlist row 2026-12-24 |
| Tick flash: the price only, in a pill (watchlist and the top quote) | – | 2026-12-21 | 2026-12-20 | 2026-12-20 | watchlist 2026-12-21 |
| Empty states: empty watchlist, no financials, no option chain, no curve, no portfolio, no screener matches | – | no financials 2026-12-21 | no financials 2026-12-20 | – | – |
| Error states: offline, a broker's sign-in ended, an unknown symbol | – | offline 2026-12-21 | offline, unknown 2026-12-20 | offline 2026-12-20 | – |
| HiDPI / Retina scale: text sharp, nothing overlaps, the first window a sensible size | – | – | 2026-12-20 | 2026-12-20 | – |

## Last full check

One row for each app, written over by the next check. What a check found and fixed is in the git history.

| App | Date | Commit | Result | Not covered |
|---|---|---|---|---|
| Mac | 2026-12-24 | f50eaf1c | Core and Swift tests, 35 app checks, the mouse test, windows and tabs opened and closed by the dozen | Live broker accounts |
| iPhone | 2026-12-24 | f50eaf1c | Smoke test, all gesture tests, 47 pictures, light and dark | iPhone Duo hardware |
| Linux | 2026-12-24 | f50eaf1c | 36 app checks, 54 pictures, the list above by mouse and keys, memory over 40 tabs and windows | Live broker accounts |
| Windows | 2026-12-24 | f50eaf1c | 36 app checks, 66 pictures, memory over 40 tabs and windows | README claims (no Python in the VM) |
| Android | 2026-12-24 | f50eaf1c | 55 pictures, then by hand: sync with a picked folder, menus, zoom, drawing, payoff and futures charts | Theme export and import, restoring a damaged file |
