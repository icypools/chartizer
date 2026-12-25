//! The tools on the chart and the lists. A few descriptions name the Mac's own things (iCloud Drive, ⌘): other platforms
//! get their own wording there (`mac_or`).

use super::*;
use chartizer_core::{crypto::Venue, flags};

/// The Mac's wording on macOS, `other` elsewhere.
pub(super) fn mac_or(mac: &str, other: &str) -> String {
    if cfg!(target_os = "macos") { mac.to_string() } else { other.to_string() }
}

/// set_theme's choices: the families, then the variants that aren't a family's id.
fn theme_choices() -> Vec<String> {
    let fams: Vec<String> = theme::families().iter().map(|f| f.id.clone()).collect();
    let mut out = fams.clone();
    out.extend(theme::builtin().iter().map(|t| t.id.clone()).filter(|id| !fams.contains(id)));
    out
}

/// Several groups of parameters, one after the other.
pub(super) fn all<const N: usize>(groups: [Vec<Param>; N]) -> Vec<Param> {
    groups.into_iter().flatten().collect()
}

/// The sector funds a screen can run on and a portfolio can start from.
fn sector_funds() -> Vec<&'static str> {
    chartizer_core::baskets::BASKETS.iter().filter(|b| b.2).map(|b| b.0).collect()
}

/// What a volume profile and a VWAP can be set to, and the net dollar volume (add_indicator, update_indicator).
#[rustfmt::skip]
fn indicator_options() -> Vec<Param> {
    vec![
        opt("period", "string", "Volume Profile (Fixed Period): one profile per this timeframe (15m, 1h, 4h, D, W, M, 3M, 6M, 12M) or 'auto' (next timeframe up from the chart's)"),
        opt("placement", "string", "Volume profiles: rows grow from the left or right edge").choices(["left", "right"]),
        opt("split_up_down", "boolean", "Volume profiles: up and down volume in two colors"),
        opt("poc", "boolean", "Volume profiles: point of control line"),
        opt("value_area_lines", "boolean", "Volume profiles: VAH / VAL lines"),
        opt("extend_poc", "boolean", "Fixed period profiles: extend each POC until price returns to it"),
        opt("outline", "boolean", "Volume profiles: outline"),
        opt("style", "string", "Volume profiles: filled rows, outline only (no fill), or outline and fill").choices(["filled", "outline", "both"]),
        opt("outline_width", "number", "Volume profiles: outline width in points (0.5–4)"),
        opt("labels", "boolean", "Volume profiles: price labels"),
        opt("extend_value_area", "boolean", "Fixed period profiles: extend VAH / VAL until price returns to them"),
        opt("prior_levels", "boolean", "Fixed period profiles: previous period's high and low across each period, labelled on the price axis (pDH / pDL, pWH…)"),
        opt("open_lines", "boolean", "Fixed period profiles: a dotted line where each period opens"),
        opt("stats", "boolean", "Fixed period profiles: volume and high–low range under each profile"),
        opt("anchor", "string", "VWAP: where it starts again: session, week, month, quarter, half, year (each period), visible (the bars in view), a date or time (UTC, 2026-03-02 or 2026-03-02T14:30), or auto"),
        opt("bands", "array", "VWAP: standard deviation bands shown, e.g. [1, 2, 3] (their multiples are the 'Band n ×' params)").items("integer"),
        opt("band_fill", "boolean", "VWAP: shade inside the innermost band"),
    ]
    .into_iter()
    .chain(net_volume_options())
    .collect()
}

/// How the net dollar volume is counted.
#[rustfmt::skip]
pub(super) fn net_volume_options() -> Vec<Param> {
    vec![
        opt("mode", "string", "Net Dollar Volume: net (long − short), gross, or one line per holding").choices(["net", "gross", "holdings"]),
        opt("all_venues", "boolean", &format!("Net Dollar Volume, crypto: add up every venue ({})", Venue::ALL.map(Venue::title).join(", "))),
        opt("perps", "boolean", "Net Dollar Volume, crypto: include perpetuals"),
        opt("filter_outliers", "boolean", "Net Dollar Volume, crypto: drop a venue's bar whose volume per unit of range is an outlier vs the other venues (wash trading)"),
        opt("exclude_venues", "array", "Net Dollar Volume, crypto: venues to leave out").items("string"),
    ]
}

