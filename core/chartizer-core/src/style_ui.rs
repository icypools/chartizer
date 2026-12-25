//! The chart style settings as every app shows them (the Mac's is the reference): the chart type,
//! the candle parts and colors, the line, the bar measures and the extended-hours shading, as rows the shells draw
//! with their own controls under the theme picker. `edit` turns a row's change into what to save: fields of the
//! chart's style ("style") or preferences ("prefs").
//!
//! Row kinds: choice {options}; columns (the Up and Down captions); part {show, shown, up, down} and colors {enabled,
//! up, down}, with up and down as {id, color}; toggle; line {color, width: {id, value, min, max, step, text}}; percent
//! {value, min, max, text}; tint {color, custom, reset}; divider. "redraw": the edit changes other rows.

use crate::prefs::defaults;
use crate::theme::{ChartStyle, ChartType};
use serde_json::{json, Value};

/// `style`: the chart's style as saved; `applied`: with the theme's colors for fields at their defaults; `prefs`: the
/// current "chart.extHoursColor", "chart.extHoursOpacity", "chart.overnightOpacity"; `tint`: the theme's own shading.
pub fn page(style: &Value, applied: &Value, prefs: &Value, tint: &str) -> Value {
    let swatch = |id: &str| json!({"id": id, "color": applied[id]});
    let part = |label: &str, show: &str, up: &str, down: &str| {
        json!({"kind": "part", "id": show, "label": label, "shown": style[show] != false, "up": swatch(up), "down": swatch(down)})
    };
    let percent = |id: &str, label: &str, value: f64, min: f64, max: f64| {
        let value = value.clamp(min, max).round();
        json!({"kind": "percent", "id": id, "label": label, "value": value, "min": min, "max": max, "text": format!("{value}%")})
    };
    let share = |id: &str, label: &str, d: f64, min: f64, max: f64| percent(id, label, style[id].as_f64().unwrap_or(d) * 100.0, min, max);
    let shipped = ChartStyle::default();
    let mono = style["monoBars"] != false;
    let width = style["lineWidth"].as_f64().unwrap_or(shipped.line_width);
    let color = prefs["chart.extHoursColor"].as_str().unwrap_or("");
    let shade = |id: &str, label: &str, d: f64| percent(id, label, prefs[id].as_f64().unwrap_or(d), 0.0, 40.0);
    json!({
        "title": "Chart Style",
        "reset": "Reset to Defaults",
        "rows": [
            {"kind": "choice", "id": "type", "label": "Type", "value": style["type"],
             "options": ChartType::ALL.iter().map(|t| json!({"value": t.name(), "title": t.label()})).collect::<Vec<_>>()},
            {"kind": "columns", "up": "Up", "down": "Down"},
            part("Body", "showBody", "upBody", "downBody"),
            part("Border", "showBorder", "upBorder", "downBorder"),
            part("Wick", "showWick", "upWick", "downWick"),
            {"kind": "colors", "label": "Bars, Baseline", "enabled": !mono, "up": swatch("upColor"), "down": swatch("downColor")},
            {"kind": "toggle", "id": "monoBars", "label": "Black and White", "value": mono, "redraw": true},
            {"kind": "line", "id": "lineColor", "label": "Line", "color": applied["lineColor"], "help": "Line width (pt)",
             "width": {"id": "lineWidth", "value": width, "min": 0.5, "max": 5.0, "step": 0.5, "text": format!("{width:.1} pt")}},
            share("thickness", "Bar Thickness", shipped.thickness, 10.0, 100.0),
            share("areaOpacity", "Area Fill", shipped.area_opacity, 0.0, 60.0),
            share("baselineLevel", "Baseline Level", shipped.baseline_level, 0.0, 100.0),
            {"kind": "divider"},
            {"kind": "tint", "id": "chart.extHoursColor", "label": "Extended Hours", "help": "Pre/post-market and overnight shading",
             "color": if color.is_empty() { tint } else { color }, "custom": !color.is_empty(), "reset": "Theme Color", "redraw": true},
            shade("chart.extHoursOpacity", "Opacity", defaults::EXT_HOURS_OPACITY),
            shade("chart.overnightOpacity", "Overnight", defaults::OVERNIGHT_OPACITY),
        ],
    })
}

/// What a row's change saves: {"style": {field: value}} or {"prefs": {key: value}}, with "text" as a slider or width
/// shows the new value. The row "reset" puts everything on the page back: {"reset": true, "prefs"} ("reset": the whole
/// chart style).
pub fn edit(row: &str, value: &Value) -> Value {
    match row {
        "reset" => json!({"reset": true, "prefs": {"chart.extHoursColor": defaults::EXT_HOURS_COLOR, "chart.extHoursOpacity": defaults::EXT_HOURS_OPACITY,
                                                  "chart.overnightOpacity": defaults::OVERNIGHT_OPACITY}}),
        "chart.extHoursColor" => json!({"prefs": { row: value.as_str().unwrap_or("") }}),
        r if r.starts_with("chart.") => {
            let n = value.as_f64().unwrap_or(0.0).round();
            json!({"prefs": { r: n }, "text": format!("{n}%")})
        }
        "thickness" | "areaOpacity" | "baselineLevel" => {
            let n = value.as_f64().unwrap_or(0.0).round();
            json!({"style": { row: n / 100.0 }, "text": format!("{n}%")})
        }
        "lineWidth" => {
            let n = value.as_f64().unwrap_or(1.5).clamp(0.5, 5.0);
            json!({"style": { row: n }, "text": format!("{n:.1} pt")})
        }
        r => json!({"style": { r: value }}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_edits() {
        let style = serde_json::to_value(ChartStyle::default()).unwrap();
        let p = page(&style, &style, &json!({"chart.extHoursColor": "", "chart.extHoursOpacity": 8.0, "chart.overnightOpacity": 50.0}), "#C9BBA8");
        let row = |id: &str| p["rows"].as_array().unwrap().iter().find(|r| r["id"] == id).unwrap().clone();
        assert_eq!(p["rows"][0]["value"], "Candles");
        assert_eq!((row("thickness")["value"].clone(), row("thickness")["text"].clone()), (json!(70.0), json!("70%")));
        assert_eq!(row("chart.overnightOpacity")["value"], 40.0);
        assert_eq!((row("chart.extHoursColor")["color"].clone(), row("chart.extHoursColor")["custom"].clone()), (json!("#C9BBA8"), json!(false)));
        assert_eq!(edit("thickness", &json!(55.0)), json!({"style": {"thickness": 0.55}, "text": "55%"}));
        assert_eq!(edit("chart.extHoursOpacity", &json!(12.4)), json!({"prefs": {"chart.extHoursOpacity": 12.0}, "text": "12%"}));
        assert_eq!(edit("showWick", &json!(false)), json!({"style": {"showWick": false}}));
        assert_eq!(edit("lineWidth", &json!(9.0)), json!({"style": {"lineWidth": 5.0}, "text": "5.0 pt"}));
        assert_eq!(edit("reset", &Value::Null)["reset"], true);
    }
}
