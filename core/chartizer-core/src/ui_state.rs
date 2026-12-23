//! settings.json: the first window's chart, its scale switches, compares, drawings, indicators, moving averages, style and
//! zoom, in the form every version and platform reads. Also the
//! rules for what is saved (averages de-duplicated, the zoom, a price scale), the watchlist's width beside the chart, and
//! the first-run check: a fresh install's state against the shipped defaults.

use serde_json::{json, Map, Value};

/// The shipped chart style, as saved.
pub fn chart_style_default() -> Value {
    json!({
        "type": "Candles", "upBody": "#FFFFFF", "downBody": "#000000", "upBorder": "#000000", "downBorder": "#000000",
        "upWick": "#000000", "downWick": "#000000", "showBody": true, "showBorder": true, "showWick": true,
        "upColor": "#089981", "downColor": "#F23645", "monoBars": true, "thickness": 0.7, "lineColor": "#000000",
        "lineWidth": 1.5, "areaOpacity": 0.15, "baselineLevel": 0.5,
    })
}

/// settings.json's text for the state.
pub fn settings_text(state: &Value) -> String {
    crate::swift_json::encoder(state, true)
}

/// Equal as values: numbers by value, absent optionals equal to each other.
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

/// The indices of the moving averages kept, dropping any equal to an earlier one but for its id.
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

/// A fixed price scale as saved: stretch 0.05–20 and shift ±20, to three decimals.
pub fn price_scale(stretch: f64, shift: f64) -> (f64, f64) {
    let s = (stretch.clamp(0.05, 20.0) * 1000.0).round() / 1000.0;
    let c = (shift.clamp(-20.0, 20.0) * 1000.0).round() / 1000.0;
    (s, c)
}

/// A chart's zoom as saved: its candle width in points, 0.2–80, to two decimals.
pub fn zoom_width(w: f64) -> f64 {
    (w.clamp(0.2, 80.0) * 100.0).round() / 100.0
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

/// How narrow and wide the strategy beside the option chain can be dragged in a page `total` wide: a leg fits in one row.
pub fn strategy_limits(total: f64) -> (f64, f64) {
    (400.0, (total - 200.0).clamp(400.0, 760.0))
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

/// The first run against the shipped defaults: `state` is a window's setup (window.rs `capture`) with its "watchlists"
/// (`[name, symbols…]` each), `prefs` prefs.json's text, `lists` the first-run watchlists.
pub fn first_run_report(state: &Value, prefs: &str, lists: &[Vec<String>]) -> Value {
    use crate::session::defaults;
    let shipped = [
        ("symbol", json!(defaults::SYMBOL)), ("interval", json!(defaults::INTERVAL.name())), ("movingAverages", json!([])), ("studies", json!([])),
        ("volume", json!(defaults::VOLUME)), ("watchlists", json!(lists)), ("logScale", json!(false)), ("percentScale", json!(false)),
        ("inverted", json!(false)), ("autoScale", json!(true)), ("layers", json!([])),
    ];
    let mut differences: Vec<String> = vec![];
    for (k, want) in shipped {
        // (What isn't there is as shipped: the volume, say, is only written once it is off.)
        if !state[k].is_null() && state[k] != want {
            differences.push(format!("{k}: {}", state[k]));
        }
    }
    if !same(&state["chartStyle"], &chart_style_default()) {
        differences.push("chartStyle".into());
    }
    let saved = crate::prefs::parse_file(prefs).unwrap_or_default();
    differences.extend(saved.iter().filter(|(k, v)| **v != crate::prefs::default_of(k)).map(|(k, v)| format!("{k}: {v}")));
    json!({
        "ok": differences.is_empty(), "differences": differences, "symbol": state["symbol"], "interval": state["interval"],
        "watchlists": state["watchlists"].as_array().into_iter().flatten().map(|l| l[0].clone()).collect::<Vec<_>>(),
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
            if vw.get("anchor").and_then(Value::as_str).is_some_and(|a| a.starts_with("t:")) {
                vw.remove("anchor");
            }
        }
    }
    crate::swift_json::encoder_compact(&t)
}

/// settings.json's new text (synced as chart.json): `new`'s keys written over the file's, the keys an earlier Mac or iPhone version can't read it
/// without added when missing (keys only another platform uses are kept).
pub fn overlay_settings(file: &str, new: &Value) -> String {
    let mut m: Map<String, Value> = crate::swift_json::parse(file).and_then(|v| v.as_object().cloned()).unwrap_or_default();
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
    // The Volume indicator on: no key (saved only when off).
    if m.get("volume").is_some_and(|v| v.as_bool() != Some(false)) {
        m.remove("volume");
    }
    settings_text(&Value::Object(m))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_vwap_date_is_no_default() {
        let t = |a: &str| super::indicator_template(&serde_json::json!({"id": "x", "vw": {"anchor": a, "fill": true}}), "y");
        assert!(!t("t:1767225600").contains("anchor") && t("W").contains("anchor"));
    }

    #[test]
    fn zooms_are_kept_per_chart_and_for_new_ones() {
        let z = super::zoom_noted(&serde_json::json!({"0|w": 5.0, "0|ps": 2.0}), "1", 7.123).unwrap();
        assert_eq!(z, serde_json::json!({"0|w": 5.0, "0|ps": 2.0, "1|w": 7.12, "*|w": 7.12}));
        assert_eq!((super::zoom_saved(&z, "0"), super::zoom_saved(&z, "1"), super::zoom_saved(&z, "4")), (Some(5.0), Some(7.12), Some(7.12)));
        assert!(super::zoom_noted(&z, "1", 7.121).is_none());
        assert_eq!((super::zoom_width(0.0), super::zoom_width(500.0), super::zoom_saved(&serde_json::Value::Null, "0")), (0.2, 80.0, None));
    }
}
