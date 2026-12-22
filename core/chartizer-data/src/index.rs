//! CFD index names (NAS100, US500 …) on every platform (IndexCFD.swift): the market picked for each in prefs.json
//! ("index.feeds", loaded with the crypto feed picks), else futures when a connected broker carries them, else the
//! perpetual, else the cash index (chartizer_core::feeds). Bars and quotes of an index name are its market's.

use chartizer_core::feeds::{self, FeedDelay};
use chartizer_core::futures::Now;
use chartizer_core::symbols::{self, IndexFamily};
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};

fn picks() -> &'static Mutex<Value> {
    static P: OnceLock<Mutex<Value>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(json!({})))
}

/// The picks from prefs.json's parsed text (crypto::load_feeds calls this); whether they changed.
pub(crate) fn load(prefs: &Value) -> bool {
    feeds::set_in_use(|raw| {
        let f = symbols::feed_family(raw)?;
        feeds::index_kind(raw, choice(raw).as_deref(), futures_broker(f).is_some())
    });
    let new = prefs.get("index.feeds").filter(|x| x.is_object()).cloned().unwrap_or_else(|| json!({}));
    picks().lock().is_ok_and(|mut p| std::mem::replace(&mut *p, new.clone()) != new)
}

/// The market picked for an index name, if any.
pub fn choice(raw: &str) -> Option<String> {
    picks().lock().ok()?.get(raw.to_uppercase())?.as_str().map(String::from)
}

/// The connected broker that carries a family's future, if any.
pub fn futures_broker(f: &IndexFamily) -> Option<&'static str> {
    let fut = f.futures?;
    let now = Now::new(crate::net::now(), chrono_tz::America::New_York);
    crate::broker::active(crate::broker::Capability::Bars).into_iter().find(|(b, _)| crate::broker::broker_symbol(fut, *b, now).is_some()).map(|(b, _)| b.title())
}

/// The symbol whose prices an index name shows, or None for any other symbol.
pub fn effective(raw: &str) -> Option<&'static str> {
    let f = symbols::feed_family(raw)?;
    feeds::index_effective(raw, choice(raw).as_deref(), futures_broker(f).is_some())
}

/// The market to read `raw` from, when that is another symbol than `raw` itself (CL1! on its future is CL1!).
pub fn redirect(raw: &str) -> Option<&'static str> {
    effective(raw).filter(|e| !e.eq_ignore_ascii_case(raw.rsplit(':').next().unwrap_or(raw)))
}

/// A commodity's perpetual, to fall back on when its future doesn't answer and nothing was picked (USOIL, CL1! …).
pub fn fallback(raw: &str) -> Option<&'static str> {
    let f = symbols::feed_family(raw).filter(|f| f.is_commodity())?;
    if choice(raw).is_some() || effective(raw) == f.perp {
        return None;
    }
    f.perp
}

/// When the futures session that `now` belongs to opened: the latest 5 PM Central on a Sunday to Thursday (CME's
/// index and commodity futures trade from 5 PM to 4 PM Central the next day; Friday's session opened Thursday at 5 PM
/// and stands until Sunday's open).
pub fn futures_session_open(now: f64) -> f64 {
    use chrono::{Datelike, TimeZone, Weekday};
    let tz = chrono_tz::America::Chicago;
    let local = tz.timestamp_opt(now as i64, 0).single().unwrap_or_else(|| tz.timestamp_opt(0, 0).unwrap());
    let mut day = local.date_naive();
    for _ in 0..8 {
        let opens = !matches!(day.weekday(), Weekday::Fri | Weekday::Sat);
        if let Some(t) = day.and_hms_opt(17, 0, 0).and_then(|d| tz.from_local_datetime(&d).earliest()) {
            if opens && (t.timestamp() as f64) <= now {
                return t.timestamp() as f64;
            }
        }
        day = day.pred_opt().unwrap_or(day);
    }
    now - 86_400.0
}

