//! The stocks and ETFs listed in the US, from Nasdaq's daily symbol directory (nasdaqtraded.txt), so a search shows
//! them as it is typed. chartizer-data's listings.rs downloads and keeps the file.

use crate::futures::Now;
use crate::search::{exchange_name, starts_word, SearchHit};

/// How many a search shows for the symbols that start with the text, and for the names that have it.
const MOST: usize = 10;

/// One line each, `symbol|name|exchange|ETF?`, in the order of the symbols (kept as text: 11,000 lines, 600 KB).
pub struct Listings(String);

impl Listings {
    /// Nasdaq's file: `traded|symbol|name|exchange|category|ETF|lot|test|status|CQS|NASDAQ symbol|NextShares`. Left out:
    /// test symbols, preferred shares, and the warrants, units and rights with a suffix. None when it isn't that file.
    pub fn parse(file: &str) -> Option<Listings> {
        let mut out = String::new();
        for line in file.lines() {
            let f: Vec<&str> = line.split('|').collect();
            let (Some(sym), Some(name), Some(exchange), Some(etf), Some(&"N")) = (f.get(1), f.get(2), f.get(3), f.get(5), f.get(7)) else { continue };
            let class = sym.split_once('.').map(|c| c.1);
            if sym.is_empty() || sym.contains('$') || class.is_some_and(|c| c.len() != 1 || "WURV".contains(c)) {
                continue;
            }
            // A share class as Yahoo writes it (BRK-B).
            out += &format!("{}|{}|{exchange}|{etf}\n", sym.replace('.', "-"), short_name(name, *etf == "Y"));
        }
        Self::read(&out)
    }

    /// The text `text` gave.
    pub fn read(s: &str) -> Option<Listings> {
        s.lines().next().is_some_and(|l| l.split('|').count() == 4).then(|| Listings(s.to_string()))
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    /// The listings a typed text finds: the symbols that start with it, the shortest first (so the symbol itself is on
    /// top), then the names with a word that starts with it (from two letters on), those that begin with it first.
    pub fn find(&self, q: &str, now: Now) -> Vec<SearchHit> {
        let q = q.trim();
        let (sym, words) = (q.to_uppercase().replace('.', "-"), q.to_lowercase());
        if q.is_empty() {
            return vec![];
        }
        let (mut by_symbol, mut by_name) = (vec![], vec![]);
        for l in self.0.lines() {
            let mut f = l.split('|');
            let (Some(s), Some(n), Some(x), Some(e)) = (f.next(), f.next(), f.next(), f.next()) else { continue };
            if s.starts_with(&sym) {
                by_symbol.push((s.len(), s, n, x, e));
            } else if words.len() > 1 {
                let name = n.to_lowercase();
                if starts_word(&name, &words) {
                    by_name.push((s.len() + if name.starts_with(&words) { 0 } else { 100 }, s, n, x, e));
                }
            }
        }
        by_symbol.sort_by_key(|r| r.0);
        by_name.sort_by_key(|r| r.0);
        let hit = |(_, s, n, x, e): (usize, &str, &str, &str, &str)| SearchHit {
            symbol: s.into(),
            name: n.into(),
            exchange: exchange_name(s, yahoo_code(x), None, now),
            kind: if e == "Y" { "ETF" } else { "stock" }.into(),
        };
        by_symbol.into_iter().take(MOST).chain(by_name.into_iter().take(MOST)).map(hit).collect()
    }
}

/// The company of "Apple Inc. - Common Stock" and "Alcoa Corporation Common Stock"; a fund's name as it is.
fn short_name(name: &str, etf: bool) -> &str {
    if etf {
        return name.trim();
    }
    let end = [" - ", " New Common S", " Common S", " common s", " Class ", " Ordinary Share", " American Depositary", " Depositary Share"].iter().filter_map(|t| name.find(t)).min();
    name[..end.unwrap_or(name.len())].trim_end_matches([' ', ','])
}

/// Yahoo's code for the exchange letter of the file.
fn yahoo_code(letter: &str) -> Option<&'static str> {
    Some(match letter {
        "Q" => "NMS",
        "N" => "NYQ",
        "A" => "ASE",
        "P" => "PCX",
        "Z" => "BTS",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "Nasdaq Traded|Symbol|Security Name|Listing Exchange|Market Category|ETF|Round Lot Size|Test Issue|Financial Status|CQS Symbol|NASDAQ Symbol|NextShares
Y|AAPL|Apple Inc. - Common Stock|Q|Q|N|40|N|N||AAPL|N
Y|ABR$D|Arbor Realty Trust 6.375% Series D Preferred Stock|N| |N|100|N||ABRpD|ABR-D|N
Y|APLE|Apple Hospitality REIT, Inc. Common Shares|N| |N|100|N||APLE|APLE|N
Y|APP|AppLovin Corporation - Class A Common Stock|Q|Q|N|100|N|N||APP|N
Y|APPF|AppFolio, Inc. - Class A Common Stock|Q|Q|N|100|N|N||APPF|N
Y|BRK.B|Berkshire Hathaway Inc. Common Stock|N| |N|40|N||BRK.B|BRK.B|N
Y|QQQ|Invesco QQQ Trust, Series 1|Q|G|Y|40|N|N||QQQ|N
Y|QQQM|Invesco NASDAQ 100 ETF|Q|G|Y|100|N|N||QQQM|N
Y|TQQQ|ProShares UltraPro QQQ|Q|G|Y|100|N|N||TQQQ|N
Y|ACHR.W|Archer Aviation Inc. Warrants|N| |N|100|N||ACHR.WS|ACHR+|N
Y|ZZZTX|TXSE Test Stk 5 Common Stock|F| |N|40|Y||ZZZTX|ZZZTX|N
File Creation Time: 1222202621:32|||||
";

    #[test]
    fn found_as_typed() {
        let l = Listings::parse(FILE).unwrap();
        let now = crate::names::now();
        let find = |q: &str| l.find(q, now).into_iter().map(|h| h.symbol).collect::<Vec<_>>();
        assert_eq!(find("qqq"), ["QQQ", "QQQM", "TQQQ"]);
        assert_eq!(find("app"), ["APP", "APPF", "AAPL", "APLE"]);
        assert_eq!(find("apple h"), ["APLE"]);
        assert_eq!((find("brk.b"), find("BRK-B")), (vec!["BRK-B".to_string()], vec!["BRK-B".to_string()]));
        assert!(find("abr").is_empty() && find("achr").is_empty() && find("zzz").is_empty() && find(" ").is_empty() && find("trust p").is_empty());
        let h = l.find("aapl", now).remove(0);
        assert_eq!((h.name.as_str(), h.exchange.as_str(), h.kind.as_str()), ("Apple Inc.", "🇺🇸 NASDAQ", "stock"));
        assert_eq!(l.find("qqq", now)[0].kind, "ETF");
        assert_eq!(l.find("aple", now)[0].name, "Apple Hospitality REIT, Inc.");
        // What is kept reads back; another page isn't the file.
        assert_eq!(Listings::read(l.text()).unwrap().text(), l.text());
        assert!(Listings::parse("<!DOCTYPE html><html></html>").is_none() && Listings::read("").is_none());
    }
}
