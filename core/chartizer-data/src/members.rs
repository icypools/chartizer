//! Who is in the S&P 500, its sectors and the Nasdaq-100 (baskets.rs), from Wikipedia's tables: downloaded when a screen
//! or a portfolio of them is asked for, kept a day.

use crate::day_list::{DayList, Fetched};
use crate::{net, DataError};
use chartizer_core::baskets::Members;

/// The file: when it was downloaded on the first line, then the members.
static MEMBERS: DayList<Members> = DayList::new("index-members.txt", read, fetch, || ());

fn read(file: &str) -> Option<(Members, f64)> {
    let (t, rows) = file.split_once('\n')?;
    Some((Members::read(rows)?, t.parse().ok()?))
}

fn fetch(_: Option<&Members>, t: f64) -> Option<Fetched<Members>> {
    let page = |title: &str| {
        let url = format!("https://en.wikipedia.org/w/index.php?title={title}&action=render");
        Some(String::from_utf8_lossy(&net::get(&url, &[("User-Agent", net::UA)], 20).ok()?).into_owned())
    };
    let m = Members::parse(&page("List_of_S%26P_500_companies")?, &page("List_of_NASDAQ-100_companies")?)?;
    let file = format!("{t}\n{}", m.text());
    Some((m, t, Some(file)))
}

/// A basket's members today, or as last known (blocks for the first of the day).
pub fn of(basket: &str) -> Result<Vec<String>, DataError> {
    MEMBERS.today().map(|m| m.of(basket)).ok_or_else(|| DataError::BadResponse("The index's members didn't load. Try again in a few minutes.".into()))
}