/// The futures sessions around `now` as trading periods: each from 5 PM Central to 4 PM Central the next day (the
/// daily one-hour break between them), Sunday evening to Friday afternoon. The session under way or last ended, and
/// the next one.
pub fn futures_hours(now: f64) -> crate::pace::Hours {
    let open = futures_session_open(now);
    // The next open: 5 PM Central on the next day that has one (a day and a bit later, found by the same rule).
    let next = (1..=4).map(|d| futures_session_open(open + d as f64 * 86_400.0 + 7_200.0)).find(|t| *t > open);
    let periods: Vec<(f64, f64)> = std::iter::once(open).chain(next).map(|s| (s, s + 23.0 * 3_600.0)).collect();
    crate::pace::Hours { regular: periods.clone(), periods }
}

/// The day's change of an index name shown from a perpetual (NAS100 on Hyperliquid): against the futures session's
/// open at 5 PM Central, as the index's future on CME counts it, not the crypto day (00:00 UTC, or the last 24
/// hours), so the row reads what the future's row reads. The price at the open comes from the perpetual's hourly
/// bars, fetched once a session per market; a lookup that fails is tried again `REFERENCE_RETRY` later (every quote
/// poll asks for the reference: without the wait a failing market's hourly bars were requested on each).
pub fn session_reference(perp: &str) -> Option<f64> {
    static REF: OnceLock<Mutex<ReferenceMemo>> = OnceLock::new();
    let now = crate::net::now();
    let open = futures_session_open(now);
    reference_with(REF.get_or_init(Default::default), perp, open, now, || {
        let bars = crate::crypto::bars(perp, chartizer_core::Interval::H1).ok()?;
        // The hour that starts at the open opens at the session's first price; without it, the last close before.
        bars.iter().find(|b| b.time == open).map(|b| b.open).or_else(|| bars.iter().rev().find(|b| b.time < open).map(|b| b.close))
    })
}

/// Seconds before a session reference that couldn't be read is asked for again.
const REFERENCE_RETRY: f64 = 60.0;

/// Per market: the session (its open) the entry is for, the price at that open (None: the lookup failed) and when
/// it was looked up.
type ReferenceMemo = std::collections::HashMap<String, (f64, Option<f64>, f64)>;

/// `session_reference`'s memo: the price kept for the session, `lookup` run when there is none (a failed lookup
/// at most every `REFERENCE_RETRY`).
fn reference_with(memo: &Mutex<ReferenceMemo>, perp: &str, open: f64, now: f64, lookup: impl FnOnce() -> Option<f64>) -> Option<f64> {
    if let Some((at, p, tried)) = memo.lock().ok().and_then(|m| m.get(perp).copied()) {
        if at == open && (p.is_some() || (now - tried).abs() < REFERENCE_RETRY) {
            return p;
        }
    }
    let p = lookup();
    if let Ok(mut m) = memo.lock() {
        m.insert(perp.to_string(), (open, p, now));
    }
    p
}

/// A symbol's delay badge.
pub fn feed_delay(raw: &str) -> Option<FeedDelay> {
    let now = Now::new(crate::net::now(), chrono_tz::America::New_York);
    crate::fred::badge(raw, feeds::feed_delay(raw, effective(raw), now))
}

/// A symbol's badge beside its ticker: `{"kind": "delayed" | "eod", "badge": "D" | "EOD", "tooltip", "color" (null: dimmed)}`, or null in real time.
pub fn delay_json(raw: &str) -> Value {
    let Some(d) = feed_delay(raw) else { return Value::Null };
    let (kind, badge, color) = if matches!(d, FeedDelay::Delayed { .. }) { ("delayed", "D", Some(chartizer_core::format::MARK)) } else { ("eod", "EOD", None) };
    json!({"kind": kind, "badge": badge, "tooltip": d.tooltip(), "color": color})
}

