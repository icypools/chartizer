//! Settings the person changes in the Settings window (Defaults.swift, Store.swift), each with its shipped default.
//! Saved as flat keys in prefs.json with the Mac's names ("chart.timeZone", "chart.eth", …), and the appearance and
//! themes as in the Mac's settings.json ("appearance", "lightTheme", "darkTheme").
//!
//! - `shipped()`: every shipped default of the apps (Defaults.swift reads them from here).
//! - `KEYS`, `read`, `resolved`: every prefs.json key and how the Mac and iOS apps read it (Foundation's casts on
//!   what `JSONSerialization` parsed, then the shipped default), so a shell gets each key's value in one call.
//! - `parse_file`, `file_text`: prefs.json's text, byte for byte what the Swift app's `JSONSerialization` wrote.

use serde_json::{json, Map, Value};

pub mod defaults {
    pub const APPEARANCE: &str = "system";
    pub const LIGHT_THEME: &str = "paper";
    pub const DARK_THEME: &str = "paper-dark";
    pub const TIME_ZONE: &str = "exchange";
    pub const SHOW_LOCAL_TIME: bool = true;
    pub const RIGHT_MARGIN: i64 = 6;
    pub const EXTENDED_HOURS: bool = true;
    pub const EXT_HOURS_COLOR: &str = "";
    pub const EXT_HOURS_OPACITY: f64 = 8.0;
    /// The overnight session's shading (8 PM–4 AM New York time), in the extended-hours color: half again the
    /// extended-hours default, as it always was; 0 turns it off.
    pub const OVERNIGHT_OPACITY: f64 = 12.0;
    /// The extended-hours price as a dotted line with its tag on daily and longer charts.
    pub const EXT_PRICE_LINE: bool = true;
    /// The earnings and dividend bubbles on the chart.
    pub const EVENTS: bool = true;
    pub const FLASH_TICKS: bool = true;
    /// Plain name under futures symbols in the watchlist ("Corn · Dec 2026").
    pub const SHOW_FUTURES_NAMES: bool = true;
    /// Starred timeframes (chips beside the picker), as Interval.defaultFavorites.
    pub const FAVORITE_INTERVALS: [&str; 10] = ["5m", "15m", "1h", "4h", "D", "W", "M", "3M", "6M", "12M"];
    pub const SETTINGS_SECTION: &str = "general";
    /// Brokerage data sources, first to last (each used only once connected).
    pub const DATA_SOURCES: [&str; 10] =
        ["ibkr", "schwab", "etrade", "tastytrade", "tradier", "alpaca", "public", "webull", "tradestation", "moomoo"];
    /// Orders shipped by earlier versions: someone still on one of these never chose an order, so they get today's.
    pub const FORMER_DATA_SOURCES: [&[&str]; 3] =
        [&["ibkr", "schwab", "etrade", "tastytrade", "tradier", "alpaca"], &["etrade", "tastytrade", "schwab", "tradier", "alpaca", "ibkr"], &["etrade", "tastytrade", "schwab", "tradier", "alpaca"]];
    pub const OPTION_RATE: f64 = 0.04;
    pub const OPTION_STRIKES: i64 = 15;
    pub const OPTION_ALL_STRIKES: bool = false;
    pub const OPTION_TWO_SIDED_ONLY: bool = true;
    pub const OPTION_STRATEGY_WIDTH: f64 = 430.0;
    pub const OPTION_DAYS: f64 = 30.0;
    pub const OPTION_COLUMNS: [&str; 9] = ["volume", "oi", "iv", "delta", "gamma", "theta", "vega", "bid", "ask"];
    pub const OPTION_COLUMNS_PHONE: [&str; 3] = ["delta", "bid", "ask"];
    pub const OPTION_COLUMNS_PHONE_GREEKS: [&str; 4] = ["gamma", "theta", "vega", "delta"];
    pub const ICLOUD_SYNC: bool = false;
    pub const AI_CONTROL: bool = false;
    pub const MAGNET_MODE: bool = false;
    pub const TOOL_RAIL_COLLAPSED: bool = false;
    /// The chart legend's indicator rows shown (not folded to a count).
    pub const LEGEND_FOLDED: bool = false;
    pub const WATCHLIST_FRACTION: f64 = 0.24;
    /// Symbol / Last / Chg% column widths of the watchlist.
    pub const COL_WIDTHS: [f64; 3] = [130.0, 84.0, 66.0];
    pub const FINANCIALS_TAB: &str = "Earnings";
    pub const CURVE_OVERLAYS: &str = "1M";
    pub const SHOW_WATCHLIST: bool = true;
}

