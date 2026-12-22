//! The words the apps' own controls show (labels, tooltips, prompts, empty states), once for every app: the Mac's are
//! the reference. Longer screens have a module of their own that gives rows with their words (settings_ui.rs,
//! study_ui.rs, fin_view.rs, options_view.rs, …); this table holds the rest. Labels, menus and headers are in Title
//! Case; tooltips, prompts and sentences in sentence case.
//!
//! `{cmd}` in a text is the platform's command key with its joiner ("⌘", "Ctrl+"), `{shift}` its shift key.

use serde_json::{json, Map, Value};

const TABLE: &[(&str, &str)] = &[
    // Indicator settings
    ("color", "Color"),
    ("width", "Width"),
    ("dashed", "Dashed"),
    ("shown", "Shown"),
    ("removeIndicator", "Remove Indicator"),
    ("noIndicators", "No indicators on the chart. Add them from the Indicators menu; their inputs, colors and sources are set here."),
    ("indicators", "Indicators"),
    ("movingAverages", "Moving Averages"),
    ("chartSettings", "Chart Settings"),
    ("theme", "Theme"),
    ("done", "Done"),
    ("notADate", "Not a date: try 1/15/2024, 2024-01-15 or Jan 15 2024"),
    // Everywhere
    ("cancel", "Cancel"),
    ("save", "Save"),
    ("delete", "Delete"),
    ("deleteMore", "Delete…"),
    ("renameMore", "Rename…"),
    ("close", "Close"),
    ("remove", "Remove"),
    ("create", "Create"),
    ("reload", "Reload"),
    ("undo", "Undo"),
    ("redo", "Redo"),
    ("name", "Name"),
    ("settings", "Settings"),
    ("settingsMore", "Settings…"),
    ("more", "More"),
    ("calendar", "Calendar"),
    ("quickDates", "Quick dates"),
    ("typeDate", "Type a date, or pick one from the calendar"),
    ("pickDate", "Pick a date"),
    ("yourFiles", "Your Files"),
    ("resetToDefaults", "Reset to Defaults"),
    ("resetToDefaultsMore", "Reset to Defaults…"),
    ("couldntLoad", "Couldn't load data"),
    // Symbol and search
    ("symbol", "Symbol"),
    ("symbolSearch", "Symbol search"),
    ("symbolSearchHelp", "Symbol search ({cmd}K, or just start typing)"),
    ("searchPrompt", "Ticker, name, or a formula like AAPL/COST or (NVDA+AMD)/2"),
    ("noMatches", "No matches. Enter charts the text as typed (formulas too: AAPL/MSFT)."),
    ("typeASymbol", "Type a symbol to start"),
    ("compare", "Compare"),
    ("compareSymbol", "Compare Symbol"),
    ("removeCompare", "Remove {name} from the comparison"),
    ("compareHelp", "Compare with other symbols or formulas ({shift}{cmd}K)"),
    ("comparePrompt", "Symbol or formula, e.g. QQQ or AAPL/MSFT"),
    ("compareRefused", "{name} is already on the chart."),
    ("compareAbout", "Drawn in % from the first visible bar. Formulas take + − × ÷ and parentheses."),
    ("removeAll", "Remove All"),
    ("switchContract", "Switch contract"),
    ("switchContractHelp", "Switch contract: front month, next month or a dated contract"),
    ("symbolOrFormula", "Symbol or Formula"),
    ("compareWithChart", "Compare with Current Chart"),
    ("addToTheWatchlist", "Add to the watchlist"),
    ("switchSymbol", "Switch to another symbol"),
    ("inYourWatchlists", "In your watchlists: {name}"),
    ("formulaHint", "Formula: press Return to chart it. Any tickers with + − × ÷ and parentheses work."),
    ("chartFormula", "Chart the Formula {name}"),
    ("pickToCompare", "Pick a symbol to compare with {name}"),
    ("switchPrompt", "Ticker or company"),
    // Watchlist
    ("watchlist", "Watchlist"),
    ("watchlists", "Watchlists"),
    ("noSymbolsYet", "No Symbols Yet"),
    ("emptyList", "Search for a symbol (or just start typing), then add it to {name}."),
    ("emptyListAndroid", "Tap + to add a symbol to {name}."),
    ("emptyListPhone", "Find a symbol in Search, then add it to {name}."),
    ("addSymbol", "Add Symbol"),
    ("addToWatchlist", "Add to Watchlist"),
    ("atTheEnd", "At the End"),
    ("newSection", "New Section"),
    ("renameSection", "Rename Section"),
    ("newWatchlist", "New Watchlist"),
    ("renameWatchlist", "Rename Watchlist"),
    ("last", "Last"),
    ("changePercent", "Chg%"),
    ("columnHelp", "Drag to resize · double-click to reset"),
    ("rowHelp", "Click to open · drag to reorder · right-click for more"),
    ("showHideWatchlist", "Show or hide the watchlist"),
    ("collapseSection", "Collapse section"),
    ("expandSection", "Expand section"),
    // Flags
    ("flagged", "Flagged"),
    ("flagKey", "Flag or Unflag the Selected Symbol"),
    ("searchCompareKey", "In search: compare with the selected result"),
    ("searchAddKey", "In search: add the selected result to the watchlist"),
    ("nextSymbol", "Chart the next symbol"),
    ("previousSymbol", "Chart the previous symbol"),
    ("removeRowKey", "Remove the selected symbol"),
    ("ok", "OK"),
    ("dateHint", "date"),
    ("dateTimeHint", "date and time"),
    ("flagColors", "Flag Colors"),
    ("newColor", "New Color"),
    ("addColor", "Add Color"),
    ("flagResetHelp", "Back to the seven built-in colors; flags in an added color are removed"),
    ("flagRemoveHelp", "Remove this color and its flags"),
    ("flagFailed", "Couldn't change the flag"),
    // Timeframes
    ("timeframes", "Timeframes"),
    ("allTimeframes", "All timeframes"),
    ("allTimeframesHelp", "All timeframes (star one to pin it to the bar)"),
    ("chartAt", "{name} chart"),
    ("ownTimeframe", "This chart has its own timeframe. Click to use the shared timeframe ({name})."),
    ("useSharedTimeframe", "Use Shared Timeframe ({name})"),
    ("addTimeframe", "Add Timeframe"),
    ("addTimeframeHelp", "Add this timeframe to the list"),
    ("removeTimeframe", "Remove this timeframe"),
    ("addToFavorites", "Add to favorites"),
    ("removeFromFavorites", "Remove from favorites"),
    ("timeframeCount", "Count"),
    ("timeframeCountHelp", "How many of the unit one bar spans"),
    ("timeframeUnit", "Unit"),
    ("timeframesFailed", "Couldn't change the timeframes"),
    // Chart type, scale and tools
    ("chartType", "Chart Type"),
    ("chartStyleSettings", "Chart style settings"),
    ("drawingTools", "Drawing tools"),
    ("showDrawingTools", "Show drawing tools"),
    ("hideDrawingTools", "Hide drawing tools"),
    ("moreDrawingTools", "More drawing tools"),
    ("cursor", "Cursor"),
    ("drawingColor", "Drawing color"),
    ("lockChart", "Lock chart in place"),
    ("unlockChart", "Unlock chart"),
    ("unlockChartHelp", "Unlock chart (allow moving, zooming and drawing)"),
    ("removeDrawings", "Remove all drawings on this symbol"),
    ("deleteDrawing", "Delete Drawing"),
    ("deleteDrawingHelp", "Delete drawing (Delete)"),
    ("magnet", "Magnet"),
    ("magnetHelpMac", "Magnet mode (hold ⌘): points snap to high, low, open or close"),
    ("magnetOnHelpMac", "Magnet mode is on: points snap to high, low, open or close (hold ⌘ to place freely)"),
    ("magnetHelp", "Magnet: snap points to the nearest high, low, open or close"),
    ("scaleExtended", "Extended trading hours: pre-market and after-hours on intraday stock charts"),
    ("scaleLog", "Logarithmic price scale"),
    ("scaleInvert", "Invert the chart"),
    ("scalePercent", "Percentage price scale (great for comparing)"),
    ("scaleAuto", "Auto-fit the price scale to the visible bars. Dragging the chart up or down or the price axis turns it off."),
    ("timeZone", "Time Zone"),
    ("zoneTip", "Time zone: {name}"),
    ("alsoMyZone", "Also Show My Time Zone"),
    ("zonesNote", "Times on the axis and crosshair, for intraday charts. With your own zone on, a second row shows the same times where you are. Daily and longer bars keep their session's date; extended-hours shading follows the exchange."),
    ("searchZones", "Search zones, cities or UTC+9"),
    ("deselect", "Deselect"),
    // Indicators
    ("indicatorsHelp", "Indicators ({cmd}/)"),
    ("searchIndicators", "Search indicators"),
    ("indicatorSettingsHelp", "Indicator and moving average settings"),
    // Layouts and windows
    ("layout", "Layout"),
    ("savedLayouts", "Saved layouts: indicators, chart type, timeframe and options"),
    ("changedSinceSaved", "Changed since saved"),
    ("saveLayoutAs", "Save Layout As"),
    ("renameLayout", "Rename Layout"),
    ("chartsInWindow", "Charts in This Window"),
    ("newTab", "New Tab"),
    ("newWindow", "New Window"),
    ("keyboardShortcuts", "Keyboard Shortcuts"),
    // Panels
    ("screener", "Screener"),
    ("screenerHelp", "Stock screener: filter US stocks, ETFs or a watchlist on price, volume, fundamentals and technicals ({shift}{cmd}S)"),
    ("screenerFailed", "The screen couldn't be run. Check the connection and try again."),
    ("screenerActions", "Save, rename, delete, reset"),
    ("newScreen", "New Screen"),
    ("options", "Options"),
    ("optionsHelp", "Options chain and strategy builder ({cmd}O)"),
    ("financials", "Financials"),
    ("financialsHelp", "Earnings, revenue, P/E ({cmd}E)"),
    ("curve", "Curve"),
    ("futuresCurve", "Futures Curve"),
    ("curveHelp", "Futures curve: every contract month, vs 1W / 1M / 3M / 1Y ago"),
    ("curveLoading", "Loading contracts…"),
    ("curveEmpty", "No contract prices available for this curve right now."),
    ("curveNone", "No futures curve for this symbol."),
    ("today", "Today"),
    ("settingsHelp", "Settings ({cmd},)"),
    ("reloadUpdated", "Reload · updated {name}"),
    ("reloadHelp", "Reload the chart ({cmd}R)"),
    // Portfolios
    ("portfolio", "Portfolio"),
    ("portfolios", "Portfolios"),
    ("portfoliosHelp", "Portfolios: chart a basket of holdings from a start date"),
    ("newPortfolio", "New Portfolio"),
    ("newPortfolioHelp", "New portfolio from a watchlist (its symbols, equally weighted) or a sector basket (weighted by market cap)"),
    ("sectorBaskets", "Sector Baskets"),
    ("holdings", "Holdings"),
    ("addHolding", "Add Holding"),
    ("removeHolding", "Remove this holding"),
    ("sideLong", "Long"),
    ("sideShort", "Short"),
    ("startDate", "Bought On"),
    ("startingValue", "Starting Value"),
    ("rebalance", "Rebalance"),
    ("baseCurrency", "Base Currency"),
    ("automatic", "Automatic"),
    ("reinvest", "Dividends (Total Return)"),
    ("reinvestHelp", "Paid into cash on the ex-date (shorts owe them)"),
    ("portfolioValue", "Value"),
    ("duplicate", "Duplicate"),
    ("portfoliosNote", if cfg!(any(target_os = "ios", target_os = "android")) { "Tap a portfolio to chart it; the pencil edits it. New ones can start from a watchlist or a sector basket. Saved portfolios are also in the Portfolios watchlist." } else { "Click a portfolio to chart it; the pencil edits it. New ones can start from a watchlist or a sector basket. Saved portfolios are also in the Portfolios watchlist." }),
    ("savedPortfolios", "Saved Portfolios"),
    ("holdingsNote", "Weights are percent of the starting value; what's left is cash. A short's proceeds are held as cash. Holdings in other currencies are converted to the base currency at each bar's FX rate; each holding's currency comes from its quotes (change it in its menu)."),
    ("compareGeo", "Compare with Its Geometric-Mean Index"),
    ("showNetVolume", "Show Net Dollar Volume"),
    ("openChartNote", "Open Chart saves the portfolio and shows it on the chart. Its value is buy-and-hold from the start: shares are fixed at the first bar's open and the weights drift (or reset when rebalancing). Candle highs and lows are bounds: every holding at its extreme at once."),
    ("currencySet", "Set by hand. Choose Automatic to use what its quotes say."),
    ("currencyFrom", "Priced in {name} (from its quotes). Click to set it by hand."),
    // Menus and prompts of the lists, layouts and portfolios
    ("search", "Search"),
    ("rename", "Rename"),
    ("layoutName", "Layout name"),
    ("watchlistName", "Watchlist name"),
    ("sectionName", "Section name"),
    ("openChart", "Open Chart"),
    ("symbolSearchMore", "Symbol Search…"),
    ("compareSymbolMore", "Compare Symbol…"),
    ("newPortfolioMore", "New Portfolio…"),
    ("addSymbolMore", "Add Symbol…"),
    ("addSectionMore", "Add Section…"),
    ("newWatchlistMore", "New Watchlist…"),
    ("renameListMore", "Rename Watchlist…"),
    ("listsAndSections", "Lists and sections"),
    ("sectionOptions", "Section options"),
    ("flag", "Flag"),
    ("unflag", "Unflag"),
    ("saveLayout", "Save Layout"),
    ("appearance", "Appearance"),
    ("newDraft", "New"),
    ("edited", "Edited"),
    ("revert", "Revert"),
    ("revertChanges", "Revert Changes"),
    ("saveChanges", "Save Changes"),
    ("edit", "Edit"),
    ("newFromWatchlist", "New from Watchlist"),
    ("weight", "Weight"),
    ("side", "Side"),
    ("currency", "Currency"),
    // Data sources
    ("dataSource", "Data Source"),
    ("feedAbout", "Where the prices come from. Pick an exchange, spot or perpetual; Default joins older daily history from the exchange that goes back furthest."),
    ("feedLoading", "Loading the exchanges' markets…"),
    ("connect", "Connect"),
    ("connected", "Connected."),
    ("reconnect", "Reconnect"),
    ("reconnectHelp", "Open Settings → Data Sources to reconnect"),
    // With a name in them (`named`)
    ("removeNamed", "Remove {name}"),
    ("removeFlagNamed", "Remove {name} and its flags"),
    ("deleteNamed", "Delete “{name}”?"),
    ("showNamed", "Show {name}"),
    ("hideNamed", "Hide {name}"),
    ("addToNamed", "Add to {name}"),
    ("alreadyIn", "Already in {name}"),
    ("notIntoPortfolios", "Portfolios holds only your portfolios. Pick another watchlist to add this symbol to."),
    ("endOfList", "End of List"),
    ("otherWatchlist", "Other Watchlist"),
    ("unflagAll", "Unflag All"),
    ("allZones", "All Time Zones"),
    ("matches", "Matches"),
    ("recentZones", "Recent"),
    ("now", "Now"),
    ("startWeight", "Start"),
    ("pnl", "P&L"),
    ("deletePortfolioNote", "Charts and watchlists that show it lose it."),
    ("loading", "loading…"),
    ("defaultLayout", "Default"),
    ("changedByAgent", "Changed by AI agent: {name}"),
    ("noWindowN", "No window {n}; there are {m}"),
    ("noChartN", "No chart {n}; the window has {m}"),
    ("inNamed", "In {name}"),
    ("sortBy", "Sort by {name}"),
    ("dataSourceNamed", "Data source: {name}"),
    ("noDataFor", "No data for {name}"),
    ("chartsAs", "Charts as {name}"),
    ("chartNamed", "Chart {name}"),
    ("editNamed", "Edit {name}"),
    ("editingNamed", "Editing {name}"),
    ("newNamed", "New: {name}"),
    ("addSymbolTo", "Add {symbol} to {name}"),
    ("geoIndex", "geometric index {name}"),
    ("timeframesNow", "All timeframes · now {name}"),
    ("noData", "No data"),
    ("nothingToUndo", "Nothing to undo"),
    ("nothingToRedo", "Nothing to redo"),
    ("mainMenu", "Main menu"),
    ("chartMenu", "Chart menu"),
    ("back", "Back"),
    ("open", "Open"),
    ("selected", "Selected"),
    ("hue", "Hue"),
    ("saturation", "Saturation"),
    ("brightness", "Brightness"),
    ("hex", "Hex"),
    ("phoneSettingsNote", "Settings, watchlists and layouts are saved on this device. AI control (MCP) is in the desktop apps only."),
    ("badAnswer", "Unexpected response"),
    ("syncIsOff", "Sync is off (set_sync_enabled)"),
    ("noWindowToOpenFrom", "No window to open from"),
    ("lastWindow", "The last window stays open"),
    ("windowNotOpen", "That window isn't open"),
    ("noChartForCard", "No chart to show the card on: open a chart with earnings or dividends"),
    ("dialogOpen", "Another dialog is open: open_panel none closes it"),
    ("cantRead", "Can't read {name}"),
    ("cantWrite", "Can't write {name}"),
    ("theFile", "the file"),
    ("syncFolder", "the sync folder"),
    ("cantMerge", "The files can't be merged"),
    ("searching", "Searching…"),
    ("searchKeysMac", "Return: open · ⌘Return: compare · ⌥Return: add to watchlist · Esc: close"),
    ("searchKeysCompare", "Return: compare · ⌥Return: add to watchlist · Esc: close"),
    ("searchKeys", "Enter opens the selected one · ↑↓ to move"),
    ("add", "Add"),
    ("addColorHelp", "Add this color to the flag colors"),
    ("newColorHex", "New color (#RRGGBB)"),
    ("screenBuiltinRename", "Save the screen first: built-in screens keep their names"),
    ("screenBuiltinDelete", "Built-in screens can't be deleted"),
    ("closeUntilSignIn", "Close until this broker ends a later sign-in (Settings → Data Sources still has Reconnect)"),
    // Keyboard shortcuts
    ("general", "General"),
    ("chart", "Chart"),
    ("panels", "Panels"),
    ("searchKey", "Symbol search (or start typing on the chart)"),
    ("saveTheLayout", "Save the layout"),
    ("stopDrawing", "Stop drawing, clear the selection"),
    ("deleteSelected", "Delete the selected drawing or series"),
    // Layers
    ("movingAverage", "Moving average"),
    ("arrangeAll", "Arrange All (Front to Back)"),
    ("resetOrder", "Reset Order"),
    // AI control
    ("noAnswer", "No answer"),
    ("appNotReady", "App not ready"),
    ("badRequest", "Bad request"),
    ("noWindowToCapture", "No window to capture"),
    ("timedOut", "Timed out"),
    ("failed", "Failed"),
];

