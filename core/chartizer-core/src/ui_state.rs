//! settings.json, the Mac and iOS apps' view state (Store.UIState): scale switches, compares, drawings, indicators,
//! moving averages, chart style, themes and zoom. Swift keeps the typed mirror and the file I/O; the text, the rules
//! applied when it is read (averages de-duplicated, the themes an older file gives) and the saved price scale are here,
//! byte for byte what the Swift code wrote and decided (SettingsModelTests). Also the first-run check
//! (Store.firstRunReport): a fresh install's state against the shipped defaults.

use serde_json::{json, Map, Value};

/// ChartStyle() as the Swift app encodes it (its shipped defaults).
pub fn chart_style_default() -> Value {
    json!({
        "type": "Candles", "upBody": "#FFFFFF", "downBody": "#000000", "upBorder": "#000000", "downBorder": "#000000",
        "upWick": "#000000", "downWick": "#000000", "showBody": true, "showBorder": true, "showWick": true,
        "upColor": "#089981", "downColor": "#F23645", "monoBars": true, "thickness": 0.7, "lineColor": "#000000",
        "lineWidth": 1.5, "areaOpacity": 0.15, "baselineLevel": 0.5,
    })
}

/// settings.json's text for the state as Swift's encoder gives it: `JSONEncoder` with `.prettyPrinted, .sortedKeys`.
pub fn settings_text(state: &Value) -> String {
    crate::swift_json::encoder(state, true)
}

/// Equal as Swift's synthesized `==` on decoded values: numbers by value, absent optionals equal to each other.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => {
            let keys = x.keys().chain(y.keys());
            keys.into_iter().all(|k| same(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null)))
        }
        _ => a == b,
    }
}

/// Store.dedupedAverages: the indices of the moving averages kept, dropping any equal to an earlier one but for its id.
pub fn deduped_averages(list: &[Value]) -> Vec<usize> {
    let strip = |m: &Value| {
        let mut m = m.clone();
        if let Some(o) = m.as_object_mut() {
            o.remove("id");
        }
        m
    };
    let mut seen: Vec<Value> = Vec::new();
    let mut keep = Vec::new();
    for (i, m) in list.iter().enumerate() {
        let k = strip(m);
        if !seen.iter().any(|s| same(s, &k)) {
            seen.push(k);
            keep.push(i);
        }
    }
    keep
}

/// The light and dark themes and the mode a settings.json gives (Store.resolvedAppearance). `old`: the light and dark
/// variants of the family of the single theme files saved before there were two; `families`: prefs "themes.families" set.
pub fn resolved_appearance(light: Option<&str>, dark: Option<&str>, old: Option<(&str, &str)>, appearance: Option<&str>, families: bool) -> (String, String, String) {
    use crate::prefs::defaults as d;
    let l = light.or(old.map(|o| o.0)).unwrap_or(d::LIGHT_THEME).to_string();
    let mut k = dark.or(old.map(|o| o.1)).unwrap_or(d::DARK_THEME).to_string();
    // Paper with Midnight was the first default pair, before Paper had a dark variant: Paper Dark carries the look over.
    if l == "paper" && k == "midnight" && !families {
        k = "paper-dark".into();
    }
    (l, k, appearance.unwrap_or(d::APPEARANCE).to_string())
}

/// Swift's `max` and `min` (NaN handling included: `y >= x ? y : x`, `y < x ? y : x`).
fn smax(x: f64, y: f64) -> f64 {
    if y >= x { y } else { x }
}
fn smin(x: f64, y: f64) -> f64 {
    if y < x { y } else { x }
}

/// A fixed price scale as saved: stretch 0.05–20 and shift ±20, to three decimals.
pub fn price_scale(stretch: f64, shift: f64) -> (f64, f64) {
    let s = (smin(smax(stretch, 0.05), 20.0) * 1000.0).round() / 1000.0;
    let c = (smin(smax(shift, -20.0), 20.0) * 1000.0).round() / 1000.0;
    (s, c)
}

/// A chart's zoom as saved: its candle width in points, 0.2–80, to two decimals.
pub fn zoom_width(w: f64) -> f64 {
    (smin(smax(w, 0.2), 80.0) * 100.0).round() / 100.0
}