/// What describes a screen.
#[rustfmt::skip]
fn screen_options() -> Vec<Param> {
    vec![
        opt("universe", "string", &format!("us_stocks (default; US listed, no OTC), us_etfs, sp500, nasdaq100, a sector fund's members ({}), or watchlist:<name>", sector_funds().join(", "))),
        opt("timeframe", "string", "The bars the moving-average, RSI, ADR and ATR filters are worked out on (default 1d)").choices(chartizer_core::screener::BAR_TIMEFRAMES.iter().map(|t| t.0)),
        opt("filters", "array", "Filters, all of which must hold: [{field, min, max}] for numbers (either bound; 1.5B, 500M and 20K are read) or [{field, values: [...]}] for sector and exchange. Fields: list_screen_fields").items("object"),
        opt("sort", "string", "Field to sort by (default: the first filter's)"),
        opt("desc", "boolean", "Highest first (default true)"),
    ]
}

/// What describes a portfolio, beside its name.
#[rustfmt::skip]
fn portfolio_options() -> Vec<Param> {
    vec![
        opt("holdings", "array", "Holdings: [{symbol, weight (percent of the starting value), side: long|short, currency (only to override what its quotes say)}]; a negative weight is a short").items("object"),
        opt("start", "string", "Bought on (YYYY-MM-DD)"),
        opt("start_value", "number", "Starting value (default 10000)"),
        opt("base_currency", "string", "Base currency (default USD)"),
        opt("rebalance", "string", "Back to the target weights").choices(["never", "monthly", "quarterly", "yearly"]),
        opt("dividends", "boolean", "Pay dividends into cash (total return)"),
    ]
}

