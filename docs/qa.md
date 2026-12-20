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
- [ ] Data sources: broker order, enable / disable, setup help; SEC email; a sign-in that ended (the Reconnect bar,
  then the red "not connected" mark on the source label)
- [ ] Sync (scratch folder): Mac ↔ iPhone both ways, and a Linux / Windows / Android device on the same folder; export / import

## 7. AI control (Mac, Linux, Windows)

- [ ] Every tool runs with valid input and returns a clear error on bad input (`scripts/control-compare.py` on the
  Mac; the CI step "AI control (MCP)" on Linux and Windows)
- [ ] State-changing tools are undoable
- [ ] docs/mcp.md lists every tool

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