/// The saved zooms (`zoom`: "<chart>|w" for each chart, "*|w" for one without its own) after chart `chart` was zoomed
/// to `w`; none when nothing changed.
pub fn zoom_noted(zoom: &serde_json::Value, chart: &str, w: f64) -> Option<serde_json::Value> {
    let w = zoom_width(w);
    let mut m = zoom.as_object().cloned().unwrap_or_default();
    let keys = [format!("{chart}|w"), "*|w".to_string()];
    if keys.iter().all(|k| m.get(k).and_then(serde_json::Value::as_f64) == Some(w)) {
        return None;
    }
    for k in keys {
        m.insert(k, serde_json::json!(w));
    }
    Some(serde_json::Value::Object(m))
}

/// The candle width saved for chart `chart`, else the last one saved for any chart.
pub fn zoom_saved(zoom: &serde_json::Value, chart: &str) -> Option<f64> {
    [format!("{chart}|w"), "*|w".to_string()].iter().find_map(|k| zoom[k.as_str()].as_f64()).filter(|w| *w > 0.0)
}

/// The candle width saved for chart `chart` itself.
pub fn zoom_own(zoom: &serde_json::Value, chart: &str) -> Option<f64> {
    zoom[format!("{chart}|w").as_str()].as_f64()
}

/// Chart `chart`'s hand-set price scale (stretch, shift) in the saved zooms ("<chart>|ps", "<chart>|pc"); None: fitted.
pub fn scale_noted(zoom: &mut serde_json::Map<String, serde_json::Value>, chart: &str, scale: Option<(f64, f64)>) {
    let v = scale.map(|(a, b)| price_scale(a, b));
    for (k, x) in [("ps", v.map(|v| v.0)), ("pc", v.map(|v| v.1).filter(|c| *c != 0.0))] {
        match x {
            Some(x) => zoom.insert(format!("{chart}|{k}"), serde_json::json!(x)),
            None => zoom.remove(&format!("{chart}|{k}")),
        };
    }
}

pub fn scale_saved(zoom: &serde_json::Value, chart: &str) -> Option<(f64, f64)> {
    let n = |k: &str| zoom[format!("{chart}|{k}").as_str()].as_f64();
    Some((n("ps")?, n("pc").unwrap_or(0.0)))
}

/// A saved watchlist width that can be used: a number, at least 150.
pub fn saved_width(w: Option<f64>) -> Option<f64> {
    w.filter(|w| w.is_finite() && *w >= 150.0)
}

/// The narrowest and widest a watchlist beside the chart may be in a window `total` wide: the chart keeps its room.
pub fn list_limits(total: f64) -> (f64, f64) {
    (210.0, (total - 500.0).clamp(210.0, 700.0))
}

/// Its width there: as dragged (`w`), or the shipped share of the window.
pub fn list_width(total: f64, w: Option<f64>) -> f64 {
    let (min, max) = list_limits(total);
    w.unwrap_or(total * crate::prefs::defaults::WATCHLIST_FRACTION).clamp(min, max)
}

/// A watchlist's columns (symbol, last, change) in `width`: the last two as wide as they were dragged, narrower where the
/// symbols would have too little room; the symbols take the rest.
pub fn list_columns(width: f64, last: f64, change: f64) -> [f64; 3] {
    const SYMBOL: f64 = 78.0;
    let width = width.max(150.0);
    let (mut l, mut c) = (last, change);
    if width - l - c < SYMBOL {
        let k = ((width - SYMBOL) / (l + c)).max(0.6);
        (l, c) = ((l * k).round().max(56.0), (c * k).round().max(50.0));
    }
    [(width - l - c).max(40.0), l, c]
}

