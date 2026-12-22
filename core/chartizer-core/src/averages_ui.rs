//! The moving averages' editor as every app shows it (the Mac's MovingAverageEditor is the reference): the words, a
//! row per average with its values and ranges, and the rules for an edit (lengths 1–2000, offsets ±500, widths
//! 0.5–6 pt, a value back at its default dropped) and for adding one (the next unused palette color, an EMA twice the
//! longest length). The shells draw the rows with their own controls and send each change back.

use crate::indicators::{MaKind, PriceSource};
use crate::records::MovingAverage;
use serde_json::{json, Value};

/// The colors a new average takes, the first one no average uses yet.
pub const PALETTE: [&str; 8] = ["#2962FF", "#FF9800", "#E91E63", "#00BCD4", "#9C27B0", "#4CAF50", "#FFC107", "#795548"];
/// A line's width when it has none of its own.
pub const WIDTH: f64 = 1.2;

/// "EMA 50", "SMA 20 HL2 +3": the average's name in the editor and the legend.
pub fn label(m: &MovingAverage) -> String {
    let mut s = format!("{} {}", m.kind.name(), m.length);
    if let Some(src) = m.source.filter(|s| *s != PriceSource::Close) {
        s += &format!(" {}", src.name());
    }
    if let Some(o) = m.offset.filter(|o| *o != 0) {
        s += &format!(" {}{o}", if o > 0 { "+" } else { "" });
    }
    s
}

fn bars(n: i64) -> String {
    format!("{n} {}", if n.abs() == 1 { "bar" } else { "bars" })
}

/// "1.2 pt", "2 pt".
fn points(w: f64) -> String {
    let t = format!("{:.1}", w);
    format!("{} pt", t.trim_end_matches('0').trim_end_matches('.'))
}

/// The editor for `list`. `hidden(id)`: the average is hidden on the chart; `saved`: the person has a set of their own.
pub fn page(list: &[MovingAverage], hidden: impl Fn(&str) -> bool, saved: bool) -> Value {
    let rows: Vec<Value> = list
        .iter()
        .map(|m| {
            let (offset, width) = (m.offset.unwrap_or(0), m.width.unwrap_or(WIDTH));
            json!({
                "id": m.id, "title": label(m), "shown": !hidden(&m.id), "color": m.color,
                "kind": m.kind.name(), "length": m.length,
                "source": m.source.unwrap_or(PriceSource::Close).name(),
                "offset": offset, "offsetText": bars(offset),
                "width": width, "widthText": points(width), "dashed": m.dashed == Some(true),
            })
        })
        .collect();
    json!({
        "title": "Moving Averages", "help": "Drawn on the price chart, in this order.",
        "empty": if list.is_empty() { json!("No moving averages. Add one below.") } else { Value::Null },
        "add": "Add Moving Average", "footer": "Your default is used on new charts and when you reset.",
        "defaults": crate::study_ui::default_buttons(saved),
        "words": {
            "type": "Type", "length": "Length", "source": "Source", "offset": "Offset", "width": "Width",
            "dashed": "Dashed", "remove": "Remove", "show": "Show on the Chart", "color": "Color",
            "offsetHelp": "Bars to shift the line: positive to the right",
        },
        "kinds": MaKind::ALL.iter().map(|k| json!({"value": k.name(), "title": k.title()})).collect::<Vec<_>>(),
        "sources": PriceSource::ALL.iter().map(|s| json!({"value": s.name(), "title": s.title()})).collect::<Vec<_>>(),
        "ranges": {"length": [1, 2000], "offset": [-500, 500], "width": [0.5, 6.0, 0.5]},
        // The fields in an average's title: a change to one needs the page again.
        "redraw": ["kind", "length", "source", "offset"],
        "rows": rows,
    })
}