/// A feature's own table with the words it shares with this one (`shared`: its key, then this table's), by its keys.
pub fn with_shared(own: &[(&str, &str)], shared: &[(&str, &str)]) -> serde_json::Map<String, serde_json::Value> {
    own.iter().map(|(k, t)| (*k, *t)).chain(shared.iter().map(|(k, of)| (*k, w(of)))).map(|(k, t)| (k.to_string(), serde_json::json!(t))).collect()
}

/// The text for `key`, for the shells written in Rust; an unknown key shows itself (and fails the test below).
pub fn w(key: &str) -> &'static str {
    TABLE.iter().find(|(k, _)| *k == key).map(|(_, t)| *t).unwrap_or_else(|| {
        debug_assert!(false, "no words for {key}");
        ""
    })
}

/// A text with {name} filled in.
pub fn named(key: &str, name: &str) -> String {
    w(key).replace("{name}", name)
}

/// A text with two numbers in it, `{n}` and `{m}`.
pub fn counted(key: &str, n: impl std::fmt::Display, m: impl std::fmt::Display) -> String {
    w(key).replace("{n}", &n.to_string()).replace("{m}", &m.to_string())
}

/// The notice after an agent's change, shown with Undo: its text, and for how many seconds.
pub fn agent_note(command: &str) -> Value {
    json!({"text": named("changedByAgent", &command.replace('_', " ")), "seconds": 6})
}

/// Every text with the platform's keys in place, for the shells that ask once and keep them.
pub fn all(platform: &str) -> Value {
    Value::Object(TABLE.iter().map(|(k, t)| (k.to_string(), Value::String(keyed(t, platform)))).collect::<Map<_, _>>())
}

/// `{cmd}` and `{shift}` as `platform` writes them.
pub fn keyed(t: &str, platform: &str) -> String {
    let apple = matches!(platform, "mac" | "ios");
    t.replace("{cmd}", if apple { "⌘" } else { "Ctrl+" }).replace("{shift}", if apple { "⇧" } else { "Shift+" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_texts_plain() {
        let mut seen = std::collections::HashSet::new();
        for (k, t) in TABLE {
            assert!(seen.insert(k), "{k} twice");
            assert!(!t.is_empty() && !t.contains('—') && t.trim() == *t, "{k}: {t}");
        }
        assert_eq!(all("mac")["color"], "Color");
        assert_eq!(keyed("Reload ({cmd}R)", "linux"), "Reload (Ctrl+R)");
        assert_eq!(keyed("Redo ({shift}{cmd}Z)", "mac"), "Redo (⇧⌘Z)");
    }
}
