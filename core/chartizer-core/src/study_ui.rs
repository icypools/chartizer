//! One indicator's settings as every app shows them (the Mac's StudySettings is the reference): the sections, their
//! rows in order with labels, values, ranges and hints, the default buttons and the footer. The shells draw the rows
//! with their own controls and send a row's edit back as `updateStudy` (records.rs `update` applies the rules: the
//! first line's color is the indicator's, a value back at its default is dropped, percentages stay within 1–100).
//! Volume profiles, VWAP and net dollar volume add a panel of their own (`{"panel": "profile" | "vwap" | "netVolume"}`)
//! that the shells fill from the description's `vp`, `vwap` and `nv`.

use serde_json::{json, Value};

/// "14", "2.5": a number as the hints and level lists show it.
fn num(v: f64) -> String {
    if v == v.round() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// The words of "Save as My Default" and its Reset menu (DefaultButtons on the Mac), for an indicator's page and the
/// moving averages' editor alike. `saved`: a default of the person's own exists ("To My Default" is offered).
pub fn default_buttons(saved: bool) -> Value {
    json!({
        "save": "Save as My Default", "saved": "Saved", "saveHelp": "New charts and new copies of this indicator start with these settings.",
        "reset": "Reset", "resetHelp": "Back to your default or the shipped one.",
        "mine": if saved { Value::String("To My Default".into()) } else { Value::Null }, "mineTitle": "To My Default",
        "shipped": "To Shipped Default",
    })
}

/// The page for one indicator, from its description (records.rs `describe`). `saved`: its kind has a default of the
/// person's own ("To My Default" is offered).
pub fn page(d: &Value, saved: bool) -> Value {
    let kind = d["kind"].as_str().unwrap_or("");
    let profile = matches!(kind, "Volume Profile (Fixed Range)" | "Volume Profile (Visible Range)") || d["vp"].is_object();
    let mut inputs = vec![];
    for (i, p) in d["params"].as_array().into_iter().flatten().enumerate() {
        let name = p["name"].as_str().unwrap_or("");
        let (value, def) = (p["value"].as_f64().unwrap_or(0.0), p["default"].as_f64().unwrap_or(0.0));
        let integer = p["integer"] == true;
        let percent = name.ends_with('%');
        inputs.push(json!({
            "kind": if percent { "percent" } else { "number" }, "id": format!("param:{i}"), "label": name, "value": value,
            "min": if percent { 1.0 } else if integer { 1.0 } else { 0.0001 }, "max": if percent { 100.0 } else { 5000.0 },
            "step": if integer || percent { 1.0 } else { 0.1 }, "digits": if integer || percent { 0 } else { 2 },
            "hint": if !percent && value != def { Value::String(format!("Default {}", num(def))) } else { Value::Null },
        }));
    }
    if inputs.is_empty() && !profile && d["nv"].is_null() {
        inputs.push(json!({"kind": "note", "id": "noInputs", "label": "No inputs."}));
    }
    if let Some(src) = d["source"].as_str() {
        let options: Vec<Value> = crate::indicators::PriceSource::ALL.iter().map(|s| json!({"value": s.name(), "title": s.title()})).collect();
        inputs.push(json!({"kind": "choice", "id": "source", "label": "Source", "value": src, "options": options}));
    }
    if let Some(m) = d["maType"].as_str() {
        let options: Vec<Value> = crate::indicators::MaKind::ALL.iter().map(|k| json!({"value": k.name(), "title": k.title()})).collect();
        inputs.push(json!({"kind": "choice", "id": "maType", "label": "Average", "value": m, "options": options}));
    }
    if let Some(o) = d["offset"].as_i64() {
        inputs.push(json!({"kind": "stepper", "id": "offset", "label": "Offset", "value": o, "min": -500, "max": 500, "unit": "bars",
                           "text": format!("{o} {}", if o.abs() == 1 { "bar" } else { "bars" })}));
    }
    let mut sections = vec![json!({"title": "Inputs", "rows": inputs})];
    let panel = if profile {
        Some(("profile", "Profile"))
    } else if d["vwap"].is_object() {
        Some(("vwap", "Anchor and Bands"))
    } else if d["nv"].is_object() {
        Some(("netVolume", "Volume"))
    } else {
        None
    };
    if let Some((id, title)) = panel {
        sections.push(json!({"title": title, "panel": id, "rows": []}));
    }
    if !profile {
        let mut style = vec![];
        for l in d["lines"].as_array().into_iter().flatten() {
            let name = l["name"].as_str().unwrap_or("");
            style.push(json!({
                "kind": "line", "id": format!("line:{name}"), "label": name, "shown": l["hidden"] != true, "color": l["color"],
                "width": l["width"], "widthText": format!("Width {}", num(l["width"].as_f64().unwrap_or(1.0))),
                "minWidth": 0.5, "maxWidth": 6.0, "widthStep": 0.5,
                "sized": l["sized"] != false, "dashed": l["dashed"] == true, "dashable": l["dashable"] == true,
            }));
        }
        let shipped: Vec<f64> = d["shippedLevels"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        if !shipped.is_empty() {
            let current: Vec<String> = d["levels"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(num).collect();
            style.push(json!({"kind": "levels", "id": "levels", "label": "Levels", "shown": d["showLevels"] != false,
                              "text": current.join(", "), "help": "Comma-separated, e.g. 20, 50, 80"}));
            if shipped.len() >= 2 {
                style.push(json!({"kind": "toggle", "id": "levelFill", "label": "Level Fill", "detail": "Between the Outer Levels",
                                  "value": d["levelFill"] == true}));
            }
        }
        let mut options = vec![json!({"value": "auto", "title": "Auto"})];
        options.extend((0..=8).map(|p| json!({"value": p.to_string(), "title": p.to_string()})));
        let value = d["precision"].as_u64().map(|p| p.to_string()).unwrap_or_else(|| "auto".into());
        style.push(json!({"kind": "choice", "id": "precision", "label": "Decimals", "value": value, "options": options}));
        sections.push(json!({"title": "Style", "rows": style}));
    }
    json!({
        "title": kind,
        "sections": sections,
        "defaults": default_buttons(saved),
        "remove": "Remove Indicator",
        "footer": "Your default is used each time you add this indicator.",
    })
}

/// A row's edit as the `updateStudy` command it sends: `id` the row's id, `value` what the control holds (a number,
/// the choice's value, the levels' text, true / false), `field` for a line row ("shown", "color", "width", "dashed").
/// `params`: the indicator's current inputs (a param row replaces one of them).
pub fn edit(row: &str, value: &Value, field: Option<&str>, params: &[f64]) -> Value {
    let (head, arg) = row.split_once(':').unwrap_or((row, ""));
    match head {
        "param" => {
            let mut p = params.to_vec();
            if let (Ok(i), Some(v)) = (arg.parse::<usize>(), value.as_f64()) {
                if i < p.len() {
                    p[i] = v;
                }
            }
            json!({"params": p})
        }
        "source" | "maType" => json!({ head: value }),
        "offset" => json!({"offset": value.as_f64().map(|v| v.round() as i64).unwrap_or(0)}),
        "precision" => json!({"precision": value.as_str().and_then(|s| s.parse::<u64>().ok()).or(value.as_u64())}),
        "levels" => match value {
            Value::Bool(b) => json!({"showLevels": b}),
            _ => json!({"levels": value.as_str().unwrap_or("").split(|c| c == ',' || c == ' ').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()}),
        },
        "levelFill" => json!({"levelFill": value.as_bool().unwrap_or(false)}),
        "line" => {
            let f = match field.unwrap_or("color") {
                "shown" => json!({"hidden": !value.as_bool().unwrap_or(true)}),
                k => json!({ k: value }),
            };
            json!({"lines": { arg: f }})
        }
        _ => json!({}),
    }
}

/// The page for an indicator saved as JSON (the Swift app's Study, settings.json's shape), on sample bars: the Apple
/// apps, which keep their indicators outside a session.
pub fn page_for_saved(study: &Value, saved: bool) -> Option<Value> {
    let r = crate::records::StudyRecord::from_json(study)?;
    let bars = crate::session::demo_bars(120, 1, crate::Interval::D1);
    Some(page(&r.describe(&bars, false), saved))
}

/// A row's edit on an indicator saved as JSON: the indicator as JSON again, with the edit and its rules applied.
pub fn edit_saved(study: &Value, row: &str, value: &Value, field: Option<&str>) -> Option<Value> {
    let mut r = crate::records::StudyRecord::from_json(study)?;
    let e = edit(row, value, field, &r.study.params);
    r.update(&e);
    Some(r.to_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rsi_page_and_edits() {
        let d = json!({"kind": "RSI", "params": [{"name": "Length", "value": 21.0, "default": 14.0, "integer": true}],
                       "source": "close", "lines": [{"name": "RSI", "color": "#7E57C2", "width": 1.5, "dashable": true, "sized": true}],
                       "levels": [30.0, 70.0], "shippedLevels": [30.0, 70.0], "showLevels": true, "levelFill": true});
        let p = page(&d, false);
        let rows = p["sections"][0]["rows"].as_array().unwrap();
        assert_eq!(rows[0]["hint"], "Default 14");
        assert_eq!(rows[1]["label"], "Source");
        let style = p["sections"][1]["rows"].as_array().unwrap();
        assert_eq!(style.iter().map(|r| r["label"].as_str().unwrap()).collect::<Vec<_>>(), ["RSI", "Levels", "Level Fill", "Decimals"]);
        assert_eq!(style[1]["text"], "30, 70");
        assert!(p["defaults"]["mine"].is_null());
        assert_eq!(edit("param:0", &json!(9.0), None, &[21.0]), json!({"params": [9.0]}));
        assert_eq!(edit("line:RSI", &json!(false), Some("shown"), &[]), json!({"lines": {"RSI": {"hidden": true}}}));
        assert_eq!(edit("levels", &json!("20, 80"), None, &[]), json!({"levels": [20.0, 80.0]}));
        assert_eq!(edit("precision", &json!("auto"), None, &[]), json!({"precision": null}));
    }
}