/// Every shipped default of the Mac and iOS apps (Defaults.swift's names), one source for all of them.
pub fn shipped() -> Value {
    use defaults::*;
    let mas: Vec<Value> = crate::session::defaults::MOVING_AVERAGES
        .iter()
        .map(|(k, n, c)| json!({"kind": k.name(), "length": n, "color": c}))
        .collect();
    let first = json!({
        "symbol": crate::session::defaults::SYMBOL,
        "dataSources": DATA_SOURCES,
        "formerDataSources": FORMER_DATA_SOURCES,
        "settingsSection": SETTINGS_SECTION,
        "interval": crate::session::defaults::INTERVAL.name(),
        // A new chart's averages (none: AVERAGES_ON), and the set "Moving Averages" adds.
        "movingAverages": if crate::session::defaults::AVERAGES_ON { mas.clone() } else { vec![] },
        "averageSet": mas,
        "volume": crate::session::defaults::VOLUME,
        "locked": false, "logScale": false, "percentScale": false, "inverted": false, "autoScale": true,
        "extendedHours": EXTENDED_HOURS,
        "flashTicks": FLASH_TICKS,
        "gridSync": {"symbol": false, "interval": false, "crosshair": true, "time": false},
        "showWatchlist": SHOW_WATCHLIST,
        "showFuturesNames": SHOW_FUTURES_NAMES,
        "optionRate": OPTION_RATE,
        "optionStrikes": OPTION_STRIKES,
        "optionAllStrikes": OPTION_ALL_STRIKES,
        "optionTwoSidedOnly": OPTION_TWO_SIDED_ONLY,
        "optionStrategyWidth": OPTION_STRATEGY_WIDTH,
        "iCloudSync": ICLOUD_SYNC,
    });
    let more = json!({
        "optionColumnsPhone": OPTION_COLUMNS_PHONE,
        "optionColumnsPhoneGreeks": OPTION_COLUMNS_PHONE_GREEKS,
        "optionDays": OPTION_DAYS,
        "optionColumns": OPTION_COLUMNS,
        "aiControl": AI_CONTROL,
        "magnetMode": MAGNET_MODE,
        "appearance": APPEARANCE,
        "lightTheme": LIGHT_THEME,
        "darkTheme": DARK_THEME,
        "toolRailCollapsed": TOOL_RAIL_COLLAPSED,
        "legendFolded": LEGEND_FOLDED,
        "extHoursColor": EXT_HOURS_COLOR,
        "extHoursOpacity": EXT_HOURS_OPACITY,
        "overnightOpacity": OVERNIGHT_OPACITY,
        "extPriceLine": EXT_PRICE_LINE,
        "chartEvents": EVENTS,
        "layerOrder": [],
        "chartTimeZone": TIME_ZONE,
        "showLocalTime": SHOW_LOCAL_TIME,
        "rightMargin": RIGHT_MARGIN,
        "excludedVenues": [],
        "favoriteIntervals": FAVORITE_INTERVALS,
        "financialsTab": FINANCIALS_TAB,
        "curveOverlays": CURVE_OVERLAYS,
        "colWidths": COL_WIDTHS,
        "chartStyle": crate::ui_state::chart_style_default(),
        // Where the source label sits before a chart has said (chart.rs `source_label_bottom` without panes).
        "sourceLabelBottom": crate::chart::TIME_AXIS_HEIGHT + crate::events::LABEL_CLEARANCE,
    });
    let mut out = first;
    if let (Value::Object(a), Value::Object(b)) = (&mut out, more) {
        a.extend(b);
    }
    out
}

/// How the Swift app reads a prefs.json key: Foundation's cast of what `JSONSerialization` parsed (`as? Bool`, `as? Int`,
/// …), then the shipped default when the cast fails.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// `as? Bool`: true / false, or a number that is exactly 0 or 1.
    Bool,
    /// `as? Int`: a number (or true / false) that is a whole number in Int's range.
    Int,
    /// `as? Double`: a number (or true / false) a double holds exactly.
    Double,
    /// `(as? NSNumber)?.doubleValue`: any number, true / false.
    Number,
    /// `as? String`.
    Str,
    /// `as? String`, none (null) when missing.
    OptStr,
    /// `as? [String]`.
    Strings,
    /// `as? [String: String]`.
    StrMap,
    /// `as? [Double]` with exactly three widths.
    Widths,
    /// Timeframe names: every timeframe the list names, in the picker's order.
    Favorites,
    /// Data source order: an order an earlier version shipped is today's.
    Sources,
    /// Whether the key is there at all (any value, null included).
    Present,
}