/// Swift's `String.debugDescription`.
fn debug_string(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '\0' => o.push_str("\\0"),
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '"' => o.push_str("\\\""),
            '\'' => o.push_str("\\'"),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => o.push_str(&format!("\\u{{{:02x}}}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// `"\(array)"` for an array of strings.
fn describe_strings(a: &[String]) -> String {
    format!("[{}]", a.iter().map(|s| debug_string(s)).collect::<Vec<_>>().join(", "))
}

/// Store.firstRunReport: `state` holds symbol, interval, movingAverages, studies (kinds), volume, watchlists (`[name, symbols…]`
/// each), appearance, lightTheme, darkTheme, chartStyle, the five scale switches, chartTimeZone, showLocalTime,
/// rightMargin and layerOrder; `default_lists` the first-run watchlists in the same shape.
pub fn first_run_report(state: &Value, default_lists: &[Vec<String>]) -> Value {
    let p = crate::prefs::shipped();
    let mut diffs: Vec<String> = Vec::new();
    let mut check = |name: &str, ok: bool, got: String| {
        if !ok {
            diffs.push(format!("{name}: {got}"));
        }
    };
    let sym = state["symbol"].as_str();
    check("symbol", sym == p["symbol"].as_str(), sym.unwrap_or("nil").to_string());
    let iv = state["interval"].as_str().unwrap_or("");
    check("interval", Some(iv) == p["interval"].as_str(), iv.to_string());
    let mas = state["movingAverages"].as_array().cloned().unwrap_or_default();
    let key = |m: &Value| format!("{}{}{}", m["kind"].as_str().unwrap_or(""), m["length"].as_i64().unwrap_or(0), m["color"].as_str().or(m["colorHex"].as_str()).unwrap_or(""));
    let shipped_mas = p["movingAverages"].as_array().cloned().unwrap_or_default();
    check("moving averages", mas.iter().map(key).collect::<Vec<_>>() == shipped_mas.iter().map(key).collect::<Vec<_>>(),
          describe_strings(&mas.iter().filter_map(crate::records::MovingAverage::from_json).map(|m| crate::averages_ui::label(&m)).collect::<Vec<_>>()));
    let studies = crate::texts(&state["studies"]);
    check("indicators", studies.is_empty(), describe_strings(&studies));
    // The Volume indicator (on when the state doesn't say).
    let vol = state["volume"].as_bool().unwrap_or(true);
    check("volume", Some(vol) == p["volume"].as_bool(), vol.to_string());
    let lists: Vec<Vec<String>> = state["watchlists"].as_array().map(|a| a.iter().map(crate::texts).collect()).unwrap_or_default();
    check("watchlists", lists == default_lists, describe_strings(&lists.iter().map(|l| l.first().cloned().unwrap_or_default()).collect::<Vec<_>>()));
    let s = |k: &str| state[k].as_str().unwrap_or("").to_string();
    check("appearance", s("appearance") == p["appearance"], s("appearance"));
    check("light theme", s("lightTheme") == p["lightTheme"], s("lightTheme"));
    check("dark theme", s("darkTheme") == p["darkTheme"], s("darkTheme"));
    check("chart style", same(&state["chartStyle"], &chart_style_default()), "changed".into());
    let scales = ["logScale", "percentScale", "inverted", "autoScale", "extendedHours"];
    check("scales", scales.iter().all(|k| state[k] == p[k]), "changed".into());
    check("time zone", s("chartTimeZone") == p["chartTimeZone"], s("chartTimeZone"));
    let lt = state["showLocalTime"].as_bool().unwrap_or(false);
    check("show local time", Some(lt) == p["showLocalTime"].as_bool(), lt.to_string());
    let rm = state["rightMargin"].as_i64().unwrap_or(0);
    check("right margin", Some(rm) == p["rightMargin"].as_i64(), rm.to_string());
    let layers = crate::texts(&state["layerOrder"]);
    check("visual order", layers.is_empty(), describe_strings(&layers));
    json!({
        "ok": diffs.is_empty(), "differences": diffs, "symbol": sym.unwrap_or(""), "interval": iv,
        "theme": [s("lightTheme"), s("darkTheme")], "moving_averages": mas.len(),
        "watchlists": lists.iter().map(|l| l.first().cloned().unwrap_or_default()).collect::<Vec<_>>(),
    })
}

/// IndicatorDefaults.save: a study kept as the person's default for its kind, without what belongs to one chart (its
/// id, which becomes `id`, its pane's height, side and stretch, a VWAP's date anchor); Swift's compact encoding of it.
pub fn indicator_template(study: &Value, id: &str) -> String {
    let mut t = study.clone();
    if let Some(o) = t.as_object_mut() {
        o.insert("id".into(), Value::from(id));
        o.remove("paneHeight");
        o.remove("abovePrice");
        o.remove("paneScale");
        if let Some(vw) = o.get_mut("vw").and_then(Value::as_object_mut) {
            if vw.get("anchor").and_then(Value::as_str).is_some_and(|a| a.starts_with("date:")) {
                vw.remove("anchor");
            }
        }
    }
    crate::swift_json::encoder_compact(&t)
}

// MARK: - Reading settings.json as Swift's JSONDecoder reads Store.UIState

/// The Swift types' shapes, with the synthesized decoders' rules: a non-optional field must be there and not null
/// (default values don't make a key optional), an optional one may be missing or null but fails the whole file when it
/// has the wrong type; unknown keys are ignored.
#[derive(Clone, Copy)]
enum T {
    Bool,
    /// A whole number in Int's range (6.0 and 1e2 too).
    Int,
    /// Any number (not true / false).
    Double,
    Str,
    /// A UUID string, any case; written upper case.
    Uuid,
    Enum(fn() -> Vec<&'static str>),
    /// A timeframe's name: a built-in one or one the person added ("90m"), as Swift's `Interval(rawValue:)` reads it.
    Interval,
    Arr(&'static T),
    Map(&'static T),
    Obj(&'static [(&'static str, T, bool)]),
    /// ChartStyle's own decoder: each key that's missing, null or of the wrong type keeps its default.
    Lenient,
}

const REQ: bool = true;
const OPT: bool = false;

fn study_kinds() -> Vec<&'static str> {
    crate::indicators::StudyKind::ALL.iter().map(|k| k.name()).collect()
}
fn ma_kinds() -> Vec<&'static str> {
    crate::indicators::MaKind::ALL.iter().map(|k| k.name()).collect()
}
fn sources() -> Vec<&'static str> {
    crate::indicators::PriceSource::ALL.iter().map(|k| k.name()).collect()
}
fn tools() -> Vec<&'static str> {
    crate::drawings::DrawingTool::ALL.iter().map(|k| k.name()).collect()
}
fn chart_types() -> Vec<&'static str> {
    crate::theme::ChartType::ALL.iter().map(|k| k.name()).collect()
}
fn intervals() -> Vec<&'static str> {
    crate::Interval::ALL.iter().map(|k| k.name()).collect()
}
fn appearances() -> Vec<&'static str> {
    vec!["system", "light", "dark"]
}
fn vp_styles() -> Vec<&'static str> {
    vec!["filled", "outline", "both"]
}
fn nv_modes() -> Vec<&'static str> {
    vec!["net", "gross", "holdings"]
}

