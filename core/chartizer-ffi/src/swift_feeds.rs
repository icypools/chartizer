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
        // A perpetual's funding and open interest, or an index name's shown from one (blocks): `{"perp", "line": text | null}`.
        "perpLine" => {
            let sym = st(&v["symbol"]);
            let perp = index::perp_of(sym).unwrap_or(sym);
            let shown = symbols::is_perp(perp) || crypto::pair(perp).is_some_and(|p| p.perp);
            Ok(json!({ "perp": shown, "line": shown.then(|| crypto::perp_stats(perp)).flatten().map(|s| index::perp_line(&s)) }))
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

