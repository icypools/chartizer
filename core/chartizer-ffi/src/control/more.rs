//! The commands on settings, data sources, options, screens, files and the edit history. The `swift_parity` test
//! compares the registry with core/chartizer-ffi/tests/fixtures/swift-tools.json (recorded by ControlToolsTests).
//!
//! What they keep beside the chart:
//! - prefs.json (`state.prefsFile`, else `<localDir>/prefs.json`, else memory): the visual order (`chart.layers`),
//!   collapsed watchlist sections, the options chain's columns and strikes, crypto and index feed choices, the brokers'
//!   order and on / off. The new text comes back as `changes.prefsFile` (also written to `<localDir>` when the shell
//!   didn't pass the text).
//! - strategies.json (`state.strategies`, `changes.strategies`): saved option strategies.
//! - The options builder's strategy: the Options window's own desk (options_call.rs; `state.desk` names the window's).
//!   `changes.options` says it, the chain's settings or the saved list changed, `changes.panel` that it should be open.
//!
//! Window and tab commands are the shell's (`Kind::Shell`): the core defines and validates them (`validate`), each
//! desktop shell answers them.

use super::*;
use chartizer_core::layers as lay;
use chartizer_core::option_chain::{self as oc, OptionChain};
use chartizer_core::options::{LegKind, OptionLeg, OptionModel, OptionStrategy, PayoffView};
use chartizer_core::options_desk::{Loaded, OptionsDesk};
use chartizer_core::options_view as ov;
use crate::options_call::{load_chain, load_desk, load_future, with_desk};
use std::path::PathBuf;

/// The 46 commands, as the Swift list has them (generated from the fixture; keep in step with it).
#[rustfmt::skip]
pub(super) fn registry_more() -> Vec<Command> {
    use Kind::*;
    vec![
        cmd("add_option_leg", Data, true, "Add a leg to the current strategy (buys at the ask, sells at the bid when the chain has it; otherwise priced from iv).", vec![req("type", "string", "call, put or shares"), opt("quantity", "integer", "+ buy, − sell (default 1)"), opt("strike", "number", "Strike (shares: entry price)"), opt("expiry", "string", "YYYY-MM-DD"), opt("price", "number", "Fill price override"), opt("iv", "number", "Volatility override")]),
        cmd("apply_preset", Data, true, "Build a ready-made strategy (see list_strategy_presets) around the money of the chart's symbol, or symbol. Same as build_strategy with preset.", vec![req("preset", "string", "Preset name, e.g. 'Iron Condor', 'Jade Lizard'"), opt("symbol", "string", "Symbol"), opt("expiry", "string", "YYYY-MM-DD (default: nearest)"), opt("width", "integer", "Strike steps between legs; above 1 skips delta picking"), opt("open", "boolean", "Show the Options panel (default true)")]),
        cmd("build_strategy", Data, true, "Set the strategy in the options builder: a preset around the money (long call, bull call spread, iron condor, straddle, calendar…) or explicit legs. Returns the payoff analysis. Opens the Options panel unless open is false.", vec![opt("symbol", "string", "Symbol (default: the chart's)"), opt("preset", "string", "Preset").choices(preset_names()), opt("expiry", "string", "YYYY-MM-DD for the preset (default: nearest)"), opt("width", "integer", "Strike steps between preset legs (default 1)"), opt("legs", "array", "Legs: {type: call|put|shares, quantity (+ buy, − sell), strike, expiry YYYY-MM-DD, price?, iv?}").items("object"), opt("open", "boolean", "Show the Options panel (default true)")]),
        cmd("clear_pane_interval", Shell, true, "Put a chart back on the window's shared timeframe (without 'chart': every chart).", vec![opt("chart", "integer", "Chart number"), opt("window", "integer", "Window number")]),
        cmd("close_tab", Shell, true, "Close a tab (by window number); the last one stays.", vec![req("window", "integer", "Window number (see list_tabs)")]),
        cmd("close_window", Shell, true, "Close a window; the last one stays.", vec![req("window", "integer", "Window number")]),
        cmd("collapse_section", Session, true, "Collapse or expand a section in the shown watchlist.", vec![req("name", "string", "Section"), req("collapsed", "boolean", "Collapsed")]),
        cmd("delete_strategy", Data, true, "Delete a saved strategy.", vec![req("name", "string", "Name")]),
        cmd("disconnect_broker", Data, false, "Forget a broker's keys and sign-in on this device (deleted from the Keychain; reconnecting needs the person's keys again). Not undoable.", vec![req("broker", "string", "ibkr, schwab, etrade, tastytrade, tradier, alpaca, public, webull, tradestation or moomoo")]),
        cmd("export_settings", Data, false, "Write watchlists, layouts, strategies and settings to one JSON file (the sync fallback).", vec![req("path", "string", "File to write")]),
        cmd("get_perp_stats", Data, false, "Funding rate (and its period), open interest in USD and mark price of a perpetual (Hyperliquid, OKX), e.g. HYPERLIQUID:BTCUSD.P.", vec![opt("symbol", "string", "Perpetual symbol (default: the chart's)")]),
        cmd("get_portfolio_series", Data, false, "A portfolio's value over time (open, high and low bounds, close), each holding's drifted weight and P&L, cash, rebalance dates, the geometric-mean index alongside, and optionally its net dollar volume.", vec![req("name", "string", "Portfolio name or symbol"), opt("timeframe", "string", "Timeframe (default D)"), opt("count", "integer", "Latest bars (default 30)"), opt("net_volume", "boolean", "Add net / gross dollar volume per bar"), opt("mode", "string", "Net Dollar Volume: net (long − short), gross, or one line per holding").choices(["net", "gross", "holdings"]), opt("all_venues", "boolean", "Net Dollar Volume, crypto: add up every venue (Coinbase, Kraken, Binance, OKX, Hyperliquid)"), opt("perps", "boolean", "Net Dollar Volume, crypto: include perpetuals"), opt("filter_outliers", "boolean", "Net Dollar Volume, crypto: drop a venue's bar whose volume per unit of range is an outlier vs the other venues (wash trading)"), opt("exclude_venues", "array", "Net Dollar Volume, crypto: venues to leave out").items("string")]),
        cmd("get_settings", Session, false, "Every setting in the Settings window by section, with its value, what it means and whether set_setting can change it. Keys and sign-ins are never included.", vec![opt("section", "string", "Only this section").choices(SECTIONS)]),
        cmd("get_visual_order", Session, false, "What's drawn on the price chart, back to front: price, volume, moving averages, overlay indicators, compares, drawings.", vec![]),
        cmd("import_settings", Data, true, "Merge a file from export_settings into this Mac's settings (item by item; nothing here is dropped).", vec![req("path", "string", "File to read")]),
        cmd("list_crypto_feeds", Data, false, "Every market a crypto symbol trades on (spot USD/USDC/USDT and perpetuals on Coinbase, Kraken, Binance, OKX, Hyperliquid), and which one the chart uses.", vec![opt("symbol", "string", "Symbol (default: the chart's)")]),
        cmd("list_data_sources", Data, false, "Brokerage accounts used for stock, ETF and index data (Interactive Brokers, Schwab, E*TRADE, tastytrade, Tradier, Alpaca, Public, Webull, TradeStation, moomoo): their order (the app lists connected brokers first, then the rest, each group in this order), whether each is on and connected, what each offers, and for a symbol which source served its quotes, chart history and options (Yahoo when no broker did), with the chart's source label (source_label: the live quote's source and the session it reports, e.g. \"Yahoo · pre-market\" or \"E*TRADE · after hours · Yahoo history\"; a crypto or index name's market). Each broker's sign_in: connected, needs_reconnect (connected before; the broker ended the sign-in, so Yahoo serves until the person reconnects) or never_connected. Connecting or reconnecting a broker needs the person's own keys and sign-in, in Settings → Data Sources or the app's Reconnect prompt; it can't be done here.", vec![opt("symbol", "string", "Symbol (default: the chart's)")]),
        cmd("list_index_feeds", Data, false, "For a CFD-style index name (NAS100, US100, US500, SPX500, US30, US2000; any broker prefix such as CAPITALCOM:), the markets it can show (Hyperliquid perpetual, CME futures, cash index) with their symbols and freshness, and which one the chart uses.", vec![opt("symbol", "string", "Symbol (default: the chart's)")]),
        cmd("list_panes", Session, false, "The chart's panes top to bottom, the price chart included (id \"price\").", vec![]),
        cmd("list_strategies", Data, false, "Saved strategies.", vec![]),
        cmd("list_tabs", Shell, false, "Windows grouped by tab bar: each group lists its tabs (window numbers, title, active chart) and which tab is showing.", vec![]),
        cmd("list_windows", Shell, false, "Open windows with their chart grids.", vec![]),
        cmd("load_strategy", Data, true, "Load a saved strategy into the builder (and its symbol on the chart).", vec![req("name", "string", "Name")]),
        cmd("move_indicator_pane", Session, true, "Move an indicator's pane up or down, or set its height in points.", vec![req("id", "string", "Indicator id or name"), opt("direction", "string", "up or down").choices(["up", "down"]), opt("height", "number", "Pane height in points (40–600)")]),
        cmd("move_pane", Session, true, "Move a pane (an indicator id or name, or \"price\" for the price chart) to a position in the stack, 0 = top, or one step up/down.", vec![req("id", "string", "Indicator id or name, or price"), opt("index", "integer", "New position, 0 = top"), opt("direction", "string", "up or down").choices(["up", "down"])]),
        cmd("new_tab", Shell, true, "Open a new tab (its own charts, starting with a copy of the active chart) next to a window's tabs.", vec![opt("window", "integer", "Window whose tab bar gets the tab (default: the active one)"), opt("symbol", "string", "Symbol for the new tab")]),
        cmd("new_window", Shell, true, "Open another window (starts with a copy of the active chart).", vec![]),
        cmd("open_settings", Shell, false, "Open the Settings window on a section (general, appearance, chart, data, sync, ai), or close it.", vec![opt("section", "string", "Section to show (default: the last one shown)").choices(SECTIONS), opt("close", "boolean", "Close the Settings window")]),
        cmd("redo_edit", Session, false, "Redo the last undone change (⇧⌘Z).", vec![]),
        cmd("remove_option_leg", Data, true, "Remove a leg (1-based) from the current strategy, or every leg with all.", vec![opt("leg", "integer", "Leg number"), opt("all", "boolean", "Clear the strategy")]),
        cmd("save_strategy", Data, true, "Save the current strategy under a name (strategies.json, on this Mac).", vec![req("name", "string", "Name")]),
        cmd("select_tab", Shell, true, "Show a tab (by window number) and make it the active window.", vec![req("window", "integer", "Window number (see list_tabs)")]),
        cmd("set_crypto_feed", Data, true, "Choose where a crypto symbol's prices come from: a feed from list_crypto_feeds (e.g. HYPERLIQUID:HYPEUSD.P, KRAKEN:BTCUSD), or 'default' (its own exchange, with older daily history joined from the exchange that goes back furthest).", vec![req("feed", "string", "Feed symbol or 'default'"), opt("symbol", "string", "Symbol (default: the chart's)")]),
        cmd("set_data_sources", Data, true, "Change the order brokers are tried in, or switch one on or off. Not connected brokers are skipped.", vec![opt("order", "array", "Brokers first to last (ibkr, schwab, etrade, tastytrade, tradier, alpaca, public, webull, tradestation, moomoo); missing ones go last").items("string"), opt("on", "array", "Brokers to switch on").items("string"), opt("off", "array", "Brokers to switch off").items("string")]),
        cmd("set_index_feed", Data, true, "Choose which market an index name (NAS100, US500 …) shows: 'perp' (Hyperliquid, live, history from late 2025), 'futures' (CME front month: live from a connected broker, else Yahoo 10 min late), 'cash' (the index itself, Yahoo) or 'automatic'.", vec![req("feed", "string", "perp, futures, cash or automatic"), opt("symbol", "string", "Symbol (default: the chart's)")]),
        cmd("set_option_columns", Data, true, &format!("Columns of the options chain, each side (puts mirror calls), saved on this Mac. reset: back to the default (volume, open interest, IV, delta, gamma, theta, vega, bid, ask)."), vec![opt("columns", "array", &format!("Column ids in order: {}", option_column_ids().join(", "))).items("string"), opt("reset", "boolean", "Back to the default columns")]),
        cmd("set_option_strikes", Data, true, "How many strikes the options chain shows: count on each side of the money, or all (every listed strike). Saved on this Mac. reset: ±15.", vec![opt("count", "integer", "Strikes each side, 3–60"), opt("all", "boolean", "Show every listed strike"), opt("reset", "boolean", "Back to the default (±15, not all)")]),
        cmd("set_pane_interval", Shell, true, "Give one chart of the grid its own timeframe; the others keep the shared one.", vec![req("chart", "integer", "Chart number"), req("timeframe", "string", "Timeframe, e.g. 5m, 1h, D, W, 3M"), opt("window", "integer", "Window number")]),
        cmd("set_pane_symbol", Shell, true, "Put a symbol on one chart of the grid without making it the active chart.", vec![req("chart", "integer", "Chart number"), req("symbol", "string", "Symbol, e.g. AAPL, BTCUSD, ES1!"), opt("window", "integer", "Window number")]),
        cmd("set_payoff_range", Data, true, "Zoom the payoff chart: the price range shown (min/max) and optionally the P&L range (pnl_min/pnl_max; left out, it fits the curves). Saved with the strategy. reset: back to the default fit.", vec![opt("min", "number", "Lowest price shown"), opt("max", "number", "Highest price shown"), opt("pnl_min", "number", "Lowest P&L shown (dollars)"), opt("pnl_max", "number", "Highest P&L shown (dollars)"), opt("reset", "boolean", "Back to the default range")]),
        cmd("set_setting", Session, true, "Change one setting by section and key (see get_settings). Undoable with undo.", vec![req("section", "string", "Section").choices(SECTIONS), req("key", "string", "Setting key from get_settings"), req("value", "string", "true/false, a number, a name, or a comma-separated list")]),
        cmd("set_shared_timeframe", Shell, true, "The timeframe every chart of a window follows (charts with their own timeframe keep it).", vec![req("timeframe", "string", "Timeframe"), opt("window", "integer", "Window number")]),
        cmd("set_visual_order", Session, true, "Bring something on the price chart forward or send it back (front / forward / backward / back), set the whole order back to front, or reset to the shipped order.", vec![opt("item", "string", "price, volume, moving_averages, drawings, an indicator id or name, or a compare symbol"), opt("move", "string", "Where to move the item").choices(["front", "forward", "backward", "back"]), opt("order", "array", "Items back to front (those left out keep their place after them)").items("string"), opt("reset", "boolean", "Back to the shipped order")]),
        cmd("show_event_card", Shell, true, "Open the card of an earnings or dividend bubble on the active chart (it must be in view), or close it with hide.", vec![opt("date", "string", "Event date, YYYY-MM-DD (nearest bubble within a few days)"), opt("type", "string", "Event type").choices(["earnings", "dividend", "next_earnings"]), opt("hide", "boolean", "Close the card")]),
        cmd("show_watchlist", Shell, true, "Show or hide the watchlist panel in a window.", vec![req("shown", "boolean", "Shown"), opt("window", "integer", "Window number")]),
        cmd("undo_edit", Session, false, "Undo the last change made in the app (by the person or an agent): watchlists, indicators, drawings, compares, moving averages, chart style. Same as ⌘Z.", vec![]),
    ]
}

