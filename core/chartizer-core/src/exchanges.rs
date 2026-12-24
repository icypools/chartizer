//! The stock exchanges and the indices Yahoo carries, one row each: the time zone they trade in, their country and what
//! they are called. How late their prices are is Yahoo's to say (feeds.rs `note_delay`).

use chrono_tz::{Africa, America, Asia, Australia, Europe, Pacific, Tz};

pub struct Exchange {
    /// Yahoo's suffix, without the dot ("T" in 7203.T).
    pub suffix: &'static str,
    pub zone: Tz,
    pub country: &'static str,
    /// Its name in search and lists.
    pub name: &'static str,
}

const fn ex(suffix: &'static str, zone: Tz, country: &'static str, name: &'static str) -> Exchange {
    Exchange { suffix, zone, country, name }
}

pub const EXCHANGES: &[Exchange] = &[
    ex("T", Asia::Tokyo, "JP", "Tokyo"),
    ex("TW", Asia::Taipei, "TW", "Taiwan"),
    ex("TWO", Asia::Taipei, "TW", "Taipei Exchange"),
    ex("KS", Asia::Seoul, "KR", "Korea"),
    ex("KQ", Asia::Seoul, "KR", "KOSDAQ"),
    ex("HK", Asia::Hong_Kong, "HK", "Hong Kong"),
    ex("SS", Asia::Shanghai, "CN", "Shanghai"),
    ex("SZ", Asia::Shanghai, "CN", "Shenzhen"),
    ex("L", Europe::London, "GB", "London"),
    ex("DE", Europe::Berlin, "DE", "Xetra"),
    ex("F", Europe::Berlin, "DE", "Frankfurt"),
    ex("PA", Europe::Paris, "FR", "Euronext Paris"),
    ex("AS", Europe::Amsterdam, "NL", "Euronext Amsterdam"),
    ex("BR", Europe::Brussels, "BE", "Euronext Brussels"),
    ex("MI", Europe::Rome, "IT", "Milan"),
    ex("MC", Europe::Madrid, "ES", "Madrid"),
    ex("SW", Europe::Zurich, "CH", "SIX Swiss"),
    ex("TO", America::Toronto, "CA", "Toronto"),
    ex("V", America::Toronto, "CA", "TSX Venture"),
    ex("AX", Australia::Sydney, "AU", "ASX"),
    ex("NZ", Pacific::Auckland, "NZ", "NZX"),
    ex("NS", Asia::Kolkata, "IN", "India NSE"),
    ex("BO", Asia::Kolkata, "IN", "India BSE"),
    ex("SI", Asia::Singapore, "SG", "Singapore"),
    ex("SA", America::Sao_Paulo, "BR", "B3 São Paulo"),
    ex("MX", America::Mexico_City, "MX", "Mexico"),
    ex("JO", Africa::Johannesburg, "ZA", "Johannesburg"),
    ex("ST", Europe::Stockholm, "SE", "Stockholm"),
    ex("CO", Europe::Copenhagen, "DK", "Copenhagen"),
    ex("OL", Europe::Oslo, "NO", "Oslo"),
    ex("HE", Europe::Helsinki, "FI", "Helsinki"),
    ex("TA", Asia::Jerusalem, "IL", "Tel Aviv"),
];

/// Indices by Yahoo's whole ticker in `suffix`; their names come with their quotes.
pub const INDICES: &[Exchange] = &[
    ex("^N225", Asia::Tokyo, "JP", ""),
    ex("^KS11", Asia::Seoul, "KR", ""),
    ex("^KS200", Asia::Seoul, "KR", ""),
    ex("^KQ11", Asia::Seoul, "KR", ""),
    ex("^FTSE", Europe::London, "GB", ""),
    ex("^GDAXI", Europe::Berlin, "DE", ""),
    ex("^FCHI", Europe::Paris, "FR", ""),
    ex("^STOXX50E", Europe::Berlin, "EU", ""),
    ex("^HSI", Asia::Hong_Kong, "HK", ""),
    ex("^AXJO", Australia::Sydney, "AU", ""),
    ex("^BSESN", Asia::Kolkata, "IN", ""),
    ex("^NSEI", Asia::Kolkata, "IN", ""),
    ex("^GSPTSE", America::Toronto, "CA", ""),
    ex("^TWII", Asia::Taipei, "TW", ""),
    ex("000001.SS", Asia::Shanghai, "CN", ""),
    ex("^SSEC", Asia::Shanghai, "CN", ""),
    ex("^MOVE", America::New_York, "US", ""),
    ex("^GSPC", America::New_York, "US", ""),
    ex("^NDX", America::New_York, "US", ""),
    ex("^DJI", America::New_York, "US", ""),
    ex("^RUT", America::New_York, "US", ""),
    ex("^IXIC", America::New_York, "US", ""),
    ex("^IRX", America::New_York, "US", ""),
    ex("^FVX", America::New_York, "US", ""),
    ex("^TNX", America::New_York, "US", ""),
    ex("^TYX", America::New_York, "US", ""),
];

/// The index or the exchange of a Yahoo ticker; None for one without a suffix, or with one not listed here.
pub fn of(yahoo: &str) -> Option<&'static Exchange> {
    index(yahoo).or_else(|| by_suffix(yahoo))
}

pub fn by_suffix(yahoo: &str) -> Option<&'static Exchange> {
    let (_, suffix) = yahoo.rsplit_once('.')?;
    EXCHANGES.iter().find(|e| e.suffix == suffix)
}

pub fn index(yahoo: &str) -> Option<&'static Exchange> {
    INDICES.iter().find(|e| e.suffix == yahoo)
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
    use crate::{feeds, futures, names, timezones};

    #[test]
    fn an_exchange_is_known_by_its_suffix_everywhere() {
        // One-letter suffixes too: the badge, the zone and the name go by the suffix.
        for (key, minutes, exchange) in [(".T", 20, "Tokyo"), (".L", 15, "LSE"), (".TWO", 20, "Taipei Exchange"), ("^NSEI", 15, "NSE"), (".CO", 0, "Copenhagen")] {
            feeds::note_delay(key, feeds::YahooDelay { minutes, exchange: exchange.into() });
        }
        let now = names::now();
        for (s, tip, zone) in [
            ("7203.T", "Delayed 20 min (Yahoo/Tokyo)", "Asia/Tokyo"), ("HSBA.L", "Delayed 15 min (Yahoo/LSE)", "Europe/London"),
            ("6488.TWO", "Delayed 20 min (Yahoo/Taipei Exchange)", "Asia/Taipei"), ("^NSEI", "Delayed 15 min (Yahoo/NSE)", "Asia/Kolkata"),
        ] {
            assert_eq!(feeds::feed_delay(s, None, now).map(|d| d.tooltip()).as_deref(), Some(tip), "{s}");
            assert_eq!(timezones::exchange_zone(s).name(), zone, "{s}");
        }
        // Live ones have no badge, nor have those not known yet.
        for (s, known) in [("NOVO-B.CO", true), ("BRK.B", true), ("PETR4.SA", false)] {
            assert_eq!((feeds::feed_delay(s, None, now), feeds::delay_known(s, now)), (None, known), "{s}");
        }
        // A listed share that is named like a commodity has no futures curve.
        assert!(futures::CurveSpec::of("WTI", now).is_none() && futures::CurveSpec::of("BRENT", now).is_some());
    }
}
