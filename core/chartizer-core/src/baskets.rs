//! Index and sector baskets: the S&P 500, the Nasdaq-100 and the eleven Select Sector SPDR funds (XLK, XLF …), each
//! of which holds the S&P 500's stocks of one sector. The members are a snapshot (baskets.txt, rewritten by
//! scripts/update-baskets.py); the screener screens them and a portfolio can start from a sector's.

use serde_json::{json, Value};

const DATA: &str = include_str!("baskets.txt");

/// id, name, and whether it is a sector fund (small enough to hold as a portfolio).
pub const BASKETS: [(&str, &str, bool); 13] = [
    ("sp500", "S&P 500", false),
    ("nasdaq100", "Nasdaq 100", false),
    ("xlc", "Communication Services (XLC)", true),
    ("xly", "Consumer Discretionary (XLY)", true),
    ("xlp", "Consumer Staples (XLP)", true),
    ("xle", "Energy (XLE)", true),
    ("xlf", "Financials (XLF)", true),
    ("xlv", "Health Care (XLV)", true),
    ("xli", "Industrials (XLI)", true),
    ("xlb", "Materials (XLB)", true),
    ("xlre", "Real Estate (XLRE)", true),
    ("xlk", "Technology (XLK)", true),
    ("xlu", "Utilities (XLU)", true),
];

/// The basket a person or an agent named: its id, the fund's ticker or its name ("xlk", "XLK", "S&P 500", "nasdaq").
pub fn find(key: &str) -> Option<&'static str> {
    let k: String = key.trim().to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let k = match k.as_str() {
        "sp" | "spx" | "spy" => "sp500",
        "nasdaq" | "ndx" | "qqq" => "nasdaq100",
        other => other,
    };
    BASKETS.iter().find(|b| b.0 == k || b.1.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>() == k).map(|b| b.0)
}

pub fn label(id: &str) -> &'static str {
    BASKETS.iter().find(|b| b.0 == id).map_or("", |b| b.1)
}

/// The basket's members, A to Z. Empty for an id that isn't one.
pub fn symbols(id: &str) -> Vec<String> {
    let lines = DATA.lines().filter(|l| !l.starts_with('#'));
    match id {
        "nasdaq100" => lines.filter_map(|l| l.strip_prefix("ndx ")).flat_map(|l| l.split_whitespace()).map(String::from).collect(),
        "sp500" => lines.filter(|l| !l.starts_with("ndx ")).filter_map(|l| l.split_whitespace().next()).map(String::from).collect(),
        _ => {
            let fund = id.to_uppercase();
            let of = |l: &str| l.split_once(' ').filter(|p| p.1 == fund).map(|p| p.0.to_string());
            lines.filter(|_| BASKETS.iter().any(|b| b.0 == id && b.2)).filter_map(of).collect()
        }
    }
}

/// `[{id, label, count, sector}]` for the shells' menus.
pub fn list() -> Value {
    Value::Array(BASKETS.iter().map(|b| json!({"id": b.0, "label": b.1, "count": symbols(b.0).len(), "sector": b.2})).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baskets_have_their_members() {
        let sp = symbols("sp500");
        assert!((495..=510).contains(&sp.len()), "{}", sp.len());
        assert!((98..=104).contains(&symbols("nasdaq100").len()));
        // The sector funds split the S&P 500 between them.
        let sectors: usize = BASKETS.iter().filter(|b| b.2).map(|b| symbols(b.0).len()).sum();
        assert_eq!(sectors, sp.len());
        assert!(symbols("xlk").contains(&"AAPL".to_string()) && symbols("xle").contains(&"XOM".to_string()));
        assert!(symbols("nope").is_empty());
        assert_eq!(find("XLK"), Some("xlk"));
        assert_eq!(find("S&P 500"), Some("sp500"));
        assert_eq!(find("Technology (XLK)"), Some("xlk"));
        assert_eq!(find("qqq"), Some("nasdaq100"));
        assert_eq!(find("watchlist:Main"), None);
        assert_eq!(list()[0]["label"], "S&P 500");
    }
}
