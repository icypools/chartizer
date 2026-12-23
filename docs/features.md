# Chartizer features in detail

The README lists the features in short; this page has the details. Names in `code` are the matching AI-control tools.
Where each platform stands: [parity.md](parity.md).

## Charts

- Candles, bars, line, area, baseline and more, black and white by default (`set_chart_style` `monoBars`), 1m to 12M timeframes (starred favorites), log / % / inverted / auto scale
- Picking a symbol or timeframe shows its name at once over an empty chart that says "loading…", its price blank until
  its own is in; a chart opened before shows its last candles meanwhile, without a last price
- Zoom is remembered per chart as candle width, so switching D / W / M keeps the candles the same size; double-click
  a chart to go back to the default zoom. Zoom stays per device (not synced)
- Time zone of the time axis and crosshair: the exchange's (default), UTC, your local zone or any other, from the corner
  under the price axis or Settings → Chart. Daily and longer bars keep their session's date (`get_time_zone`, `set_time_zone`)
- "Also show my time zone" (on by default): intraday charts get a second, smaller row of times in your own zone under the
  exchange's, and the crosshair label shows both ("Fri 12 Dec 14:30 ET" / "11:30 PT"). Hidden when the zones match
  (`set_time_zone` `show_local`)
- Right margin: empty bars between the last candle and the price axis when a chart opens or goes back to the latest
  bar (6 by default; Settings, `set_zoom` `right_margin`). Scrolling sets it: the space you leave is kept for every chart
- The price axis names its currency or unit at the top (USD, KRW, GBp, US¢, pts, %), as the data source says. A price is
  written by its size alone, for every symbol: two decimals from 1, none from 100,000 (1,201,000), and shortened
  without losing digits (1.188M) only where a label or a price tag doesn't fit the axis
- Click a line on the chart (a moving average, an indicator, a compare), a volume bar, a volume profile or an
  indicator pane, or its legend line, to select it: it's drawn bolder and its legend line is outlined. Delete removes it
  (the volume and the moving averages too: they are indicators, added back from the indicator picker), Esc deselects, ⌘Z brings it back. On iPhone tap it, then Remove
- Visual order: right-click what you want to move (a line, the volume, a profile, a legend line; on the phones the chart
  menu while the crosshair shows) → Visual Order: <it> → Bring to Front / Bring Forward / Send
  Backward / Send to Back. Nothing under the pointer means the price. "Arrange All (Front to Back)" lists everything on the price chart front to back, grouped like the legend
  (the moving averages as one row, each indicator its own row), each with the same moves. Saved with the chart and its layouts (`get_visual_order`, `set_visual_order`)
- The price chart is a pane like the indicator panes: move any pane up or down (legend arrows or right-click), RSI
  can sit above the chart; drag the edge between two panes to resize, or a pane's axis to stretch it
- The phones' chart menu (the iPhone's chart menu button, Android's overflow) is the core's (menus.rs `phone_chart`):
  Indicators, Chart Type, Charts (1, 2 or 3 stacked, 2 × 2, and on an iPad 2 side by side and 3 × 2; with several
  charts what they follow), Layout, Compare With…, Portfolios, Screener, Options, Futures Curve,
  Financials, Invert, Remove All Compares; each phone leaves out what its toolbar shows as buttons or chips
- Timeframes of your own: Add Timeframe in the picker takes a count and a unit (minutes to 1439, hours to 23, days to
  365, weeks to 52, months to 12); a group's heading folds it. The chevron under the legend folds its rows to a count, for every chart
- Undo and redo cover the chart, watchlists, layouts, portfolios, option strategies and preferences, and show the
  chart or window the step was made in. Reload asks for every chart's prices again (the desktops' toolbar and key, the phones'
  chart menu or a pull on the watchlist)
- The chart type menu is the core's (menus.rs `chart_type`): the types by their Title Case names ("Hollow Candles",
  "Line with Markers"; `ChartType::label`, the saved names unchanged), then Style Settings…; Linux and Windows show
  the same names in their type pickers
- The Layouts menu is the core's (menus.rs `layouts`) on every platform: the layouts, Save Layout (on the built-in
  Default it names a new one), Save As…, Rename…, Revert Changes, Delete (asks first), Include Symbol and Compares
