//! Nasdaq's daily directory of every US-listed stock and ETF (free, no key), kept a day: what a symbol search finds in
//! `chartizer_core::listings` before the online sources answer.

use crate::day_list::{DayList, Fetched};
use crate::net;
use chartizer_core::listings::Listings;

const URL: &str = "https://www.nasdaqtrader.com/dynamic/SymDir/nasdaqtraded.txt";

/// The file: when it was downloaded on the first line, then the listings.
pub static LISTINGS: DayList<Listings> = DayList::new("us-listings.txt", read, fetch, || ());

fn read(file: &str) -> Option<(Listings, f64)> {
    let (t, rows) = file.split_once('\n')?;
    Some((Listings::read(rows)?, t.parse().ok()?))
}

fn fetch(_: Option<&Listings>, t: f64) -> Option<Fetched<Listings>> {
    let body = net::get(URL, &[("User-Agent", net::UA)], 20).ok()?;
    let l = Listings::parse(&String::from_utf8_lossy(&body))?;
    let file = format!("{t}\n{}", l.text());
    Some((l, t, Some(file)))
}
