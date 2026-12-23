//! More of the Swift bridge's JSON functions (`cz_swift_call`, `{"fn":"swift.<name>", …}`; swift_call.rs has the
//! encoding): the small pure functions whose answer the Mac and iOS apps take in a form of their own.

use crate::swift_call::{flag, interval, st, R};
use chartizer_core::timezones as tzs;
use serde_json::{json, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    Some(match f {
        "dateParse" => Ok(json!({"r": crate::date_parse(v)})),
        // A quote's text (format.rs `quote_text`): {q: [price, previousClose, ext?, extLabel?]}.
        "quoteText" => Ok(crate::quote_text_of(&v["q"])),
        // The iCloud sync's status line (CloudSync.swift's state): {"state","synced","changes","error"}.
        "syncStatusText" => {
            let changes: Vec<String> = chartizer_core::texts(&v["changes"]);
            let text = chartizer_core::settings_ui::sync_status(v["state"].as_str().unwrap_or("off"), v["synced"] == true, &changes, v["error"].as_str());
            Ok(json!({"text": text}))
        }
        // What a live quote does to a chart's newest bar (live.rs, with the symbol's trading periods from pace.rs):
        // {"bar": one bar, "symbol", "interval", "eth", "quote": {"price","time"?,"ext"?,"extTime"?,"session"?},
        // "traded"? (the size traded so far) and "seen"? (that at the last call), "now"?} → {"r": null} (nothing), {"move": bar} or {"add": bar}.
        "liveStep" => (|| {
            let bars = crate::swift_call::dec_bars(&v["bar"])?;
            let last = bars.last().ok_or("liveStep: no bar")?;
            let q = chartizer_core::symbols::LiveQuote::from_json(&v["quote"]).ok_or("liveStep: no price")?;
            let sym = st(&v["symbol"]);
            let now = v["now"].as_f64().unwrap_or_else(chartizer_data::net::now);
            let rules = chartizer_data::pace::live_rules(sym, q.time, flag(&v["eth"]), now);
            let tz = tzs::exchange_zone(sym);
            let volume = v["traded"].as_f64().map_or(0.0, |t| chartizer_core::live::volume_since(v["seen"].as_f64(), t));
            Ok(match chartizer_core::live::step(last, interval(&v["interval"])?, tz, &q, now, volume, rules) {
                chartizer_core::live::Step::None => json!({ "r": null }),
                chartizer_core::live::Step::Move(b) => json!({ "move": crate::swift_call::enc_bars(&[b]) }),
                chartizer_core::live::Step::Add(b) => json!({ "add": crate::swift_call::enc_bars(&[b]) }),
            })
        })(),
        // A timeframe's facts; `{}` when the name isn't one ("60m" is "1h").
        "interval" => Ok(chartizer_core::Interval::from_name(st(&v["name"])).map_or(json!({}), |i| {
            json!({"name": i.name(), "long": i.long_name(), "intraday": i.is_intraday(), "custom": i.is_custom()})
        })),
        _ => return None,
    })
}
