//! The chart's time zone setting: "exchange" (the symbol's market), "utc", "local"
//! (this device's) or a zone id, with the names the pickers show.

use crate::futures::Now;
use crate::symbols;
use chrono::{DateTime, Offset, TimeZone, Utc};
use chrono_tz::Tz;

pub const EXCHANGE: &str = "exchange";
pub const UTC: &str = "utc";
pub const LOCAL: &str = "local";

/// The months' names; an abbreviation is the first three letters.
pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// The month (1 to 12) an English name or its three-letter abbreviation says, in any case.
pub fn month_named(s: &str) -> Option<u32> {
    MONTHS.iter().position(|m| m.eq_ignore_ascii_case(s) || m[..3].eq_ignore_ascii_case(s)).map(|i| i as u32 + 1)
}

/// The clock in `tz` at `t` (seconds since 1970; a time no calendar has reads as 1970).
pub fn at(t: f64, tz: Tz) -> DateTime<Tz> {
    utc(t).with_timezone(&tz)
}

pub fn utc(t: f64) -> DateTime<Utc> {
    DateTime::from_timestamp(t.floor() as i64, 0).unwrap_or_default()
}

/// The clock in New York, the US exchanges'.
pub fn ny(t: f64) -> DateTime<Tz> {
    at(t, chrono_tz::America::New_York)
}

/// This device's zone (New York when the system doesn't say).
pub fn local_zone() -> Tz {
    iana_time_zone::get_timezone().ok().and_then(|id| id.parse().ok()).unwrap_or(chrono_tz::America::New_York)
}

/// How a time of day is written, everywhere (chrono's format): "14:05", or "2:05 PM" with the person's `clock12`.
pub fn clock(clock12: bool) -> &'static str {
    if clock12 { "%-I:%M %p" } else { "%H:%M" }
}

/// The setting behind it ("clock"), for what has no chart's `Prefs` at hand.
pub fn clock12() -> bool {
    crate::docs::pref("clock") == "12"
}

/// The time of day at `t` on this device's clock.
pub fn time_of_day(t: f64, seconds: bool) -> String {
    at(t, local_zone()).format(&clock(clock12()).replace(":%M", if seconds { ":%M:%S" } else { ":%M" })).to_string()
}

/// The moment in `to` whose clock reads what `t`'s does in `from`: a date field shows the device's clock, so a date of the
/// chart's goes to it and back this way.
pub fn same_clock(t: f64, from: Tz, to: Tz) -> f64 {
    chrono::DateTime::from_timestamp(t as i64, 0)
        .and_then(|d| d.with_timezone(&from).naive_local().and_local_timezone(to).earliest())
        .map_or(t, |d| d.timestamp() as f64)
}

/// The zone of the second row of times under the axis (ChartTimeZone.second on the Mac and iPhone): this device's
/// zone `mine`, on intraday charts with "Also show my time zone" on, when it differs from the chart's `primary` (a
/// different offset now or at any point of the next year, which catches a different daylight-saving rule).
pub fn second_zone(primary: Tz, mine: Tz, show_local: bool, intraday: bool, now: f64) -> Option<Tz> {
    if !show_local || !intraday || primary == mine {
        return None;
    }
    let differs = (0..=26).any(|k| {
        let t = now + k as f64 * 14.0 * 86_400.0;
        seconds_from_gmt(primary, t) != seconds_from_gmt(mine, t)
    });
    differs.then_some(mine)
}

/// The exchange's zone for a symbol.
pub fn exchange_zone(symbol: &str) -> Tz {
    exchange_zone_at(symbol, Now::new(crate::unix_now(), chrono_tz::America::New_York))
}

/// The zone a symbol's days are in, by whose midnight its daily bars are dated: its exchange's, but New York for futures
/// (whose clock is Chicago's) and London for currencies (UTC).
pub fn day_zone(symbol: &str) -> Tz {
    let first = symbol.split(|c: char| "+-*/() ".contains(c)).find(|s| !s.is_empty()).filter(|_| crate::expr::Expr::parse(symbol).is_some()).unwrap_or(symbol);
    match exchange_zone(first) {
        chrono_tz::America::Chicago => chrono_tz::America::New_York,
        chrono_tz::UTC if symbols::yahoo(first, crate::names::now()).ends_with("=X") => chrono_tz::Europe::London,
        zone => zone,
    }
}