/// Every key the Mac and iOS apps keep in prefs.json.
pub const KEYS: &[(&str, Kind)] = &[
    ("aiControl", Kind::Bool),
    ("appearance", Kind::Str),
    ("chart.eth", Kind::Bool),
    ("chart.events", Kind::Bool),
    ("chart.extHoursColor", Kind::Str),
    ("chart.extHoursOpacity", Kind::Number),
    ("chart.extPriceLine", Kind::Bool),
    ("chart.overnightOpacity", Kind::Number),
    ("chart.hidden", Kind::Strings),
    ("chart.layers", Kind::Strings),
    ("chart.legendFolded", Kind::Bool),
    ("chart.rightMargin", Kind::Int),
    ("chart.showLocalTime", Kind::Bool),
    ("chart.timeZone", Kind::Str),
    ("chart.timeZoneRecents", Kind::Strings),
    ("crypto.feeds", Kind::StrMap),
    ("curve.overlays", Kind::Str),
    ("darkTheme", Kind::Str),
    ("data.sources", Kind::Sources),
    ("data.sources.off", Kind::Strings),
    ("draw.magnet", Kind::Bool),
    ("draw.railCollapsed", Kind::Bool),
    ("fin.tab", Kind::Str),
    ("flashTicks", Kind::Bool),
    ("index.feeds", Kind::StrMap),
    ("indicator.defaults", Kind::StrMap),
    ("indicator.movingAverages", Kind::OptStr),
    ("lightTheme", Kind::Str),
    ("options.allStrikes", Kind::Bool),
    ("options.columns", Kind::Strings),
    ("options.columns.phone", Kind::Strings),
    ("options.strategyWidth", Kind::Double),
    ("options.strikes", Kind::Int),
    ("options.twoSided", Kind::Bool),
    ("screener.screens", Kind::Strings),
    ("settings.section", Kind::Str),
    ("sync.bookmark", Kind::OptStr),
    ("sync.enabled", Kind::Bool),
    ("sync.folder", Kind::OptStr),
    ("tf.collapsed", Kind::Strings),
    ("tf.custom", Kind::Favorites),
    ("tf.favorites", Kind::Favorites),
    ("themes.families", Kind::Present),
    ("watchlist.colWidths", Kind::Widths),
    ("watchlist.collapsed", Kind::Strings),
    ("watchlist.flagColors", Kind::Strings),
    ("watchlist.flags", Kind::StrMap),
    ("watchlist.futuresNames", Kind::Bool),
];

/// What "Reset to Defaults" leaves in prefs.json: the watchlists' flags (the lists themselves are kept), and what has
/// a reset of its own: AI control (only the person turns it off, not an agent's reset), the brokers and sync.
const RESET_KEEPS: [&str; 9] = [
    "aiControl", "data.sources", "data.sources.off", "sync.bookmark", "sync.enabled", "sync.folder", "themes.families",
    "watchlist.flagColors", "watchlist.flags",
];

/// Every prefs.json key "Reset to Defaults" removes, each with null, as `edit` takes them.
pub fn reset_keys() -> Value {
    Value::Object(KEYS.iter().filter(|(k, _)| !RESET_KEEPS.contains(k)).map(|(k, _)| (k.to_string(), Value::Null)).collect())
}

/// Keys left out of the file while they are at their default.
const DEFAULT_UNWRITTEN: [&str; 5] = ["aiControl", "chart.layers", "chart.legendFolded", "draw.railCollapsed", "watchlist.collapsed"];
/// What the session's answers have beside the prefs themselves.
const NOT_SAVED: [&str; 2] = ["dark", "timeZoneTitle"];

/// prefs.json's text with `changes` written over it (null removes a key; every other key stays).
pub fn edit(text: &str, changes: &Value) -> String {
    let mut m = parse_file(text).unwrap_or_default();
    for (k, v) in changes.as_object().into_iter().flatten().filter(|(k, _)| !NOT_SAVED.contains(&k.as_str())) {
        if v.is_null() || (DEFAULT_UNWRITTEN.contains(&k.as_str()) && *v == default_of(k)) {
            m.remove(k);
        } else {
            m.insert(k.clone(), v.clone());
        }
    }
    file_text(&m)
}

/// Everything the charts take from a prefs.json text, the defaults for what it doesn't have.
pub fn whole(text: &str) -> Value {
    let mut p = Prefs::default().to_json();
    p["indicator.defaults"] = Value::Null;
    p["indicator.movingAverages"] = Value::Null;
    for (k, v) in parse_file(text).unwrap_or_default() {
        p[&k] = v;
    }
    p
}

/// These keys of a prefs.json text as the apps read them (`read`).
pub fn values(text: &str, keys: &[&str]) -> Value {
    let m = parse_file(text).unwrap_or_default();
    Value::Object(keys.iter().map(|k| (k.to_string(), read(&m, k))).collect())
}

