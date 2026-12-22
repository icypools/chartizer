//! More of the Swift bridge's JSON functions (`cz_swift_call`, `{"fn":"swift.<name>", …}`; swift_call.rs has the
//! encoding): the small pure functions the Mac and iOS apps keep no Swift copy of. Symbols and instruments, time
//! zones, futures names, option days, indicator metadata, moving averages, formulas and option strategies. The ones
//! called on every frame or bar have direct calls in swift_fast.rs instead.

use crate::swift_call::{flag, int, interval, num, opt_hex, st, zone, R};
use chartizer_core::futures::Now;
use chartizer_core::instrument::Instrument;
use chartizer_core::timezones as tzs;
use serde_json::{json, Map, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    Some(match f {
        // The settings sync's pass over files the app reads and writes, and what its page offers (sync_call.rs).
        "syncPass" | "syncPassDone" | "syncPlaces" | "syncFromFile" => Ok(crate::sync_call::call(v)),
        "stylePage" => Ok(chartizer_core::style_ui::page(&v["style"], &v["applied"], &v["prefs"], st(&v["tint"]))),
        "styleEdit" => Ok(chartizer_core::style_ui::edit(st(&v["row"]), &v["value"])),
        "dateParse" => Ok(json!({"r": crate::date_parse(v)})),
        "words" => Ok(chartizer_core::words::all(st(&v["platform"]))),
        // A quote's text (format.rs `quote_text`): {q: [price, previousClose, ext?, extLabel?]}.
        "quoteText" => Ok(crate::quote_text_of(v["symbol"].as_str().unwrap_or(""), &v["q"])),
        "listView" | "listMenu" | "listRun" | "searchView" | "searchChoice" => Ok(crate::list_call(f, v)),
        // The iCloud sync's status line (CloudSync.swift's state): {"state","synced","changes","error"}.
        "syncStatusText" => {
            let changes: Vec<String> = v["changes"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
            let text = chartizer_core::settings_ui::sync_status(v["state"].as_str().unwrap_or("off"), v["synced"] == true, &changes, v["error"].as_str());
            Ok(json!({"text": text}))
        }
        "toggleSection" => Ok(json!({"collapsed": chartizer_core::watchlist::set_collapsed(st(&v["list"]), st(&v["name"]), None, &crate::texts(&v["collapsed"]))})),
        "moveColors" => Ok(chartizer_core::format::move_colors()),
        "stepperText" => Ok(json!({"text": chartizer_core::settings_ui::stepper_label(&v["row"], v["value"].as_i64().unwrap_or(0))})),
        "settingsUi" => Ok(chartizer_core::settings_ui::all(v["platform"].as_str().unwrap_or(""), &v["prefs"])),
        "screenLayout" => Ok(chartizer_core::screen::layout(v["width"].as_f64().unwrap_or(0.0), v["height"].as_f64().unwrap_or(0.0))),
        // What a live quote does to a chart's newest bar (live.rs, with the symbol's trading periods from pace.rs):
        // {"bar": one bar, "symbol", "interval", "eth", "quote": {"price","time"?,"ext"?,"extTime"?,"session"?},
        // "volume"?, "now"?} → {"r": null} (nothing), {"move": bar} or {"add": bar}.
        "liveStep" => (|| {
            let bars = crate::swift_call::dec_bars(&v["bar"])?;
            let last = bars.last().ok_or("liveStep: no bar")?;
            let q = chartizer_core::symbols::LiveQuote::from_json(&v["quote"]).ok_or("liveStep: no price")?;
            let sym = st(&v["symbol"]);
            let now = v["now"].as_f64().unwrap_or_else(chartizer_data::net::now);
            let rules = chartizer_data::pace::live_rules(sym, q.time, flag(&v["eth"]), now);
            let tz = tzs::exchange_zone(sym);
            Ok(match chartizer_core::live::step(last, interval(&v["interval"])?, tz, &q, now, v["volume"].as_f64().unwrap_or(0.0), rules) {
                chartizer_core::live::Step::None => json!({ "r": null }),
                chartizer_core::live::Step::Move(b) => json!({ "move": crate::swift_call::enc_bars(&[b]) }),
                chartizer_core::live::Step::Add(b) => json!({ "add": crate::swift_call::enc_bars(&[b]) }),
            })
        })(),
        "tzZone" => tz_zone(v),
        "tzOffset" => Ok(json!({ "r": tzs::offset_label(int(&v["secs"]).unwrap_or(0)) })),
        "tzAbbr" => Ok(json!({ "r": st(&v["id"]).parse::<chrono_tz::Tz>().ok().map(|z| tzs::abbr(z, num(&v["t"]).unwrap_or(0.0))) })),
        "tzPicker" => Ok(json!({ "sections": tzs::picker(st(&v["query"]), &crate::texts(&v["recents"]), st(&v["symbol"])) })),
        "datePresets" => Ok(json!({ "r": crate::call(&json!({"fn": "datePresets", "zone": v["zone"], "offset": v["offset"], "now": v["now"]})) })),
        // Each drawing tool's title and the clicks it takes, by name.
        "tools" => Ok(chartizer_core::drawings::DrawingTool::ALL.iter().map(|t| (t.name().to_string(), json!({"title": t.title(), "clicks": t.clicks(), "favorite": t.favorite(), "hint": t.tap_hint()}))).collect::<serde_json::Map<_, _>>().into()),
        "chartTypeButton" => Ok(chartizer_core::menus::chart_type_button(v)),
        "intervalName" => Ok(json!({ "r": chartizer_core::model::Interval::from_name(st(&v["interval"])).map(|i| i.long_name()) })),
        "tzTitle" => Ok(json!({ "r": tzs::title_with(st(&v["setting"]), st(&v["zone"]), int(&v["secs"]).unwrap_or(0)) })),
        "tzRecent" => {
            let rec: Vec<String> = v["recents"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            Ok(json!({ "r": tzs::note_recent(&rec, st(&v["id"])) }))
        }
        _ => return None,
    })
}

/// `t` (seconds since 1970) and `tz` (the device's zone): the clock the Swift code read.
fn now(v: &Value) -> Result<Now, String> {
    Ok(Now::new(num(&v["t"])?, zone(&v["tz"])?))
}

// MARK: - Time zones

/// `{"setting","symbol","perp":[symbols shown from a perpetual],"t","tz"}` → the zone's id (ChartTimeZone.zone).
fn tz_zone(v: &Value) -> R {
    let n = now(v)?;
    let (setting, symbol) = (st(&v["setting"]), st(&v["symbol"]));
    let exchange = || tzs::exchange_zone_at(symbol, n).name().to_string();
    let id = match setting {
        tzs::EXCHANGE => exchange(),
        tzs::UTC => "UTC".to_string(),
        tzs::LOCAL => n.tz.name().to_string(),
        other => match other.parse::<chrono_tz::Tz>() {
            Ok(z) => z.name().to_string(),
            Err(_) => exchange(),
        },
    };
    Ok(json!({ "r": id }))
}

// MARK: - Instruments

pub(crate) fn inst_json(i: &Instrument) -> Value {
    let mut m = Map::new();
    m.insert("assetClass".into(), json!(i.asset_class.name()));
    m.insert("root".into(), json!(i.root));
    let mut put = |k: &str, x: Value| {
        if !x.is_null() {
            m.insert(k.into(), x);
        }
    };
    put("venue", json!(i.venue));
    put("currency", json!(i.currency));
    put("continuous", json!(i.continuous));
    put("contractMonth", json!(i.contract_month));
    put("contractYear", json!(i.contract_year));
    put("expiry", json!(i.expiry));
    put("right", json!(i.right.map(|r| r.code())));
    put("strike", opt_hex(i.strike));
    m.insert("perp".into(), json!(i.perp));
    Value::Object(m)
}