/// The exchange's zone for a symbol at `now` (futures years are read against it). An index name
/// shown from a perpetual trades around the clock like crypto.
pub fn exchange_zone_at(symbol: &str, now: Now) -> Tz {
    use chrono_tz::*;
    if symbol.is_empty() {
        return America::New_York;
    }
    let up = symbol.to_uppercase();
    if symbols::crypto_product(symbol).is_some()
        || crate::feeds::perp_backed(symbol)
        || symbols::dvol_currency(symbol).is_some()
        || symbols::fred_series(symbol).is_some()
        || symbols::cap_series(symbol).is_some()
        || up.starts_with("CRYPTOCAP:")
    {
        return UTC;
    }
    if crate::expr::Expr::parse(symbol).is_some() {
        // A formula: the zone of its first symbol (Swift's split drops empty pieces).
        let first = symbol.split(|c: char| "+-*/() ".contains(c)).find(|s| !s.is_empty()).unwrap_or("");
        return if first.is_empty() || first == symbol { America::New_York } else { exchange_zone_at(first, now) };
    }
    let y = symbols::yahoo(symbol, now);
    if y.ends_with("=X") {
        return UTC;
    }
    if y.ends_with("=F") || crate::futures::FuturesInfo::of(symbol, now).is_some() {
        return America::Chicago;
    }
    // (The US keeps one clock: Yahoo dates Cboe's indices by Chicago's.)
    crate::exchanges::of(symbol, now).and_then(|m| m.zone).filter(|z| *z != America::Chicago).unwrap_or(America::New_York)
}

/// The zone a setting means for a symbol.
pub fn zone(setting: &str, symbol: &str) -> Tz {
    match setting {
        EXCHANGE => exchange_zone(symbol),
        UTC => chrono_tz::UTC,
        LOCAL => local_zone(),
        id => id.parse().unwrap_or_else(|_| exchange_zone(symbol)),
    }
}

pub fn is_valid(setting: &str) -> bool {
    [EXCHANGE, UTC, LOCAL].contains(&setting) || setting.parse::<Tz>().is_ok()
}

/// A setting as a person or an agent types it, in its own spelling (any case): "Exchange", "europe/london".
pub fn setting(raw: &str) -> Option<String> {
    let l = raw.trim().to_lowercase();
    if [EXCHANGE, UTC, LOCAL].contains(&l.as_str()) {
        return Some(l);
    }
    chrono_tz::TZ_VARIANTS.iter().map(|z| z.name()).find(|n| n.to_lowercase() == l).map(String::from)
}

/// The zone's offset from GMT at `t`, in seconds.
pub fn seconds_from_gmt(tz: Tz, t: f64) -> i32 {
    at(t, tz).offset().fix().local_minus_utc()
}

/// "UTC−5", "UTC+5:30", "UTC".
pub fn offset(tz: Tz, t: f64) -> String {
    offset_label(seconds_from_gmt(tz, t) as i64)
}

/// A legible abbreviation for axis labels at `t` (ChartTimeZone.abbr): UTC, CET/CEST, BST, JST, ET, PT …; else
/// "UTC+9".
pub fn abbr(tz: Tz, t: f64) -> String {
    let secs = seconds_from_gmt(tz, t);
    let id = tz.name();
    if secs == 0 && (id == "UTC" || id == "GMT" || id == "Etc/UTC" || id == "Etc/GMT") {
        return "UTC".into();
    }
    // Daylight saving: ahead of the zone's offset in January and July, whichever is smaller (its standard time).
    let year = chrono::Datelike::year(&utc(t));
    let at = |m: u32| Utc.with_ymd_and_hms(year, m, 1, 12, 0, 0).single().map(|d| seconds_from_gmt(tz, d.timestamp() as f64)).unwrap_or(secs);
    let dst = secs > at(1).min(at(7));
    const CENTRAL: [&str; 15] = [
        "Europe/Berlin", "Europe/Paris", "Europe/Amsterdam", "Europe/Brussels", "Europe/Rome", "Europe/Madrid", "Europe/Zurich", "Europe/Stockholm",
        "Europe/Oslo", "Europe/Copenhagen", "Europe/Vienna", "Europe/Prague", "Europe/Warsaw", "Europe/Budapest", "Europe/Luxembourg",
    ];
    if CENTRAL.contains(&id) {
        return if dst { "CEST" } else { "CET" }.into();
    }
    let fixed = match id {
        "Europe/London" => if dst { "BST" } else { "GMT" },
        "Europe/Dublin" => if dst { "IST" } else { "GMT" },
        "Europe/Lisbon" => if dst { "WEST" } else { "WET" },
        "Europe/Helsinki" | "Europe/Athens" => if dst { "EEST" } else { "EET" },
        "Asia/Tokyo" => "JST",
        "Asia/Seoul" => "KST",
        "Asia/Hong_Kong" => "HKT",
        "Asia/Singapore" => "SGT",
        "Asia/Kolkata" => "IST",
        "Asia/Shanghai" | "Asia/Taipei" => "CST",
        "Australia/Sydney" => if dst { "AEDT" } else { "AEST" },
        "Pacific/Auckland" => if dst { "NZDT" } else { "NZST" },
        "Asia/Dubai" => "GST",
        // Foundation's short generic names (en_US) of four letters or fewer.
        "America/New_York" | "America/Toronto" | "America/Detroit" | "America/Indiana/Indianapolis" => "ET",
        "America/Chicago" => "CT",
        "America/Denver" => "MT",
        "America/Los_Angeles" | "America/Vancouver" => "PT",
        "America/Phoenix" => "MST",
        "America/Mexico_City" => "CST",
        "America/Anchorage" => "AKT",
        "Pacific/Honolulu" => "HST",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.into();
    }
    offset(tz, t)
}