pub fn kind(key: &str) -> Option<Kind> {
    KEYS.iter().find(|(k, _)| *k == key).map(|(_, t)| *t)
}

/// A key's shipped default (null for one with none).
pub fn default_of(key: &str) -> Value {
    use defaults::*;
    match key {
        "aiControl" => json!(AI_CONTROL),
        "appearance" => json!(APPEARANCE),
        "darkTheme" => json!(DARK_THEME),
        "lightTheme" => json!(LIGHT_THEME),
        "chart.eth" => json!(EXTENDED_HOURS),
        "chart.events" => json!(EVENTS),
        "chart.extHoursColor" => json!(EXT_HOURS_COLOR),
        "chart.extHoursOpacity" => json!(EXT_HOURS_OPACITY),
        "chart.extPriceLine" => json!(EXT_PRICE_LINE),
        "chart.legendFolded" => json!(LEGEND_FOLDED),
        "chart.overnightOpacity" => json!(OVERNIGHT_OPACITY),
        "chart.rightMargin" => json!(RIGHT_MARGIN),
        "chart.showLocalTime" => json!(SHOW_LOCAL_TIME),
        "chart.timeZone" => json!(TIME_ZONE),
        "curve.overlays" => json!(CURVE_OVERLAYS),
        "data.sources" => json!(DATA_SOURCES),
        "draw.magnet" => json!(MAGNET_MODE),
        "draw.railCollapsed" => json!(TOOL_RAIL_COLLAPSED),
        "fin.tab" => json!(FINANCIALS_TAB),
        "flashTicks" => json!(FLASH_TICKS),
        "options.allStrikes" => json!(OPTION_ALL_STRIKES),
        "options.columns" => json!(OPTION_COLUMNS),
        "options.columns.phone" => json!(OPTION_COLUMNS_PHONE),
        "options.strategyWidth" => json!(OPTION_STRATEGY_WIDTH),
        "options.strikes" => json!(OPTION_STRIKES),
        "options.twoSided" => json!(OPTION_TWO_SIDED_ONLY),
        "settings.section" => json!(SETTINGS_SECTION),
        "sync.enabled" => json!(ICLOUD_SYNC),
        "tf.custom" => json!([]),
        "tf.favorites" => json!(FAVORITE_INTERVALS),
        "watchlist.colWidths" => json!(COL_WIDTHS),
        "watchlist.futuresNames" => json!(SHOW_FUTURES_NAMES),
        _ => match kind(key) {
            Some(Kind::Str) => json!(""),
            Some(Kind::Strings) => json!([]),
            Some(Kind::StrMap) => json!({}),
            Some(Kind::Present) => json!(false),
            _ => Value::Null,
        },
    }
}

/// Foundation's `as? Bool` on a parsed JSON value.
pub fn cast_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(_) => match cast_double(v)? {
            x if x == 0.0 => Some(false),
            x if x == 1.0 => Some(true),
            _ => None,
        },
        _ => None,
    }
}

/// Foundation's `as? Int`.
pub fn cast_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64().or_else(|| {
            let f = n.as_f64().filter(|_| n.is_f64())?;
            (f.fract() == 0.0 && f >= -9.223372036854775808e18 && f < 9.223372036854775808e18).then_some(f as i64)
        }),
        _ => None,
    }
}

/// Foundation's `as? Double`: only a value a double holds exactly.
pub fn cast_double(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                let f = i as f64;
                (f < 9.223372036854775808e18 && f as i64 == i).then_some(f)
            } else if let Some(u) = n.as_u64() {
                let f = u as f64;
                (f < 1.8446744073709552e19 && f as u64 == u).then_some(f)
            } else {
                n.as_f64()
            }
        }
        _ => None,
    }
}