- On the phones, press and hold the chart for the crosshair (a tap ends it); while it shows, the chart menu has what a
  right-click has on the desktops, Anchor VWAP Here included
- A legend line under the pointer shows its buttons: hide, move its pane, settings, remove. On the phones a tap opens
  its settings and a long press its menu. Every indicator, the volume and each compared symbol has a line
- A legend line's menu (right-click on the desktops, long-press on the phones, also ⋮ on Android's selection bar) is the
  core's (menus.rs `legend`): Move Pane Up / Down, Settings…, Hide / Show, Visual Order, Arrange All, Remove
- The chart's menu is the core's (menus.rs `chart`) on every platform: Delete Drawing, Visual Order, Arrange All
  (Front to Back), Remove <what's under the pointer>, then Reset Chart View, Anchor VWAP Here, Move Price Chart Up /
  Down and Remove All Compares, each only where it applies
- Several charts per window (presets up to 16, custom rows × columns up to 32; on the phones up to 4, on a tablet or open foldable 6; draggable dividers, a double-click makes the charts beside one even) and several windows (⌘N) or tabs (⌘T), each tab its own charts, titled by its symbol and timeframe, reopened at launch.
  Charts share one timeframe by default; changing the timeframe of the active chart changes only that chart
  (marked with a pin, click it to go back). Sync Between Charts (the core's toggles, menus.rs `grid_sync`, on all five): Same Symbol, Same Timeframe, Crosshair, Time Range (scrolling or zooming the active chart shows the same dates on the others; viewport.rs `view_times` / `view_for_times`).
  The grid is saved with the window and in saved layouts.
- Dates are typed (1/15/2024, 2024-01-15, Jan 15 2024, 15 Jan 24, in your locale or ISO; ↑ / ↓ step a day), picked
  from a calendar that opens on the field's month, or set from presets (start of the year, 1 / 3 / 5 / 10 years ago):
  the portfolio start and the VWAP anchor.

## Keyboard shortcuts

On the Mac, Linux and Windows (⌘ is Ctrl off the Mac, ⌥ is Alt); ⌘? lists them in the app. Typing a letter or digit opens search.

| | |
|---|---|
| ⌘N, ⌘T | New window, new tab |
| ⌘Z, ⇧⌘Z (⌘Y) | Undo, redo |
| ⌘, | Settings |
| ⌘K, ⇧⌘K | Search, compare a symbol |
| ⌘/ | Indicators |
| ⌘R | Reload |
| ⌘S | Save the layout |
| Esc | Stop drawing, deselect |
| Delete | Delete what is selected on the chart |
| ↑ / ↓ | The previous or next symbol of the watchlist |
| ⌥Return | Flag the symbol; in search, add the result to the watchlist |
| ⌘Return | In search, compare the result |
| ⌘⌫ | Remove the watchlist's selected row |
| ⌘E, ⌘O, ⇧⌘S | Financials, Options, Screener |

## Look and themes

- Liquid Glass design (macOS 26 / iOS 26): a native glass toolbar in groups, the watchlist as a floating glass panel
  over the chart, drawing tools in a floating glass capsule, glass scale switches, and symbol search as a floating
  glass panel like Spotlight. The plot, the watchlist text and the options chain stay opaque for readability.
  Reduce Transparency and Increase Contrast are handled by the system; on macOS 14 and 15 the same pieces use
  materials.
- Chart themes, each in a light and a dark version: Paper (black and white, the default), Classic, Midnight, Terminal,
  Solar, Ocean and High contrast (both colorblind-friendly) and Synthwave. A theme colors the whole chart: background,
  axes, candles, volume, moving averages, every indicator, drawings, volume profiles. Colors you pick yourself stay;
  "Reset Colors to Theme" drops them. Pick one in the chart style menu (`list_themes`, `set_theme`)
- Custom themes: "New Theme" in the theme grid (or right-click a theme → Customize a Copy) starts one from the current
  theme; the editor sets every color of its light and dark variants (chart, candles, volume, volume profile, the 8
  moving averages, the 15 indicator and compare colors) with the chart updating as you go; Reset Colors… puts back
  the colors of the theme it was made from. Export… / Import Theme… share a theme as a JSON file. The words and the
  color groups are the core's (theme.rs `ui_words`, `color_keys_json`) on all five. Saved in themes.json, which syncs like the watchlists; Reset to defaults keeps them.
  (`create_theme`, `get_theme`, `update_theme`, `delete_theme`, `export_theme`, `import_theme`)
- Light and dark mode: by default the app matches the system's light / dark mode (including Auto at sunset), showing
  the theme's light or dark version, window included; or keep it always light or always dark (Settings → Appearance:
  Match System, Always Light, Always Dark). It can also mix themes (one's light version with another's dark)
  (`get_appearance`, `set_appearance`). Settings' General, Appearance and Chart pages are the core's rows
  (settings_ui.rs) on all five, with the Mac's labels and help, and Reset to Defaults asks first everywhere

