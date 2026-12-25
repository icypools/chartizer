//! The stock exchanges and indices as Yahoo describes them: the time zone they trade in, their country, what they are
//! called and how late their prices are. The feeds fetch it (chartizer-data exchanges.rs) and note it here; nothing is
//! claimed of an exchange before that.

use crate::expr::Expr;
use crate::futures::{self, FuturesInfo, Now};
use crate::{lock, symbols};
use chrono_tz::Tz;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// What Yahoo says of a `key`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Market {
    /// How late its prices are (0: live); None until its quotes said so.
    pub minutes: Option<i64>,
    /// Yahoo's name and code for the exchange ("Tokyo", "JPX").
    pub name: String,
    pub code: String,
    /// Two letters ("JP"); empty when it is no country's.
    pub country: String,
    pub zone: Option<Tz>,
}

static MARKETS: LazyLock<Mutex<HashMap<String, Market>>> = LazyLock::new(Default::default);

pub fn note(key: &str, m: Market) {
    lock(&MARKETS).insert(key.to_string(), m);
}

/// The time zone a chart answer names, known before its bars are drawn.
pub fn note_zone(symbol: &str, zone: Tz, now: Now) {
    if let Some((key, _)) = key(symbol, now) {
        lock(&MARKETS).entry(key).or_default().zone = Some(zone);
    }
}

/// What a symbol's market at Yahoo goes by, and the ticker to ask Yahoo about it: its exchange (".T", a future's ".NYM"),
/// an index by itself ("^N225"). None for a US listing, a currency, or what comes from elsewhere.
pub fn key(raw: &str, now: Now) -> Option<(String, String)> {
    if Expr::parse(raw).is_some() || symbols::crypto_product(raw).is_some() || symbols::dvol_currency(raw).is_some() || symbols::fred_series(raw).is_some() || symbols::cap_series(raw).is_some() || symbols::cnbc_symbol(raw).is_some() {
        return None;
    }
    if let Some(f) = futures::root_of(raw, now).and_then(|r| FuturesInfo::of(&format!("{r}1!"), now)) {
        return Some((format!(".{}", futures::yahoo_suffix(f.exchange)?), format!("{}=F", f.root)));
    }
    let y = symbols::yahoo(raw, now);
    match y.rfind('.') {
        _ if y.starts_with('^') => Some((y.clone(), y)),
        Some(dot) => Some((y[dot..].to_string(), y)),
        None => None,
    }
}

/// A symbol's market, once it is known.
pub fn of(raw: &str, now: Now) -> Option<Market> {
    lock(&MARKETS).get(&key(raw, now)?.0).cloned()
}

/// The country in Yahoo's name for a market ("es_market" → "ES"): its first two letters, but for the few that aren't a
/// country's code. Empty for currencies.
pub fn country(market: &str) -> String {
    let two = market.get(..2).unwrap_or("").to_uppercase();
    match two.as_str() {
        "SR" => "SA", // Saudi Arabia
        "DR" => "DE", // Germany's regional exchanges
        "TL" => "EE", // Tallinn
        "VS" => "LT", // Vilnius
        "RG" => "LV", // Riga
        "IC" => "IS", // Iceland
        "CB" => "US", // Cboe
        "CC" => "",
        c => c,
    }
    .into()
}

/// What the app calls an exchange where Yahoo's own name is an abbreviation or says too little, by Yahoo's code.
const NAMES: &[(&str, &str)] = &[
    ("NMS", "NASDAQ"), ("NGM", "NASDAQ"), ("NCM", "NASDAQ"), ("NIM", "NASDAQ"),
    ("NYQ", "NYSE"), ("PCX", "NYSE Arca"), ("ASE", "NYSE American"), ("BTS", "Cboe BZX"),
    ("PNK", "OTC"), ("OQB", "OTC"), ("OQX", "OTC"),
    ("SNP", "S&P"), ("DJI", "Dow Jones"), ("WCB", "Cboe"), ("CXI", "Cboe"), ("CGI", "Cboe"),
    ("CME", "CME"), ("NYM", "NYMEX"), ("CMX", "COMEX"), ("CBT", "CBOT"), ("NYB", "ICE US"),
    ("KSC", "Korea"), ("HKG", "Hong Kong"), ("SES", "Singapore"), ("NSI", "India NSE"), ("BSE", "India BSE"), ("NZE", "NZX"),
    ("LSE", "London"), ("IOB", "London IOB"), ("GER", "Xetra"), ("PAR", "Euronext Paris"), ("AMS", "Euronext Amsterdam"),
    ("BRU", "Euronext Brussels"), ("MCE", "Madrid"), ("EBS", "SIX Swiss"), ("IST", "Istanbul"), ("SAO", "B3 São Paulo"),
];