/// `(as? NSNumber)?.doubleValue`.
pub fn cast_number(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

fn cast_strings(v: &Value) -> Option<Vec<String>> {
    v.as_array()?.iter().map(|x| x.as_str().map(str::to_string)).collect()
}

/// A key as the app reads it from prefs.json's contents: the saved value if it has the key's type, else the default.
pub fn read(map: &Map<String, Value>, key: &str) -> Value {
    let Some(k) = kind(key) else { return map.get(key).cloned().unwrap_or(Value::Null) };
    if k == Kind::Present {
        return json!(map.contains_key(key));
    }
    let v = map.get(key).unwrap_or(&Value::Null);
    let got: Option<Value> = match k {
        Kind::Bool => cast_bool(v).map(Value::from),
        Kind::Int => cast_int(v).map(Value::from),
        Kind::Double => cast_double(v).map(Value::from),
        Kind::Number => cast_number(v).map(Value::from),
        Kind::Str | Kind::OptStr => v.as_str().map(Value::from),
        Kind::Strings => cast_strings(v).map(Value::from),
        Kind::StrMap => v.as_object().and_then(|o| o.iter().map(|(a, b)| Some((a.clone(), Value::from(b.as_str()?)))).collect::<Option<Map<_, _>>>()).map(Value::Object),
        Kind::Widths => v.as_array().and_then(|a| a.iter().map(cast_double).collect::<Option<Vec<f64>>>()).filter(|w| w.len() == 3).map(Value::from),
        Kind::Favorites => cast_strings(v).map(|names| {
            let custom = key == "tf.custom";
            Value::from(crate::Interval::ordered(&names).into_iter().filter(|i| !custom || i.is_custom()).map(|i| i.name()).collect::<Vec<_>>())
        }),
        Kind::Sources => cast_strings(v).map(|s| {
            let former = defaults::FORMER_DATA_SOURCES.iter().any(|f| f.len() == s.len() && f.iter().zip(&s).all(|(a, b)| a == b));
            if former { default_of(key) } else { Value::from(s) }
        }),
        Kind::Present => None,
    };
    got.unwrap_or_else(|| default_of(key))
}

/// Every known key as the app reads it (unknown keys as saved).
pub fn resolved(map: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, _) in KEYS {
        out.insert(k.to_string(), read(map, k));
    }
    out
}

/// prefs.json's contents; None when the file is unreadable or not an object (the app then starts empty).
pub fn parse_file(text: &str) -> Option<Map<String, Value>> {
    match crate::swift_json::parse_serialization(text)? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

/// prefs.json's text: `JSONSerialization` with `.prettyPrinted, .sortedKeys`, as the Swift app wrote it.
pub fn file_text(map: &Map<String, Value>) -> String {
    crate::swift_json::serialization(&Value::Object(map.clone()))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// "system", "light" or "dark".
    pub appearance: String,
    pub light_theme: String,
    pub dark_theme: String,
    /// timezones: "exchange", "utc", "local" or a zone id.
    pub time_zone: String,
    pub time_zone_recents: Vec<String>,
    /// Also show this device's time under the chart's (intraday).
    pub show_local_time: bool,
    /// Empty bars past the last one (0–50).
    pub right_margin: i64,
    /// Pre- and post-market bars on intraday stock charts.
    pub extended_hours: bool,
    /// Shading of extended hours: "" for the theme's tint, and its opacity in percent.
    pub ext_hours_color: String,
    pub ext_hours_opacity: f64,
    /// "chart.overnightOpacity": the overnight session's shading, in percent, in the same color.
    pub overnight_opacity: f64,
    /// "chart.extPriceLine": the extended-hours price line on daily and longer charts.
    pub ext_price_line: bool,
    /// "chart.events": the earnings and dividend bubbles, switched like an indicator.
    pub events: bool,
    pub flash_ticks: bool,
    /// "draw.magnet": drawing points snap to the bars.
    pub magnet: bool,
    /// "watchlist.futuresNames".
    pub show_futures_names: bool,
    /// "tf.favorites": starred timeframes, always in the picker's order.
    pub favorite_intervals: Vec<String>,
    /// "tf.custom": the timeframes the person added ("7m", "90m", "4D"), in the picker's order.
    pub custom_intervals: Vec<String>,
    /// "tf.collapsed": the picker groups folded shut ("Minutes", "Hours" …).
    pub collapsed_tf_groups: Vec<String>,
    /// "chart.hidden": series hidden from the chart ("volume", "ma", "ma:<id>", "st:<id>", "cmp:<symbol>").
    pub hidden: Vec<String>,
    /// "chart.layers": the visual order on the price chart, back to front (crate::layers); empty: the shipped order.
    /// Read here but not in `to_json`: the visual-order commands write the key themselves (removed when empty, as
    /// the Mac does).
    pub layers: Vec<String>,
    /// "indicator.defaults": the person's saved default per indicator kind ("Save as my default"), kind name → the
    /// study's template as JSON text (ui_state::indicator_template). New indicators of that kind start from it. Read
    /// here but not in `to_json`: the shells write the key themselves with the map `saveStudyDefault` / `resetStudy`
    /// answer (removed when empty, as the Mac does), so a stale copy never overwrites another device's or AI
    /// control's save.
    pub indicator_defaults: Map<String, Value>,
    /// "indicator.movingAverages": the person's saved moving-average set (the Mac's JSONEncoder text), used by "To My
    /// Default" and when "Moving Averages" is added. Read here but not in `to_json`, as `indicator_defaults`.
    pub averages_default: Option<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        use defaults::*;
        Prefs {
            appearance: APPEARANCE.into(),
            light_theme: LIGHT_THEME.into(),
            dark_theme: DARK_THEME.into(),
            time_zone: TIME_ZONE.into(),
            time_zone_recents: vec![],
            show_local_time: SHOW_LOCAL_TIME,
            right_margin: RIGHT_MARGIN,
            extended_hours: EXTENDED_HOURS,
            ext_hours_color: EXT_HOURS_COLOR.into(),
            ext_hours_opacity: EXT_HOURS_OPACITY,
            overnight_opacity: OVERNIGHT_OPACITY,
            ext_price_line: EXT_PRICE_LINE,
            events: EVENTS,
            flash_ticks: FLASH_TICKS,
            magnet: MAGNET_MODE,
            show_futures_names: SHOW_FUTURES_NAMES,
            favorite_intervals: FAVORITE_INTERVALS.iter().map(|s| s.to_string()).collect(),
            custom_intervals: vec![],
            collapsed_tf_groups: vec![],
            hidden: vec![],
            layers: vec![],
            indicator_defaults: Map::new(),
            averages_default: None,
        }
    }
}