/// "UTC−5", "UTC+5:30", "UTC" for an offset from GMT in seconds.
pub fn offset_label(s: i64) -> String {
    if s == 0 {
        return "UTC".into();
    }
    let (h, m) = (s.abs() / 3600, s.abs() % 3600 / 60);
    format!("UTC{}{h}{}", if s < 0 { "−" } else { "+" }, if m > 0 { format!(":{m:02}") } else { String::new() })
}

/// A zone id's city: "America/New_York" → "New York".
pub fn city(id: &str) -> String {
    id.split('/').filter(|s| !s.is_empty()).last().unwrap_or(id).replace('_', " ")
}

/// The setting's name in menus: "Exchange (New York, UTC−5)", "UTC", "Local (Berlin, UTC+1)", "Tokyo (UTC+9)".
pub fn title(setting: &str, symbol: &str) -> String {
    let tz = zone(setting, symbol);
    title_with(setting, tz.name(), seconds_from_gmt(tz, crate::unix_now()) as i64)
}

/// The setting's name in menus, given the zone it means (`zone_id`) and that zone's offset now (`secs`).
pub fn title_with(setting: &str, zone_id: &str, secs: i64) -> String {
    match setting {
        EXCHANGE => {
            if zone_id == "UTC" {
                "Exchange (UTC)".into()
            } else {
                format!("Exchange ({}, {})", city(zone_id), offset_label(secs))
            }
        }
        UTC => "UTC".into(),
        LOCAL => format!("Local ({}, {})", city(zone_id), offset_label(secs)),
        _ => format!("{} ({})", city(zone_id), offset_label(secs)),
    }
}

/// The switch for the second row of times, with this device's zone ("Also Show My Time Zone (CET)").
pub fn also_mine() -> String {
    format!("{} ({})", crate::words::w("alsoMyZone"), abbr(local_zone(), crate::unix_now()))
}

/// Every zone id, or those matching a search (city, id, offset like "utc+9", or its abbreviation: "jst").
pub fn search(query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    let t = crate::unix_now();
    chrono_tz::TZ_VARIANTS
        .iter()
        .filter(|z| {
            let n = z.name();
            n.contains('/') && !n.starts_with("Etc/") && !n.starts_with("SystemV/") && !n.starts_with("US/") && n.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        })
        .filter(|z| q.is_empty() || z.name().to_lowercase().replace('_', " ").contains(&q) || offset(**z, t).to_lowercase().replace('−', "-").contains(&q) || abbr(**z, t).to_lowercase() == q)
        .map(|z| z.name().to_string())
        .collect()
}

/// The picker for what was typed: {"sections": [{"title" | null, "rows": [{"id","title","on"}]}], "also", "showsLocal"}:
/// Exchange, UTC and Local, the recent zones, then every zone, or the matches; the one in use "on"; and the switch for
/// one's own zone beside it. A row's id is what `windowRun` picks it by; the switch is its "showLocalTime".
pub fn picker(query: &str, p: &crate::prefs::Prefs, symbol: &str) -> serde_json::Value {
    use crate::words::w;
    use serde_json::json;
    let row = |id: &str, title: String| json!({"id": format!("timeZone:{id}"), "title": title, "on": id == p.time_zone});
    let named = |id: &str| row(id, title(id, symbol));
    let all: Vec<_> = search(query).iter().map(|id| row(id, format!("{} ({})", id.replace('_', " "), offset(zone(id, symbol), crate::unix_now())))).collect();
    let mut sections = vec![];
    if query.trim().is_empty() {
        sections.push(json!({"title": null, "rows": ([EXCHANGE, UTC, LOCAL].map(named))}));
        let recents: Vec<_> = p.time_zone_recents.iter().filter(|r| is_valid(r)).map(|r| named(r)).collect();
        if !recents.is_empty() {
            sections.push(json!({"title": w("recentZones"), "rows": recents}));
        }
        sections.push(json!({"title": w("allZones"), "rows": all}));
    } else {
        sections.push(json!({"title": w("matches"), "rows": all}));
    }
    json!({"sections": sections, "also": also_mine(), "showsLocal": p.show_local_time})
}

/// Recently picked zones, newest first, at most 6 (prefs "chart.timeZoneRecents").
pub fn note_recent(recents: &[String], id: &str) -> Vec<String> {
    if [EXCHANGE, UTC, LOCAL].contains(&id) {
        return recents.to_vec();
    }
    std::iter::once(id.to_string()).chain(recents.iter().filter(|r| *r != id).cloned()).take(6).collect()
}
