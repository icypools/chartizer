# Feature parity: Mac, iPhone, Linux, Windows, Android

Every user-facing feature is on all five (CLAUDE.md, "Definition of done"). A cell is `✓` (the platform has it), `open` (it
doesn't yet and should: "Open: <n>" in the notes, listed under "Open items") or `n/a` (it deliberately doesn't, with the
reason in the notes: "n/a: …"). "Verified" is when every part of the row was last seen working in the running apps.
Notes say only where a platform differs; the details of a feature are in [features.md](features.md).
`scripts/check-dod.sh` checks the table's form.

## Features

| Feature | Mac | iPhone | Linux | Windows | Android | Verified | Notes |
|---|---|---|---|---|---|---|---|
| Native look: Liquid Glass on Mac and iPhone, libadwaita on Linux, Fluent with Mica on Windows, Material 3 on Android | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | Older systems than macOS and iOS 26: materials |
| One toolbar across the window, the watchlist as a panel at its right; it folds in steps in a narrow window | ✓ | n/a | ✓ | ✓ | n/a | 2026-12-24 | n/a: the phones have a tab bar and one chart to a screen |
| Panels (Financials, Options, Portfolio, Screener, futures curve) open inside the window; a click beside one or Esc closes it | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-24 | Sheets on the phones |
| Watchlist beside the chart on a wide screen (tablet, open foldable) | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-22 | The desktops always have it. Not seen on an iPhone Duo |
| Several windows and window tabs, opened again at the next launch | ✓ | n/a | ✓ | ✓ | n/a | 2026-12-24 | n/a: a phone app has one window. Windows: tabs keep the order they were opened in |
| Keyboard shortcuts | ✓ | n/a | ✓ | ✓ | n/a | 2026-12-14 | n/a: touch apps, no keyboard expected |
| The phones' chart menu | n/a | ✓ | n/a | n/a | ✓ | 2026-12-21 | n/a: the desktops have these as toolbar buttons |
| 13 chart types, volume, last-price tag, chart style settings | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | |
| Symbol or timeframe switch: the new name at once, an empty chart that says "loading…" until its bars are in | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-23 | |
| Pan, zoom, crosshair, price-axis stretch and fit (indicator panes too), panes resized; zoom and price scale kept per chart | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | A long press shows the crosshair on touch screens |
| Log, %, invert, auto scale, extended hours | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | iPhone: Invert is in the chart menu |
| Price axis: its currency or unit, decimals by size, shortened only where it doesn't fit | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-22 | |
| 24 timeframes, starred ones as chips, your own ones, foldable groups | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | Nothing shorter than a minute: no source here has second bars |
| Time zone of the axis with your own beside it, the zone's name in the corner, 24-hour or AM/PM times, right margin set by scrolling | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-24 | Android: the corner opens Settings, where the zone is picked |
| Extended-hours shading and price line, the US overnight session | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-15 | |
| Earnings and dividend bubbles with cards, the next earnings and declared dividends ahead; switched like an indicator | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-24 | Linux, Windows, Android: the card closes when the chart is panned |
| Source label at the chart's bottom left, which is also the source menu | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-15 | |
| Legend: a line per indicator, compare and pane with its buttons and menu; its rows fold | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-24 | The phones: a tap opens the settings, a long press the menu |
| Select a line, volume, profile or pane and remove it; visual order; anchor a VWAP and move the price chart from the chart's menu | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | |
| Grid of charts, per-chart timeframes, Sync Between Charts, saved layouts | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-24 | The phones offer up to 4 charts, on a wide screen 6 |
| Lock chart in place | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-20 | |
| Indicator picker and every indicator's settings; your own defaults | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-16 | |
| Moving averages and volume as indicators; the averages' editor | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | |
| Anchored VWAP with bands | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | |
| Volume profiles | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | Opacity is a slider on Apple, a number elsewhere |
| Net Dollar Volume over every crypto venue | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | |
| 11 drawing tools, magnet, range labels, remove all | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | iPhone: its drawing bar shows only while drawing, Done stands in for the cursor |
| The drawing tools fold to one button | ✓ | n/a | ✓ | ✓ | ✓ | 2026-12-14 | n/a: the iPhone's drawing bar shows only while drawing, so there is nothing to fold |
| Compare symbols, formulas | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | |
| Watchlists with sections, reorder, collapse, tab strip, their menus | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | Android: rows move by menu, not by dragging. The Mac's columns can be dragged wider, elsewhere the whole list |
| Rows: live price, tick flash, change, extended-hours line, logo, name, delay badges | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | Windows draws flag emoji as letters, so it fetches a picture of each flag it shows |
| Symbol flags in colors of your own | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-20 | No shortcut on the phones |
| Symbol search: typed in capitals, typing over the chart starts it, the exact ticker first | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-20 | The phones have a search tab |
| Futures contract switch on the chart and in a row's menu | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-20 | |
| Free sources: Yahoo, Coinbase, Kraken, Binance, OKX, Hyperliquid, CNBC, Deribit, market caps | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | |
| FRED series, optional free key | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | Linux, Windows and Android need the key: FRED blocks its free download for them |
| Index names and commodities with a choice of perpetual, future or cash | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | |
| Brokers: Schwab, E*TRADE, tastytrade, Tradier, Alpaca, Public, Webull, TradeStation; off until connected, ranked, Yahoo fills in | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | None but E*TRADE has run against a live account |
| Interactive Brokers and moomoo | ✓ | n/a | ✓ | ✓ | n/a | 2026-12-13 | n/a: their gateways run on a computer and are reached at localhost. moomoo hasn't run against a live account |
| A broker's sign-in that ended: a Reconnect bar, then a red mark on the source label | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-15 | |
| The freshest quote wins between a broker and Yahoo; live quotes and bars, quiet when no chart can be seen | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | |
| Cache with the last copy at once, 200 MB cap, Clear Cache | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | |
| Financials: overview, earnings, estimates, dividends, statements; filled in where Yahoo has none | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-24 | The phones scroll the income statement sideways. EPS forecasts a few quarters further out on the Mac and iPhone: Nasdaq answers only them |
| Futures curve | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-24 | |
| Options: chain, columns, strikes, greeks | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-24 | |
| Options: strategy builder with presets, legs, payoff with zoom, saved strategies | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-24 | |
| A panel's title switches its symbol in place | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | |
| Portfolios as symbols: list, editor, Now table, from a watchlist or a sector basket | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | |
| Dates typed, from a calendar or a preset | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | |
| Stock screener: universes, timeframes, filters, built-in and saved screens | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-20 | |
| Every setting, Reset to Defaults | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | Grouped as each platform does it |
| 8 theme families in light and dark, custom themes with an editor, export and import, the picker in the chart style settings | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-13 | |
| Sync through any cloud folder, or one file in it; export and import | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | The phones have no list of services: their file picker shows them |
| Undo and redo of your own changes | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-22 | |
| Damaged files kept aside, restored from the sync folder, cleaned up | ✓ | ✓ | ✓ | ✓ | ✓ | 2026-12-14 | The Mac's and iPhone's prefs.json isn't restored: it holds the sync switch |
| AI control (`chartizer-mcp`): every feature, windows and grids too, undoable, off by default | ✓ | n/a | ✓ | ✓ | n/a | 2026-12-14 | n/a: the owner decided the iPhone and Android have none: "no new way into the phone" |

## Open items

None. A gap found later goes here as a numbered item in the owner's words. Technical work that isn't a platform gap is
in [follow-ups.md](follow-ups.md).