/// An index name's sources for the Feed menu and AI control's list_index_feeds (Control.swift's answer): the pick
/// ("automatic" when none), what automatic means, the market in use and every source with its title and freshness.
pub fn info(raw: &str) -> Option<Value> {
    let f = symbols::feed_family(raw)?;
    let live_via = futures_broker(f);
    let k = feeds::index_kind(raw, choice(raw).as_deref(), live_via.is_some())?;
    let now = Now::new(crate::net::now(), chrono_tz::America::New_York);
    let auto = feeds::index_automatic(f, live_via.is_some());
    let fresh = |k: symbols::IndexKind| feeds::index_freshness(f, k, if k == symbols::IndexKind::Futures { live_via } else { None }, now);
    Some(json!({
        "symbol": raw, "index": f.name,
        "choice": choice(raw).filter(|c| feeds::index_kind_named(c).is_some_and(|k| f.symbol(k).is_some())).unwrap_or_else(|| "automatic".into()),
        "automatic": auto.name(), "automatic_source": symbols::index_source_title(f, auto),
        "in_use": k.name(), "in_use_symbol": f.symbol(k),
        "in_use_source": symbols::index_source_title(f, k), "in_use_freshness": fresh(k),
        "feeds": f.kinds().into_iter().map(|k| json!({"feed": k.name(), "symbol": f.symbol(k).unwrap_or(""), "row": f.row_symbol(k),
            "source": symbols::index_source_title(f, k), "freshness": fresh(k)})).collect::<Vec<_>>(),
    }))
}

/// prefs.json's text with an index name's pick set (`None`: automatic), and the picks loaded. Err with the reason
/// when the name has no such source.
pub fn set_choice(prefs_file: &str, raw: &str, kind: Option<&str>) -> Result<String, String> {
    let f = symbols::feed_family(raw).ok_or_else(|| format!("{raw} isn't an index or commodity name with sources; see list_index_feeds"))?;
    let k = match kind.map(|k| k.trim().to_lowercase()).filter(|k| k != "automatic" && k != "default") {
        None => None,
        Some(k) => Some(feeds::index_kind_named(&k).filter(|k| f.symbol(*k).is_some()).ok_or_else(|| {
            format!("{} has {}", f.name, f.kinds().iter().map(|k| k.name()).collect::<Vec<_>>().join(", "))
        })?),
    };
    let mut m: serde_json::Map<String, Value> = serde_json::from_str(prefs_file).ok().and_then(|v: Value| v.as_object().cloned()).unwrap_or_default();
    let mut picks = m.get("index.feeds").and_then(Value::as_object).cloned().unwrap_or_default();
    let key = raw.trim().to_uppercase();
    match k {
        Some(k) => {
            picks.insert(key, json!(k.name()));
        }
        None => {
            picks.remove(&key);
        }
    }
    if picks.is_empty() {
        m.remove("index.feeds");
    } else {
        m.insert("index.feeds".into(), Value::Object(picks));
    }
    let v = Value::Object(m);
    load(&v);
    Ok(serde_json::to_string_pretty(&v).unwrap_or_default())
}

/// How often a chart asks for the line again while it shows.
pub const PERP_LINE_EVERY_S: u32 = 30;

/// "funding 0.0013%/1h · OI $1.24B" under a perpetual's quote (CryptoFeedLabel's line).
pub fn perp_line(stats: &Value) -> String {
    let fr = stats["funding_rate"].as_f64().unwrap_or(0.0) * 100.0;
    let oi = stats["open_interest_usd"].as_f64().unwrap_or(0.0);
    let compact = if oi >= 1e9 { format!("{:.2}B", oi / 1e9) } else if oi >= 1e6 { format!("{:.1}M", oi / 1e6) } else { format!("{oi:.0}") };
    format!("funding {fr:.4}%/{} · OI ${compact}", stats["funding_period"].as_str().unwrap_or(""))
}