/// The exchange with a Yahoo `code` as the app names it; None where Yahoo's own name does.
pub fn name(code: &str) -> Option<&'static str> {
    NAMES.iter().find(|n| n.0 == code).map(|n| n.1)
}

/// A country's flag as an emoji ("JP" → 🇯🇵).
pub fn flag(country: &str) -> String {
    country.to_uppercase().chars().filter_map(|c| char::from_u32(127_397 + c as u32)).collect()
}

/// The country of the flag emoji a text starts with ("🇯🇵 Tokyo" → "jp"); None without one.
pub fn flag_code(text: &str) -> Option<String> {
    let letter = |c: char| (c as u32).checked_sub(127_397).filter(|l| (65..=90).contains(l)).and_then(char::from_u32);
    let two: String = text.chars().take(2).filter_map(letter).collect();
    (two.len() == 2).then(|| two.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{calendar, feeds, names, search, timezones, Interval};

    fn told(key: &str, minutes: i64, name: &str, code: &str, market: &str, zone: &str) {
        note(key, Market { minutes: Some(minutes), name: name.into(), code: code.into(), country: country(market), zone: zone.parse().ok() });
    }

    #[test]
    fn an_exchange_is_what_yahoo_says_of_it() {
        told(".T", 20, "Tokyo", "JPX", "jp_market", "Asia/Tokyo");
        told(".L", 15, "LSE", "LSE", "gb_market", "Europe/London");
        told(".IS", 15, "Istanbul", "IST", "tr_market", "Europe/Istanbul");
        told(".SR", 0, "Saudi", "SAU", "sr_market", "Asia/Riyadh");
        told("^BVSP", 15, "São Paulo", "SAO", "br_market", "America/Sao_Paulo");
        told("^VIX", 15, "Cboe Indices", "CXI", "cboe_market", "America/Chicago");
        let now = names::now();
        for (s, tip, zone, place) in [
            ("7203.T", Some("Delayed 20 min (Yahoo/Tokyo)"), "Asia/Tokyo", "🇯🇵 Tokyo"),
            ("HSBA.L", Some("Delayed 15 min (Yahoo/LSE)"), "Europe/London", "🇬🇧 London"),
            ("THYAO.IS", Some("Delayed 15 min (Yahoo/Istanbul)"), "Europe/Istanbul", "🇹🇷 Istanbul"),
            ("2222.SR", None, "Asia/Riyadh", "🇸🇦 Saudi"),
            ("^BVSP", Some("Delayed 15 min (Yahoo/São Paulo)"), "America/Sao_Paulo", "🇧🇷 B3 São Paulo"),
            // The US keeps one clock.
            ("^VIX", Some("Delayed 15 min (Yahoo/Cboe Indices)"), "America/New_York", "🇺🇸 Cboe"),
        ] {
            assert_eq!(feeds::feed_delay(s, None, now).map(|d| d.tooltip()).as_deref(), tip, "{s}");
            assert_eq!((timezones::exchange_zone(s).name(), timezones::day_zone(s).name()), (zone, zone), "{s}");
            assert_eq!(search::exchange_name(s, None, None, now), place, "{s}");
        }
        // Live ones have no badge, nor have those not known yet.
        for (s, known) in [("2222.SR", true), ("BRK.B", true), ("PKO.WA", false)] {
            assert_eq!((feeds::feed_delay(s, None, now), feeds::delay_known(s, now)), (None, known), "{s}");
        }
        // A listed share that is named like a commodity has no futures curve.
        assert!(futures::CurveSpec::of("WTI", now).is_none() && futures::CurveSpec::of("BRENT", now).is_some());
    }

    /// A chart's own answer says the zone before Yahoo's quotes have said the rest.
    #[test]
    fn a_charts_answer_gives_the_zone() {
        let now = names::now();
        assert_eq!(timezones::exchange_zone("BBCA.JK").name(), "America/New_York", "nothing said yet");
        note_zone("BBCA.JK", chrono_tz::Asia::Jakarta, now);
        assert_eq!(timezones::exchange_zone("TLKM.JK"), chrono_tz::Asia::Jakarta);
        assert!(!feeds::delay_known("BBCA.JK", now));
        // Its week starts on Jakarta's Monday (Dec 21 2026, 00:00 there).
        let monday = 1_797_786_000.0;
        let week = |t: f64| calendar::period_start(t, Interval::W1, timezones::day_zone("BBCA.JK"));
        assert_eq!((week(monday), week(monday + 4.0 * 86_400.0)), (monday, monday));
        assert!(week(monday - 1.0) < monday);
    }
}
