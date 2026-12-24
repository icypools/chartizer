//! Index and sector baskets: the S&P 500, the Nasdaq-100 and the eleven Select Sector SPDR funds (XLK, XLF …), each
//! of which holds the S&P 500's stocks of one sector. The members are read from Wikipedia's tables (chartizer-data's
//! members.rs downloads and keeps them); the screener screens them and a portfolio can start from a sector's.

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

/// The baskets' members, one line each: the symbol and its basket ("AAPL xlk", "AAPL nasdaq100"); the S&P 500 is every
/// sector fund's together.
#[derive(Clone, Debug, PartialEq)]
pub struct Members(String);

/// The GICS sectors by their fund.
const SECTORS: [(&str, &str); 11] = [
    ("Communication Services", "xlc"), ("Consumer Discretionary", "xly"), ("Consumer Staples", "xlp"), ("Energy", "xle"), ("Financials", "xlf"), ("Health Care", "xlv"),
    ("Industrials", "xli"), ("Materials", "xlb"), ("Real Estate", "xlre"), ("Information Technology", "xlk"), ("Utilities", "xlu"),
];

impl Members {
    /// The two articles' tables of constituents. None when they aren't those tables, or far too short.
    pub fn parse(sp500: &str, nasdaq100: &str) -> Option<Members> {
        let fund = |sector: &str| SECTORS.iter().find(|s| s.0 == sector).map(|s| s.1);
        let sp: Vec<String> = columns(sp500, &["Symbol", "GICS Sector"])?.into_iter().filter_map(|r| Some(format!("{} {}\n", r[0], fund(&r[1])?))).collect();
        let ndx: Vec<String> = columns(nasdaq100, &["Ticker"])?.into_iter().map(|r| format!("{} nasdaq100\n", r[0])).collect();
        (sp.len() > 400 && ndx.len() > 80).then(|| Members(sp.concat() + &ndx.concat()))
    }

    /// The text `text` gave.
    pub fn read(s: &str) -> Option<Members> {
        s.lines().next().is_some_and(|l| l.split(' ').count() == 2).then(|| Members(s.to_string()))
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    /// A basket's members. Empty for an id that isn't one.
    pub fn of(&self, id: &str) -> Vec<String> {
        let of = |b: &str| b == id || id == "sp500" && b != "nasdaq100";
        self.0.lines().filter_map(|l| l.split_once(' ')).filter(|(_, b)| of(b)).map(|(s, _)| s.to_string()).collect()
    }
}

/// The cells under these headings in each row of a page's table of constituents.
fn columns(page: &str, headings: &[&str]) -> Option<Vec<Vec<String>>> {
    let table = page.split_once("id=\"constituents\"")?.1.split("</table>").next()?;
    let mut rows = table.split("<tr").skip(1).map(|r| r.split("<t").skip(1).filter(|c| c.starts_with(['h', 'd'])).map(|c| text_of(&format!("<t{c}"))).collect::<Vec<_>>());
    let head = rows.next()?;
    let at: Vec<usize> = headings.iter().map(|h| head.iter().position(|c| c == h)).collect::<Option<_>>()?;
    Some(rows.filter_map(|r| at.iter().map(|i| r.get(*i).filter(|c| !c.is_empty()).cloned()).collect()).collect())
}

/// What a piece of HTML says, without its tags.
fn text_of(html: &str) -> String {
    let mut out = String::new();
    for piece in html.split('<').skip(1) {
        out += piece.rsplit_once('>').map_or("", |p| p.1);
    }
    out.trim().replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_basket_is_found_by_its_names() {
        for (name, id) in [("XLK", "xlk"), ("S&P 500", "sp500"), ("Technology (XLK)", "xlk"), ("qqq", "nasdaq100")] {
            assert_eq!(find(name), Some(id));
        }
        assert_eq!(find("watchlist:Main"), None);
        // Every sector has its fund.
        assert!(SECTORS.iter().all(|s| BASKETS.iter().any(|b| b.0 == s.1 && b.2)) && BASKETS.iter().filter(|b| b.2).count() == SECTORS.len());
    }

    /// Wikipedia's tables as rendered on Dec 23 2026, their first rows (`times` over, for the size of the real ones).
    #[test]
    fn members_come_from_the_tables() {
        let sp = |times: usize| {
            let rows = r#"<tr id="a"><td id="b"><a href="https://www.nyse.com/quote/XNYS:MMM" data-mw='{"parts":[{"template":{"target":{"wt":"NyseSymbol"}}]}'>MMM</a></td>
<td id="c"><a href="/3M">3M</a></td><td id="d">Industrials</td><td>Industrial Conglomerates</td></tr>
<tr id="e"><td><a href="x">BRK.B</a></td><td><a href="y">Berkshire Hathaway</a></td><td>Financials</td><td>Multi-Sector Holdings</td></tr>
<tr><td>AAPL</td><td>Apple Inc.</td><td>Information Technology</td><td>Technology Hardware, Storage &amp; Peripherals</td></tr>"#;
            format!(r#"<p>text</p><table class="wikitable" id="constituents"><tbody><tr id="h"><th><a href="t">Symbol</a></th><th>Security</th><th><a href="g">GICS</a> Sector</th><th>GICS Sub-Industry</th></tr>
{}</tbody></table><table id="changes"><tr><td>OLD</td></tr></table>"#, rows.repeat(times))
        };
        let ndx = format!(r#"<table id="constituents"><tr><th>Ticker</th><th>Company</th></tr>{}</table>"#, r#"<tr><td>ADBE</td><td>Adobe Inc.</td></tr>"#.repeat(101));
        let m = Members::parse(&sp(160), &ndx).unwrap();
        assert_eq!((m.of("sp500").len(), m.of("nasdaq100").len(), m.of("xlk").len(), m.of("nope").len()), (480, 101, 160, 0));
        assert_eq!((m.of("xlf")[0].as_str(), m.of("sp500")[0].as_str()), ("BRK.B", "MMM"));
        assert_eq!(Members::read(m.text()), Some(m));
        // Half a page, another page, or a table with other headings is none.
        assert!(Members::parse(&sp(10), &ndx).is_none() && Members::parse(&ndx, &ndx).is_none() && Members::parse("<html></html>", &ndx).is_none() && Members::read("").is_none());
    }
}
