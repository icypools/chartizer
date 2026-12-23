//! The bars charts loaded lately, for every chart of the app: one fetch for all that ask for the same at the same time,
//! none for bars that are fresh or can't have changed since (`pace::bars_final`), and an older copy to show while a slow
//! source answers. In memory only; another source for prices empties it (`sources_changed`).

use crate::{memo::Memo, net::now, router, DataError};
use chartizer_core::{Bar, Interval};

/// The most kept (a grid of 32 charts on two timeframes, and their compares).
const LIMIT: usize = 80;

static SHELF: Memo<String, Vec<Bar>> = Memo::new(LIMIT);

fn key(symbol: &str, interval: Interval, r: router::Route) -> String {
    format!("{symbol}|{}|{}|{}", interval.name(), r.extended && interval.is_intraday(), r.brokers)
}

/// `symbol`'s bars: the ones kept when younger than `max_age` seconds or final, else loaded (blocks).
pub fn bars(symbol: &str, interval: Interval, r: router::Route, tz: chrono_tz::Tz, max_age: f64) -> Result<Vec<Bar>, DataError> {
    let fresh = |_: &Vec<Bar>, age: f64| age <= max_age || (max_age > 0.0 && crate::pace::bars_final(symbol, age, now()));
    SHELF
        .get_if(key(symbol, interval, r), fresh, || Ok((router::bars(symbol, interval, r, tz)?, Some(now()))))
        .map_err(|e| DataError::BadResponse(e.to_string()))
}

/// The copy kept, however old. No network.
pub fn peek(symbol: &str, interval: Interval, r: router::Route) -> Option<Vec<Bar>> {
    SHELF.peek(&key(symbol, interval, r)).map(|k| k.0)
}

/// Prices come from elsewhere now (a feed picked, a broker connected or moved, a portfolio edited, the exchanges'
/// lists loaded), or the person asked for fresh ones: nothing kept counts.
pub fn sources_changed() {
    SHELF.clear();
}