/// Settings window sections (SettingsSection.allCases).
pub const SECTIONS: [&str; 6] = ["general", "appearance", "chart", "data", "sync", "ai"];

fn preset_names() -> Vec<&'static str> {
    chartizer_core::presets::PRESETS.iter().map(|p| p.name).collect()
}

fn option_column_ids() -> Vec<String> {
    ov::COLUMNS.iter().map(|c| c.0.to_string()).collect()
}

// MARK: - Shell commands

/// show_event_card on a shell: the bubble meant among the active chart's `eventSpots` (the session's; the Mac passes
/// its own chart's bubbles the same way), of the type asked, the nearest to the date, within 4 days; next_earnings
/// without a date: the next-earnings bubble wherever it is in view. `args` are the checked ones (`validate`). Answers
/// {"spot": the bubble, "shown": "earnings 2026-01-29"}, or {"spot": null, "missing": why, for the agent: which bubbles
/// are in view} when none is meant (the shell answers that as an error).
pub fn event_card(spots: &Value, args: &Value, now: f64) -> Value {
    let kind = match args["type"].as_str() {
        Some("next_earnings") => Some("upcoming"),
        Some(k) => Some(k),
        None => None,
    };
    let dated = args["date"].as_str().is_some();
    // The Mac reads the date as midnight UTC.
    let at = args["date"].as_str().and_then(|d| parse_time(&json!(d))).unwrap_or(now);
    let day = |t: f64| iso(t)[..10].to_string();
    let name = |k: Option<&str>| match k {
        Some("dividend") => "dividend",
        Some("upcoming") => "next earnings",
        _ => "earnings",
    };
    let all: Vec<(&Value, f64)> = spots.as_array().into_iter().flatten().filter_map(|s| s["time"].as_f64().map(|t| (s, t))).collect();
    let best = all
        .iter()
        .filter(|(s, _)| kind.is_none_or(|k| s["kind"] == k))
        .min_by(|a, b| (a.1 - at).abs().total_cmp(&(b.1 - at).abs()))
        .filter(|(_, t)| (kind == Some("upcoming") && !dated) || (t - at).abs() < 4.0 * 86_400.0 || day(*t) == day(at));
    match best {
        Some((s, t)) => json!({"spot": s, "shown": format!("{} {}", name(s["kind"].as_str()), day(*t))}),
        None => {
            let what = match kind {
                Some(k) => format!("{} bubble", name(Some(k))),
                None => "earnings or dividend bubble".into(),
            };
            let near = if kind == Some("upcoming") && !dated { String::new() } else { format!(" within 4 days of {}", day(at)) };
            let mut seen: Vec<String> = all.iter().map(|(s, t)| format!("{} {}", name(s["kind"].as_str()), day(*t))).collect();
            seen.dedup();
            let shown = if seen.is_empty() {
                "none is in view (scroll or zoom the chart, or check get_events)".to_string()
            } else {
                let n = seen.len();
                let list = if n > 8 { format!("{} … {}", seen[..4].join(", "), seen[n - 4..].join(", ")) } else { seen.join(", ") };
                format!("in view: {list}")
            };
            json!({"spot": null, "missing": format!("No {what} in view{near}; {shown}")})
        }
    }
}

/// Checks a command's arguments against its parameters as the Mac does (unknown names, required ones, types, choices)
/// plus each shell command's own rules; returns them normalized (integers as integers, a timeframe by its name, a
/// symbol and a search trimmed and upper-cased, an empty one left out where it is optional). `windows`: how many are open.
pub fn validate(name: &str, args: &Value, windows: Option<i64>) -> Result<Value, String> {
    let c = registry().into_iter().find(|c| c.name == name).ok_or_else(|| format!("Unknown command {name}"))?;
    unknown_args(&c, args)?;
    let a = Args(args);
    let mut out = Map::new();
    for p in &c.params {
        let v = &args[p.name];
        if v.is_null() {
            if p.required {
                return Err(format!("Missing parameter {}", p.name));
            }
            continue;
        }
        let bad = || format!("{}: expected {}", p.name, p.kind);
        let n = match p.kind {
            "integer" => json!(a.f64(p.name).ok_or_else(bad)? as i64),
            "number" => json!(a.f64(p.name).ok_or_else(bad)?),
            "boolean" => json!(a.bool(p.name).ok_or_else(bad)?),
            "string" => json!(a.str(p.name).ok_or_else(bad)?),
            "array" => Value::Array(v.as_array().cloned().ok_or_else(bad)?),
            _ => v.clone(),
        };
        if let (Some(ch), Some(s)) = (&p.choices, n.as_str()) {
            if !ch.iter().any(|c| c == s) {
                return Err(format!("{}: one of {}", p.name, ch.join(", ")));
            }
        }
        out.insert(p.name.into(), n);
    }
    for k in ["window", "chart"] {
        if let Some(n) = out.get(k).and_then(Value::as_i64) {
            if n < 1 {
                return Err(format!("No {k} {n}: they're numbered from 1"));
            }
        }
    }
    if let (Some(n), Some(m)) = (out.get("window").and_then(Value::as_i64), windows) {
        if n > m {
            return Err(chartizer_core::words::counted("noWindowN", n, m));
        }
    }
    match name {
        "open_panel" => {
            let upper = |v: &Value| v.as_str().unwrap_or("").trim().to_uppercase();
            if let Some(s) = out.remove("symbol").map(|s| upper(&s)).filter(|s| !s.is_empty()) {
                out.insert("symbol".into(), json!(s));
            }
            if out["panel"] == "search" && out.contains_key("query") {
                let q = upper(&out["query"]);
                out.insert("query".into(), json!(q));
            }
        }
        "set_pane_interval" | "set_shared_timeframe" => {
            let t = out["timeframe"].as_str().unwrap_or("").to_string();
            let i = Interval::typed(&t).ok_or("Unknown timeframe")?;
            out.insert("timeframe".into(), json!(i.name()));
        }
        "set_pane_symbol" | "new_tab" => {
            if let Some(s) = out.get("symbol").and_then(Value::as_str) {
                let s = s.trim().to_uppercase();
                if s.is_empty() {
                    return Err("symbol is required".into());
                }
                out.insert("symbol".into(), json!(s));
            }
        }
        "show_event_card" => {
            if out.get("hide") != Some(&json!(true)) {
                match out.get("date").and_then(Value::as_str) {
                    Some(d) => {
                        oc::parse_day(d).ok_or("Date as YYYY-MM-DD")?;
                    }
                    None if out.get("type").and_then(Value::as_str) != Some("next_earnings") => return Err("Give a date (or type next_earnings)".into()),
                    None => {}
                }
            }
        }
        _ => {}
    }
    Ok(Value::Object(out))
}

/// What every command checks first, as the Mac does: a parameter it doesn't take is an error that lists those it does
/// (unknown keys starting with "_" are a shell's own). Then what this core can't do yet for a command the Mac runs
/// itself: another window or grid chart than the active one (shells pass `state.grid.preset` or `.cells`, and
/// `.active`, 0-based), locked drawings, an indicator pane's stretch.
pub(super) fn check_args(c: &Command, args: &Value, state: &Value) -> Result<(), String> {
    unknown_args(c, args)?;
    if c.kind == Kind::Shell {
        return Ok(());
    }
    let a = Args(args);
    if let Some(n) = a.f64("chart").map(|n| n as i64) {
        // A shell that keeps each chart's zoom (control/cells.rs) checks the chart there.
        if !cells::keeps(c.name, state) {
            let g = &state["grid"];
            let cells = g["cells"].as_i64().or_else(|| chartizer_core::layouts::GridPreset::from_json(&g["preset"]).map(|p| p.count() as i64)).unwrap_or(1);
            if n < 1 || n > cells {
                return Err(chartizer_core::words::counted("noChartN", n, cells));
            }
            // Only when the shell says which chart is active (the session is that chart).
            if g["active"].as_i64().is_some_and(|a| a + 1 != n) {
                return Err(format!("Chart {n} isn't the active chart here: select_chart {n} first"));
            }
        }
    }
    Ok(())
}

/// A parameter the command doesn't take is an error that lists those it does (keys starting with "_" are a shell's
/// own), as the Mac says it.
pub(super) fn unknown_args(c: &Command, args: &Value) -> Result<(), String> {
    let empty = Map::new();
    let given = args.as_object().unwrap_or(&empty);
    let mut unknown: Vec<&str> = given.keys().map(String::as_str).filter(|k| !k.starts_with('_') && !c.params.iter().any(|p| p.name == *k)).collect();
    if !unknown.is_empty() {
        unknown.sort();
        let takes: Vec<&str> = c.params.iter().map(|p| p.name).collect();
        return Err(format!("{} doesn't take {}; {}", c.name, unknown.join(", "), if takes.is_empty() { "it takes no parameters".to_string() } else { format!("it takes: {}", takes.join(", ")) }));
    }
    Ok(())
}

// MARK: - prefs.json and strategies.json

static PREFS_MEM: Mutex<String> = Mutex::new(String::new());

fn local_dir(ctx: &Ctx) -> Option<PathBuf> {
    ctx.state["localDir"].as_str().filter(|d| !d.is_empty()).map(PathBuf::from)
}

/// prefs.json's text as this command sees it.
pub(super) fn prefs_text(ctx: &Ctx) -> String {
    if let Some(t) = ctx.changes.get("prefsFile").and_then(Value::as_str).or_else(|| ctx.state["prefsFile"].as_str()) {
        return t.to_string();
    }
    if let Some(d) = local_dir(ctx) {
        return chartizer_core::userfile::read(&d.join("prefs.json")).unwrap_or_default();
    }
    PREFS_MEM.lock().map(|m| m.clone()).unwrap_or_default()
}

pub(super) fn prefs_map(ctx: &Ctx) -> Map<String, Value> {
    chartizer_core::prefs::parse_file(&prefs_text(ctx)).unwrap_or_default()
}

pub(super) fn set_prefs_text(ctx: &mut Ctx, text: String) {
    if !ctx.state["prefsFile"].is_string() {
        if let Some(d) = local_dir(ctx) {
            let _ = chartizer_core::userfile::save(&d.join("prefs.json"), &text);
        }
    }
    if let Ok(mut m) = PREFS_MEM.lock() {
        *m = text.clone();
    }
    chartizer_data::crypto::load_feeds(&text);
    ctx.changes.insert("prefsFile".into(), json!(text));
}

pub(super) fn edit_prefs(ctx: &mut Ctx, f: impl FnOnce(&mut Map<String, Value>)) {
    let mut m = prefs_map(ctx);
    f(&mut m);
    set_prefs_text(ctx, chartizer_core::prefs::file_text(&m));
}