/// The raw values of the Swift enums settings.json uses (the Swift tests check them against `allCases`).
pub fn enum_values() -> Value {
    json!({
        "StudyKind": study_kinds(), "MovingAverage.Kind": ma_kinds(), "PriceSource": sources(), "DrawingTool": tools(),
        "ChartType": chart_types(), "Interval": intervals(), "AppearanceMode": appearances(),
        "VPStyle": vp_styles(), "NetVolumeOptions.Mode": nv_modes(),
    })
}

static DOUBLE: T = T::Double;
static BOOL: T = T::Bool;
static STR: T = T::Str;
static DRAWING: T = T::Obj(&[
    ("id", T::Uuid, REQ), ("tool", T::Enum(tools), REQ), ("a", T::Obj(&[("time", T::Double, REQ), ("price", T::Double, REQ)]), REQ),
    ("b", T::Obj(&[("time", T::Double, REQ), ("price", T::Double, REQ)]), REQ),
    ("c", T::Obj(&[("time", T::Double, REQ), ("price", T::Double, REQ)]), OPT), ("colorHex", T::Str, REQ),
]);
static DRAWINGS: T = T::Arr(&DRAWING);
static AVERAGE: T = T::Obj(&[
    ("id", T::Uuid, REQ), ("kind", T::Enum(ma_kinds), REQ), ("length", T::Int, REQ), ("colorHex", T::Str, REQ),
    ("source", T::Enum(sources), OPT), ("offset", T::Int, OPT), ("width", T::Double, OPT), ("dashed", T::Bool, OPT),
]);
static LINE_STYLE: T = T::Obj(&[("color", T::Str, OPT), ("width", T::Double, OPT), ("dashed", T::Bool, OPT), ("hidden", T::Bool, OPT)]);
static STUDY: T = T::Obj(&[
    ("id", T::Uuid, REQ), ("kind", T::Enum(study_kinds), REQ), ("params", T::Arr(&DOUBLE), REQ), ("colorHex", T::Str, REQ),
    ("paneHeight", T::Double, OPT), ("abovePrice", T::Bool, OPT), ("paneScale", T::Double, OPT), ("period", T::Str, OPT),
    ("vp", T::Obj(&[
        ("left", T::Bool, REQ), ("split", T::Bool, REQ), ("poc", T::Bool, REQ), ("valueArea", T::Bool, REQ), ("extendPOC", T::Bool, REQ),
        ("outline", T::Bool, REQ), ("labels", T::Bool, REQ), ("extendVA", T::Bool, OPT), ("priorLevels", T::Bool, OPT),
        ("openLines", T::Bool, OPT), ("stats", T::Bool, OPT), ("style", T::Enum(vp_styles), OPT), ("outlineWidth", T::Double, OPT),
    ]), OPT),
    ("vw", T::Obj(&[("anchor", T::Str, OPT), ("bands", T::Arr(&BOOL), REQ), ("fill", T::Bool, REQ)]), OPT),
    ("nv", T::Obj(&[
        ("mode", T::Enum(nv_modes), REQ), ("allVenues", T::Bool, REQ), ("perps", T::Bool, REQ), ("dropOutliers", T::Bool, REQ),
        ("excluded", T::Arr(&STR), REQ),
    ]), OPT),
    ("style", T::Obj(&[
        ("source", T::Enum(sources), OPT), ("maType", T::Enum(ma_kinds), OPT), ("offset", T::Int, OPT), ("precision", T::Int, OPT),
        ("lines", T::Map(&LINE_STYLE), OPT), ("levels", T::Arr(&DOUBLE), OPT), ("showLevels", T::Bool, OPT), ("levelFill", T::Bool, OPT),
    ]), OPT),
]);
static UI_STATE: T = T::Obj(&[
    ("locked", T::Bool, REQ), ("logScale", T::Bool, REQ), ("percentScale", T::Bool, REQ), ("percentFromCompare", T::Bool, OPT), ("inverted", T::Bool, REQ),
    ("autoScale", T::Bool, REQ), ("compareSymbols", T::Arr(&STR), REQ), ("drawings", T::Map(&DRAWINGS), REQ),
    ("watchlistWidth", T::Double, OPT), ("studies", T::Arr(&STUDY), OPT), ("symbol", T::Str, OPT), ("interval", T::Interval, OPT),
    ("movingAverages", T::Arr(&AVERAGE), OPT), ("chartStyle", T::Lenient, OPT),
    ("theme", T::Str, OPT), ("appearance", T::Enum(appearances), OPT), ("lightTheme", T::Str, OPT), ("darkTheme", T::Str, OPT),
    ("zoom", T::Map(&DOUBLE), OPT), ("volume", T::Bool, OPT),
]);

