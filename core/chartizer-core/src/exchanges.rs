//! The stock exchanges and the indices Yahoo carries, one row each: the time zone they trade in, their country, how
//! late Yahoo's prices are (help.yahoo.com, "Exchanges and data providers", read 2026-12-22) and what they are called.

use chrono_tz::{Africa, America, Asia, Australia, Europe, Pacific, Tz};

pub struct Exchange {
    /// Yahoo's suffix, without the dot ("T" in 7203.T).
    pub suffix: &'static str,
    pub zone: Tz,
    pub country: &'static str,
    /// Its name in search and lists.
    pub name: &'static str,
    /// Minutes Yahoo's prices are late (0: live), and its short name in that badge's tooltip.
    pub delay: i64,
    pub source: &'static str,
}

const fn ex(suffix: &'static str, zone: Tz, country: &'static str, name: &'static str, delay: i64, source: &'static str) -> Exchange {
    Exchange { suffix, zone, country, name, delay, source }
}

pub const EXCHANGES: &[Exchange] = &[
    ex("T", Asia::Tokyo, "JP", "Tokyo", 20, "Tokyo"),
    ex("TW", Asia::Taipei, "TW", "Taiwan", 20, "TWSE"),
    ex("TWO", Asia::Taipei, "TW", "Taipei Exchange", 20, "TPEx"),
    ex("KS", Asia::Seoul, "KR", "Korea", 20, "KRX"),
    ex("KQ", Asia::Seoul, "KR", "KOSDAQ", 20, "KOSDAQ"),
    ex("HK", Asia::Hong_Kong, "HK", "Hong Kong", 15, "HKEX"),
    ex("SS", Asia::Shanghai, "CN", "Shanghai", 30, "Shanghai"),
    ex("SZ", Asia::Shanghai, "CN", "Shenzhen", 30, "Shenzhen"),
    ex("L", Europe::London, "GB", "London", 20, "LSE"),
    ex("DE", Europe::Berlin, "DE", "Xetra", 15, "Xetra"),
    ex("F", Europe::Berlin, "DE", "Frankfurt", 15, "Frankfurt"),
    ex("PA", Europe::Paris, "FR", "Euronext Paris", 15, "Euronext Paris"),
    ex("AS", Europe::Amsterdam, "NL", "Euronext Amsterdam", 15, "Euronext Amsterdam"),
    ex("BR", Europe::Brussels, "BE", "Euronext Brussels", 15, "Euronext Brussels"),
    ex("MI", Europe::Rome, "IT", "Milan", 20, "Milan"),
    ex("MC", Europe::Madrid, "ES", "Madrid", 15, "Madrid"),
    ex("SW", Europe::Zurich, "CH", "SIX Swiss", 30, "SIX"),
    ex("TO", America::Toronto, "CA", "Toronto", 0, "TSX"),
    ex("V", America::Toronto, "CA", "TSX Venture", 0, "TSXV"),
    ex("AX", Australia::Sydney, "AU", "ASX", 20, "ASX"),
    ex("NZ", Pacific::Auckland, "NZ", "NZX", 20, "NZX"),
    ex("NS", Asia::Kolkata, "IN", "India NSE", 0, "NSE"),
    ex("BO", Asia::Kolkata, "IN", "India BSE", 15, "BSE"),
    ex("SI", Asia::Singapore, "SG", "Singapore", 20, "SGX"),
    ex("SA", America::Sao_Paulo, "BR", "B3 São Paulo", 15, "B3"),
    ex("MX", America::Mexico_City, "MX", "Mexico", 20, "BMV"),
    ex("JO", Africa::Johannesburg, "ZA", "Johannesburg", 15, "JSE"),
    ex("ST", Europe::Stockholm, "SE", "Stockholm", 0, "Stockholm"),
    ex("CO", Europe::Copenhagen, "DK", "Copenhagen", 0, "Copenhagen"),
    ex("OL", Europe::Oslo, "NO", "Oslo", 15, "Oslo"),
    ex("HE", Europe::Helsinki, "FI", "Helsinki", 0, "Helsinki"),
    ex("TA", Asia::Jerusalem, "IL", "Tel Aviv", 20, "TASE"),
];

/// Indices by Yahoo's whole ticker in `suffix`; their names come with their quotes.
pub const INDICES: &[Exchange] = &[
    ex("^N225", Asia::Tokyo, "JP", "", 20, "Osaka"),
    ex("^KS11", Asia::Seoul, "KR", "", 20, "KRX"),
    ex("^KS200", Asia::Seoul, "KR", "", 20, "KRX"),
    ex("^KQ11", Asia::Seoul, "KR", "", 20, "KRX"),
    ex("^FTSE", Europe::London, "GB", "", 15, "LSE"),
    ex("^GDAXI", Europe::Berlin, "DE", "", 15, "Xetra"),
    ex("^FCHI", Europe::Paris, "FR", "", 15, "Euronext"),
    ex("^STOXX50E", Europe::Berlin, "EU", "", 15, "Stoxx"),
    ex("^HSI", Asia::Hong_Kong, "HK", "", 15, "HKEX"),
    ex("^AXJO", Australia::Sydney, "AU", "", 20, "ASX"),
    ex("^BSESN", Asia::Kolkata, "IN", "", 15, "BSE"),
    ex("^NSEI", Asia::Kolkata, "IN", "", 15, "NSE"),
    ex("^GSPTSE", America::Toronto, "CA", "", 15, "TSX"),
    ex("^TWII", Asia::Taipei, "TW", "", 20, "TWSE"),
    ex("000001.SS", Asia::Shanghai, "CN", "", 30, "SSE"),
    ex("^SSEC", Asia::Shanghai, "CN", "", 30, "SSE"),
    ex("^MOVE", America::New_York, "US", "", 15, "ICE"),
    ex("^GSPC", America::New_York, "US", "", 0, ""),
    ex("^NDX", America::New_York, "US", "", 0, ""),
    ex("^DJI", America::New_York, "US", "", 0, ""),
    ex("^RUT", America::New_York, "US", "", 0, ""),
    ex("^IXIC", America::New_York, "US", "", 0, ""),
    ex("^IRX", America::New_York, "US", "", 0, ""),
    ex("^FVX", America::New_York, "US", "", 0, ""),
    ex("^TNX", America::New_York, "US", "", 0, ""),
    ex("^TYX", America::New_York, "US", "", 0, ""),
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

    fn delay(s: &str) -> Option<feeds::FeedDelay> {
        feeds::feed_delay(s, None, names::now())
    }

    #[test]
    fn an_exchange_is_known_by_its_suffix_everywhere() {
        // One-letter suffixes too: the badge, the zone and the name come from the one table.
        for (s, minutes, zone) in [("7203.T", 20, "Asia/Tokyo"), ("HSBA.L", 20, "Europe/London"), ("6488.TWO", 20, "Asia/Taipei"), ("^NSEI", 15, "Asia/Kolkata")] {
            let d = format!("{:?}", delay(s));
            assert!(d.contains(&format!("minutes: {minutes}")), "{s}: {d}");
            assert_eq!(timezones::exchange_zone(s).name(), zone, "{s}");
        }
        // Live ones have no badge; an unknown suffix has none either.
        assert!(delay("SHOP.TO").is_none() && delay("BRK.B").is_none());
        // A listed share that is named like a commodity has no futures curve.
        assert!(futures::CurveSpec::of("WTI", names::now()).is_none() && futures::CurveSpec::of("BRENT", names::now()).is_some());
    }
}
