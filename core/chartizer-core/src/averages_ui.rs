//! The moving averages' editor as every app shows it (the Mac's MovingAverageEditor is the reference): the words, a
//! row per average with its values and ranges, and the rules for an edit (lengths 1–2000, offsets ±500, widths
//! 0.5–6 pt, a value back at its default dropped) and for adding one (the next unused palette color, an EMA twice the
//! longest length). An average's fields are rows as study_ui.rs has them, so an app draws them with the same code and sends
//! each change back the same way (`studyEdit`, the indicator "ma").

use crate::format::typed_number;
use crate::indicators::{MaKind, PriceSource};
use crate::records::MovingAverage;
use crate::words::w;
use serde_json::{json, Value};

/// The colors a new average takes, the first one no average uses yet.
pub const PALETTE: [&str; 8] = ["#2962FF", "#FF9800", "#E91E63", "#00BCD4", "#9C27B0", "#4CAF50", "#FFC107", "#795548"];
/// A line's width when it has none of its own.
pub const WIDTH: f64 = 1.2;
const LENGTH: f64 = 2000.0;
const OFFSET: f64 = 500.0;
const WIDTHS: (f64, f64) = (0.5, 6.0);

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

/// The editor for `list`: {"title","help","empty" (none yet: said so) | null,"add","items": [{"id","title","shown","color",
/// "rows","remove"}],"remove","defaults","footer"}. "remove": the menu item that takes it, or all of them, away. A row's id is "<average>:<field>"; the average's own id is the row of "shown" and "color"
/// (`studyEdit`'s "field"). `hidden(id)`: the average is hidden on the chart; `mine`: study_ui.rs `default_buttons`'.
pub fn page(list: &[MovingAverage], hidden: impl Fn(&str) -> bool, mine: Option<bool>) -> Value {
    let kinds: Vec<Value> = MaKind::ALL.iter().map(|k| json!({"value": k.name(), "title": k.title()})).collect();
    let sources: Vec<Value> = PriceSource::ALL.iter().map(|s| json!({"value": s.name(), "title": s.title()})).collect();
    let items: Vec<Value> = list
        .iter()
        .map(|m| {
            let id = |field: &str| format!("{}:{field}", m.id);
            let choice = |field: &str, label: &str, value: &str, options: &[Value]| json!({"kind": "choice", "id": id(field), "label": label, "value": value, "options": options, "redraw": true});
            let number = |field: &str, label: &str, value: f64, (min, max): (f64, f64), step: f64| {
                json!({"kind": "number", "id": id(field), "label": label, "value": value, "text": crate::study_ui::num(value), "min": min, "max": max, "step": step, "digits": if step < 1.0 { 1 } else { 0 }})
            };
            // (The title says them.)
            let titled = |mut row: Value| {
                row["redraw"] = json!(true);
                row
            };
            let mut offset = titled(number("offset", w("averages.offset"), m.offset.unwrap_or(0) as f64, (-OFFSET, OFFSET), 1.0));
            offset["help"] = json!(w("averages.offsetHelp"));
            json!({
                "id": m.id, "title": label(m), "shown": !hidden(&m.id), "color": m.color,
                "remove": {"id": format!("remove:ma:{}", m.id), "label": w("remove")},
                "rows": [
                    choice("kind", w("type"), m.kind.name(), &kinds),
                    titled(number("length", w("averages.length"), m.length as f64, (1.0, LENGTH), 1.0)),
                    choice("source", w("averages.source"), m.source.unwrap_or(PriceSource::Close).name(), &sources),
                    offset,
                    number("width", w("width"), m.width.unwrap_or(WIDTH), WIDTHS, 0.5),
                    {"kind": "toggle", "id": id("dashed"), "label": w("dashed"), "value": m.dashed == Some(true)},
                ],
            })
        })
        .collect();
    json!({
        "id": "ma", "title": "Moving Averages", "help": "Drawn on the price chart, in this order.",
        "empty": if list.is_empty() { json!("No moving averages. Add one.") } else { Value::Null },
        "add": "Add Moving Average", "footer": "Your default is used on new charts and when you reset.",
        "defaults": crate::study_ui::default_buttons(mine),
        "items": items,
        "remove": (!list.is_empty()).then(|| crate::study_ui::remove("ma")),
    })
}

/// Keeps an average within the editor's ranges, with a value back at its default dropped (Swift's `validated`).
pub fn validate(m: &mut MovingAverage) {
    m.length = m.length.clamp(1, LENGTH as usize);
    m.offset = m.offset.map(|o| o.clamp(-OFFSET as i64, OFFSET as i64)).filter(|o| *o != 0);
    m.width = m.width.map(|w| w.clamp(WIDTHS.0, WIDTHS.1));
    m.source = m.source.filter(|s| *s != PriceSource::Close);
    m.dashed = m.dashed.filter(|d| *d);
}