impl Prefs {
    /// Reads the keys present (others keep their current value), clamped and checked as the Mac app does.
    pub fn apply(&mut self, v: &Value) {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let b = |k: &str| v.get(k).and_then(Value::as_bool);
        if let Some(a) = s("appearance").filter(|a| ["system", "light", "dark"].contains(&a.as_str())) {
            self.appearance = a;
        }
        // Built-in ids, or a custom theme's variant (dropped later if that theme doesn't exist).
        let known = |t: &String| crate::theme::builtin().iter().any(|x| &x.id == t) || t.starts_with(crate::theme::CUSTOM_PREFIX);
        if let Some(t) = s("lightTheme").filter(known) {
            self.light_theme = t;
        }
        if let Some(t) = s("darkTheme").filter(known) {
            self.dark_theme = t;
        }
        if let Some(z) = s("chart.timeZone").filter(|z| crate::timezones::is_valid(z)) {
            self.time_zone = z;
        }
        if let Some(a) = v.get("chart.timeZoneRecents").and_then(Value::as_array) {
            self.time_zone_recents = a.iter().filter_map(|x| x.as_str().map(str::to_string)).filter(|z| crate::timezones::is_valid(z)).take(6).collect();
        }
        if let Some(x) = b("chart.showLocalTime") {
            self.show_local_time = x;
        }
        if let Some(m) = v.get("chart.rightMargin").and_then(Value::as_f64) {
            self.right_margin = (m.round() as i64).clamp(0, 50);
        }
        if let Some(x) = b("chart.eth") {
            self.extended_hours = x;
        }
        if let Some(c) = s("chart.extHoursColor") {
            self.ext_hours_color = c;
        }
        if let Some(o) = v.get("chart.extHoursOpacity").and_then(Value::as_f64) {
            self.ext_hours_opacity = o.clamp(0.0, 100.0);
        }
        if let Some(o) = v.get("chart.overnightOpacity").and_then(Value::as_f64) {
            self.overnight_opacity = o.clamp(0.0, 100.0);
        }
        if let Some(x) = b("chart.extPriceLine") {
            self.ext_price_line = x;
        }
        if let Some(x) = b("chart.events") {
            self.events = x;
        }
        if let Some(x) = b("draw.magnet") {
            self.magnet = x;
        }
        if let Some(x) = b("flashTicks") {
            self.flash_ticks = x;
        }
        if let Some(x) = b("watchlist.futuresNames") {
            self.show_futures_names = x;
        }
        if let Some(a) = v.get("chart.hidden").and_then(Value::as_array) {
            self.hidden = a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        }
        if let Some(a) = v.get("chart.layers").and_then(Value::as_array) {
            self.layers = a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        }
        // An object replaces the saved defaults (string entries only); null forgets them all.
        match v.get("indicator.defaults") {
            Some(Value::Object(o)) => self.indicator_defaults = o.iter().filter(|(_, t)| t.is_string()).map(|(k, t)| (k.clone(), t.clone())).collect(),
            Some(Value::Null) => self.indicator_defaults.clear(),
            _ => {}
        }
        match v.get("indicator.movingAverages") {
            Some(Value::String(t)) => self.averages_default = Some(t.clone()),
            Some(Value::Null) => self.averages_default = None,
            _ => {}
        }
        if let Some(a) = v.get("tf.favorites").and_then(Value::as_array) {
            // As the Mac reads it: every timeframe the list names, in the picker's order (unknown names dropped).
            let names: Vec<&str> = a.iter().filter_map(Value::as_str).collect();
            self.favorite_intervals = crate::Interval::ordered(&names).iter().map(|i| i.name().to_string()).collect();
        }
        if let Some(a) = v.get("tf.custom").and_then(Value::as_array) {
            let names: Vec<&str> = a.iter().filter_map(Value::as_str).collect();
            self.custom_intervals = crate::Interval::ordered(&names).iter().filter(|i| i.is_custom()).map(|i| i.name().to_string()).collect();
        }
        if let Some(a) = v.get("tf.collapsed").and_then(Value::as_array) {
            self.collapsed_tf_groups =
                crate::Interval::GROUPS.iter().map(|g| g.0).filter(|t| a.iter().any(|x| x.as_str() == Some(t))).map(String::from).collect();
        }
    }

