//! Market data types (Models.swift).

/// One OHLCV bar. `time` is seconds since 1970 (UTC), as Swift's `Date.timeIntervalSince1970`.
/// `repr(C)`: the Swift apps hand their `[Bar]` storage (six doubles a bar) to the direct calls as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Bar {
    pub time: f64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// Chart timeframes (Models.swift, `Interval`). The names are what the toolbar shows and what settings save.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Interval {
    M1, M2, M3, M5, M10, M15, M30, M45,
    H1, H2, H3, H4, H6, H8, H12,
    D1, D2, D3, W1, W2, Mo1, Mo3, Mo6, Mo12,
    /// A timeframe the person added ("7m", "90m", "5h", "4D", "3W", "2M"): any whole number of a unit that isn't one
    /// of the built-in ones (those keep their own variant, so "60m" is `H1`). Built from the same base bars.
    Custom(Unit, u16),
}

/// A custom timeframe's unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    Minute,
    Hour,
    Day,
    Week,
    Month,
}

impl Unit {
    pub fn suffix(self) -> &'static str {
        match self {
            Unit::Minute => "m",
            Unit::Hour => "h",
            Unit::Day => "D",
            Unit::Week => "W",
            Unit::Month => "M",
        }
    }

    /// The most of this unit one bar may span: under a day for minutes and hours, a year for the rest.
    pub fn max(self) -> u16 {
        match self {
            Unit::Minute => 1439,
            Unit::Hour => 23,
            Unit::Day => 365,
            Unit::Week => 52,
            Unit::Month => 12,
        }
    }
}

/// Custom timeframes' names, kept for the life of the app so `Interval::name` stays a `&'static str`.
fn custom_name(u: Unit, n: u16) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<HashMap<(Unit, u16), &'static str>>> = OnceLock::new();
    let mut m = NAMES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    m.entry((u, n)).or_insert_with(|| Box::leak(format!("{n}{}", u.suffix()).into_boxed_str()))
}