pub(super) fn pref_strings(m: &Map<String, Value>, k: &str) -> Vec<String> {
    m.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

pub(super) fn set_or_remove(m: &mut Map<String, Value>, k: &str, v: Value) {
    let empty = v.is_null() || v.as_array().is_some_and(|a| a.is_empty()) || v.as_object().is_some_and(|o| o.is_empty());
    if empty {
        m.remove(k);
    } else {
        m.insert(k.into(), v);
    }
}

/// A file's text as the shell hands it over (`state.<key>`), else as it is in the app's folder (`state.localDir`).
pub(super) fn file_text(state: &Value, key: &str, name: &str) -> String {
    match (state[key].as_str(), state["localDir"].as_str().filter(|d| !d.is_empty())) {
        (Some(t), _) => t.to_string(),
        (None, Some(d)) => chartizer_core::userfile::read(&PathBuf::from(d).join(name)).unwrap_or_default(),
        _ => String::new(),
    }
}

pub(super) fn strategies_text(ctx: &Ctx) -> String {
    ctx.changes.get("strategies").and_then(Value::as_str).map(String::from).unwrap_or_else(|| file_text(ctx.state, "strategies", "strategies.json"))
}

// MARK: - Edit history (undo_edit / redo_edit)

/// The person's and agents' changes, for undo_edit / redo_edit and the apps' own Undo and Redo. An agent's changes are
/// pushed by `run`; the person's when the shell says something was saved (`edit_changed`): what an undo puts back is
/// the state after the change before it (`BASES`). A burst within a second is one step.
pub(super) struct History {
    pub undo: Vec<Snap>,
    pub redo: Vec<Snap>,
    pub last_note: f64,
}

#[derive(Clone)]
pub(super) struct Snap {
    /// The grid chart `chart` is of (its index; null from a shell that doesn't say).
    pub cell: Value,
    /// The window it is in (`state.desk`).
    pub desk: Value,
    pub chart: Value,
    pub files: Value,
    pub builder: Value,
    /// The whole window before a layout was applied (`Window::snapshot`); null for any other step.
    pub window: Value,
}

pub(super) static HISTORY: Mutex<History> = Mutex::new(History { undo: vec![], redo: vec![], last_note: 0.0 });
const HISTORY_DEPTH: usize = 50;

pub(super) fn push_edit(snap: Snap) {
    if let Ok(mut h) = HISTORY.lock() {
        h.undo.push(snap);
        let n = h.undo.len();
        if n > HISTORY_DEPTH {
            h.undo.drain(..n - HISTORY_DEPTH);
        }
        h.redo.clear();
    }
}

/// The files an undo puts back: those the shell passes, prefs.json and strategies.json.
pub(super) fn files_now(ctx: &Ctx) -> Value {
    let mut f = files_of(ctx.state);
    f["prefsFile"] = json!(prefs_text(ctx));
    f["strategies"] = json!(strategies_text(ctx));
    f
}

pub(super) fn snap_now(ctx: &Ctx) -> Snap {
    Snap { cell: ctx.state["grid"]["active"].clone(), desk: ctx.state["desk"].clone(), chart: ctx.s.as_ref().map(|s| snapshot(s)).unwrap_or(Value::Null), files: files_now(ctx), builder: with_desk(desk_id(ctx), |d| d.snapshot()), window: Value::Null }
}

/// Puts a snapshot back: the chart, the builder, and the files as changes (prefs.json also applied to the brokers'
/// order and the crypto feeds).
pub(super) fn restore_snap(ctx: &mut Ctx, snap: &Snap) -> Value {
    let mut ch = json!({});
    if let Some(s) = ctx.s.as_deref_mut() {
        if snap.chart.is_object() {
            let (sym, iv) = (s.symbol.clone(), s.interval);
            let themes_before = theme::custom().to_json();
            restore(s, &snap.chart);
            let themes_after = theme::custom().to_json();
            ch["chart"] = json!(true);
            ch["prefs"] = json!(true);
            ch["reload"] = json!(s.symbol != sym || s.interval != iv || !s.missing_compares().is_empty());
            ch["extras"] = json!(s.extras_request().is_some());
            if themes_after != themes_before {
                ch["themes"] = json!(themes_after);
            }
        }
    }
    if snap.window.is_object() {
        ch["window"] = snap.window.clone();
    }
    let id = desk_id(ctx);
    if with_desk(id, |d| d.snapshot()) != snap.builder {
        with_desk(id, |d| d.restore(&snap.builder));
        ch["options"] = json!(true);
    }
    let now = files_now(ctx);
    for k in ["watchlists", "layouts", "portfolios", "strategies"] {
        if snap.files[k] != now[k] {
            ch[k] = whole_file(k, &snap.files[k]);
        }
    }
    if snap.files["prefsFile"] != now["prefsFile"] {
        let t = snap.files["prefsFile"].as_str().unwrap_or("").to_string();
        set_prefs_text(ctx, t.clone());
        apply_prefs_side_effects(ctx, &t);
        ch["prefsFile"] = json!(t);
    }
    // The visual order lives in prefs.json: the live chart takes the restored one (removed key: the shipped order).
    let order = pref_strings(&prefs_map(ctx), "chart.layers");
    if let Some(s) = ctx.s.as_deref_mut() {
        if s.prefs.layers != order {
            s.prefs.layers = order;
            s.chart.layers = s.resolved_layers();
            ch["chart"] = json!(true);
        }
    }
    ch
}

/// A step's text of a file; where there was no file yet an empty one, which every shell can save and read back.
fn whole_file(k: &str, v: &Value) -> Value {
    match (k, v.as_str()) {
        ("layouts", Some("")) => json!(chartizer_core::layouts::LayoutFile::parse("").to_json().to_string()),
        ("portfolios" | "strategies", Some("")) => json!("[]"),
        _ => v.clone(),
    }
}

fn apply_prefs_side_effects(ctx: &Ctx, text: &str) {
    chartizer_data::crypto::load_feeds(text);
    if let Some(d) = local_dir(ctx) {
        chartizer_data::broker::load_order(&d);
    }
}

fn edit_step(ctx: &mut Ctx, redo: bool) -> R {
    // A change not noted yet is the one undone.
    if BASES.lock().is_ok_and(|b| b.contains_key(&ctx.state["desk"].to_string())) {
        edit_noted(ctx, true);
    }
    let snap = {
        let mut h = HISTORY.lock().map_err(|_| "Busy")?;
        let from = if redo { &mut h.redo } else { &mut h.undo };
        from.pop()
    };
    let Some(snap) = snap else { return Err(if redo { "Nothing to redo" } else { "Nothing to undo" }.into()) };
    let mut cur = snap_now(ctx);
    if snap.window.is_object() {
        cur.window = ctx.state["window"].clone();
    }
    if let Ok(mut h) = HISTORY.lock() {
        if redo { h.undo.push(cur) } else { h.redo.push(cur) }
    }
    if let Ok(mut h) = HISTORY.lock() {
        h.last_note = 0.0; // the next change is a new step
    }
    let ch = restore_snap(ctx, &snap);
    if let Ok(mut b) = BASES.lock() {
        let desk = ctx.state["desk"].to_string();
        if b.contains_key(&desk) {
            b.insert(desk, Snap { files: snap.files.clone(), ..snap_now(ctx) });
        }
    }
    if let Value::Object(o) = ch {
        ctx.changes.extend(o);
    }
    Ok(edit_state())
}

fn edit_state() -> Value {
    let h = HISTORY.lock();
    let (u, r) = h.map(|h| (!h.undo.is_empty(), !h.redo.is_empty())).unwrap_or((false, false));
    json!({"can_undo": u, "can_redo": r})
}

/// Each window's state since its last change (by `state.desk`).
static BASES: Mutex<std::collections::BTreeMap<String, Snap>> = Mutex::new(std::collections::BTreeMap::new());

/// Whether two states differ in something an undo puts back (scrolling and zooming are no edits).
fn differs(a: &Snap, b: &Snap) -> bool {
    let still = |c: &Value| {
        let mut c = c.clone();
        if let Some(o) = c.as_object_mut() {
            o.remove("view");
            o.remove("range");
        }
        c
    };
    // (A saved strategy keeps its payoff's zoom.)
    let files = |f: &Value| {
        let mut f = f.clone();
        if let Some(mut l) = f["strategies"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()) {
            l.as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut).for_each(|s| {
                s.remove("view");
            });
            f["strategies"] = l;
        }
        f
    };
    (a.files != b.files && files(&a.files) != files(&b.files)) || chartizer_core::options_desk::OptionsDesk::edited(&a.builder, &b.builder) || still(&a.chart) != still(&b.chart)
}

/// `edit_base`: the state now is where the person's next change starts from (at start, after an agent's change or an
/// undo, after a save that is no edit). `edit_changed`: something was saved; what differs from the base is a step of
/// the history (none when another chart of the window came to the front, unless a layout did that). → {can_undo, can_redo}.
pub(super) fn edit_noted(ctx: &Ctx, step: bool) -> Value {
    let after = snap_now(ctx);
    let before = BASES.lock().ok().and_then(|mut b| {
        let was = b.insert(after.desk.to_string(), after.clone());
        // The lists and the files are every window's: another window's next step starts from them as they are.
        for other in b.values_mut() {
            other.files = after.files.clone();
        }
        was
    });
    let mut window = chartizer_core::window::before_layout();
    if let (false, Some(s)) = (step, HISTORY.lock().ok().as_mut().and_then(|h| h.undo.last_mut())) {
        // An agent's layout, whose step is there already.
        if window.is_some() && s.window.is_null() && s.desk == after.desk {
            s.window = window.take().unwrap_or(Value::Null);
        }
    }
    if let Some(mut b) = before.filter(|b| step && (window.is_some() || b.cell == after.cell && differs(b, &after))) {
        b.window = window.unwrap_or(Value::Null);
        // Where the chart is scrolled to stays.
        if let Some(o) = b.chart.as_object_mut() {
            o.remove("view");
        }
        let t = now();
        if HISTORY.lock().is_ok_and(|h| t - h.last_note > 1.0) {
            push_edit(b);
        } else if let Some(s) = HISTORY.lock().ok().as_mut().and_then(|h| h.undo.last_mut()).filter(|s| s.window.is_null() && s.desk == b.desk) {
            s.window = b.window;
        }
        if let Ok(mut h) = HISTORY.lock() {
            h.last_note = t;
        }
    }
    edit_state()
}

