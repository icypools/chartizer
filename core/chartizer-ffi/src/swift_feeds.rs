//! What a symbol is and where its prices come from, for the Swift apps (SymbolInfo.swift).

use crate::swift_call::{st, R};
use chartizer_core::{feeds, names, symbols, validate};
use chartizer_data::{crypto, index};
use serde_json::{json, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    Some(match f {
        "symbolInfo" => Ok(symbol_info(st(&v["symbol"]), v["futuresNames"] == true, v["full"] == true)),
        // The feed picks ("crypto.feeds", "index.feeds") as prefs.json holds them now.
        "feedPicks" => {
            chartizer_data::crypto::load_feeds(&v["prefs"].to_string());
            Ok(json!({}))
        }
        "feedMenu" => Ok(crate::feed_menu(v)),
        "curveView" => Ok(crate::curve_call(v)),
        "curveToggle" => Ok(json!({"overlays": chartizer_core::curve_view::toggled(st(&v["overlays"]), st(&v["id"]))})),
        // Runs a source menu's item for a symbol ({prefs: prefs.json's text, symbol, id}): "feed:<market>" (crypto; empty:
        // the default) and "indexFeed:<kind>" → {"prefs": the keys to save}, the charts to load again; "addRow:<symbol>"
        // → {"listEdit"}.
        "feedPick" => {
            let (sym, text) = (st(&v["symbol"]), st(&v["prefs"]));
            let (kind, arg) = st(&v["id"]).split_once(':').unwrap_or_default();
            let next = match kind {
                "feed" => Ok(("crypto.feeds", chartizer_core::crypto::set_feed_in_prefs(text, sym, Some(arg)))),
                "indexFeed" => index::set_choice(text, sym, Some(arg).filter(|a| !a.is_empty())).map(|t| ("index.feeds", t)),
                "addRow" => return Some(Ok(json!({"listEdit": {"op": "add", "symbol": arg}}))),
                _ => return Some(Ok(json!({}))),
            };
            next.map(|(k, t)| json!({"prefs": {k: chartizer_core::prefs::parse_file(&t).and_then(|m| m.get(k).cloned())}}))
        }
        // The funding and open interest under a perpetual's chart: the symbol's own, the picked feed's or the one an index
        // name is shown from (blocks): `{"perp", "line": text | null, "everyMs": when to ask again}`.
        "perpLine" => {
            let sym = st(&v["symbol"]);
            let picked = index::perp_of(sym).map(str::to_string).or_else(|| crypto::feed(sym));
            let perp = picked.as_deref().unwrap_or(sym);
            let shown = symbols::is_perp(perp) || crypto::pair(perp).is_some_and(|p| p.perp);
            let stats = || if v["demo"] == true {
                let r = crate::control::run(None, &json!({"command": "get_perp_stats", "args": {"symbol": perp}, "state": {"demo": true}}));
                Some(r["result"].clone())
            } else {
                crypto::perp_stats(perp)
            };
            Ok(json!({ "perp": shown, "line": shown.then(stats).flatten().map(|s| index::perp_line(&s)), "everyMs": index::PERP_LINE_EVERY_S * 1000 }))
        }
        "validateList" => Ok(json!({
            "symbols": validate::SYMBOLS.iter().map(|(f, s)| json!([f, s])).collect::<Vec<_>>(),
            "intervals": validate::INTERVALS.iter().map(|i| i.name()).collect::<Vec<_>>(),
        })),
        "validateReport" => validate_report(v),
        _ => return None,
    })
}

/// The CHARTIZER_VALIDATE table: `rows` are `{"feed","symbol","interval","bars"}` or, for a failed fetch, `"error"`.
fn validate_report(v: &Value) -> R {
    let mut rows = vec![];
    for r in v["rows"].as_array().into_iter().flatten() {
        let iv = chartizer_core::Interval::from_name(st(&r["interval"])).ok_or("interval")?;
        let (feed, sym) = (st(&r["feed"]), st(&r["symbol"]));
        rows.push(match r["error"].as_str() {
            Some(e) => validate::Row { error: Some(e.to_string()), ..validate::Row::new(feed, sym, iv) },
            None => validate::check(feed, sym, iv, &crate::swift_call::dec_bars(&r["bars"])?),
        });
    }
    Ok(json!({ "text": validate::table(&rows) }))
}

/// Everything the views show of a symbol: its names, its badge, whether it is a formula, and its source menu's kind.
fn symbol_info(sym: &str, futures_names: bool, full: bool) -> Value {
    let n = names::now();
    json!({
        "formula": chartizer_core::expr::Expr::parse(sym).is_some(),
        "subtitle": names::subtitle(sym, futures_names, full, n),
        "name": names::describe(sym, n).map(|d| d.0),
        "legend": names::legend_label(sym, n),
        "delay": index::delay_json(sym),
        "currency": chartizer_data::currency(sym),
        "roundTheClock": feeds::around_the_clock(sym),
        "sourceMenu": symbols::crypto_product(sym).is_some() || symbols::feed_family(sym).is_some(),
    })
}