    pub fn is_hidden(&self, key: &str) -> bool {
        self.hidden.iter().any(|k| k == key)
    }

    /// Shows or hides a series (Store.toggleHidden).
    pub fn set_hidden(&mut self, key: &str, hidden: bool) {
        self.hidden.retain(|k| k != key);
        if hidden {
            self.hidden.push(key.to_string());
        }
    }

    /// Stars or unstars a timeframe (Store.toggleFavorite); the list stays in the picker's order.
    pub fn toggle_favorite(&mut self, name: &str) -> bool {
        let Some(iv) = crate::Interval::from_name(name) else { return false };
        let mut set: Vec<String> = self.favorite_intervals.clone();
        if let Some(k) = set.iter().position(|s| s == iv.name()) {
            set.remove(k);
        } else {
            set.push(iv.name().to_string());
        }
        self.favorite_intervals = crate::Interval::ordered(&set).iter().map(|i| i.name().to_string()).collect();
        true
    }

    /// The timeframe picker: groups with each timeframe's long name and star, the starred ones (chips) and the current.
    /// Each group also says whether it is folded (`collapsed`) and each timeframe whether the person added it
    /// (`custom`); `custom` lists those, and `units` what "Add timeframe" offers.
    pub fn timeframes_json(&self, current: &str) -> Value {
        use crate::model::Unit;
        let units = [("m", "Minutes", Unit::Minute), ("h", "Hours", Unit::Hour), ("D", "Days", Unit::Day), ("W", "Weeks", Unit::Week), ("M", "Months", Unit::Month)]
            .map(|(suffix, name, u)| json!({"suffix": suffix, "name": name, "max": u.max()}));
        let fav = &self.favorite_intervals;
        let custom = crate::Interval::ordered(&self.custom_intervals);
        json!({
            "groups": crate::Interval::GROUPS.iter().map(|(title, ivs)| {
                let mut all: Vec<crate::Interval> = ivs.iter().copied().chain(custom.iter().copied().filter(|c| c.group() == *title)).collect();
                all.sort_by_key(|i| i.sort_key());
                let folded = self.collapsed_tf_groups.iter().any(|t| t == title);
                // Folded, the heading names the current timeframe when that is inside.
                let inside = folded && all.iter().any(|i| i.name() == current);
                json!({
                    "title": title,
                    "heading": if inside { format!("{title} · {current}") } else { title.to_string() },
                    "tip": crate::words::named(if folded { "showNamed" } else { "hideNamed" }, title),
                    "collapsed": folded,
                    "intervals": all.iter().map(|i| json!({"name": i.name(), "long": i.long_name(), "starred": fav.iter().any(|f| f == i.name()),
                                                            "custom": i.is_custom()})).collect::<Vec<_>>(),
                })
            }).collect::<Vec<_>>(),
            "favorites": fav,
            // The bar's chips, the same on every platform: the starred timeframes and the current one, in order.
            "chips": crate::Interval::ordered(&fav.iter().map(String::as_str).chain(std::iter::once(current)).collect::<Vec<_>>())
                .iter().map(|i| json!({"name": i.name(), "long": i.long_name(), "starred": fav.iter().any(|f| f == i.name())}))
                .collect::<Vec<_>>(),
            "custom": self.custom_intervals,
            "collapsed": self.collapsed_tf_groups,
            "units": units,
            "current": current,
        })
    }

    /// The most timeframes a person can add.
    pub const MAX_CUSTOM_INTERVALS: usize = 24;