impl Interval {
    pub const ALL: &'static [Interval] = &[
        Interval::M1, Interval::M2, Interval::M3, Interval::M5, Interval::M10, Interval::M15, Interval::M30, Interval::M45,
        Interval::H1, Interval::H2, Interval::H3, Interval::H4, Interval::H6, Interval::H8, Interval::H12,
        Interval::D1, Interval::D2, Interval::D3, Interval::W1, Interval::W2, Interval::Mo1, Interval::Mo3, Interval::Mo6, Interval::Mo12,
    ];

    pub fn name(self) -> &'static str {
        use Interval::*;
        match self {
            M1 => "1m", M2 => "2m", M3 => "3m", M5 => "5m", M10 => "10m", M15 => "15m", M30 => "30m", M45 => "45m",
            H1 => "1h", H2 => "2h", H3 => "3h", H4 => "4h", H6 => "6h", H8 => "8h", H12 => "12h",
            D1 => "D", D2 => "2D", D3 => "3D", W1 => "W", W2 => "2W", Mo1 => "M", Mo3 => "3M", Mo6 => "6M", Mo12 => "12M",
            Custom(u, n) => custom_name(u, n),
        }
    }

    /// A built-in timeframe by its name, or a custom one ("7m", "90m", "5h", "4D", "3W", "2M": a count within the
    /// unit's range). A custom name that equals a built-in span is that built-in ("60m" → 1h, "24h" is refused).
    pub fn from_name(s: &str) -> Option<Interval> {
        if let Some(i) = Self::ALL.iter().copied().find(|i| i.name() == s) {
            return Some(i);
        }
        let split = s.find(|c: char| !c.is_ascii_digit())?;
        let (digits, suffix) = s.split_at(split);
        let n: u16 = digits.parse().ok()?;
        let unit = [Unit::Minute, Unit::Hour, Unit::Day, Unit::Week, Unit::Month].into_iter().find(|u| u.suffix() == suffix)?;
        Self::custom(unit, n)
    }

    /// Timeframe from what an agent is likely to write: "5m", "1h", "D", "1D", "daily", "W", "1W", "M" (month).
    pub fn typed(s: &str) -> Option<Interval> {
        let t = s.trim();
        if let Some(i) = Interval::from_name(t) {
            return Some(i);
        }
        let l = t.to_lowercase();
        let alias = match l.as_str() {
            "1d" | "d1" | "daily" | "day" | "d" => Some("D"),
            "1w" | "weekly" | "week" | "w" => Some("W"),
            "1mo" | "monthly" | "month" | "1month" => Some("M"),
            "60m" | "60" => Some("1h"),
            "240m" => Some("4h"),
            "1min" => Some("1m"),
            "5min" => Some("5m"),
            "15min" => Some("15m"),
            _ => None,
        };
        if let Some(i) = alias.and_then(Interval::from_name).or_else(|| Interval::ALL.iter().copied().find(|i| i.name().to_lowercase() == l)) {
            return Some(i);
        }
        // A custom timeframe in the other case: "5H", "4d", "3w" ("m" and "M" stay as typed: minutes and months).
        let (digits, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit())?);
        let unit = match unit {
            "H" => "h",
            "d" => "D",
            "w" => "W",
            _ => return None,
        };
        Interval::from_name(&format!("{digits}{unit}"))
    }

    /// `n` of `unit` as a timeframe: the built-in one of that span when there is one, else a custom one. None when
    /// `n` is 0 or beyond the unit's range.
    pub fn custom(unit: Unit, n: u16) -> Option<Interval> {
        if n == 0 || n > unit.max() {
            return None;
        }
        let same = |i: &&Interval| match unit {
            Unit::Minute => i.minutes() == Some(n as i64),
            Unit::Hour => i.minutes() == Some(n as i64 * 60),
            Unit::Day => i.days() == Some(n as i64),
            Unit::Week => i.weeks() == Some(n as i64),
            Unit::Month => i.months() == Some(n as u32),
        };
        if let Some(i) = Self::ALL.iter().find(same) {
            return Some(*i);
        }
        // 90 minutes and "1h 30m" are one timeframe: whole hours are named in hours.
        Some(match unit {
            Unit::Minute if n % 60 == 0 => Interval::Custom(Unit::Hour, n / 60),
            _ => Interval::Custom(unit, n),
        })
    }

    pub fn is_custom(self) -> bool {
        matches!(self, Interval::Custom(..))
    }

    /// The picker's order: sub-day timeframes by their minutes, then days, weeks and months.
    pub fn sort_key(self) -> (u8, i64) {
        if let Some(m) = self.minutes() {
            (0, m)
        } else if let Some(d) = self.days() {
            (1, d)
        } else if let Some(w) = self.weeks() {
            (2, w)
        } else {
            (3, self.months().unwrap_or(1) as i64)
        }
    }

    /// The picker group a timeframe belongs to (a `GROUPS` title): whole hours under Hours, other sub-day ones
    /// (90 minutes too) under Minutes.
    pub fn group(self) -> &'static str {
        match self.minutes() {
            Some(m) if m >= 60 && m % 60 == 0 => "Hours",
            Some(_) => "Minutes",
            None if self.days().is_some() => "Days",
            None if self.weeks().is_some() => "Weeks",
            None => "Months",
        }
    }

    /// `names` as timeframes in the picker's order: unknown names dropped, each once, under its own name
    /// ("60m" comes back as "1h").
    pub fn ordered<S: AsRef<str>>(names: &[S]) -> Vec<Interval> {
        let mut out: Vec<Interval> = vec![];
        for n in names {
            if let Some(i) = Interval::from_name(n.as_ref()) {
                if !out.contains(&i) {
                    out.push(i);
                }
            }
        }
        out.sort_by_key(|i| i.sort_key());
        out
    }

    /// Minutes per bar for intraday timeframes.
    pub fn minutes(self) -> Option<i64> {
        use Interval::*;
        Some(match self {
            M1 => 1, M2 => 2, M3 => 3, M5 => 5, M10 => 10, M15 => 15, M30 => 30, M45 => 45,
            H1 => 60, H2 => 120, H3 => 180, H4 => 240, H6 => 360, H8 => 480, H12 => 720,
            Custom(Unit::Minute, n) => n as i64,
            Custom(Unit::Hour, n) => n as i64 * 60,
            _ => return None,
        })
    }

    pub fn days(self) -> Option<i64> {
        match self { Interval::D1 => Some(1), Interval::D2 => Some(2), Interval::D3 => Some(3), Interval::Custom(Unit::Day, n) => Some(n as i64), _ => None }
    }

    pub fn weeks(self) -> Option<i64> {
        match self { Interval::W1 => Some(1), Interval::W2 => Some(2), Interval::Custom(Unit::Week, n) => Some(n as i64), _ => None }
    }

    pub fn months(self) -> Option<u32> {
        match self {
            Interval::Mo1 => Some(1),
            Interval::Mo3 => Some(3),
            Interval::Mo6 => Some(6),
            Interval::Mo12 => Some(12),
            Interval::Custom(Unit::Month, n) => Some(n as u32),
            _ => None,
        }
    }

    pub fn is_intraday(self) -> bool {
        self.minutes().is_some()
    }

    /// Largest base resolution (in minutes) from `supported` that divides this timeframe evenly (Interval.base): the
    /// largest supported one for daily and longer, 1 when none divides it.
    pub fn base(self, supported: &[i64]) -> i64 {
        match self.minutes() {
            None => supported.iter().copied().max().unwrap_or(1),
            Some(m) => supported.iter().copied().filter(|s| *s != 0 && m % s == 0).max().unwrap_or(1),
        }
    }

    /// Long name for the picker ("6 Hours", "3 Months (Quarterly)"), as Interval.longName.
    pub fn long_name(self) -> String {
        let pl = |n: i64| if n == 1 { "" } else { "s" };
        if let Some(m) = self.minutes() {
            return if m < 60 || m % 60 != 0 { format!("{m} Minute{}", pl(m)) } else { format!("{} Hour{}", m / 60, if m == 60 { "" } else { "s" }) };
        }
        if let Some(d) = self.days() {
            return format!("{d} Day{}", pl(d));
        }
        if let Some(w) = self.weeks() {
            return format!("{w} Week{}", pl(w));
        }
        match self.months().unwrap_or(1) {
            3 => "3 Months (Quarterly)".into(),
            6 => "6 Months (Half-Year)".into(),
            12 => "12 Months (1 Year)".into(),
            n => format!("{n} Month{}", pl(n as i64)),
        }
    }

    /// The timeframe picker's groups (Interval.groups).
    pub const GROUPS: [(&'static str, &'static [Interval]); 5] = [
        ("Minutes", &[Interval::M1, Interval::M2, Interval::M3, Interval::M5, Interval::M10, Interval::M15, Interval::M30, Interval::M45]),
        ("Hours", &[Interval::H1, Interval::H2, Interval::H3, Interval::H4, Interval::H6, Interval::H8, Interval::H12]),
        ("Days", &[Interval::D1, Interval::D2, Interval::D3]),
        ("Weeks", &[Interval::W1, Interval::W2]),
        ("Months", &[Interval::Mo1, Interval::Mo3, Interval::Mo6, Interval::Mo12]),
    ];
}

/// The first instant of a local day, as Foundation's `Calendar.startOfDay` gives it: midnight, or where a clock change
/// skips midnight (Havana, Tehran, São Paulo in some years) the first time that exists that day.
pub fn day_start<T: chrono::TimeZone>(d: chrono::NaiveDate, tz: &T) -> i64 {
    use chrono::TimeZone;
    let midnight = d.and_hms_opt(0, 0, 0).unwrap_or_default();
    for m in 0..=24 * 60 {
        if let Some(x) = tz.from_local_datetime(&(midnight + chrono::Duration::minutes(m))).earliest() {
            return x.timestamp();
        }
    }
    chrono::Utc.from_utc_datetime(&midnight).timestamp()
}

/// The start of the day time `t` falls on in `tz`.
pub fn day_start_at(t: f64, tz: chrono_tz::Tz) -> i64 {
    day_start(chrono::DateTime::from_timestamp(t.floor() as i64, 0).unwrap_or_default().with_timezone(&tz).date_naive(), &tz)
}

/// A daily bar's time: the start of the New York day `t` falls on.
pub fn ny_day_start(t: f64) -> f64 {
    day_start_at(t, chrono_tz::America::New_York) as f64
}