/// ChartStyle's fields and their types (its defaults: `chart_style_default`).
const STYLE_FIELDS: &[(&str, T)] = &[
    ("type", T::Enum(chart_types)), ("upBody", T::Str), ("downBody", T::Str), ("upBorder", T::Str), ("downBorder", T::Str),
    ("upWick", T::Str), ("downWick", T::Str), ("showBody", T::Bool), ("showBorder", T::Bool), ("showWick", T::Bool),
    ("upColor", T::Str), ("downColor", T::Str), ("monoBars", T::Bool), ("thickness", T::Double), ("lineColor", T::Str),
    ("lineWidth", T::Double), ("areaOpacity", T::Double), ("baselineLevel", T::Double),
];

/// A UUID as `UUID(uuidString:)` reads it, upper case; None when it isn't one.
fn uuid(s: &str) -> Option<String> {
    let ok = s.len() == 36
        && s.char_indices().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() });
    ok.then(|| s.to_ascii_uppercase())
}

fn decode(v: &Value, t: &T) -> Option<Value> {
    match t {
        T::Bool => v.as_bool().map(Value::from),
        T::Int => match v {
            Value::Number(n) => n.as_i64().map(Value::from).or_else(|| {
                let f = n.as_f64().filter(|_| n.is_f64())?;
                (f.fract() == 0.0 && (-9.223372036854775808e18..9.223372036854775808e18).contains(&f)).then(|| Value::from(f as i64))
            }),
            _ => None,
        },
        T::Double => match v {
            Value::Number(n) => n.as_f64().map(Value::from),
            _ => None,
        },
        T::Str => v.as_str().map(Value::from),
        T::Uuid => v.as_str().and_then(uuid).map(Value::from),
        T::Enum(values) => v.as_str().filter(|s| values().contains(s)).map(Value::from),
        T::Interval => v.as_str().and_then(crate::Interval::from_name).map(|i| Value::from(i.name())),
        T::Arr(e) => v.as_array()?.iter().map(|x| decode(x, e)).collect::<Option<Vec<_>>>().map(Value::Array),
        T::Map(e) => v.as_object()?.iter().map(|(k, x)| Some((k.clone(), decode(x, e)?))).collect::<Option<Map<_, _>>>().map(Value::Object),
        T::Obj(fields) => {
            let o = v.as_object()?;
            let mut out = Map::new();
            for (k, ft, required) in fields.iter() {
                match o.get(*k) {
                    None | Some(Value::Null) if *required => return None,
                    None | Some(Value::Null) => {}
                    Some(x) => {
                        out.insert(k.to_string(), decode(x, ft)?);
                    }
                }
            }
            Some(Value::Object(out))
        }
        T::Lenient => {
            let o = v.as_object()?;
            let mut out = chart_style_default();
            for (k, ft) in STYLE_FIELDS {
                if let Some(x) = o.get(*k).and_then(|x| decode(x, ft)) {
                    out[*k] = x;
                }
            }
            Some(out)
        }
    }
}