/// The perpetual an index name shows (its perp source picked or automatic), for the funding line.
pub fn perp_of(raw: &str) -> Option<&'static str> {
    effective(raw).filter(|s| symbols::crypto_product(s).is_some() && symbols::is_perp(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_and_lines() {
        let t = set_choice("{}", "NAS100", Some("cash")).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&t).unwrap()["index.feeds"]["NAS100"], "cash");
        assert_eq!(choice("nas100").as_deref(), Some("cash"));
        assert_eq!(info("NAS100").unwrap()["in_use_symbol"], "NDX");
        assert!(set_choice(&t, "US30", Some("perp")).unwrap_err().contains("Dow Jones 30 has futures, cash"));
        let t = set_choice(&t, "NAS100", Some("automatic")).unwrap();
        assert!(serde_json::from_str::<Value>(&t).unwrap().get("index.feeds").is_none());
        assert!(info("AAPL").is_none());
        // A commodity: on its future unless the perpetual is picked; the perpetual is its fallback meanwhile.
        assert_eq!((effective("USOIL"), redirect("USOIL"), fallback("USOIL")), (Some("CL1!"), Some("CL1!"), Some("HYPERLIQUID:CLUSD.P")));
        assert_eq!((effective("CL1!"), redirect("CL1!"), fallback("cl1!")), (Some("CL1!"), None, Some("HYPERLIQUID:CLUSD.P")));
        assert_eq!(info("USOIL").unwrap()["in_use_source"], "NYMEX CL futures");
        let t = set_choice("{}", "CL1!", Some("perp")).unwrap();
        assert_eq!((redirect("CL1!"), fallback("CL1!")), (Some("HYPERLIQUID:CLUSD.P"), None));
        assert!(set_choice(&t, "CL1!", Some("cash")).unwrap_err().contains("WTI Crude Oil has perp, futures"));
        set_choice(&t, "CL1!", None).unwrap();
        assert!(fallback("NAS100").is_none() && fallback("AAPL").is_none());
        // The session's reference: looked up once; a failed lookup again only after the wait, a new session at once.
        let memo = Mutex::new(ReferenceMemo::new());
        let asked = std::cell::Cell::new(0);
        let ask = |open: f64, now: f64, answer: Option<f64>| reference_with(&memo, "P", open, now, || { asked.set(asked.get() + 1); answer });
        assert_eq!((ask(100.0, 110.0, None), ask(100.0, 115.0, Some(7.0)), ask(100.0, 169.0, Some(7.0)), asked.get()), (None, None, None, 1));
        assert_eq!((ask(100.0, 171.0, Some(7.0)), ask(100.0, 999.0, None), asked.get()), (Some(7.0), Some(7.0), 2));
        assert_eq!((ask(200.0, 1000.0, Some(8.0)), asked.get()), (Some(8.0), 3));
        let s = json!({"funding_rate": 0.0000125, "funding_period": "1h", "open_interest_usd": 1.24e9});
        assert_eq!(perp_line(&s), "funding 0.0013%/1h · OI $1.24B");
        // Saturday 2026-12-19 11:00 Central: Friday's session, opened Thursday 17:00 Central (23:00 UTC).
        let at = |d: u32, h: u32| chrono::TimeZone::with_ymd_and_hms(&chrono_tz::America::Chicago, 2026, 12, d, h, 0, 0).unwrap().timestamp() as f64;
        assert_eq!(futures_session_open(at(19, 11)), at(17, 17));
        assert_eq!(futures_session_open(at(20, 16)), at(17, 17));
        assert_eq!(futures_session_open(at(20, 17)), at(20, 17));
        assert_eq!(futures_session_open(at(16, 9)), at(15, 17));
        // The weekend: closed from Friday 4 PM to Sunday 5 PM Central, open on Sunday evening and after midnight.
        let h = futures_hours(at(19, 11));
        assert_eq!(h.periods, vec![(at(17, 17), at(18, 16)), (at(20, 17), at(21, 16))]);
        assert!(!h.open_at(at(19, 11)) && !h.open_at(at(20, 16)));
        assert!(futures_hours(at(20, 18)).open_at(at(20, 18)) && futures_hours(at(21, 1)).open_at(at(21, 1)));
    }
}