/// A sync changed files (`userfile::shown`): the steps already kept take those changes too, so an undo puts back what
/// was done here and leaves what another device did.
pub(crate) fn synced(files: &[(&'static str, Option<String>, String)]) {
    if files.is_empty() {
        return;
    }
    for f in files {
        if let Ok(mut h) = HISTORY.lock() {
            let h = &mut *h;
            h.undo.iter_mut().chain(&mut h.redo).for_each(|s| snap_takes(s, f));
        }
        if let Ok(mut u) = super::UNDO.lock() {
            u.iter_mut().for_each(|s| snap_takes(s, f));
        }
        if let Ok(mut t) = TOKENS.lock() {
            t.snaps.values_mut().for_each(|s| shell_takes(s, f));
        }
    }
}

fn text_takes(v: &mut Value, (name, from, now): &(&'static str, Option<String>, String)) {
    let Some(t) = v.as_str() else { return };
    let none = |t: &str| matches!(t.trim(), "" | "null");
    // No file in the step: without one here either, all of it is the sync's; else what was made here since goes.
    let empty = if from.as_deref().is_none_or(none) {
        None
    } else if *name == "layouts.json" {
        whole_file("layouts", &json!("")).as_str().map(String::from)
    } else {
        Some(if now.trim_start().starts_with('[') { "[]" } else { "{}" }.to_string())
    };
    let took = match empty {
        None if none(t) => Some(now.clone()),
        Some(e) if none(t) => chartizer_core::sync::rebased(name, from.as_deref(), now, &e),
        _ => chartizer_core::sync::rebased(name, from.as_deref(), now, t),
    };
    if let Some(t) = took {
        *v = json!(t);
    }
}

/// The builder of window `id` changed without a step (it was opened, its prices came): the next change starts from it.
pub(crate) fn builder_moved(id: &str, was: &Value, is: &Value) {
    if let Ok(mut b) = BASES.lock() {
        for s in b.values_mut().filter(|s| s.desk.as_str().unwrap_or("") == id && s.builder == *was) {
            s.builder = is.clone();
        }
    }
}

/// The keys of `o` (its names → the file's) that hold values of prefs.json or settings.json.
fn keys_take(o: &mut Value, keys: &[(&str, &str)], (name, from, now): &(&'static str, Option<String>, String)) {
    let read = |t: &str| serde_json::from_str::<Value>(t).unwrap_or(Value::Null);
    let (from, now) = (read(from.as_deref().unwrap_or("")), read(now));
    for (mine, key) in keys {
        let Some(v) = o.get_mut(*mine) else { continue };
        // A key the file doesn't have is at its default.
        let whole = |f: &Value| match &f[*key] {
            Value::Null => match chartizer_core::prefs::default_of(key) {
                Value::Null if v.is_object() => json!({}),
                Value::Null if v.is_array() => json!([]),
                d => d,
            },
            x => x.clone(),
        };
        let doc = |x: &Value| json!({*key: x}).to_string();
        if let Some(t) = chartizer_core::sync::rebased(name, Some(&doc(&whole(&from))), &doc(&whole(&now)), &doc(v)) {
            let took = read(&t)[*key].take();
            if !took.is_null() {
                *v = took;
            }
        }
    }
}

fn snap_takes(s: &mut Snap, f: &(&'static str, Option<String>, String)) {
    let file = |k: &str| match k {
        "watchlists.json" => Some("watchlists"),
        "layouts.json" => Some("layouts"),
        "portfolios.json" => Some("portfolios"),
        "strategies.json" => Some("strategies"),
        "prefs.json" => Some("prefsFile"),
        _ => None,
    };
    if let Some(k) = file(f.0) {
        text_takes(&mut s.files[k], f);
    }
    match f.0 {
        "themes.json" if s.chart.is_object() => text_takes(&mut s.chart["themes"], f),
        "settings.json" if s.chart["settings"].is_object() => keys_take(&mut s.chart["settings"], &[("drawings", "drawings")], f),
        "prefs.json" if s.chart["prefs"].is_object() => {
            let keys: Vec<String> = s.chart["prefs"].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
            keys_take(&mut s.chart["prefs"], &keys.iter().map(|k| (k.as_str(), k.as_str())).collect::<Vec<_>>(), f);
        }
        _ => {}
    }
}

/// A snapshot of the Mac's or the iPhone's Store (AgentState.swift `undoSnapshot`): the chart's state as text, whose
/// "prefs" is the whole file, and the Store's own copies.
fn shell_takes(s: &mut Value, f: &(&'static str, Option<String>, String)) {
    if f.0 == "prefs.json" {
        if let Some(mut c) = s["chart"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()) {
            let mut t = json!(c["prefs"].to_string());
            text_takes(&mut t, f);
            c["prefs"] = serde_json::from_str(t.as_str().unwrap_or("")).unwrap_or(Value::Null);
            s["chart"] = json!(c.to_string());
        }
    }
    let shell = &mut s["shell"];
    if !shell.is_object() {
        return;
    }
    match f.0 {
        "layouts.json" => text_takes(&mut shell["layouts"], f),
        "portfolios.json" => text_takes(&mut shell["portfolios"], f),
        "strategies.json" => text_takes(&mut shell["strategies"], f),
        "themes.json" => text_takes(&mut shell["customThemes"], f),
        "watchlists.json" => keys_take(shell, &[("watchlists", "watchlists")], f),
        "settings.json" => keys_take(shell, &[("drawings", "drawings")], f),
        "prefs.json" => {
            keys_take(shell, &[("cryptoFeeds", "crypto.feeds"), ("indexFeeds", "index.feeds"), ("flags", "watchlist.flags"),
                ("flagColors", "watchlist.flagColors"), ("screens", "screener.screens"), ("layers", "chart.layers"),
                ("brokerOrder", chartizer_data::broker::ORDER_KEY), ("brokersOff", chartizer_data::broker::OFF_KEY)], f);
            if let Some(mut o) = shell["optionPrefs"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()) {
                let keys: Vec<String> = o.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
                keys_take(&mut o, &keys.iter().map(|k| (k.as_str(), k.as_str())).collect::<Vec<_>>(), f);
                // One the step hasn't, set elsewhere.
                let read = |t: &str| serde_json::from_str::<Value>(t).unwrap_or(Value::Null);
                let had = read(f.1.as_deref().unwrap_or(""));
                for (k, v) in read(&f.2).as_object().into_iter().flatten().filter(|(k, _)| k.starts_with("options.") && had[k.as_str()].is_null()) {
                    if o[k.as_str()].is_null() {
                        o[k.as_str()] = v.clone();
                    }
                }
                shell["optionPrefs"] = json!(o.to_string());
            }
        }
        _ => {}
    }
}

/// `edit_peek` {redo?}: the window and the grid chart the next undo or redo is for, so the shell shows it before the step.
pub(super) fn edit_peek(ctx: &Ctx, redo: bool) -> Value {
    if ctx.s.is_some() {
        edit_noted(ctx, true);
    }
    HISTORY.lock().ok().and_then(|h| if redo { h.redo.last() } else { h.undo.last() }.map(|s| json!({"cell": s.cell, "desk": s.desk}))).unwrap_or(Value::Null)
}

/// The files an answer's `changes` hold, by their name on disk.
const CHANGED_FILES: [(&str, &str); 6] = [("watchlists", "watchlists.json"), ("layouts", "layouts.json"), ("portfolios", "portfolios.json"),
    ("strategies", "strategies.json"), ("themes", "themes.json"), ("prefsFile", "prefs.json")];

/// `state.writeFiles`: the core saves the changed files in the app's folder itself and answers their names (`files`),
/// for the app to read again as after a sync.
pub(super) fn write_files(ctx: &mut Ctx) {
    let Some(dir) = local_dir(ctx).filter(|_| ctx.state["writeFiles"] == true) else { return };
    let mut names = vec![];
    for (k, name) in CHANGED_FILES {
        if let Some(Value::String(t)) = ctx.changes.remove(k) {
            let _ = chartizer_core::userfile::save(&dir.join(name), &t);
            names.push(name);
        }
    }
    ctx.changes.insert("files".into(), json!(names));
}

/// The edit history for a shell that keeps its own state (the Mac's and the iPhone's Store): the core keeps the
/// snapshots the shell hands it (JSON, the shell's own encoding of what it puts back), decides what is a step (a burst
/// within a second is one), what an undo or redo puts back, and when a snapshot is forgotten. The hidden command
/// `history`: `{"op":"note","snap"}` before the person's change (`pushed`: it started a step and kept `snap`),
/// `{"op":"undo" | "redo","snap"}` with the state now (`restore`: the snapshot to put back, null when there is
/// nothing), `{"op":"agent","snap"}` before an agent's change and `{"op":"agent_undo"}` (the toast's Undo and the undo
/// tool), `{"op":"state"}`, `{"op":"clear"}`. `snap` may be left out of note: then `pushed` asks for it, sent with
/// `{"op":"keep","snap"}` (a snapshot is only built when a step starts). Every answer has `can_undo`, `can_redo` and
/// `agent_depth`.
struct Tokens {
    undo: Vec<u64>,
    redo: Vec<u64>,
    agent: Vec<u64>,
    last_note: f64,
    next: u64,
    /// The snapshot behind each token a stack holds; `pending`: a note's token waiting for its snapshot.
    snaps: std::collections::BTreeMap<u64, Value>,
    pending: Option<u64>,
}

static TOKENS: Mutex<Tokens> =
    Mutex::new(Tokens { undo: vec![], redo: vec![], agent: vec![], last_note: 0.0, next: 1, snaps: std::collections::BTreeMap::new(), pending: None });
/// The Mac's depths: 50 steps of the person's changes, 30 of an agent's.
const TOKEN_DEPTH: usize = 50;
const AGENT_TOKEN_DEPTH: usize = 30;

pub(super) fn history(a: &Args) -> Value {
    match history_op(a.str("op").as_deref().unwrap_or(""), a.0.get("snap").filter(|v| !v.is_null()).cloned()) {
        Ok(m) => json!({"ok": true, "result": m}),
        Err(e) => json!({"ok": false, "error": e}),
    }
}

fn whole_files(snap: Option<Value>) -> Value {
    let mut s = snap.unwrap_or(Value::Null);
    for k in ["layouts", "portfolios", "strategies"] {
        if let Some(v) = s.get_mut("shell").and_then(|s| s.get_mut(k)) {
            *v = whole_file(k, v);
        }
    }
    s
}

/// One step of the history (see `history`).
pub(super) fn history_op(op: &str, snap: Option<Value>) -> Result<Map<String, Value>, String> {
    let Ok(mut guard) = TOKENS.lock() else { return Err("Busy".into()) };
    let t = &mut *guard;
    let mut dropped: Vec<u64> = vec![];
    let mut out = Map::new();
    let trim = |v: &mut Vec<u64>, depth: usize, dropped: &mut Vec<u64>| {
        let n = v.len();
        if n > depth {
            dropped.extend(v.drain(..n - depth));
        }
    };
    let fresh = |t: &mut Tokens, snap: Option<Value>| {
        let tok = t.next;
        t.next += 1;
        if let Some(v) = snap {
            t.snaps.insert(tok, v);
        }
        tok
    };
    match op {
        "note" => {
            let n = now();
            let start = n - t.last_note > 1.0;
            if start {
                let has = snap.is_some();
                let tok = fresh(t, snap);
                if !has {
                    t.pending = Some(tok);
                }
                t.undo.push(tok);
                trim(&mut t.undo, TOKEN_DEPTH, &mut dropped);
                dropped.append(&mut t.redo);
            }
            t.last_note = n;
            out.insert("pushed".into(), json!(start));
        }
        "keep" => {
            if let (Some(tok), Some(v)) = (t.pending.take(), snap) {
                t.snaps.insert(tok, v);
            }
        }
        "undo" | "redo" => {
            let redo = op == "redo";
            let popped = if redo { t.redo.pop() } else { t.undo.pop() };
            let back = popped.map(|p| whole_files(t.snaps.remove(&p)));
            if back.is_some() {
                let tok = fresh(t, snap);
                if redo { t.undo.push(tok) } else { t.redo.push(tok) }
            }
            out.insert("restore".into(), back.unwrap_or(Value::Null));
            t.last_note = 0.0; // the next change is a new step
        }
        "agent" => {
            let tok = fresh(t, snap);
            t.agent.push(tok);
            trim(&mut t.agent, AGENT_TOKEN_DEPTH, &mut dropped);
        }
        "agent_undo" => {
            let back = t.agent.pop().map(|p| whole_files(t.snaps.remove(&p)));
            out.insert("restore".into(), back.unwrap_or(Value::Null));
        }
        "state" => {}
        "clear" => {
            dropped.append(&mut t.undo);
            dropped.append(&mut t.redo);
            dropped.append(&mut t.agent);
            t.last_note = 0.0;
        }
        other => return Err(format!("Unknown history op {other}")),
    }
    for d in dropped {
        t.snaps.remove(&d);
        if t.pending == Some(d) {
            t.pending = None;
        }
    }
    out.insert("can_undo".into(), json!(!t.undo.is_empty()));
    out.insert("can_redo".into(), json!(!t.redo.is_empty()));
    out.insert("agent_depth".into(), json!(t.agent.len()));
    Ok(out)
}

/// undo, undo_edit and redo_edit for a shell whose history is the token one (`state.shellSnap`: the state now, for
/// the redo / undo stack): the snapshot to put back comes back as `changes.restore`.
pub(super) fn shell_step(ctx: &mut Ctx, name: &str) -> R {
    let op = match name {
        "undo" => "agent_undo",
        "redo_edit" => "redo",
        _ => "undo",
    };
    let snap = if op == "agent_undo" { None } else { Some(ctx.state["shellSnap"].clone()) };
    let m = history_op(op, snap)?;
    let back = m.get("restore").cloned().unwrap_or(Value::Null);
    if back.is_null() {
        return Err(if op == "redo" { "Nothing to redo" } else { "Nothing to undo" }.into());
    }
    ctx.changes.insert("restore".into(), back);
    Ok(if op == "agent_undo" { json!("undone") } else { json!({"can_undo": m["can_undo"], "can_redo": m["can_redo"]}) })
}

/// Forgets the edit history and the builder (tests).
pub fn clear_history() {
    if let Ok(mut h) = HISTORY.lock() {
        h.undo.clear();
        h.redo.clear();
        h.last_note = 0.0;
    }
    if let Ok(mut b) = BASES.lock() {
        b.clear();
    }
    crate::options_call::clear();
    if let Ok(mut m) = PREFS_MEM.lock() {
        m.clear();
    }
}

// MARK: - Dispatch

pub(super) fn exec_more(ctx: &mut Ctx, name: &str, a: &Args) -> Option<R> {
    Some(match name {
        "undo_edit" => edit_step(ctx, false),
        "redo_edit" => edit_step(ctx, true),
        "list_panes" => ctx.s().map(|s| pane_list(s)),
        "move_pane" | "move_indicator_pane" => panes(ctx, name, a),
        "get_visual_order" | "set_visual_order" => layers(ctx, name, a),
        "get_settings" | "set_setting" => settings(ctx, name, a),
        "list_data_sources" | "set_data_sources" | "disconnect_broker" => brokers(ctx, name, a),
        "list_crypto_feeds" | "set_crypto_feed" => crypto(ctx, name, a),
        "list_index_feeds" | "set_index_feed" | "get_perp_stats" => pending(ctx, name, a),
        "get_portfolio_series" => portfolio_series(ctx, a),
        "export_settings" | "import_settings" => bundle(ctx, name, a),
        "build_strategy" | "apply_preset" | "add_option_leg" | "remove_option_leg" | "set_payoff_range" | "save_strategy" | "list_strategies"
        | "load_strategy" | "delete_strategy" | "set_option_columns" | "set_option_strikes" | "get_payoff" => {
            let before = with_desk(desk_id(ctx), |d| d.snapshot());
            let r = builder(ctx, name, a);
            if with_desk(desk_id(ctx), |d| d.snapshot()) != before || ["strategies", "prefsFile"].iter().any(|k| ctx.changes.contains_key(*k)) {
                ctx.changes.insert("options".into(), json!(true));
            }
            r
        }
        _ => return None,
    })
}

// MARK: - Panes

fn pane_list(s: &Session) -> Value {
    Value::Array(
        s.pane_stack()
            .iter()
            .map(|id| match id.as_ref().and_then(|id| s.studies.iter().find(|r| &r.id == id)) {
                Some(r) => json!({"id": r.id, "name": r.title(), "height": r.pane_height}),
                None => json!({"id": "price", "name": "Price Chart"}),
            })
            .collect(),
    )
}

fn panes(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let key = a.need("id")?;
    let s = ctx.s()?;
    let id = if name == "move_pane" && key.eq_ignore_ascii_case("price") { None } else { Some(find_study(s, &key)?) };
    if let Some(d) = a.str("direction") {
        s.move_pane(id.as_deref(), if d == "up" { -1 } else { 1 });
    }
    if name == "move_pane" {
        if let Some(to) = a.f64("index") {
            let mut st = s.pane_stack();
            if let Some(from) = st.iter().position(|x| *x == id) {
                st.remove(from);
                let to = (to.max(0.0) as usize).min(st.len());
                st.insert(to, id.clone());
                s.set_pane_stack(&st);
            }
        }
    } else if let (Some(h), Some(id)) = (a.f64("height"), id.as_ref()) {
        if let Some(r) = s.studies.iter_mut().find(|r| &r.id == id) {
            r.pane_height = Some(h.clamp(40.0, 600.0));
        }
    }
    s.recompute();
    let out = pane_list(s);
    ctx.chart_changed();
    Ok(out)
}

// MARK: - Visual order (Layers.swift; kept in prefs.json "chart.layers")

fn layer_studies(s: &Session) -> Vec<lay::LayerStudy<'_>> {
    s.studies.iter().map(|r| (r.id.as_str(), r.study.kind)).collect()
}

fn layers_present(s: &Session) -> Vec<String> {
    lay::present(&layer_studies(s), !s.averages.is_empty(), s.volume, &s.compare_symbols)
}

fn layers_resolve(order: &[String], present: &[String], s: &Session) -> Vec<String> {
    lay::resolve(order, present, &layer_studies(s))
}

fn layer_title(key: &str, s: &Session) -> String {
    lay::title(key, &layer_studies(s))
}

fn layer_key(s: &Session, raw: &str) -> Result<String, String> {
    match raw.to_lowercase().replace('_', " ").as_str() {
        "price" | "candles" => return Ok("price".into()),
        "volume" | "vol" => return Ok("volume".into()),
        "ma" | "mas" | "moving averages" | "averages" => return Ok("ma".into()),
        "drawings" | "drawing" => return Ok("drawings".into()),
        _ => {}
    }
    let present = layers_present(s);
    if present.iter().any(|k| k == raw) {
        return Ok(raw.into());
    }
    let st = s.studies.iter().find(|r| r.id.eq_ignore_ascii_case(raw)).or_else(|| study_kind(raw).and_then(|k| s.studies.iter().find(|r| r.study.kind == k)));
    if let Some(r) = st {
        let k = format!("st:{}", r.id);
        if present.contains(&k) {
            return Ok(k);
        }
    }
    if let Some(c) = s.compare_symbols.iter().find(|c| c.eq_ignore_ascii_case(raw)) {
        return Ok(format!("cmp:{c}"));
    }
    Err(format!("Nothing called {raw} on the price chart (indicators in their own pane have no visual order)"))
}

fn layer_list(s: &Session, order: &[String]) -> Value {
    let items: Vec<Value> = layers_resolve(order, &layers_present(s), s)
        .iter()
        .map(|k| {
            let item = k.strip_prefix("st:").or_else(|| k.strip_prefix("cmp:")).unwrap_or(k);
            json!({"item": item, "name": layer_title(k, s)})
        })
        .collect();
    json!({"back_to_front": items, "custom": !order.is_empty()})
}

pub(super) fn layers(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let mut order = pref_strings(&prefs_map(ctx), "chart.layers");
    let s = ctx.s()?;
    if name == "get_visual_order" {
        return Ok(layer_list(s, &order));
    }
    let before = order.clone();
    if a.bool("reset") == Some(true) {
        order.clear();
    }
    if let Some(o) = a.0["order"].as_array() {
        let keys = o.iter().filter_map(Value::as_str).map(|k| layer_key(s, k)).collect::<Result<Vec<_>, _>>()?;
        order = layers_resolve(&keys, &layers_present(s), s);
    }
    if let Some(item) = a.str("item") {
        let m = a.str("move").filter(|m| ["front", "forward", "backward", "back"].contains(&m.as_str())).ok_or("move: front, forward, backward or back")?;
        let k = layer_key(s, &item)?;
        let present = layers_present(s);
        if !layers_resolve(&order, &present, s).contains(&k) {
            return Err("Not on the chart".into());
        }
        let Some(cur) = lay::moved(&order, &k, &m, &present, &layer_studies(s)) else {
            return Err(format!("{} is already at the {}", layer_title(&k, s), if m == "front" || m == "forward" { "front" } else { "back" }));
        };
        order = lay::stored(cur, &present);
    }
    let out = layer_list(s, &order);
    if s.prefs.layers != order {
        s.prefs.layers = order.clone();
        s.chart.layers = s.resolved_layers();
    }
    if order != before {
        edit_prefs(ctx, |m| set_or_remove(m, "chart.layers", json!(order)));
        ctx.chart_changed();
    }
    Ok(out)
}

// MARK: - Watchlist sections

// MARK: - Settings

pub(super) fn truthy(a: &Args) -> Result<bool, String> {
    if let Some(Value::Bool(b)) = a.0.get("value") {
        return Ok(*b);
    }
    match a.str("value").map(|v| v.to_lowercase()).as_deref() {
        Some("true" | "on" | "yes" | "1") => Ok(true),
        Some("false" | "off" | "no" | "0") => Ok(false),
        _ => Err("value: true or false".into()),
    }
}

pub(super) fn value_list(a: &Args) -> Vec<String> {
    if let Some(v) = a.0["value"].as_array() {
        return v.iter().filter_map(|x| x.as_str().map(String::from)).collect();
    }
    a.str("value").unwrap_or_default().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

pub(super) fn broker_ids(names: &[String]) -> Result<Vec<chartizer_data::broker::BrokerId>, String> {
    use chartizer_data::broker::BrokerId;
    names
        .iter()
        .map(|n| BrokerId::from_id(&n.to_lowercase().replace('*', "")).ok_or_else(|| format!("Unknown broker {n}: use {}", BrokerId::ALL.iter().map(|b| b.id()).collect::<Vec<_>>().join(", "))))
        .collect()
}

/// (section, key, summary, settable)
pub(super) fn entries() -> Vec<(&'static str, &'static str, String, bool)> {
    let themes = |dark: bool| theme::all_themes().into_iter().filter(|t| t.dark == dark).map(|t| t.id).collect::<Vec<_>>().join(", ");
    vec![
        ("general", "flash_ticks", "Flash prices green or red when they tick (true/false)".into(), true),
        ("general", "show_futures_names", "Name line under futures symbols in the watchlist (true/false)".into(), true),
        ("appearance", "mode", "system (match the system), light or dark".into(), true),
        ("appearance", "light_theme", format!("Theme used in light mode ({})", themes(false)), true),
        ("appearance", "dark_theme", format!("Theme used in dark mode ({})", themes(true)), true),
        ("chart", "time_zone", "exchange, utc, local or an IANA zone id".into(), true),
        ("chart", "show_local_time", "Also show this device's time zone on the time axis (true/false)".into(), true),
        ("chart", "right_margin", "Empty bars between the last candle and the price axis (0–50)".into(), true),
        ("chart", "extended_price_line", "Extended-hours price line: on daily and longer charts, the pre-market / after-hours / overnight price as a dotted line with its own tag (true/false)".into(), true),
        ("chart", "event_bubbles", "Earnings and dividend bubbles on the chart (true/false)".into(), true),
        ("data", "broker_order", "Brokers first to last (list); missing ones go last".into(), true),
        ("data", "brokers_off", "Brokers that are off (list); one that isn't connected is always off".into(), true),
        ("data", "broker_status", "Each broker's connection (read-only: connecting needs the person's own keys, in Settings)".into(), false),
        ("data", "fred_key_set", "Whether a FRED API key is set (read-only; only the person adds it, in Settings)".into(), false),
        ("sync", "icloud_sync", "Sync between devices (true/false)".into(), true),
        ("ai", "ai_control", "Allow AI control (read-only here: only the person turns it on or off)".into(), false),
    ]
}

fn setting_value(ctx: &Ctx, key: &str) -> Value {
    let s = ctx.s.as_deref();
    let p = s.map(|s| s.prefs.clone()).unwrap_or_default();
    let m = prefs_map(ctx);
    match key {
        "flash_ticks" => json!(p.flash_ticks),
        "show_futures_names" => json!(p.show_futures_names),
        "mode" => json!(p.appearance),
        "light_theme" => json!(p.light_theme),
        "dark_theme" => json!(p.dark_theme),
        "time_zone" => json!(p.time_zone),
        "show_local_time" => json!(p.show_local_time),
        "right_margin" => json!(p.right_margin),
        "extended_price_line" => json!(p.ext_price_line),
        "event_bubbles" => json!(p.events),
        "broker_order" | "brokers_off" | "broker_status" | "fred_key_set" => data_value(key),
        "icloud_sync" => {
            let dir = ctx.state["localDir"].as_str().unwrap_or("");
            if dir.is_empty() {
                json!(m.get("sync.enabled").and_then(Value::as_bool).unwrap_or(false))
            } else {
                crate::sync_call::call(&json!({"fn": "syncStatus", "localDir": dir}))["enabled"].clone()
            }
        }
        // Read only: whether the person turned it on (they did, or this command wouldn't run).
        "ai_control" => json!(m.get("aiControl").and_then(Value::as_bool).unwrap_or(true)),
        _ => Value::Null,
    }
}

fn settings_values(ctx: &Ctx, only: Option<&str>) -> Value {
    let titles = [("general", "General"), ("appearance", "Appearance"), ("chart", "Chart"), ("data", "Data Sources"), ("sync", "Sync"), ("ai", "AI Control")];
    let mut out = Map::new();
    for (sec, title) in titles {
        if only.is_some_and(|o| o != sec) {
            continue;
        }
        let mut d = Map::new();
        for (s, k, summary, settable) in entries() {
            if s == sec {
                d.insert(k.into(), json!({"value": setting_value(ctx, k), "summary": summary, "settable": settable}));
            }
        }
        out.insert(sec.into(), json!({"title": title, "settings": d}));
    }
    Value::Object(out)
}

pub(super) fn section_of(raw: &str) -> Result<&'static str, String> {
    let r = raw.to_lowercase().replace(' ', "_");
    let titles = [("general", "general"), ("appearance", "appearance"), ("chart", "chart"), ("data", "data_sources"), ("sync", "sync"), ("ai", "ai_control")];
    if let Some((s, _)) = titles.iter().find(|(s, t)| *s == r || *t == r) {
        return Ok(s);
    }
    if r == "brokers" {
        return Ok("data");
    }
    Err(format!("Unknown section {raw}: use {}", SECTIONS.join(", ")))
}

fn settings(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    if name == "get_settings" {
        let only = a.str("section").map(|s| section_of(&s)).transpose()?;
        return Ok(settings_values(ctx, only));
    }
    let sec = section_of(&a.need("section")?)?;
    let key = a.need("key")?.to_lowercase();
    let list = entries();
    let Some(e) = list.iter().find(|e| e.0 == sec && e.1 == key) else {
        return Err(format!("No setting {key} in {sec}: {}", list.iter().filter(|e| e.0 == sec).map(|e| e.1).collect::<Vec<_>>().join(", ")));
    };
    if !e.3 {
        return Err(format!("{key} can only be changed by the person in Settings"));
    }
    let mut p = json!({});
    match key.as_str() {
        "flash_ticks" => p["flashTicks"] = json!(truthy(a)?),
        "show_futures_names" => p["watchlist.futuresNames"] = json!(truthy(a)?),
        "show_local_time" => p["chart.showLocalTime"] = json!(truthy(a)?),
        "extended_price_line" => p["chart.extPriceLine"] = json!(truthy(a)?),
        "event_bubbles" => p["chart.events"] = json!(truthy(a)?),
        "mode" => {
            let v = a.str("value").map(|v| v.to_lowercase()).filter(|v| ["system", "light", "dark"].contains(&v.as_str())).ok_or("value: system, light or dark")?;
            p["appearance"] = json!(v);
        }
        "light_theme" | "dark_theme" => {
            let dark = key == "dark_theme";
            let v = a.str("value").unwrap_or_default();
            let t = themes::named(&v).filter(|t| t.dark == dark).ok_or(if dark { "value: a dark theme id" } else { "value: a light theme id" })?;
            p[if dark { "darkTheme" } else { "lightTheme" }] = json!(t.id);
        }
        "time_zone" => {
            let raw = a.need("value")?;
            let z = chartizer_core::timezones::setting(&raw).ok_or("value: exchange, utc, local or an IANA id like Europe/London")?;
            p["chart.timeZone"] = json!(z);
        }
        "right_margin" => {
            let n = a.f64("value").filter(|n| (0.0..=50.0).contains(n)).ok_or("value: 0 to 50")?;
            p["chart.rightMargin"] = json!(n as i64);
        }
        "broker_order" | "brokers_off" => {
            set_broker_setting(ctx, &key, a)?;
            save_broker_order(ctx);
            return Ok(settings_values(ctx, Some(sec)));
        }
        "icloud_sync" => {
            let on = truthy(a)?;
            let dir = local_dir(ctx).ok_or("The app didn't say where its settings live")?;
            crate::sync_call::call(&json!({"fn": "syncSet", "localDir": dir.display().to_string(), "enabled": on}));
            ctx.changes.insert("sync".into(), json!({"enabled": on}));
            return Ok(settings_values(ctx, Some(sec)));
        }
        _ => return Err(format!("{key} can only be changed by the person in Settings")),
    }
    ctx.s()?.command(&json!({"cmd": "applyPrefs", "prefs": p}));
    ctx.prefs_changed();
    ctx.chart_changed();
    Ok(settings_values(ctx, Some(sec)))
}

/// "broker_order" and "brokers_off", in the core's hub.
pub(super) fn set_broker_setting(ctx: &mut Ctx, key: &str, a: &Args) -> Result<(), String> {
    use chartizer_data::broker;
    let ids = broker_ids(&value_list(a))?;
    if key == "broker_order" {
        if ids.is_empty() {
            return Err("value: a list of brokers".into());
        }
        // Missing ones go last, in the shipped order.
        broker::set_order(ids, broker::disabled());
    } else {
        broker::set_order(broker::order(), ids.into_iter().collect());
    }
    hub_changed(ctx);
    Ok(())
}

/// The brokers' state for the shell: the secrets to save, and the Mac's order and on / off (broker_call.rs `state`).
fn hub_changed(ctx: &mut Ctx) {
    ctx.changes.insert("hub".into(), Value::Object(crate::broker_call::state(&Value::Null)));
}

/// get_settings' values the core has itself.
pub(super) fn data_value(key: &str) -> Value {
    use chartizer_data::broker;
    match key {
        "broker_order" => json!(broker::order().iter().map(|b| b.id()).collect::<Vec<_>>()),
        "brokers_off" => json!(broker::off_now().iter().map(|b| b.id()).collect::<Vec<_>>()),
        "broker_status" => Value::Object(broker::BrokerId::ALL.iter().map(|b| (b.id().to_string(), json!(broker::status(*b).label(now())))).collect()),
        "fred_key_set" => json!(chartizer_data::fred::has_key()),
        _ => Value::Null,
    }
}

/// The brokers' order and on / off into prefs.json ("data.sources", "data.sources.off").
fn save_broker_order(ctx: &mut Ctx) {
    use chartizer_data::broker;
    let order: Vec<&str> = broker::order().iter().map(|b| b.id()).collect();
    let mut off: Vec<&str> = broker::disabled().iter().map(|b| b.id()).collect();
    off.sort();
    edit_prefs(ctx, |m| {
        m.insert("data.sources".into(), json!(order));
        set_or_remove(m, "data.sources.off", json!(off));
    });
}

// MARK: - Data sources

/// A broker's sign-in for AI control, read-only: it can see that one needs reconnecting, never reconnect it.
fn sign_in_id(s: chartizer_data::broker::SignIn) -> &'static str {
    use chartizer_data::broker::SignIn;
    match s {
        SignIn::Connected => "connected",
        SignIn::NeedsReconnect => "needs_reconnect",
        SignIn::NeverConnected => "never_connected",
    }
}

fn brokers(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    use chartizer_data::broker::{self, BrokerId};
    if let Some(d) = local_dir(ctx) {
        broker::load_order(&d);
    }
    match name {
        "list_data_sources" => {
            let sym = ctx.symbol(a);
            let route = broker::route_info(&sym);
            let t = now();
            // Only the connected brokers have a place in the order (they come first in it).
            let ranked = broker::ranked();
            let rest: Vec<_> = broker::order().into_iter().filter(|b| !ranked.contains(b)).collect();
            let list: Vec<Value> = ranked
                .iter()
                .chain(rest.iter())
                .enumerate()
                .map(|(i, b)| {
                    let st = broker::status(*b);
                    // What the broker calls the symbol, connected or not (null: it doesn't carry it).
                    let here = broker::broker_symbol(&sym, *b, chartizer_core::futures::Now::new(t, chrono_tz::America::New_York));
                    let mut offers: Vec<&str> = b.capabilities().iter().map(|c| c.title()).collect();
                    offers.sort();
                    json!({"broker": b.id(), "name": b.title(), "position": (i < ranked.len()).then_some(i + 1), "on": broker::is_on(*b), "status": st.label(t), "connected": st.is_connected(), "sign_in": sign_in_id(broker::SignIn::of(&st)),
                           "offers": offers, "tested_with_live_account": b.tested_live(), "symbol_here": here})
                })
                .collect();
            let mut served = Map::new();
            for (id, title) in [("quotes", "quotes"), ("bars", "chart history"), ("options", "option chains"), ("search", "symbol search")] {
                let v = route["served"][id].as_str().map(String::from).unwrap_or_else(|| "Yahoo".into());
                served.insert(title.into(), json!(v));
            }
            Ok(json!({"sources": list, "symbol": sym, "served": served, "fallback": "Yahoo", "source_label": chartizer_data::source::label(&sym)}))
        }
        "set_data_sources" => {
            let ids = |k: &str| -> Result<Vec<BrokerId>, String> {
                let names: Vec<String> = a.0[k].as_array().map(|x| x.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                broker_ids(&names)
            };
            let o = ids("order")?;
            let mut order = broker::order();
            if !o.is_empty() {
                order = o.clone();
                order.extend(BrokerId::ALL.iter().filter(|b| !o.contains(b)));
            }
            let mut d = broker::disabled();
            // Only a connected broker can be switched on: connecting needs the person's keys or sign-in, in Settings.
            for b in ids("on")? {
                if !broker::is_connected(b) {
                    return Err(broker::not_connected_text(b));
                }
                d.remove(&b);
            }
            for b in ids("off")? {
                d.insert(b);
            }
            broker::set_order(order, d);
            save_broker_order(ctx);
            hub_changed(ctx);
            let off: Vec<&str> = broker::off_now().iter().map(|b| b.id()).collect();
            Ok(json!({"order": broker::order().iter().map(|b| b.id()).collect::<Vec<_>>(), "off": off}))
        }
        _ => {
            let b = BrokerId::from_id(&a.need("broker")?.to_lowercase().replace('*', "")).ok_or("Unknown broker")?;
            let r = crate::broker_call::call(&json!({"fn": "brokerDo", "act": "disconnect", "broker": b.id()}));
            // The shell deletes the secure-store item (Keychain, libsecret, Credential Manager).
            ctx.changes.insert("hub".into(), r);
            Ok(json!({"broker": b.id(), "status": broker::status(b).label(now())}))
        }
    }
}

// MARK: - Crypto feeds

fn crypto(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let sym = ctx.symbol(a);
    if chartizer_core::symbols::crypto_product(&sym).is_none() {
        return Err(format!("{sym} isn't a crypto symbol"));
    }
    if ctx.demo {
        return Err("Crypto feeds need the network (not in demo mode)".into());
    }
    let prefs = prefs_text(ctx);
    chartizer_data::crypto::load_feeds(&prefs);
    if name == "list_crypto_feeds" {
        let d = chartizer_data::crypto::directory();
        let feeds: Vec<Value> = d.feeds(&sym).iter().map(|p| json!({"feed": p.symbol(), "exchange": p.venue.title(), "pair": format!("{}/{}", p.base, p.quote), "perpetual": p.perp})).collect();
        return Ok(json!({"symbol": sym, "choice": chartizer_data::crypto::feed(&sym).unwrap_or_else(|| "default".into()),
            "in_use": chartizer_data::crypto::pair(&sym).map(|p| p.symbol()), "default": d.resolve(&sym).map(|p| p.symbol()), "feeds": feeds}));
    }
    let f = a.need("feed")?;
    if f.eq_ignore_ascii_case("default") {
        let next = chartizer_core::crypto::set_feed_in_prefs(&prefs, &sym, None);
        chartizer_data::crypto::load_feeds(&next);
        set_prefs_text(ctx, next);
        ctx.reload();
        return Ok(json!({"symbol": sym, "feed": "default"}));
    }
    let f = f.to_uppercase();
    if !chartizer_data::crypto::directory().feeds(&sym).iter().any(|p| p.symbol() == f) {
        return Err(format!("{f} isn't one of {sym}'s feeds; see list_crypto_feeds"));
    }
    let next = chartizer_core::crypto::set_feed_in_prefs(&prefs, &sym, Some(&f));
    chartizer_data::crypto::load_feeds(&next);
    set_prefs_text(ctx, next);
    ctx.reload();
    Ok(json!({"symbol": sym, "feed": f}))
}

// MARK: - Index feeds and perp stats

/// Index CFD names' sources (IndexCFD.swift; chartizer_data::index) and a perpetual's funding and open interest.
fn pending(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let sym = ctx.symbol(a);
    match name {
        "get_perp_stats" => {
            // An index name showing its perpetual: that perpetual's stats.
            let perp = chartizer_data::index::perp_of(&sym).map(String::from).unwrap_or_else(|| sym.clone());
            if !(chartizer_core::symbols::crypto_product(&perp).is_some() && chartizer_core::symbols::is_perp(&perp)) {
                return Err(format!("{sym} isn't a perpetual (Hyperliquid or OKX, e.g. HYPERLIQUID:BTCUSD.P)"));
            }
            let mut st = if ctx.demo {
                json!({"funding_rate": 0.0000125, "funding_period": "1h", "open_interest_usd": 1.24e9, "mark": 0.0})
            } else {
                chartizer_data::crypto::perp_stats(&perp).ok_or_else(|| format!("No funding or open interest for {perp}"))?
            };
            st["symbol"] = json!(perp);
            st["line"] = json!(chartizer_data::index::perp_line(&st));
            Ok(st)
        }
        "list_index_feeds" => {
            chartizer_data::crypto::load_feeds(&prefs_text(ctx));
            chartizer_data::index::info(&sym).ok_or_else(|| {
                let all: Vec<&str> = chartizer_core::symbols::INDEX_FAMILIES.iter().flat_map(|f| f.aliases.iter().copied()).collect();
                format!("{sym} isn't an index or commodity name with sources ({})", all.join(", "))
            })
        }
        _ => {
            let feed = a.need("feed")?;
            let next = chartizer_data::index::set_choice(&prefs_text(ctx), &sym, Some(&feed))?;
            set_prefs_text(ctx, next);
            ctx.reload();
            let info = chartizer_data::index::info(&sym).unwrap_or_default();
            if info["choice"] == "automatic" {
                return Ok(json!({"symbol": sym, "feed": "automatic"}));
            }
            Ok(json!({"symbol": sym, "feed": info["in_use"], "shows": info["in_use_symbol"]}))
        }
    }
}

// MARK: - Portfolio series

struct DemoLeaf;

impl chartizer_data::portfolio::Leaf for DemoLeaf {
    fn bars(&self, symbol: &str, interval: Interval) -> Result<Vec<chartizer_core::Bar>, chartizer_data::DataError> {
        let seed = symbol.bytes().fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(b as u64));
        Ok(session::demo_bars(400, seed, interval))
    }
    fn currency(&self, _: &str) -> Option<String> {
        Some("USD".into())
    }
    fn dividends(&self, _: &str) -> Vec<chartizer_core::portfolio::Dividend> {
        vec![]
    }
}

fn r2(v: f64) -> Value {
    if v.is_finite() { json!((v * 100.0).round() / 100.0) } else { Value::Null }
}

fn r4(v: f64) -> Value {
    if v.is_finite() { json!((v * 10_000.0).round() / 10_000.0) } else { Value::Null }
}

fn portfolio_series(ctx: &mut Ctx, a: &Args) -> R {
    use chartizer_core::portfolios::PortfoliosFile;
    let file = PortfoliosFile::parse(&ctx.portfolios_text());
    let n = a.need("name")?;
    let p = file
        .portfolios
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(n.trim()) || p.symbol().eq_ignore_ascii_case(n.trim()) || p.id.eq_ignore_ascii_case(n.trim()))
        .cloned()
        .ok_or_else(|| format!("No portfolio {n}; there are: {}", file.portfolios.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")))?;
    let iv = a.str("timeframe").and_then(|t| Interval::from_name(&t)).unwrap_or(Interval::D1);
    let res = if ctx.demo {
        chartizer_data::portfolio::series(&p, iv, &DemoLeaf)
    } else if let Some(r) = super::routed::routed(ctx) {
        // The shell's routing (the Mac's charts: brokers first, its extended-hours setting).
        let leaf = chartizer_data::router::RouteLeaf { route: r.r, tz: r.tz };
        let res = chartizer_data::portfolio::series(&p, iv, &leaf);
        r.finish(ctx);
        res
    } else {
        chartizer_data::portfolio::series(&p, iv, &chartizer_data::portfolio::Net { extended: false })
    }
    .map_err(|e| e.to_string())?;
    let count = a.f64("count").unwrap_or(30.0).max(1.0) as usize;
    let nv = if a.bool("net_volume") == Some(true) || a.str("mode").is_some() {
        let q = json!({"command": "get_net_volume", "args": {"symbol": p.symbol(), "timeframe": iv.name(), "count": count}, "state": {"demo": ctx.demo, "portfolios": ctx.portfolios_text(), "route": ctx.state["route"]}});
        let mut q = q;
        if let Value::Object(m) = &a.0 {
            for k in ["mode", "all_venues", "perps", "filter_outliers", "exclude_venues"] {
                if let Some(v) = m.get(k) {
                    q["args"][k] = v.clone();
                }
            }
        }
        let r = run(None, &q);
        r["ok"].as_bool().filter(|x| *x).map(|_| r["result"].clone())
    } else {
        None
    };
    let start = res.bars.len().saturating_sub(count);
    let names: Vec<String> = p.holdings.iter().map(|h| format!("{}{}", h.holding.symbol, if h.holding.short { " (short)" } else { "" })).collect();
    let rows: Vec<Value> = (start..res.bars.len())
        .map(|k| {
            let b = &res.bars[k];
            let w: Map<String, Value> = names.iter().enumerate().map(|(i, n)| (n.clone(), r4(res.weights.get(k).and_then(|w| w.get(i)).copied().unwrap_or(0.0)))).collect();
            let mut d = json!({"time": iso(b.time), "open": r2(b.open), "high_bound": r2(b.high), "low_bound": r2(b.low), "close": r2(b.close),
                "geometric": r2(res.geometric.get(k).map(|g| g.close).unwrap_or(f64::NAN)), "weights": w});
            if let Some(nv) = &nv {
                if let Some(row) = nv["bars"].as_array().and_then(|rows| rows.iter().find(|r| r["time"] == json!(iso(b.time)))) {
                    d["net_dollar_volume"] = row["net"].clone();
                    d["gross_dollar_volume"] = row["gross"].clone();
                }
            }
            d
        })
        .collect();
    let day = |t: f64| iso(t)[..10].to_string();
    let mut out = json!({
        "symbol": p.symbol(), "timeframe": iv.name(), "bars": rows, "cash": r2(res.cash),
        "started": res.started_at.map(iso), "rebalances": res.rebalances.iter().map(|t| day(*t)).collect::<Vec<_>>(),
        "holdings": p.holdings.iter().enumerate().map(|(k, h)| json!({"symbol": h.holding.symbol, "side": if h.holding.short { "short" } else { "long" },
            "start_weight": h.holding.weight, "weight_now": r2(res.weights.last().and_then(|w| w.get(k)).copied().unwrap_or(0.0) * 100.0),
            "pnl": r2(res.pnl.get(k).copied().unwrap_or(0.0))})).collect::<Vec<_>>(),
        "note": "high_bound / low_bound assume every holding at its extreme at once.",
    });
    if let Some(nv) = nv {
        out["venues"] = nv["venues"].clone();
    }
    Ok(out)
}

// MARK: - Export / import settings

fn bundle(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    use chartizer_core::sync;
    let dir = local_dir(ctx).ok_or("The app didn't say where its settings live")?;
    let path = expand(&a.need("path")?);
    if name == "export_settings" {
        sync::write_atomic(&path, &sync::export_dir(&dir, false)).map_err(|e| e.to_string())?;
        return Ok(json!({"path": path.display().to_string()}));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let changed = sync::import_dir(&dir, &text, false)?;
    crate::sync_call::feeds_follow(&dir, &changed);
    // The files as they are named here, to read again.
    let reload: Vec<&str> = changed.iter().map(|f| sync::local_name(f)).collect();
    ctx.changes.insert("sync".into(), json!({"reload": reload}));
    Ok(json!({"changed": changed}))
}

fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(rest),
        None => PathBuf::from(p),
    }
}

// MARK: - Options builder

/// The desk of the window a command is for.
fn desk_id<'a>(ctx: &Ctx<'a>) -> &'a str {
    ctx.state["desk"].as_str().unwrap_or("")
}

fn day(t: f64) -> String {
    iso(t)[..10].to_string()
}

pub(super) fn round(v: f64, places: i32) -> Value {
    if !v.is_finite() {
        return Value::Null;
    }
    let p = 10f64.powi(places);
    json!((v * p).round() / p)
}

fn leg_info(l: &OptionLeg, k: usize) -> Value {
    let u = l.kind == LegKind::Underlying;
    json!({"leg": k + 1, "type": if u { "shares".to_string() } else { l.kind.name().to_lowercase() }, "quantity": l.quantity,
        "strike": if u { Value::Null } else { round(l.strike, 2) }, "expiry": if u { Value::Null } else { json!(day(l.expiry)) },
        "price": round(l.price, 3), "iv": if u { Value::Null } else { round(l.iv, 4) }})
}

fn payoff_range(s: &OptionStrategy) -> Value {
    match s.view {
        Some(v) => json!({"min": round(v.lo, 2), "max": round(v.hi, 2), "pnl_min": v.pnl_lo.map(|x| round(x, 2)), "pnl_max": v.pnl_hi.map(|x| round(x, 2))}),
        None => Value::Null,
    }
}

fn analysis_info(b: &OptionsDesk, points: usize) -> Value {
    let st = &b.strategy;
    let mut out = json!({"symbol": st.symbol, "name": st.name, "spot": round(b.spot, 2), "multiplier": st.multiplier,
        "model": if st.model == OptionModel::Black76 { "Black-76" } else { "Black-Scholes" }, "rate": round(st.rate, 4),
        "legs": st.legs.iter().enumerate().map(|(k, l)| leg_info(l, k)).collect::<Vec<_>>(), "days_forward": b.days_forward, "iv_change": b.iv_shift,
        "payoff_range": payoff_range(st)});
    let Some(a) = b.analysis(now()) else { return out };
    out["net"] = json!(if a.cost >= 0.0 { format!("debit {:.2}", a.cost) } else { format!("credit {:.2}", -a.cost) });
    out["max_profit"] = a.max_profit.map(|v| round(v, 2)).unwrap_or(json!("unlimited"));
    out["max_loss"] = a.max_loss.map(|v| round(v, 2)).unwrap_or(json!("unlimited"));
    out["breakevens"] = json!(a.breakevens.iter().map(|v| round(*v, 2)).collect::<Vec<_>>());
    out["probability_of_profit"] = a.prob_profit.map(|v| round(v, 3)).unwrap_or(Value::Null);
    out["greeks"] = json!({"delta": round(a.greeks.delta, 2), "gamma": round(a.greeks.gamma, 4), "theta_per_day": round(a.greeks.theta, 2),
        "vega_per_vol_point": round(a.greeks.vega, 2), "rho_per_rate_point": round(a.greeks.rho, 2)});
    out["valued_at_expiry"] = a.expiry.map(|e| json!(day(e))).unwrap_or(Value::Null);
    let step = (a.prices.len() / points.max(2)).max(1);
    out["payoff"] = json!((0..a.prices.len()).step_by(step).map(|i| json!({"price": round(a.prices[i], 2), "at_expiry": round(a.at_expiry[i], 2), "on_date": round(a.at_date[i], 2)})).collect::<Vec<_>>());
    out
}

/// The listed expiry nearest a YYYY-MM-DD day.
fn expiry_near(s: &str, c: Option<&OptionChain>) -> Result<f64, String> {
    let d = oc::parse_day(s).ok_or("Expiry as YYYY-MM-DD")?;
    Ok(match c {
        Some(c) if !c.expiries.is_empty() => c.expiries.iter().copied().fold(c.expiries[0], |a, b| if (b - d).abs() < (a - d).abs() { b } else { a }),
        _ => d + 16.0 * 3600.0,
    })
}

/// A chain for the symbol (and expiry), as `Store.loadOptionChain`.
fn chain_for(sym: &str, expiry: Option<&str>, demo: bool) -> Result<OptionChain, String> {
    let first = load_chain(sym, None, demo)?;
    match expiry {
        Some(e) => {
            let x = expiry_near(e, Some(&first))?;
            if oc::same_day(x, first.expiry) { Ok(first) } else { load_chain(sym, Some(x), demo) }
        }
        None => Ok(first),
    }
}

/// get_option_expiries and get_option_chain: the symbol's listed expiries, or one expiry's chain (the one nearest
/// `expiry`, else the one about a month out, as the Options window opens), `strikes` each side of the money.
pub(super) fn chain_commands(ctx: &Ctx, name: &str, a: &Args) -> R {
    let c = chain_for(&ctx.symbol(a).to_uppercase(), a.str("expiry").as_deref(), ctx.demo)?;
    let t = now();
    let days = |e: f64| chartizer_core::option_chain::dte(e, t);
    if name == "get_option_expiries" {
        return Ok(json!({"symbol": c.symbol, "source": c.source, "expiries": c.expiries.iter().map(|e| json!({"date": day(*e), "days": days(*e)})).collect::<Vec<_>>()}));
    }
    let opt = |v: Option<f64>, places: i32| v.map(|x| round(x, places)).unwrap_or(Value::Null);
    let contract = |q: Option<&chartizer_core::option_chain::OptionContract>| match q {
        None => Value::Null,
        Some(q) => json!({"contract": q.id, "bid": opt(q.bid, 2), "ask": opt(q.ask, 2), "mid": opt(q.mid(), 3), "last": opt(q.last, 2), "change": opt(q.change, 2),
            "volume": q.volume, "open_interest": q.open_interest, "iv": opt(q.iv, 4), "delta": opt(q.greeks.map(|g| g.delta), 4),
            "gamma": opt(q.greeks.map(|g| g.gamma), 5), "theta": opt(q.greeks.map(|g| g.theta), 4), "vega": opt(q.greeks.map(|g| g.vega), 4),
            "rho": opt(q.greeks.map(|g| g.rho), 4), "theoretical": opt(q.theo, 3)}),
    };
    let ks = c.strikes();
    let n = if a.bool("all_strikes") == Some(true) { ks.len() } else { a.f64("strikes").map(|x| x.max(0.0) as usize).unwrap_or(10) };
    let atm = c.atm_strike().unwrap_or(c.underlying);
    let i = ks.iter().position(|k| *k == atm).unwrap_or(0);
    let shown = &ks[i.saturating_sub(n)..(i + n + 1).min(ks.len())];
    Ok(json!({"symbol": c.symbol, "underlying": round(c.underlying, 2), "expiry": day(c.expiry), "days": days(c.expiry), "source": c.source,
        "as_of": iso(c.as_of), "rate": round(c.rate, 4), "dividend_yield": round(c.yield_, 4), "multiplier": c.multiplier, "atm_iv": opt(c.atm_iv(), 4),
        "strikes": shown.iter().map(|k| json!({"strike": k, "call": contract(c.call(*k)), "put": contract(c.put(*k))})).collect::<Vec<_>>()}))
}

/// One leg from an agent's {type, quantity, strike, expiry, price, iv}.
fn add_leg(b: &mut OptionsDesk, d: &Value) -> Result<(), String> {
    let a = Args(d);
    let t = a.str("type").unwrap_or_else(|| "call".into()).to_lowercase();
    let kind = if t.starts_with('c') { LegKind::Call } else if t.starts_with('p') { LegKind::Put } else { LegKind::Underlying };
    let q = a.f64("quantity").map(|x| x as i64).unwrap_or(1);
    let k = a.f64("strike").unwrap_or(b.spot);
    let e = match a.str("expiry") {
        Some(s) => expiry_near(&s, b.chain.as_ref())?,
        None => b.chain.as_ref().map(|c| c.expiry).unwrap_or(now() + 30.0 * 86_400.0),
    };
    let iv = a.f64("iv").map(|v| if v > 3.0 { v / 100.0 } else { v });
    let default_iv = b.chain.as_ref().and_then(|c| c.atm_iv()).unwrap_or(b.default_iv);
    ov::add_theoretical_leg(&mut b.strategy, b.chain.as_ref(), kind, q, k, e, iv, b.spot, default_iv, now());
    if let (Some(px), Some(l)) = (a.f64("price"), b.strategy.legs.last_mut()) {
        l.price = px;
    }
    Ok(())
}

/// A desk to start a strategy on a symbol: its chain (for `expiry`, a YYYY-MM-DD day), or what a future is priced from.
fn start(sym: &str, expiry: Option<&str>, demo: bool) -> Result<OptionsDesk, String> {
    let l = match load_future(sym, demo) {
        Some(f) => f?,
        None => Loaded::Chain(Box::new(chain_for(sym, expiry, demo)?), None),
    };
    Ok(OptionsDesk::on(sym, l, now()))
}

fn saved_list(ctx: &Ctx) -> Vec<chartizer_core::strategies::SavedStrategy> {
    chartizer_core::strategies::parse(&strategies_text(ctx)).unwrap_or_default()
}

/// The Options window for get_state.
pub(super) fn options_state(ctx: &Ctx) -> Value {
    with_desk(desk_id(ctx), |d| {
        json!({"symbol": d.strategy.symbol, "expiry": d.chain.as_ref().map(|c| day(c.expiry)), "strategy_legs": d.strategy.legs.len(),
            "saved_strategies": saved_list(ctx).len(), "payoff_range": payoff_range(&d.strategy)})
    })
}

/// A step on the desk as the window takes it (`OptionsDesk::act`), with strategies.json at hand.
fn window_step(ctx: &mut Ctx, mut step: Value) -> Result<(), String> {
    step["strategies"] = json!(strategies_text(ctx));
    let r = with_desk(desk_id(ctx), |d| d.act(&step, now(), watchlist::new_id));
    if let Some(t) = r.get("strategies") {
        ctx.changes.insert("strategies".into(), t.clone());
    }
    match r.get("failed").and_then(Value::as_str) {
        Some(e) => Err(e.into()),
        None => Ok(()),
    }
}

fn open_options(ctx: &mut Ctx, a: &Args) {
    if a.bool("open").unwrap_or(true) {
        ctx.changes.insert("panel".into(), json!("options"));
    }
}

fn builder(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    use chartizer_core::strategies as sf;
    let demo = ctx.demo;
    match name {
        "list_strategies" => {
            return Ok(Value::Array(saved_list(ctx).iter().map(|s| json!({"name": s.name, "symbol": s.symbol, "legs": sf::to_strategy(s).legs.iter().enumerate().map(|(k, l)| leg_info(l, k)).collect::<Vec<_>>()})).collect()));
        }
        "delete_strategy" => {
            let n = a.need("name")?;
            let id = saved_list(ctx).iter().find(|s| s.name.eq_ignore_ascii_case(&n)).map(|s| s.id.clone()).ok_or_else(|| format!("No strategy named {n}"))?;
            window_step(ctx, json!({"op": "delete", "id": id}))?;
            return Ok(json!(saved_list(ctx).iter().map(|s| s.name.clone()).collect::<Vec<_>>()));
        }
        "set_option_columns" => {
            let catalog = option_column_ids();
            if a.bool("reset") == Some(true) {
                edit_prefs(ctx, |m| {
                    m.remove("options.columns");
                });
            } else if let Some(list) = a.0["columns"].as_array() {
                let cols: Vec<String> = list.iter().map(|c| c.as_str().filter(|c| catalog.iter().any(|x| x == c)).map(String::from).ok_or_else(|| format!("Unknown column {}", c.as_str().map(String::from).unwrap_or_else(|| c.to_string())))).collect::<Result<_, _>>()?;
                if cols.is_empty() {
                    return Err("At least one column".into());
                }
                edit_prefs(ctx, |m| {
                    m.insert("options.columns".into(), json!(cols));
                });
            }
            let m = prefs_map(ctx);
            let cols = pref_strings(&m, "options.columns");
            return Ok(json!(if cols.is_empty() { ov::ChainOptions::default().columns } else { cols }));
        }
        "set_option_strikes" => {
            let d = ov::ChainOptions::default();
            let m = prefs_map(ctx);
            let mut count = m.get("options.strikes").and_then(Value::as_i64).unwrap_or(d.strikes as i64);
            let mut all = m.get("options.allStrikes").and_then(Value::as_bool).unwrap_or(d.all_strikes);
            if a.bool("reset") == Some(true) {
                count = d.strikes as i64;
                all = d.all_strikes;
            }
            if let Some(n) = a.f64("count") {
                count = (n as i64).clamp(3, 60);
                if a.bool("all").is_none() {
                    all = false;
                }
            }
            if let Some(v) = a.bool("all") {
                all = v;
            }
            edit_prefs(ctx, |m| {
                m.insert("options.strikes".into(), json!(count));
                m.insert("options.allStrikes".into(), json!(all));
            });
            return Ok(json!({"count": count, "all": all}));
        }
        _ => {}
    }
    let id = desk_id(ctx);
    match name {
        // The builder's strategy as it stands (an empty one before any), valued days_forward ahead with an IV change.
        "get_payoff" => {
            return Ok(with_desk(id, |b| {
                if let Some(d) = a.f64("days_forward") {
                    b.days_forward = d.max(0.0);
                }
                if let Some(v) = a.f64("iv_change") {
                    b.iv_shift = v.clamp(-0.9, 2.0);
                }
                analysis_info(b, a.f64("points").map(|p| p as usize).unwrap_or(25))
            }));
        }
        "build_strategy" | "apply_preset" => {
            let sym = ctx.symbol(a).to_uppercase();
            let mut b = start(&sym, a.str("expiry").as_deref(), demo)?;
            if let Some(p) = a.str("preset") {
                let pr = chartizer_core::presets::named(&p).ok_or_else(|| if name == "apply_preset" { format!("Unknown preset {p}. See list_strategy_presets.") } else { format!("Unknown preset {p}") })?;
                let next = b.chain.as_ref().and_then(|c| ov::later_expiry(pr, c)).and_then(|e| load_chain(&sym, Some(e), demo).ok());
                b.build(pr.name, a.f64("width").map(|w| w as i64).unwrap_or(1), next.as_ref(), now());
            } else if let Some(legs) = a.0["legs"].as_array() {
                b.strategy.name = "Custom".into();
                for d in legs {
                    add_leg(&mut b, d)?;
                }
            } else {
                return Err("Give a preset or legs".into());
            }
            with_desk(id, |d| {
                // The date and volatility the payoff is valued at stay with the symbol.
                if d.strategy.symbol.eq_ignore_ascii_case(&sym) {
                    (b.days_forward, b.iv_shift) = (d.days_forward, d.iv_shift);
                }
                let mut b = b.in_place_of(Some(std::mem::take(d)));
                b.demo = demo;
                *d = b;
            });
            open_options(ctx, a);
        }
        "add_option_leg" => {
            // No strategy yet: one starts on the chart's symbol.
            let sym = ctx.symbol(a).to_uppercase();
            with_desk(id, |d| {
                d.demo = demo;
                if d.strategy.symbol.is_empty() {
                    d.act(&json!({"op": "symbol", "symbol": sym}), now(), watchlist::new_id);
                }
            });
            load_desk(id);
            with_desk(id, |b| match b.error() {
                Some(e) => Err(e.to_string()),
                None => add_leg(b, a.0),
            })?;
        }
        "remove_option_leg" => with_desk(id, |b| {
            if a.bool("all") == Some(true) {
                b.strategy.legs.clear();
                return Ok(());
            }
            let n = a.f64("leg").map(|x| x as i64).unwrap_or(0);
            if n < 1 || n as usize > b.strategy.legs.len() {
                return Err("No such leg".to_string());
            }
            b.strategy.legs.remove(n as usize - 1);
            Ok(())
        })?,
        "set_payoff_range" => {
            let r = with_desk(id, |b| {
                if a.bool("reset") == Some(true) {
                    b.zoom_to(None);
                    return Ok(payoff_range(&b.strategy));
                }
                let an = b.analysis(now()).ok_or("No strategy: add legs first.")?;
                let lo = a.f64("min").or(an.prices.first().copied()).unwrap_or(0.0);
                let hi = a.f64("max").or(an.prices.last().copied()).unwrap_or(1.0);
                if hi <= lo {
                    return Err("max must be above min".to_string());
                }
                let mut pl = a.f64("pnl_min").or(b.strategy.view.and_then(|v| v.pnl_lo));
                let mut ph = a.f64("pnl_max").or(b.strategy.view.and_then(|v| v.pnl_hi));
                if pl.is_none() != ph.is_none() {
                    let ys: Vec<f64> = an.at_expiry.iter().chain(an.at_date.iter()).copied().collect();
                    pl = pl.or(Some(ys.iter().copied().fold(0.0, f64::min)));
                    ph = ph.or(Some(ys.iter().copied().fold(0.0, f64::max)));
                }
                if let (Some(l), Some(h)) = (pl, ph) {
                    if h <= l {
                        return Err("pnl_max must be above pnl_min".into());
                    }
                }
                b.zoom_to(Some(PayoffView::clamped(lo, hi, b.spot, pl, ph)));
                Ok(payoff_range(&b.strategy))
            })?;
            // A saved strategy keeps its zoom.
            window_step(ctx, json!({}))?;
            return Ok(r);
        }
        "save_strategy" => {
            window_step(ctx, json!({"op": "save", "name": a.need("name")?}))?;
            return Ok(json!(saved_list(ctx).iter().map(|s| s.name.clone()).collect::<Vec<_>>()));
        }
        "load_strategy" => {
            let n = a.need("name")?;
            let st = saved_list(ctx).into_iter().find(|s| s.name.eq_ignore_ascii_case(&n)).ok_or_else(|| format!("No strategy named {n}"))?;
            with_desk(id, |d| {
                d.demo = demo;
                d.show_saved(&st);
            });
            load_desk(id);
            if let Some(s) = ctx.s.as_deref_mut() {
                if s.symbol != st.symbol {
                    s.symbol = st.symbol.clone();
                    ctx.chart_changed();
                    ctx.reload();
                }
            }
            ctx.changes.insert("panel".into(), json!("options"));
        }
        _ => return Err(format!("Unknown command {name}")),
    }
    Ok(with_desk(id, |b| analysis_info(b, 25)))
}

#[cfg(test)]
mod synced_tests {
    use super::*;

    #[test]
    fn an_older_step_takes_what_a_sync_brought() {
        let lists = |s: Value| json!({"watchlists": [{"id": "A", "name": "Tech", "symbols": s}]}).to_string();
        let f = ("watchlists.json", Some(lists(json!(["AAPL", "AMD"]))), lists(json!(["AAPL", "AMD", "NVDA"])));
        // The step before AMD was added here.
        let mut s = Snap { cell: Value::Null, desk: Value::Null, chart: json!({"prefs": {"chart.eth": false}}), files: json!({"watchlists": lists(json!(["AAPL"]))}), builder: Value::Null, window: Value::Null };
        snap_takes(&mut s, &f);
        let v: Value = serde_json::from_str(s.files["watchlists"].as_str().unwrap()).unwrap();
        assert_eq!(v["watchlists"][0]["symbols"], json!(["AAPL", "NVDA"]));
        snap_takes(&mut s, &("prefs.json", Some("{}".into()), json!({"chart.eth": !chartizer_core::prefs::default_of("chart.eth").as_bool().unwrap()}).to_string()));
        assert_eq!(s.chart["prefs"]["chart.eth"], !chartizer_core::prefs::default_of("chart.eth").as_bool().unwrap());

        // A step from before there was a file: all of it came with the sync; or a part, beside what was made here since.
        let two = r#"[{"id":"B","name":"b"}]"#;
        let mut s = Snap { files: json!({"portfolios": "", "strategies": ""}), ..s };
        snap_takes(&mut s, &("portfolios.json", None, two.into()));
        snap_takes(&mut s, &("strategies.json", Some(r#"[{"id":"A","name":"a"}]"#.into()), r#"[{"id":"A","name":"a"},{"id":"B","name":"b"}]"#.into()));
        for k in ["portfolios", "strategies"] {
            assert_eq!(serde_json::from_str::<Value>(s.files[k].as_str().unwrap()).unwrap(), serde_json::from_str::<Value>(two).unwrap(), "{k}");
        }

        let layouts = |ids: &[&str]| json!({"layouts": ids.iter().map(|i| json!({"id": i, "name": i})).collect::<Vec<_>>()}).to_string();
        let mut s = Snap { files: json!({"layouts": ""}), ..s };
        snap_takes(&mut s, &("layouts.json", Some(layouts(&["A"])), layouts(&["A", "B"])));
        let v: Value = serde_json::from_str(s.files["layouts"].as_str().unwrap()).unwrap();
        assert_eq!(v["layouts"].as_array().unwrap().iter().map(|l| l["id"].clone()).collect::<Vec<_>>(), ["B"]);

        let mut m = json!({"chart": "{\"prefs\":{}}", "shell": {"watchlists": [{"id": "A", "name": "Tech", "symbols": ["AAPL"]}], "flags": {"AAPL": "red"}}});
        shell_takes(&mut m, &f);
        shell_takes(&mut m, &("prefs.json", Some(r#"{"watchlist.flags":{"AAPL":"red","AMD":"red"}}"#.into()), r#"{"watchlist.flags":{"AAPL":"red","AMD":"red","NVDA":"blue"}}"#.into()));
        assert_eq!(m["shell"]["watchlists"][0]["symbols"], json!(["AAPL", "NVDA"]));
        assert_eq!(m["shell"]["flags"], json!({"AAPL": "red", "NVDA": "blue"}));
    }
}