    /// Adds a timeframe of the person's own ("7m", "90m", "5h", "4D", "3W", "2M") to the picker. Ok: its name;
    /// Err: why not (a sentence for the person).
    pub fn add_custom_interval(&mut self, name: &str) -> Result<String, String> {
        let t = name.trim();
        let Some(iv) = crate::Interval::from_name(t) else {
            return Err(format!("\"{t}\" isn't a timeframe. Use a whole number and a unit: 7m, 90m, 5h, 4D, 3W, 2M (up to 1439 minutes, 23 hours, 365 days, 52 weeks, 12 months)."));
        };
        if !iv.is_custom() {
            return Err(format!("{} is already in the list.", iv.long_name()));
        }
        if self.custom_intervals.iter().any(|c| c == iv.name()) {
            return Err(format!("{} is already in the list.", iv.long_name()));
        }
        if self.custom_intervals.len() >= Self::MAX_CUSTOM_INTERVALS {
            return Err(format!("{} timeframes of your own is the most: remove one first.", Self::MAX_CUSTOM_INTERVALS));
        }
        self.custom_intervals.push(iv.name().to_string());
        self.custom_intervals = crate::Interval::ordered(&self.custom_intervals).iter().map(|i| i.name().to_string()).collect();
        Ok(iv.name().to_string())
    }

    /// Takes an added timeframe out of the picker, and its star with it. False: it wasn't one.
    pub fn remove_custom_interval(&mut self, name: &str) -> bool {
        let n = crate::Interval::from_name(name.trim()).map(|i| i.name()).unwrap_or("");
        let had = self.custom_intervals.iter().any(|c| c == n);
        self.custom_intervals.retain(|c| c != n);
        if had {
            self.favorite_intervals.retain(|c| c != n);
        }
        had
    }

    /// Folds or unfolds a picker group ("Minutes", "Hours" …). False: no such group.
    pub fn toggle_tf_group(&mut self, title: &str) -> bool {
        let Some(g) = crate::Interval::GROUPS.iter().map(|g| g.0).find(|t| t.eq_ignore_ascii_case(title.trim())) else { return false };
        if let Some(k) = self.collapsed_tf_groups.iter().position(|t| t == g) {
            self.collapsed_tf_groups.remove(k);
        } else {
            self.collapsed_tf_groups.push(g.to_string());
        }
        true
    }

    pub fn to_json(&self) -> Value {
        json!({
            "appearance": self.appearance,
            "lightTheme": self.light_theme,
            "darkTheme": self.dark_theme,
            "chart.timeZone": self.time_zone,
            "chart.timeZoneRecents": self.time_zone_recents,
            "chart.showLocalTime": self.show_local_time,
            "chart.rightMargin": self.right_margin,
            "chart.eth": self.extended_hours,
            "chart.extHoursColor": self.ext_hours_color,
            "chart.extHoursOpacity": self.ext_hours_opacity,
            "chart.overnightOpacity": self.overnight_opacity,
            "chart.extPriceLine": self.ext_price_line,
            "chart.events": self.events,
            "flashTicks": self.flash_ticks,
            "draw.magnet": self.magnet,
            "watchlist.futuresNames": self.show_futures_names,
            "tf.favorites": self.favorite_intervals,
            "tf.custom": self.custom_intervals,
            "tf.collapsed": self.collapsed_tf_groups,
            "chart.hidden": self.hidden,
        })
    }

    /// Every key a chart's preferences are saved under (null: back to the default).
    pub fn saved(&self) -> Value {
        let mut v = self.to_json();
        let or_null = |empty: bool, v: Value| if empty { Value::Null } else { v };
        v["chart.layers"] = or_null(self.layers.is_empty(), json!(self.layers));
        v["indicator.defaults"] = or_null(self.indicator_defaults.is_empty(), json!(self.indicator_defaults));
        v["indicator.movingAverages"] = json!(self.averages_default);
        v
    }

    /// prefs.json's text with these values written over it (keys this app doesn't know are kept, for sync).
    pub fn merge_into(&self, file: &str) -> String {
        edit(file, &self.to_json())
    }

    /// The theme to draw with when the system is (or isn't) dark.
    pub fn theme_id(&self, system_dark: bool) -> &str {
        if self.is_dark(system_dark) { &self.dark_theme } else { &self.light_theme }
    }

    /// That theme. A picked custom theme that was deleted (here, elsewhere or by sync) falls back to Paper's variant.
    pub fn theme(&mut self, system_dark: bool) -> crate::theme::ChartTheme {
        use crate::theme::{custom_loaded, lookup, named};
        if custom_loaded() {
            for (pick, paper) in [(&mut self.light_theme, defaults::LIGHT_THEME), (&mut self.dark_theme, defaults::DARK_THEME)] {
                if lookup(pick).is_none() {
                    *pick = paper.into();
                }
            }
        }
        let paper = if self.is_dark(system_dark) { defaults::DARK_THEME } else { defaults::LIGHT_THEME };
        lookup(self.theme_id(system_dark)).unwrap_or_else(|| named(paper).clone())
    }

    pub fn is_dark(&self, system_dark: bool) -> bool {
        match self.appearance.as_str() {
            "light" => false,
            "dark" => true,
            _ => system_dark,
        }
    }
}