## Indicators

- The indicator picker (Indicators, ⌘/ on the Mac) is the core's list on all five (menus.rs `indicator_picker`): a
  search, Moving Averages, Volume and Events (each switched on or off), On the Price Chart and Below the Chart (each
  click adds one more: "Added", "2 Added"); on the iPhone "On the Chart" first, to edit or swipe away.
- A new chart has candles and volume only. "Moving Averages" in the indicator picker adds one 50 SMA (in the theme's
  orange; add more lines from its settings), or the set you saved with "Save as My Default".
- Moving averages: SMA, EMA, WMA, Hull, volume-weighted, smoothed (RMA), DEMA and TEMA, each with its own length,
  price source, offset, color, width, dash and a switch to hide it; add as many as you like (each new one an EMA at
  twice the longest length, in the next unused color), save the set as your default or go back to it (the editor and
  its rules are the core's, averages_ui.rs, on all five). Every indicator's settings cover its inputs,
  price source and moving-average type where it has them, each line's color / width / dash / visibility, guide levels
  and their fill, and decimals (the page, its words and its edit rules are the core's, study_ui.rs, on all five).
  "Save as My Default" makes new charts and new copies start that way; "Reset" goes back to your default or the
  shipped one. See [docs/indicators.md](indicators.md) (`set_moving_averages`,
  `update_indicator` with `source`, `ma_type`, `offset`, `lines`, `levels`, `precision`, `save_as_default`, `reset`)
- Volume profiles, two indicators: Visible Range (one profile for the bars in view) and Fixed Period (one per
  15m / 1h / 4h / day / week / month / quarter / half / year on any timeframe; by default the next timeframe up, so a
  daily profile spans that day's hourly candles). Up / down split, value area (70 %), POC and VAH / VAL lines, POCs
  extended until revisited, labels, left or right. Style: filled rows, outline only (one stepped outline, no fill,
  width settable) or outline and fill; opacity 80 % by default. Fixed Period extras: value area extended until revisited,
  the previous period's high / low across each period with pDH / pDL (pWH, pMH…) tags on the price axis, period open
  lines, and each profile's volume and range under it. Built from finer bars than the chart where they load
  (`add_indicator`, `update_indicator` with `period`, `placement`, `prior_levels`, `extend_value_area`, `open_lines`,
  `stats`…; `get_volume_profile`)
- VWAP anchored to each session, week, month, quarter, half year or year, to the bars in view, or to a date (right-click
  a bar: "Anchor VWAP Here"); ±1σ / ±2σ / ±3σ volume-weighted standard deviation bands with a shaded inner band. Add
  as many as you like, each in its own color (`add_indicator` / `update_indicator` with `anchor`, `bands`, `band_fill`)
- Net Dollar Volume indicator: volume × typical price, so assets add up; for a portfolio, long minus short (or gross,
  or one line per holding). Crypto can be summed across every venue Chartizer reads (Coinbase, Kraken, Binance, OKX,
  Hyperliquid; perpetuals optional), with a wash-trading filter that drops a venue's bar when its volume per unit of
  price range is far above the other venues' (3 robust standard deviations); venues can be left out, and the legend
  says which were counted or filtered

## Drawings, compares and formulas

- Drawing tools with magnet mode (the magnet in the tool capsule, or hold ⌘: points snap to the high, low, open or
  close), compare symbols, formula symbols (e.g. `AAPL/COST`)
- Lock chart in place (the lock by the drawing tools): no moving, zooming or drawing until you unlock it
- Date & price range labels move out of the way: past the end the range points to, else the other end, inside, or
  stepped further out, never over another range's label, a drawing's label, the legend or the drawing tools.

## Watchlists and search

- Beside the chart where the screen has room (a tablet, a foldable opened), as on the desktops, with a button that hides
  it; folding or turning the device keeps the chart as it was (screen.rs `layout`, one rule for Android, iPhone and iPad)
- Watchlists with sections, drag-to-reorder lists and rows, resizable columns, ticker logos, delayed-feed badges
- A row's menu (right-click, long-press on the phones) and a section header's are the core's (menus.rs), the same
  items in the same order everywhere: Compare with Current Chart, Flag, Contract (futures), Move to Section, Add
  Section Above…, Remove; a header's Collapse, Rename…, Add Section…, Remove Section (Keep Tickers), Delete Section
  and Its Tickers. The phones add Open Chart; Android, where rows aren't dragged, Move Up / Move Down. A Portfolios
  row has Compare, Flag and Edit Portfolio…
- The watchlists menu (the Mac's ⋯ beside the list's name, the phones' ⋯, the Linux and Windows title button) and a
  list tab's menu (right-click, long-press) are the core's too: Add Section…, the lists to pick from, New Watchlist…,
  Rename Watchlist…, Delete This Watchlist; a tab's Move Left, Move Right, Rename…, Delete. Deleting a list asks
  first everywhere. Right-click below the rows on the desktops: Add Symbol…, Add Section…, New Watchlist…, Rename
  Watchlist…. A new symbol goes to the section picked or the end, and an empty list says how to fill it
- Flags: Flag in a row's menu marks a symbol in every list with a bar in one of seven colors, or up to 12 of your own
  (Flag Colors…); ⌥Return / Alt+Enter flags with the last color; Unflag All clears them (`flag_symbol`, `list_flags`)
- A future is one row under its contract symbol: USOIL, UKOIL, SILVER or WHEAT, typed or in a saved list, shows as
  CL1!, BZ1!, SI1! or ZW1! (its flag too); the old names still find it in search. A name that is also a listed
  ticker is the ticker: GOLD is Gold.com's stock and CORN Teucrium's corn ETF (a list or flag saved before
  2026-12-20 reads its GOLD and CORN as GC1! and ZC1!, the futures they meant then)
- Watchlist: the chart's symbol has the app's soft capsule highlight; clicking a row never scrolls the list, and a
  symbol picked elsewhere (typed, searched, from MCP) is scrolled into view only when it's off-screen; ↑ / ↓ step
  through the symbols. Removing a row from the keyboard takes ⌘⌫ (a plain Delete doesn't).
- Symbol search (its rows, menus, texts and what Return opens are the core's, list_ui.rs): each result has + (a section
  or the end of the shown list, which opens it too, or another list; a check when it's already there) and the compare
  button (the toolbar's ⊕). A typed formula is charted as it is. Return opens the top result (or the row you moved to with ↑↓), ⌘Return compares, ⌥Return adds. Symbols
  already in a watchlist say which ones. The symbol typed is on top, then stocks and ETFs, then futures and indices, then
  crypto and perpetuals, from the first letter on: US stocks and ETFs and the exchanges' coins come from lists kept on the
  device, the rest when the online sources (asked at the same time) answer. `open_panel` with `search` takes a `query`.

## Data

- Pre-market / after-hours bars and quotes for US stocks, and the overnight session (8 PM–4 AM New York time, Sunday
  to Thursday nights): the watchlist row's line reads "night 801.72 -0.58%" (against the day's close), the quote pill
  and the chart's source label say overnight, the daily chart's dotted extended-price line shows it, and the intraday
  charts (extended hours on) build overnight candles from the prices the app sees, from the moment it sees them
- Extended-hours shading on intraday US stock charts, in every theme: one color (the theme's warm gray, or one you
  pick), with its own opacity for pre-/post-market (default 8 %) and for overnight (default 12 %, 0 turns it off), in
  the chart style settings under "Extended hours"; Reset to defaults puts all three back
- Live crypto over exchange websockets: Coinbase, Kraken, Binance, OKX and Hyperliquid, spot and perpetuals (`.P`,
  e.g. `HYPERLIQUID:HYPEUSD.P`, with funding and open interest). Pick a coin's exchange, spot or perp in the source
  menu under the chart. The default joins older daily history from the
  exchange that goes back furthest, only where the two agree within 1%. Every source menu, a coin's or an index name's,
  also adds one source as its own watchlist row ("Add One Source as Its Own Watchlist Row", whenever the symbol has more
  than one source). The menus are the core's (menus.rs `crypto_feed`, `index_feed`) on all five.
- CFD-style index names (NAS100 / US100 / USTEC, US500 / SPX500, US30, US2000, with or without a broker prefix such as
  `CAPITALCOM:`) pick their source like a crypto coin, from the label at the chart's bottom left: the Hyperliquid
  perpetual (trade.xyz XYZ100 and SP500: free, live around the clock, history from late 2025), the CME front-month
  future (live from a connected broker that carries it, otherwise Yahoo, 10 minutes late) or the cash index. They're
  different series (funding, basis), so a chart shows one and the label says which; automatic is futures with such a
  broker, else the perpetual, else the cash index. Rows, the
  chart and search show the index by its own name ("Nasdaq 100", "S&P 500", "Nikkei 225"), the source under it; a list
  shows each index once: its other names and its plain cash index (SPX, NDX, DJI, RUT, ^N225, ^KS200) fold into one row
  when a list loads, and search offers one hit per index found by any of those names; a row pinned to a source
  (TVC:SPX, NQ1!, the perpetual) stays its own: the perpetual or the cash index (added from the source menu as TVC:SPX) shows as
  the index with "Pinned" under it. A coin on an exchange names it under its ticker ("Kraken", "Binance"), so two rows of one
  instrument read apart. Yahoo's spellings fold the same way into the
  app's names (^VIX into VIX, DX-Y.NYB into DXY, EURUSD=X into EURUSD, GC=F into GC1!).
- Oil, Brent, natural gas, gold, silver, copper, platinum, palladium and heating oil have the same choice: the
  front-month future (automatic) or trade.xyz's perpetual on Hyperliquid (`set_index_feed`)
- Nikkei 225 and KOSPI 200 index names the same way: JP225 (JPN225, NIKKEI225) and KR200 (KOSPI200). Their sources, in
  that order and automatic first: the Hyperliquid perpetual (trade.xyz JP225 / KR200, live around the clock; they trade
  only a few times an hour, so the quote and the last bar are the venue's mark price, the history its trade candles),
  the CME NKD future (Nikkei only: live from a connected broker that carries it, otherwise Yahoo, 10 minutes late)
  and the cash index (Nikkei 225 from Yahoo, KOSPI 200 from CNBC, both 20 minutes late). NIKKEI / NI225 typed on
  a chart still open the cash Nikkei 225, KOSPI / ^KS11 the KOSPI Composite.
- Earnings and dividend markers (earnings green for a beat, red for a miss) with reported vs. estimate details

## Financials, options and futures

- Financials sheet: overview, earnings, estimates, dividends, income statement; it opens on the tab last
  used, and shows the cached copy while a fresh one loads. Estimates reach about 5 quarters
  and 2–4 fiscal years ahead (Yahoo, plus Nasdaq for EPS further out when the two agree). Quarters reported but not
  filed yet take revenue from the earnings release
- Dividends tab: dividends per share by quarter or by year (the current year marked YTD), special dividends flagged.
  Adjusted (per today's share) or As Paid; the note names the splits, including spinoffs the data books as splits. Estimates show every
  period with a published consensus (about five quarters and four years of EPS, two of revenue) and never extrapolate.
- Financials, Options and the futures curve: click the panel's title (company name ⌄) to switch to another symbol in
  place: type to search, or pick from the current watchlist. The chart follows. `open_panel` takes a `symbol`.
- Options (⌘O): chain with bid/ask/last/volume/open interest, IV and greeks (pick the columns; ±15 strikes or All
  strikes), and a strategy builder: click an ask to buy or a bid to sell, or start from one of 35 strategies in the
  Strategies menu (single legs, covered/collar, verticals, straddles/strangles, condors and butterflies, ratios and
  backspreads, synthetics, jade lizard, calendars and diagonals), with short strikes picked by delta. Payoff at expiry and on any date with an IV change, max profit/loss, breakevens, probability of
  profit, position greeks (delta, gamma, theta, vega, rho). Zoom the payoff chart with scroll or pinch, drag to pan,
  drag an axis to scale it, double-click to reset; the zoom is saved with the strategy. Strategies are saved in strategies.json. Stocks, ETFs and indices from a connected broker that serves chains, else Yahoo; BTC and
  ETH from Deribit; futures have no free chain, so their legs are priced with Black-76 from a volatility you set.
- Futures curve with historical overlays
- Futures contract switch: beside a future's symbol on the chart (the up-down chevron; on the iPhone a tap on the
  symbol, on Android the top bar's contract button), a menu lists Front Month (GC1!), Next Month (GC2!) and 3rd Month,
  then the dated contracts with their months (GCG27, Feb 2027), the chart's own checked; picking one charts it. A
  watchlist row's menu has the same under Contract and changes that row in place (the chart too when it shows that
  row); undo brings the row back. For the roots with a curve whose contracts Yahoo carries (energy, metals, grains,
  livestock, softs, index, rate and currency futures, micros included); a commodity's other name (USOIL, SILVER) gets
  the menu too. The next and third month say which month they chart today. Up to eight dated contracts, four for the
  quarterly index, rate and currency futures.

## Portfolios

- Portfolios as symbols: a starting composition (holdings with weights, long or short, a start date and value) charted
  as `PF:NAME` anywhere a symbol goes (chart, watchlist, compare, grid panes). Buy-and-hold from the first open, so the
  weights drift; optional monthly / quarterly / yearly rebalancing, dividends paid into cash, holdings in other
  currencies converted at each bar's FX rate, and markets with different calendars forward-filled. A short's proceeds
  are held as cash. `PFGEO:NAME` is the weighted geometric-mean index of the same holdings, to compare against. Candle
  highs and lows are bounds (every holding at its extreme at once). The Portfolio button (briefcase) lists the saved
  portfolios with their return (a click charts one, the pencil edits it), edits them (Save and Revert, Duplicate, Delete, a new one from a watchlist or a sector basket), and shows a Now table: each
  holding's weight at the start and now and its P&L, then the value and the return; Open Chart saves and charts, with
  the geometric index compared and Net Dollar Volume shown if you turn them on. Each holding's currency comes from its quotes (pence and other minor
  units included), with a per-holding override. Saved portfolios also appear in an automatic, read-only
  **Portfolios** watchlist (right-click → Edit Portfolio…)

## Screener

- Screener (the funnel button; in the chart menu on the phones): finds stocks by what you ask of them. A screen is a
  universe (US stocks, US ETFs, the S&P 500, the Nasdaq 100, the members of a sector fund such as XLK or XLF, or one
  of your watchlists), a timeframe, up to 20 filters and a sort. The timeframe (hourly, daily, weekly, quarterly or
  yearly; daily unless you change it) is the bars the moving-average, RSI, ADR and ATR filters are worked out on: on
  a weekly screen "above the 50-day average" means the 50-week one. Quarterly and yearly bars use every month of
  history there is, and a long average needs that many bars: a 50-quarter average takes twelve and a half years of
  listing, a 50-year one very few stocks have, and a stock without the number doesn't pass a filter on it. Today's change, gap and volume are always the session's, and
  performance over a week to a year keeps its calendar meaning. The index and sector members are a list that ships
  with the app (`scripts/update-baskets.py` renews it). Filters, each a minimum, a
  maximum or both (amounts as 1.5B, 500M, 20K): price, change, gap, volume, average and relative volume, dollar
  volume, market cap, P/E, forward P/E, price to book, EPS, dividend yield, EPS and revenue growth, revenue, return on
  equity, margins, debt to equity, short interest, beta, shares, analyst rating, days to earnings, distance from the
  52-week high and low, performance over a week to a year, distance from the 10 / 21 EMA and the 20 / 50 / 200 SMA,
  the 50 over the 200, RSI, ADR and ATR percent, plus sector and exchange. Ten screens are built in (top gainers and
  losers, most active, unusual volume, gapping up, near 52-week highs, momentum leaders, fast growers, oversold large
  caps, large-cap value with a dividend); yours are saved with the settings and sync with them. A match charts on a
  click; the matches go to a watchlist of yours or a new one. The data is Yahoo's screener and quotes: a market screen
  reads up to 2,000 candidates, and the filters that need price history (moving averages, RSI, ADR, performance
  beyond the 52-week numbers) are checked on the first 300 of them, which the window says when it applies. Growth,
  margins, return on equity, debt, sector and exchange filter US stocks and ETFs only and show no column.
  "Reset to Defaults" forgets your saved screens; it keeps watchlists, their flags, drawings and layouts.