/// settings.json read as the Swift app reads it (`JSONDecoder` into Store.UIState): the state in the shape Swift's
/// encoder writes it (UUIDs upper case, optionals left out when missing), or None when Swift's decoder fails and the
/// app keeps its defaults.
pub fn settings_load(text: &str) -> Option<Value> {
    decode(&crate::swift_json::parse_decoder(text)?, &UI_STATE)
}

/// What the shells save as settings.json (chart.json locally): `new`'s keys written over the file's, the keys the Mac's
/// settings.json needs added when missing, as the Mac's encoder writes it (keys only another platform uses are kept).
pub fn overlay_settings(file: &str, new: &Value) -> String {
    let mut m: Map<String, Value> = crate::swift_json::parse_serialization(file).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    if let Value::Object(o) = new {
        for (k, v) in o {
            m.insert(k.clone(), v.clone());
        }
    }
    for (k, d) in [("locked", json!(false)), ("logScale", json!(false)), ("percentScale", json!(false)), ("inverted", json!(false)),
                   ("autoScale", json!(true)), ("compareSymbols", json!([])), ("drawings", json!({}))] {
        if m.get(k).is_none_or(Value::is_null) {
            m.insert(k.into(), d);
        }
    }
    // The Volume indicator on: no key, as the Mac writes it (Store.UIState's optional `volume`, saved only when off).
    if m.get("volume").is_some_and(|v| v.as_bool() != Some(false)) {
        m.remove("volume");
    }
    settings_text(&Value::Object(m))
}

#[cfg(test)]
mod tests {
    #[test]
    fn zooms_are_kept_per_chart_and_for_new_ones() {
        let z = super::zoom_noted(&serde_json::json!({"0|w": 5.0, "0|ps": 2.0}), "1", 7.123).unwrap();
        assert_eq!(z, serde_json::json!({"0|w": 5.0, "0|ps": 2.0, "1|w": 7.12, "*|w": 7.12}));
        assert_eq!((super::zoom_saved(&z, "0"), super::zoom_saved(&z, "1"), super::zoom_saved(&z, "4")), (Some(5.0), Some(7.12), Some(7.12)));
        assert!(super::zoom_noted(&z, "1", 7.121).is_none());
        assert_eq!((super::zoom_width(0.0), super::zoom_width(500.0), super::zoom_saved(&serde_json::Value::Null, "0")), (0.2, 80.0, None));
    }
}