/// Keeps an average within the editor's ranges, with a value back at its default dropped (Swift's `validated`).
pub fn validate(m: &mut MovingAverage) {
    m.length = m.length.clamp(1, 2000);
    m.offset = m.offset.map(|o| o.clamp(-500, 500)).filter(|o| *o != 0);
    m.width = m.width.map(|w| w.clamp(0.5, 6.0));
    m.source = m.source.filter(|s| *s != PriceSource::Close);
    m.dashed = m.dashed.filter(|d| *d);
}

/// One change to average `id`: `field` is kind, length, color, source, offset, width or dashed. False when there is
/// no such average or the value doesn't fit the field.
pub fn edit(list: &mut [MovingAverage], id: &str, field: &str, value: &Value) -> bool {
    let Some(m) = list.iter_mut().find(|m| m.id == id) else { return false };
    let int = || value.as_f64().or_else(|| value.as_str().and_then(|s| s.trim().parse().ok())).map(|x| x.round() as i64);
    match field {
        "kind" => match value.as_str().and_then(MaKind::from_name) {
            Some(k) => m.kind = k,
            None => return false,
        },
        "length" => match int() {
            Some(n) => m.length = n.max(1) as usize,
            None => return false,
        },
        "color" => match value.as_str() {
            Some(c) if c.starts_with('#') => m.color = c.to_uppercase(),
            _ => return false,
        },
        "source" => match value.as_str().and_then(PriceSource::from_name) {
            Some(s) => m.source = Some(s),
            None => return false,
        },
        "offset" => match int() {
            Some(n) => m.offset = Some(n),
            None => return false,
        },
        "width" => match value.as_f64() {
            Some(w) => m.width = Some(w),
            None => return false,
        },
        "dashed" => m.dashed = Some(value.as_bool().unwrap_or(false)),
        _ => return false,
    }
    validate(m);
    true
}

/// "Add Moving Average": an EMA twice the longest length (at most 500) in the first palette color no average uses.
pub fn add(list: &mut Vec<MovingAverage>, id: String) {
    let used: Vec<String> = list.iter().map(|m| m.color.to_uppercase()).collect();
    let color = PALETTE.iter().find(|c| !used.contains(&c.to_string())).unwrap_or(&PALETTE[list.len() % PALETTE.len()]);
    let next = list.iter().map(|m| m.length).max().unwrap_or(10) * 2;
    list.push(MovingAverage { id, kind: MaKind::Ema, length: next.min(500), color: color.to_string(), source: None, offset: None, width: None, dashed: None });
}

/// The saved set as prefs.json "indicator.movingAverages" holds it (the Mac's JSONEncoder text).
pub fn saved_text(list: &[MovingAverage]) -> String {
    crate::swift_json::encoder_compact(&Value::Array(list.iter().map(MovingAverage::to_json).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_adds_and_words() {
        let mut l = MovingAverage::defaults(|i| format!("m{i}"));
        let first = l[0].length;
        add(&mut l, "new".into());
        let n = l.last().unwrap();
        assert_eq!(n.kind, MaKind::Ema);
        assert_eq!(n.length, (first * 2).min(500));
        assert!(!l[..l.len() - 1].iter().any(|m| m.color.eq_ignore_ascii_case(&n.color)));
        assert!(edit(&mut l, "new", "offset", &json!(0)));
        assert_eq!(l.last().unwrap().offset, None);
        assert!(edit(&mut l, "new", "offset", &json!(900)));
        assert_eq!(l.last().unwrap().offset, Some(500));
        assert!(edit(&mut l, "new", "source", &json!("close")));
        assert_eq!(l.last().unwrap().source, None);
        assert!(edit(&mut l, "new", "length", &json!("0")));
        assert_eq!(l.last().unwrap().length, 1);
        assert!(!edit(&mut l, "nope", "length", &json!(3)));
        let p = page(&l, |id| id == "new", false);
        let r = p["rows"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(r["title"], "EMA 1 +500");
        assert_eq!(r["shown"], false);
        assert_eq!(r["offsetText"], "500 bars");
        assert_eq!(r["widthText"], "1.2 pt");
        assert!(p["defaults"]["mine"].is_null());
    }
}
