//! Checks an app runs when asked to at its start (debug hooks), each on the core's own data and files.
//!
//! - `validate` {"spec"?} → {"text"}: every feed's bars in every timeframe looked over (validate.rs), from the free
//!   sources alone. `spec` "SYMBOL|timeframe|time prefix": the bars around that time (UTC) instead. Blocks for minutes.
//! - `firstRun` {"window"} → {"ok","differences",…}: a fresh install shows the shipped defaults (ui_state.rs).
//! - `probe` {"window"} → what a gesture changes (lists, layouts, zoom, drawings, the payoff's view), for the UI tests.
//! - `fakeTicks` {"window","up"}: a trade's flash on the list's first symbols and the chart's.

use chartizer_core::docs::{self, Doc};
use chartizer_core::{ui_state, validate, watchlist, Interval};
use chartizer_data::router::{self, Route};
use serde_json::{json, Value};

pub(crate) fn call(name: &str, v: &Value) -> Option<Value> {
    Some(match name {
        "validate" => json!({"text": v["spec"].as_str().map_or_else(all, around)}),
        "firstRun" => first_run(v["window"].as_str().unwrap_or("")),
        "probe" => probe(v["window"].as_str().unwrap_or("")),
        "fakeTicks" => {
            let (listed, chart) = (listed(), crate::windows::chart_state(v["window"].as_str().unwrap_or("")).and_then(|(_, s)| s["symbol"].as_str().map(String::from)));
            listed.iter().chain(chart.iter().filter(|s| !listed.contains(s))).for_each(|s| chartizer_data::stream::force_flash(s, v["up"] == true));
            json!({})
        }
        _ => return None,
    })
}

fn bars(symbol: &str, interval: Interval) -> Result<Vec<chartizer_core::Bar>, String> {
    let free = Route { extended: false, brokers: false };
    router::bars(symbol, interval, free, chartizer_core::timezones::local_zone()).map_err(|e| e.to_string())
}

fn all() -> String {
    let mut rows = vec![];
    for (feed, symbol) in validate::SYMBOLS {
        for i in validate::INTERVALS {
            rows.push(match bars(symbol, i) {
                Ok(b) => validate::check(feed, symbol, i, &b),
                Err(e) => validate::Row { error: Some(e.chars().take(60).collect()), ..validate::Row::new(feed, symbol, i) },
            });
        }
    }
    validate::table(&rows)
}

fn around(spec: &str) -> String {
    let mut f = spec.split('|');
    let symbol = f.next().unwrap_or("");
    let interval = f.next().and_then(Interval::from_name).unwrap_or(chartizer_core::session::defaults::INTERVAL);
    let at = f.next().unwrap_or("");
    let b = bars(symbol, interval).unwrap_or_default();
    let time = |b: &chartizer_core::Bar| validate::minute(b.time);
    let Some(i) = b.iter().position(|b| time(b).starts_with(at)) else { return String::new() };
    b[i.saturating_sub(4)..(i + 5).min(b.len())].iter().map(|b| format!("{} {} {} {} {} {}\n", time(b), b.open, b.high, b.low, b.close, b.volume)).collect()
}

/// The first symbols of the list shown.
fn listed() -> Vec<String> {
    let f = watchlist::WatchlistFile::stored(&docs::text(Doc::Watchlists));
    chartizer_core::list_ui::shown(&f).into_iter().flat_map(|l| l.symbols.iter()).filter(|s| !watchlist::is_header(s)).take(8).cloned().collect()
}

fn probe(window: &str) -> Value {
    let Some((chart, shown)) = crate::windows::chart_state(window) else { return Value::Null };
    let f = watchlist::WatchlistFile::stored(&docs::text(Doc::Watchlists));
    let list = chartizer_core::list_ui::shown(&f);
    let (mut sections, mut name) = (serde_json::Map::new(), "");
    for s in list.into_iter().flat_map(|l| &l.symbols) {
        if let Some(n) = watchlist::section(s) {
            name = n;
            sections.insert(name.into(), json!([]));
        } else if let Some(Value::Array(l)) = sections.get_mut(name) {
            l.push(json!(s));
        }
    }
    let layouts = crate::call(&json!({"fn": "windowRead", "window": window, "op": "layoutMenu"}))["result"].take();
    let strategy = crate::call(&json!({"fn": "optionsState", "desk": window}))["strategy"].take();
    let mut p = crate::charts::with(chart, |s| {
        let tool = s.command(&json!({"cmd": "drawState"}));
        json!({
            "bars": s.chart.bars.len(), "drawings": s.drawings.get(&s.symbol).map_or(0, Vec::len), "tool": tool["tool"], "magnet": tool["magnet"],
            "studies": s.studies.iter().map(|r| r.study.kind.name()).collect::<Vec<_>>(),
        })
    })
    .unwrap_or_default();
    p["symbol"] = shown["symbol"].clone();
    p["list"] = json!(list.map(|l| &l.name));
    p["sections"] = json!(sections);
    p["layout"] = layouts["name"].clone();
    p["layouts"] = layouts["layouts"].as_array().into_iter().flatten().map(|l| l["name"].clone()).collect();
    p["zoom"] = chartizer_core::swift_json::parse_serialization(&docs::text(Doc::Settings)).map_or(json!({}), |s| s["zoom"].clone());
    p["legs"] = json!(strategy["legs"].as_array().map_or(0, Vec::len));
    p["payoff"] = if strategy["view"].is_object() { json!({"lo": strategy["view"]["lo"], "hi": strategy["view"]["hi"]}) } else { json!({}) };
    p
}

fn first_run(window: &str) -> Value {
    let mut s = crate::windows::capture(window);
    let p = chartizer_core::prefs::values(&docs::text(Doc::Prefs), &["appearance", "lightTheme", "darkTheme", "chart.timeZone", "chart.showLocalTime", "chart.rightMargin"]);
    for (to, from) in [("appearance", "appearance"), ("lightTheme", "lightTheme"), ("darkTheme", "darkTheme"), ("chartTimeZone", "chart.timeZone"), ("showLocalTime", "chart.showLocalTime"), ("rightMargin", "chart.rightMargin")] {
        s[to] = p[from].clone();
    }
    s["studies"] = s["studies"].as_array().into_iter().flatten().map(|x| x["kind"].clone()).collect();
    s["layerOrder"] = s["layers"].take();
    let named = |l: Vec<watchlist::Watchlist>| l.into_iter().map(|w| std::iter::once(w.name).chain(w.symbols).collect::<Vec<_>>()).collect::<Vec<_>>();
    s["watchlists"] = json!(named(watchlist::WatchlistFile::stored(&docs::text(Doc::Watchlists)).watchlists));
    ui_state::first_run_report(&s, &named(watchlist::defaults(String::new())))
}
