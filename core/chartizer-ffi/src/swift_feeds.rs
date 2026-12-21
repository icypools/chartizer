//! FeedDelay and IndexCFD for the Swift apps (FeedDelay.swift, IndexCFD.swift): the rules are chartizer_core::feeds and
//! symbols.rs; Swift passes the saved pick (prefs.json "index.feeds") and whether a connected broker carries the future.

use crate::swift_call::{num, st, zone, R};
use chartizer_core::feeds::{self, FeedDelay};
use chartizer_core::futures::Now;
use chartizer_core::symbols::{self, IndexFamily, IndexKind, HIP3_PERPS, INDEX_FAMILIES};
use chartizer_core::validate;
use serde_json::{json, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    Some(match f {
        "feedDelay" => now(v).map(|n| delay_json(chartizer_data::fred::badge(st(&v["raw"]), feeds::feed_delay(st(&v["raw"]), v["effective"].as_str(), n)))),
        "indexFamilies" => Ok(json!({
            "families": INDEX_FAMILIES.iter().map(|f| json!({ "name": f.name, "aliases": f.aliases, "cash": f.cash, "futures": f.futures, "perp": f.perp,
                "cashRow": f.row_symbol(IndexKind::Cash) })).collect::<Vec<_>>(),
            "hip3": HIP3_PERPS.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
            "markQuoted": symbols::HIP3_MARK_QUOTED,
        })),
        "indexFamily" => Ok(json!({ "r": symbols::feed_family(st(&v["raw"])).map(|f| f.name) })),
        "indexAutomatic" => family(v).map(|f| json!({ "r": feeds::index_automatic(f, v["live"].as_bool().unwrap_or(false)).name() })),
        "indexKind" => Ok(json!({ "r": feeds::index_kind(st(&v["raw"]), v["choice"].as_str(), v["live"].as_bool().unwrap_or(false)).map(|k| k.name()) })),
        "indexTitle" => family(v).and_then(|f| Ok(json!({ "r": symbols::index_source_title(f, kind(v)?) }))),
        "indexFreshness" => family(v).and_then(|f| Ok(json!({ "r": feeds::index_freshness(f, kind(v)?, v["via"].as_str(), now(v)?) }))),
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

fn now(v: &Value) -> Result<Now, String> {
    Ok(Now::new(num(&v["t"])?, zone(&v["tz"])?))
}

fn family(v: &Value) -> Result<&'static IndexFamily, String> {
    INDEX_FAMILIES.iter().find(|f| f.name == st(&v["family"])).ok_or_else(|| "family".to_string())
}

fn kind(v: &Value) -> Result<symbols::IndexKind, String> {
    feeds::index_kind_named(st(&v["kind"])).ok_or_else(|| "kind".to_string())
}

fn delay_json(d: Option<FeedDelay>) -> Value {
    match d {
        Some(FeedDelay::Delayed { minutes, ref source }) => json!({ "kind": "delayed", "minutes": minutes, "source": source, "tooltip": d.as_ref().unwrap().tooltip() }),
        Some(FeedDelay::EndOfDay { ref source }) => json!({ "kind": "eod", "source": source, "tooltip": d.as_ref().unwrap().tooltip() }),
        None => json!({ "kind": null }),
    }
}