#[rustfmt::skip]
pub(super) fn registry_shared() -> Vec<Command> {
    use Kind::*;
    vec![
        cmd("add_compare", Session, true, "Overlay another symbol for comparison (switches to % scale).", vec![req("symbol", "string", "Symbol")]),
        cmd("add_drawing", Session, true, "Draw on the chart. Points are {time (ISO 8601 or unix seconds), price}: 1 point for horizontal/vertical lines and horizontal rays, 3 for a parallel channel (third sets the width) or position (third is the stop), 2 otherwise.", vec![req("tool", "string", "Drawing tool").choices(DrawingTool::ALL.iter().map(|t| t.name())), req("points", "array", "Points").items("object"), opt("color", "string", "Hex color")]),
        cmd("add_flag_color", Session, true, &format!("Add a flag color of your own (#RRGGBB) to the {} built in; up to {}.", flags::BUILTIN.len(), flags::MAX_CUSTOM), vec![req("color", "string", "#RRGGBB")]),
        cmd("add_indicator", Session, true, "Add an indicator from the library (see list_indicator_types). Returns its id.", all([vec![req("name", "string", "e.g. 'RSI', 'Bollinger Bands', 'VWAP', 'MACD'"), opt("params", "object", "Parameter values by name, e.g. {\"Length\": 7}"), opt("color", "string", "Hex color")], indicator_options()])),
        cmd("add_section", Session, true, "Add a section header to a watchlist, at the end or above a symbol.", vec![req("name", "string", "Section name"), opt("before", "string", "Put it above this symbol"), opt("list", "string", "Watchlist")]),
        cmd("create_portfolio", Session, true, "Create a portfolio from a starting composition: holdings bought at the start date's first open and held (weights drift), shorts' proceeds held as cash. Chart it as PF:NAME anywhere a symbol goes.", all([vec![req("name", "string", "Name (letters and digits)")], portfolio_options(), vec![opt("chart", "boolean", "Chart it now"), opt("from_watchlist", "string", "A watchlist's name: hold its symbols, equally weighted (instead of holdings)"), opt("from_basket", "string", "A sector fund: hold the S&P 500's stocks of that sector, weighted by market cap (instead of holdings)").choices(sector_funds())]])),
        cmd("create_theme", Session, true, &format!("Make a custom theme (light and dark variants) from a built-in or custom family, optionally with colors set, and pick it. {}", color_keys_doc()), vec![opt("name", "string", "Name (default: My Theme)"), opt("from", "string", "Family to start from (default: the current one)"), opt("light", "object", "Colors for the light variant, {key: hex}"), opt("dark", "object", "Colors for the dark variant, {key: hex}")]),
        cmd("create_watchlist", Session, true, "New watchlist, empty or with symbols (\"###NAME\" starts a section).", vec![req("name", "string", "Name"), opt("symbols", "array", "Symbols to start with").items("string")]),
        cmd("delete_layout", Session, true, "Delete a saved layout.", vec![req("name", "string", "Layout name")]),
        cmd("delete_screen", Session, true, "Delete a saved screen.", vec![req("name", "string", "Screen name")]),
        cmd("flag_symbol", Session, true, "Flag a symbol with a color: a marker at the left edge of its row in every watchlist. color 'none' removes the flag.", vec![opt("symbol", "string", "Defaults to the chart's symbol"), opt("color", "string", &format!("{} (default: the first), an added color (#RRGGBB), or none", flags::BUILTIN.map(|f| f.0).join(", ")))]),
        cmd("get_appearance", Session, false, "Light / dark: the mode (system = Match system, light, dark), the light and dark chart themes, whether the system is dark, and the theme showing.", vec![]),
        cmd("get_cache_status", Data, false, &format!("The download cache's size: bytes, files, the cap ({}, least recently used out) and the line Settings shows. Read-only: clearing it is the person's, in Settings → Data Sources.", chartizer_data::cache::size_text(chartizer_data::cache::DEFAULT_LIMIT)), vec![]),
        cmd("get_estimates", Data, false, "Analyst consensus for the coming quarters and fiscal years: EPS (avg/high/low, analysts) and revenue, with the sources used (Yahoo for the next 2 quarters and years with revenue, Nasdaq for EPS further out).", vec![opt("symbol", "string", "Defaults to the chart's symbol")]),
        cmd("get_greeks", Data, false, "Price, implied volatility and greeks of one option from inputs (Black-Scholes; Black-76 with model 'black76'). Give iv, or price to solve for it.", vec![req("type", "string", "call or put"), req("strike", "number", "Strike"), req("spot", "number", "Underlying price"), opt("days", "number", "Days to expiry"), opt("expiry", "string", "YYYY-MM-DD instead of days"), opt("iv", "number", "Volatility, e.g. 0.25 or 25"), opt("price", "number", "Option price (solves for iv)"), opt("rate", "number", "Risk-free rate (default: 13-week T-bill)"), opt("dividend_yield", "number", "Dividend yield"), opt("model", "string", "bsm or black76").choices(["bsm", "black76"])]),
        cmd("get_net_volume", Data, false, "Net Dollar Volume of a symbol or portfolio per bar: dollar volume (volume × typical price), for a portfolio signed by side (long − short) and gross; crypto summed across venues with the wash-trade outlier filter, reporting which venues were counted or filtered.", all([vec![opt("symbol", "string", "Symbol or PF:NAME (default: the chart's)"), opt("timeframe", "string", "Timeframe (default: the chart's)"), opt("count", "integer", "Latest bars (default 30)")], net_volume_options()])),
        cmd("get_option_chain", Data, false, "Option chain for one expiry: per strike, call and put bid/ask/last/volume/open interest, implied volatility and greeks (computed from the mid).", vec![opt("symbol", "string", "Symbol"), opt("expiry", "string", "YYYY-MM-DD (default: nearest)"), opt("strikes", "integer", "Strikes on each side of the money (default 10)"), opt("all_strikes", "boolean", "Every listed strike")]),
        cmd("get_option_expiries", Data, false, "Listed option expiries for a symbol (default: the chart's). Stocks, ETFs and indices from Yahoo; BTC and ETH from Deribit.", vec![opt("symbol", "string", "Symbol")]),
        cmd("get_payoff", Data, false, "The current strategy's analysis: net debit/credit, max profit and loss, breakevens, probability of profit, position greeks, and the P&L curve at expiry and on a date (days_forward) with an IV change.", vec![opt("days_forward", "number", "Value the 'now' curve this many days ahead"), opt("iv_change", "number", "Relative IV change, e.g. -0.2 for 20% lower"), opt("points", "integer", "Curve points (default 25)")]),
        cmd("get_price_scale", Session, false, "The price axis: auto-fit on or off, and with it off the saved stretch (range height relative to the auto-fitted range: 2 = twice the span, flatter candles; 0.5 = taller) and shift (middle moved by that fraction of the fitted span). Also each indicator pane's stretch.", vec![opt("chart", "integer", "Chart number in the window's grid (default: the active one)")]),
        cmd("get_state", Session, false, "Everything on screen: symbol, timeframe, chart type and style, indicators, moving averages, compares, toggles, layout, watchlists.", vec![]),
        cmd("get_theme", Session, false, &format!("A custom theme's colors (light and dark). {}", color_keys_doc()), vec![req("theme", "string", "Custom theme id or name")]),
        cmd("get_time_zone", Session, false, "Time zone of the chart's times (axis and crosshair, intraday): the setting (exchange, utc, local or a zone id), the zone it means for the current symbol, and recent picks.", vec![]),
        cmd("get_volume_profile", Session, false, "Rows, POC, value area high / low of a volume profile indicator on the chart. Fixed period: the latest profiles; visible range: the bars between from and to (default: the last 150 bars).", vec![req("id", "string", "Volume profile indicator id or name"), opt("count", "integer", "Fixed period: how many of the latest profiles (default 1)"), opt("from", "string", "Visible range: ISO date"), opt("to", "string", "Visible range: ISO date"), opt("rows", "boolean", "Include every row's up / down volume (default true)")]),
        cmd("get_zoom", Session, false, &mac_or("Chart zoom as candle width (points per bar, anchored to the latest bar), saved per chart and the same on every timeframe. Null means the default (150 bars across on a Mac).", "Chart zoom as candle width (points per bar, anchored to the latest bar), saved per chart and the same on every timeframe. Null means the default (150 bars across)."), vec![opt("chart", "integer", "Chart number in the window's grid (default: the active one)")]),
        cmd("list_chart_types", Session, false, "Chart types and drawing tools available.", vec![]),
        cmd("list_screen_fields", Data, false, "The fields a screen can filter and sort on, by group (price & volume, fundamentals, technicals, descriptive), with each one's unit and choices.", vec![]),
        cmd("list_screens", Data, false, "The stock screener's screens: the saved ones and the built-in ones (top gainers, unusual volume, momentum leaders…), each with its universe, filters and sort, and the universes a screen can run on.", vec![]),
        cmd("list_flags", Session, false, "The flag colors (built in and added) and every flagged symbol with its color.", vec![]),
        cmd("list_drawings", Session, false, "Drawings on a symbol's chart.", vec![opt("symbol", "string", "Defaults to the chart's symbol")]),
        cmd("list_layouts", Session, false, "Saved layouts.", vec![]),
        cmd("list_portfolios", Session, false, "Portfolios: each one's holdings, start date and value, rebalancing, and the symbol it's charted as (PF:NAME; PFGEO:NAME is its geometric-mean index).", vec![]),
        cmd("list_strategy_presets", Data, false, "Ready-made option strategies by group, with what each is for and its legs (offsets in strike steps from the money; target delta when strikes are picked by delta).", vec![]),
        cmd("list_themes", Session, false, "Chart themes: one palette for the chart, volume, moving averages, every indicator, drawings and volume profiles.", vec![]),
        cmd("list_watchlists", Session, false, "All watchlists with their sections and symbols.", vec![]),
        cmd("load_layout", Session, true, "Switch to a saved layout.", vec![req("name", "string", "Layout name")]),
        cmd("move_watchlist", Session, true, "Move a watchlist's tab left or right.", vec![req("list", "string", "Name"), req("direction", "string", "left or right").choices(["left", "right"])]),
        cmd("open_panel", Shell, true, "Open a panel for the chart's symbol: financials, curve (futures curve), options, portfolio, screener (the stock screener; 'query' names a screen to run), search, settings; or 'none' to close.", vec![req("panel", "string", "Panel").choices(["financials", "curve", "options", "portfolio", "screener", "search", "settings", "none"]), opt("tab", "string", "Financials tab").choices(["Overview", "Earnings", "Estimates", "Dividends", "Statements"]), opt("query", "string", "Search: text to put in the search field. Screener: a screen's name to run"), opt("symbol", "string", "Open it for this symbol (an open panel switches to it in place; the chart follows)")]),
        cmd("pan_chart", Session, false, "Scroll the live chart sideways: by a number of bars (positive shows older bars, and past the first bar leaves empty space on the left; negative leaves empty space after the latest bar), or back to the latest bar.", vec![opt("bars", "number", "Bars to scroll; positive = back in time"), opt("latest", "boolean", "Back to the latest bar")]),
        cmd("rename_screen", Session, true, "Rename a saved screen.", vec![req("name", "string", "Current name"), req("new_name", "string", "New name")]),
        cmd("remove_compare", Session, true, "Remove a compare symbol, or all with 'all': true.", vec![opt("symbol", "string", "Symbol"), opt("all", "boolean", "Remove all")]),
        cmd("remove_flag_color", Session, true, "Remove an added flag color; symbols flagged with it lose their flag.", vec![req("color", "string", "#RRGGBB")]),
        cmd("remove_drawing", Session, true, "Remove a drawing by id, or all drawings on the chart with 'all': true.", vec![opt("id", "string", "Drawing id"), opt("all", "boolean", "Clear the chart's drawings")]),
        cmd("remove_section", Session, true, "Remove a section header (its symbols stay), or with 'with_symbols': true remove its symbols too.", vec![req("name", "string", "Section"), opt("with_symbols", "boolean", "Also remove its symbols"), opt("list", "string", "Watchlist")]),
        cmd("rename_layout", Session, true, "Rename a saved layout.", vec![req("name", "string", "Current name"), req("new_name", "string", "New name")]),
        cmd("rename_section", Session, true, "Rename a section.", vec![req("name", "string", "Section"), req("new_name", "string", "New name"), opt("list", "string", "Watchlist")]),
        cmd("reset_to_defaults", Session, true, "Reset chart options, indicators, moving averages, timeframe and preferences to the shipped defaults (watchlists, drawings and layouts are kept).", vec![]),
        cmd("save_layout", Session, true, "Save the current chart setup: with 'name', as a new layout (or overwrite that name); without, update the current layout.", vec![opt("name", "string", "Layout name"), opt("include_symbol", "boolean", "Also save the symbol and compares")]),
        cmd("screenshot", Shell, false, "PNG of the app window (chart, indicators, watchlist), or of the open panel (options, financials, curve).", vec![]),
        cmd("select_chart", Shell, true, "Make a chart of the grid the active one (the one other tools change). Charts are numbered left to right, top to bottom, from 1.", vec![req("chart", "integer", "Chart number"), opt("window", "integer", "Window number")]),
        cmd("set_appearance", Session, true, "Set light / dark: mode system (follow the system's light and dark mode), light or dark; and the theme used in light mode and in dark mode.", vec![opt("mode", "string", "Match system, always light or always dark").choices(["system", "light", "dark"]), opt("light_theme", "string", "Theme for light mode (a light theme)").choices(theme::builtin().iter().filter(|t| !t.dark).map(|t| t.id.clone())), opt("dark_theme", "string", "Theme for dark mode (a dark theme)").choices(theme::builtin().iter().filter(|t| t.dark).map(|t| t.id.clone()))]),
        cmd("set_chart_sync", Shell, true, "What the charts of a window share: symbol, timeframe, crosshair, time range.", vec![opt("symbol", "boolean", "Same symbol"), opt("timeframe", "boolean", "Same timeframe"), opt("crosshair", "boolean", "Crosshair"), opt("time", "boolean", "Scroll and zoom together"), opt("window", "integer", "Window number")]),
        cmd("set_grid", Shell, true, "How many charts a window shows. Either rows and columns (up to 32 charts), or 'groups': charts per row, e.g. [1,2] = one on top, two below; with 'columns': true the groups are columns, e.g. [1,2] = one big left, two stacked right.", vec![opt("rows", "integer", "Rows"), opt("cols", "integer", "Columns"), opt("groups", "array", "Charts per row (or column)").items("integer"), opt("columns", "boolean", "Groups are columns"), opt("window", "integer", "Window number (default: the active one)")]),
        cmd("set_magnet_mode", Session, true, &mac_or("Magnet mode for drawing: points snap to the nearest high, low, open or close of the bar (on the Mac, holding ⌘ flips it while held).", "Magnet mode for drawing: points snap to the nearest high, low, open or close of the bar."), vec![req("on", "boolean", "On or off")]),
        cmd("set_moving_averages", Session, true, "Replace the moving averages: list of {kind: SMA|EMA|WMA|HMA|VWMA|SMMA|DEMA|TEMA, length, color, source (close, open, high, low, hl2, hlc3, ohlc4), offset (bars, + right), width (pt), dashed, visible}. Empty list removes all. 'reset': 'mine' (your saved set, else shipped) or 'shipped'. 'save_as_default' saves the resulting set as yours for new charts.", vec![opt("averages", "array", "Moving Averages").items("object"), opt("reset", "string", "Back to your saved set ('mine') or the shipped one ('shipped', also forgets yours)").choices(["mine", "shipped"]), opt("save_as_default", "boolean", "Save the set as your default")]),
        cmd("set_preferences", Session, true, "App preferences: flash prices on ticks, starred timeframes, futures names in the watchlist.", vec![opt("flash_ticks", "boolean", "Flash watchlist/top-bar prices green or red on each tick"), opt("favorite_timeframes", "array", "Timeframes shown in the top bar").items("string"), opt("show_futures_names", "boolean", "Name line under futures symbols in the watchlist"), opt("drawing_tools_folded", "boolean", "Fold the drawing-tools strip to one button"), opt("legend_folded", "boolean", "Fold the chart legend's indicator rows to a count"), opt("extended_hours_color", "string", "Pre/post-market and overnight shading color as hex, or 'theme' for the theme's warm gray"), opt("extended_hours_opacity", "number", "Pre/post-market shading opacity in percent (0–40)"), opt("overnight_opacity", "number", "Overnight (8 PM–4 AM ET) shading opacity in percent, same color (0–40; 0 turns it off)")]),
        cmd("set_price_scale", Session, true, "Stretch or squeeze the price axis, as dragging it does. auto: true fits prices again (like double-clicking the axis). stretch (0.05-20; >1 squeezes candles, <1 stretches them) and shift turn auto off. With indicator (an id from list_panes) it sets that pane's stretch instead (1 = fitted).", vec![opt("auto", "boolean", "Fit prices automatically"), opt("stretch", "number", "Range height / fitted height"), opt("shift", "number", "Middle shift, fraction of the fitted height (up is positive)"), opt("indicator", "string", "Indicator pane id"), opt("chart", "integer", "Chart number (default: the active one)")]),
        cmd("set_sync_enabled", Session, true, "Turn sync of watchlists, layouts, strategies and settings through the shared folder on or off (default off). Only the person chooses the folder, in Settings (on the Mac it is iCloud Drive/Chartizer until they do). The first sync merges this device's files with the folder's; nothing is dropped.", vec![req("enabled", "boolean", "On or off")]),
        cmd("set_theme", Session, true, "Pick a chart theme family (each has a light and a dark variant, used by light / dark mode), or with variant only its light or dark one (a variant id such as paper-dark also works) to mix families (see set_appearance). Under always light / dark, a theme of the other kind switches the mode. Colors picked by hand stay; reset_colors puts every color back to the theme's.", vec![opt("theme", "string", "A family (both its light and dark variants), or one variant's id").choices(theme_choices()), opt("variant", "string", "Only this variant of the family (light or dark)").choices(["light", "dark"]), opt("reset_colors", "boolean", "Drop hand-picked candle, moving average and indicator colors")]),
        cmd("set_time_zone", Session, true, &mac_or("Set the chart's time zone: exchange (the symbol's exchange; crypto in UTC), utc, local (this Mac's) or any IANA zone id such as Europe/London. Daily and longer bars keep their session's date.", "Set the chart's time zone: exchange (the symbol's exchange; crypto in UTC), utc, local (this computer's) or any IANA zone id such as Europe/London. Daily and longer bars keep their session's date."), vec![opt("zone", "string", "exchange, utc, local or an IANA zone id (America/Chicago, Asia/Tokyo…)"), opt("show_local", "boolean", "Also show this device's zone in a second row on the time axis and crosshair (intraday; default on)")]),
        cmd("set_toggles", Session, true, "Scale and session switches; pass only those to change.", vec![opt("log", "boolean", "Log scale"), opt("percent", "boolean", "Percent scale"), opt("invert", "boolean", "Inverted scale"), opt("auto", "boolean", "Auto-fit the price scale"), opt("eth", "boolean", "Show extended hours (US stocks)"), opt("locked", "boolean", "Lock drawings")]),
        cmd("run_screen", Data, false, "Run a stock screen and get the matches as a table (symbol, name, price, change, volume, market cap and every field filtered or sorted on). Give a saved or built-in screen's name, or describe one with universe / filters / sort. To chart a match use set_symbol; to keep the matches use create_watchlist or watchlist_add.", all([vec![opt("name", "string", "A saved or built-in screen (instead of filters)")], screen_options(), vec![opt("limit", "integer", "Most rows to return (default 100, at most 500)")]])),
        cmd("save_screen", Session, true, "Save a screen under a name (a saved screen of that name is replaced). It appears in the Screener window.", all([vec![req("name", "string", "Screen name")], screen_options()])),
        cmd("set_zoom", Session, true, "Set the chart zoom as candle width in points per bar (0.2 to 80; 6 is about 150 bars on a wide chart). It holds when the timeframe changes. reset: back to the default.", vec![opt("width", "number", "Points per bar"), opt("reset", "boolean", "Forget the saved zoom"), opt("right_margin", "integer", "Empty bars between the last candle and the price axis (0–50, default 6), on every chart"), opt("chart", "integer", "Chart number (default: the active one)")]),
        cmd("sync_now", Data, true, "Sync with the folder now (when sync is on). Returns what moved.", vec![]),
        cmd("sync_status", Session, false, "Settings sync: on or off, the folder, last sync, what changed last, errors, and the files that sync.", vec![]),
        cmd("unflag_all", Session, true, "Remove every symbol's flag.", vec![]),
        cmd("undo", Session, true, "Undo the last change made by an AI agent.", vec![]),
        cmd("update_indicator", Session, true, "Change an indicator's parameters, color or visibility.", all([vec![req("id", "string", "Indicator id (or its name)"), opt("params", "object", "Parameter values by name"), opt("color", "string", "Hex color"), opt("visible", "boolean", "Show or hide"), opt("reset", "string", "Back to 'mine' (your saved default for this indicator, else shipped) or 'shipped' (also forgets your saved default)").choices(["mine", "shipped"]), opt("source", "string", "Price source, for indicators that take one").choices(chartizer_core::indicators::PriceSource::ALL.iter().map(|s| s.name())), opt("ma_type", "string", "Moving average it's built on (Bollinger, envelope, Keltner, MACD)").choices(chartizer_core::indicators::MaKind::ALL.iter().map(|k| k.name())), opt("offset", "integer", "Bars to shift the lines (overlays such as Bollinger, Keltner, Donchian, the averages)"), opt("precision", "string", "Decimals in the legend and axis: 0–8 or 'auto'"), opt("lines", "object", "Per output line, by name: {color, width, dashed, visible}"), opt("levels", "array", "Guide levels, e.g. [20, 50, 80]").items("number"), opt("show_levels", "boolean", "Show the guide levels"), opt("level_fill", "boolean", "Shade between the outer levels"), opt("save_as_default", "boolean", "Save this indicator's settings as your default for new ones")], indicator_options()])),
        cmd("update_portfolio", Session, true, "Change a portfolio: rename, replace its holdings, start, starting value, currency, rebalancing or dividends.", all([vec![req("name", "string", "Portfolio name or symbol"), opt("new_name", "string", "New name")], portfolio_options()])),
        cmd("update_theme", Session, true, &format!("Change a custom theme: rename it, set colors in either variant, monospaced labels. Charts using it update at once. {}", color_keys_doc()), vec![req("theme", "string", "Custom theme id or name"), opt("name", "string", "New name"), opt("light", "object", "Colors for the light variant, {key: hex}"), opt("dark", "object", "Colors for the dark variant, {key: hex}"), opt("monospaced", "boolean", "Monospaced numbers and labels")]),
        cmd("watchlist_add", Session, true, "Add a symbol to a watchlist, optionally into a section.", vec![req("symbol", "string", "Symbol or formula"), opt("section", "string", "Section name"), opt("after", "string", "Put it right below this symbol instead"), opt("list", "string", "Watchlist (default: the one shown)")]),
        cmd("watchlist_move_symbol", Session, true, "Move a symbol to another section (or the end of the list without a section).", vec![req("symbol", "string", "Symbol"), opt("section", "string", "Section name"), opt("list", "string", "Watchlist")]),
        cmd("watchlist_set_contract", Session, true, "Switch a future's watchlist row to another contract, in place (GC1! to GC2! or GCG27; see list_contracts). The chart keeps its symbol: set_symbol changes it.", vec![req("symbol", "string", "The row's symbol"), req("contract", "string", "One of list_contracts' symbols"), opt("list", "string", "Watchlist")]),
        cmd("watchlist_remove", Session, true, "Remove a symbol from a watchlist.", vec![req("symbol", "string", "Symbol"), opt("list", "string", "Watchlist")]),
    ]
}