/// One change to average `id`: `field` is kind, length, color, source, offset, width or dashed. False when there is
/// no such average or the value doesn't fit the field.
pub fn edit(list: &mut [MovingAverage], id: &str, field: &str, value: &Value) -> bool {
    let Some(m) = list.iter_mut().find(|m| m.id == id) else { return false };
    let number = || value.as_f64().or_else(|| typed_number(value.as_str()?));
    let int = || number().map(|x| x.round() as i64);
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
        "width" => match number() {
            Some(w) => m.width = Some(w),
            None => return false,
        },
        "dashed" => m.dashed = Some(value.as_bool().unwrap_or(false)),
        _ => return false,
    }
    validate(m);
    true
}

/// The first palette color no average uses.
fn next_color(list: &[MovingAverage]) -> String {
    PALETTE.iter().find(|c| !list.iter().any(|m| m.color.eq_ignore_ascii_case(c))).unwrap_or(&PALETTE[list.len() % PALETTE.len()]).to_string()
}

/// A whole set as AI control sends it: `[{"length", "kind"?: "EMA", "color"?, "source"?, "offset"?, "width"?, "dashed"?,
/// "id"?}]`, kept within the editor's ranges; one without a color takes the next unused one. Err: what is wrong.
pub fn from_list(list: &[Value], id: impl Fn() -> String) -> Result<Vec<MovingAverage>, String> {
    let mut out: Vec<MovingAverage> = vec![];
    for (i, v) in list.iter().enumerate() {
        let kind = v["kind"].as_str().unwrap_or("EMA");
        let kind = MaKind::ALL.iter().find(|x| x.name().eq_ignore_ascii_case(kind)).ok_or_else(|| format!("Unknown average kind {kind}"))?;
        let length = v["length"].as_f64().ok_or_else(|| format!("Average {}: length missing", i + 1))?;
        let mut m = MovingAverage {
            id: v["id"].as_str().map(String::from).unwrap_or_else(&id),
            kind: *kind,
            length: length.round().max(1.0) as usize,
            color: v["color"].as_str().or(v["colorHex"].as_str()).map(String::from).unwrap_or_else(|| next_color(&out)),
            source: v["source"].as_str().and_then(PriceSource::from_name),
            offset: v["offset"].as_f64().map(|x| x.round() as i64),
            width: v["width"].as_f64(),
            dashed: v["dashed"].as_bool(),
        };
        validate(&mut m);
        out.push(m);
    }
    Ok(out)
}

/// "Add Moving Average": an EMA twice the longest length (at most 500) in the first palette color no average uses.
pub fn add(list: &mut Vec<MovingAverage>, id: String) {
    let color = next_color(list);
    let next = list.iter().map(|m| m.length).max().unwrap_or(10) * 2;
    list.push(MovingAverage { id, kind: MaKind::Ema, length: next.min(500), color, source: None, offset: None, width: None, dashed: None });
}

/// The saved set as prefs.json "indicator.movingAverages" holds it (the Mac's JSONEncoder text).
pub fn saved_text(list: &[MovingAverage]) -> String {
    crate::swift_json::encoder_compact(&Value::Array(list.iter().map(MovingAverage::to_json).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_set_keeps_the_ranges() {
        let l = from_list(&[json!({"length": 21}), json!({"kind": "sma", "length": 9000, "width": 40, "offset": 900, "color": "#FF9800"}), json!({"length": 5, "id": "x"})], || "new".into()).unwrap();
        assert_eq!((l[0].kind, l[0].length, l[0].color.as_str(), l[0].id.as_str()), (MaKind::Ema, 21, PALETTE[0], "new"));
        assert_eq!((l[1].kind, l[1].length, l[1].width, l[1].offset), (MaKind::Sma, 2000, Some(6.0), Some(500)));
        assert_eq!((l[2].color.as_str(), l[2].id.as_str()), (PALETTE[2], "x"));
        assert_eq!(from_list(&[json!({"length": 5, "kind": "XMA"})], String::new).unwrap_err(), "Unknown average kind XMA");
        assert_eq!(from_list(&[json!({})], String::new).unwrap_err(), "Average 1: length missing");
    }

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
        let p = page(&l, |id| id == "new", None);
        let r = p["items"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(r["title"], "EMA 1 +500");
        assert_eq!(r["shown"], false);
        let row = |k: usize| (r["rows"][k]["id"].as_str().unwrap(), r["rows"][k]["text"].as_str().unwrap());
        assert_eq!((row(1), row(3), row(4)), (("new:length", "1"), ("new:offset", "500"), ("new:width", "1.2")));
        assert!(edit(&mut l, "new", "width", &json!("2,5")));
        assert_eq!(l.last().unwrap().width, Some(2.5));
        assert_eq!(p["defaults"]["resets"][0]["id"], "shipped");
    }
}
