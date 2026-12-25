//! One indicator's settings as every app shows them (the Mac's is the reference): the sections, their
//! rows in order with labels, values, ranges and hints, the default buttons and the footer. The shells draw the rows
//! with their own controls and send a row's edit back as `studyEdit` (records.rs `update` applies the rules: the
//! first line's color is the indicator's, a value back at its default is dropped, percentages stay within 1–100).
//! Row kinds: number and percent ("text": for a field to type it in; the edit's value may be what was typed), stepper,
//! choice {options}, toggle {value, detail?}, toggles {items: [{id, title, long, value}]} (small boxes on one line, or
//! one switch row each, labelled `long`), line, levels, date {value, min, max: seconds, on the device's clock what the
//! chart's shows; time: ask for the time too}, note (a line in place of rows), heading and caption (small text). Two
//! marks on a row: "redraw": other rows come or go with its value, so an app that keeps its controls draws the page
//! again; "loads": the edit may need other data (finer bars, venue sums). The page "waits" while that is on its way:
//! read it again then. "pointer": for apps with a mouse only.

use crate::indicators::{MaKind, PriceSource};
use crate::{crypto::Venue, records::StudyRecord, volume_profile, Interval};
use serde_json::{json, Value};

/// "14", "2.5": a number as the fields, hints and level lists show it.
pub(crate) fn num(v: f64) -> String {
    if v == v.round() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// "Save as My Default" and its Reset menu ("resets": the "to" of `resetStudy` as "id"), for an indicator's page and the
/// moving averages' editor alike. `mine`: a default of the person's own exists, and whether it is what is on the page
/// (nothing to save).
pub fn default_buttons(mine: Option<bool>) -> Value {
    json!({
        "save": if mine == Some(true) { "Saved" } else { "Save as My Default" }, "canSave": mine != Some(true), "saveHelp": "New charts and new copies of this indicator start with these settings.",
        "reset": "Reset", "resetHelp": "Back to your default or the shipped one.",
        "resets": mine.map(|_| json!({"id": "mine", "label": "To My Default"})).into_iter().chain([json!({"id": "shipped", "label": "To Shipped Default"})]).collect::<Vec<_>>(),
    })
}

/// The menu item that takes what is on a settings page off the chart, by its legend line's key.
pub(crate) fn remove(key: &str) -> Value {
    json!({"id": format!("remove:{key}"), "label": crate::words::w("removeIndicator")})
}

/// The prices an indicator or an average can be computed from, as options.
pub(crate) fn sources() -> Vec<Value> {
    PriceSource::ALL.iter().map(|s| json!({"value": s.name(), "title": s.title()})).collect()
}

/// The kinds of moving average, as options.
pub(crate) fn averages() -> Vec<Value> {
    MaKind::ALL.iter().map(|k| json!({"value": k.name(), "title": k.title()})).collect()
}

/// The earliest date a date row takes: 1900.
const FIRST_DATE: f64 = -2_208_988_800.0;

/// The page for one indicator, from its description (records.rs `describe`). `mine`: `default_buttons`'.
/// `at`: the chart's timeframe, `tz` its time zone; `venues`: what net volume counted and filtered, once it is in.
pub fn page(d: &Value, mine: Option<bool>, at: Interval, tz: chrono_tz::Tz, venues: Option<&str>) -> Value {
    let kind = d["kind"].as_str().unwrap_or("");
    let profile = d["vp"].is_object();
    let mut inputs = vec![];
    for (i, p) in d["params"].as_array().into_iter().flatten().enumerate() {
        let name = p["name"].as_str().unwrap_or("");
        let (value, def) = (p["value"].as_f64().unwrap_or(0.0), p["default"].as_f64().unwrap_or(0.0));
        let integer = p["integer"] == true;
        let percent = name.ends_with('%');
        inputs.push(json!({
            "kind": if percent { "percent" } else { "number" }, "id": format!("param:{i}"), "label": name, "value": value, "text": num(value),
            "min": if percent || integer { 1.0 } else { 0.0001 }, "max": if percent { 100.0 } else { 5000.0 },
            "step": if integer || percent { 1.0 } else { 0.1 }, "digits": if integer || percent { 0 } else { 2 },
            "hint": if !percent && value != def { Value::String(format!("Default {}", num(def))) } else { Value::Null },
        }));
    }
    if inputs.is_empty() && !profile && d["nv"].is_null() {
        inputs.push(json!({"kind": "note", "id": "noInputs", "label": "No inputs."}));
    }
    if let Some(src) = d["source"].as_str() {
        inputs.push(json!({"kind": "choice", "id": "source", "label": "Source", "value": src, "options": sources()}));
    }
    if let Some(m) = d["maType"].as_str() {
        inputs.push(json!({"kind": "choice", "id": "maType", "label": "Average", "value": m, "options": averages()}));
    }
    if let Some(o) = d["offset"].as_i64() {
        inputs.push(json!({"kind": "stepper", "id": "offset", "label": "Offset", "value": o, "min": -500, "max": 500, "unit": "bars",
                           "text": format!("{o} {}", if o.abs() == 1 { "bar" } else { "bars" })}));
    }
    let mut sections = vec![json!({"title": "Inputs", "rows": inputs})];
    if profile {
        sections.push(json!({"title": "Profile", "rows": profile_rows(d, at)}));
    } else if d["vwap"].is_object() {
        sections.push(json!({"title": "Anchor and Bands", "rows": vwap_rows(&d["vwap"], at, tz)}));
    } else if d["nv"].is_object() {
        sections.push(json!({"title": "Volume", "rows": net_volume_rows(&d["nv"], venues)}));
    }
    if !profile {
        let mut style = vec![];
        for l in d["lines"].as_array().into_iter().flatten() {
            let name = l["name"].as_str().unwrap_or("");
            style.push(json!({
                "kind": "line", "id": format!("line:{name}"), "label": name, "shown": l["hidden"] != true, "color": l["color"],
                "width": l["width"], "widthText": format!("Width {}", num(l["width"].as_f64().unwrap_or(1.0))), "text": num(l["width"].as_f64().unwrap_or(1.0)),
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
        "id": d["id"], "title": kind,
        "sections": sections,
        "defaults": default_buttons(mine),
        "remove": remove(&format!("st:{}", d["id"].as_str().unwrap_or(""))),
        "footer": "Your default is used each time you add this indicator.",
    })
}

fn choice(id: &str, label: &str, value: &str, options: &[(String, String)]) -> Value {
    json!({"kind": "choice", "id": id, "label": label, "value": value,
           "options": options.iter().map(|(v, t)| json!({"value": v, "title": t})).collect::<Vec<_>>()})
}

fn pairs(l: &[(&str, &str)]) -> Vec<(String, String)> {
    l.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

fn marked(mut row: Value, marks: &[&str]) -> Value {
    for m in marks {
        row[*m] = json!(true);
    }
    row
}

/// A volume profile: its period (fixed range), placement, how the rows are drawn and what is shown with them.
fn profile_rows(d: &Value, at: Interval) -> Vec<Value> {
    let o = crate::chart::VpOptions::from_json(&d["vp"]);
    let fixed = d["kind"] == crate::indicators::StudyKind::VpFixed.name();
    let mut rows = vec![];
    if fixed {
        let mut options = vec![(String::new(), format!("Auto ({})", volume_profile::default_period(at).long_name()))];
        options.extend(volume_profile::PERIODS.iter().map(|p| (p.name().to_string(), p.long_name())));
        rows.push(marked(choice("period", "Period", d["period"].as_str().unwrap_or(""), &options), &["loads"]));
    }
    rows.push(choice("vp:placement", "Placement", if o.left { "left" } else { "right" }, &pairs(&[("left", "Left"), ("right", "Right")])));
    let style = o.style.as_deref().unwrap_or(if o.outline { "both" } else { "filled" });
    rows.push(marked(choice("vp:style", "Style", style, &pairs(&[("filled", "Filled"), ("outline", "Outline Only"), ("both", "Outline and Fill")])), &["redraw"]));
    if style != "filled" {
        let w = o.outline_width.unwrap_or(1.0).clamp(0.5, 4.0);
        rows.push(json!({"kind": "stepper", "id": "vp:outlineWidth", "label": "Outline Width", "value": w, "min": 0.5, "max": 4.0,
                         "step": 0.5, "digits": 1, "text": format!("{} pt", num(w))}));
    }
    let mut flag = |id: &str, label: &str, on: bool| rows.push(json!({"kind": "toggle", "id": format!("vp:{id}"), "label": label, "value": on}));
    flag("split", "Up / Down Colors", o.split);
    flag("poc", "Point of Control", o.poc);
    flag("valueArea", "Value Area Lines", o.value_area);
    if fixed {
        flag("extendPOC", "Extend POC until Revisited", o.extend_poc);
        flag("extendVA", "Extend Value Area until Revisited", o.extend_va == Some(true));
        flag("priorLevels", "Previous Period High / Low", o.prior_levels == Some(true));
        flag("openLines", "Period Open Lines", o.open_lines == Some(true));
        flag("stats", "Volume and Range under Each", o.stats == Some(true));
    }
    flag("labels", "Price Labels", o.labels);
    rows.push(json!({"kind": "caption", "id": "vp:colors", "label": "Colors follow the chart theme."}));
    rows
}

/// A VWAP's anchor (automatic, a period, the bars in view, or a date), its ±σ bands and their fill.
fn vwap_rows(v: &Value, at: Interval, tz: chrono_tz::Tz) -> Vec<Value> {
    let intraday = at.is_intraday();
    let raw = v["anchor"].as_str().unwrap_or("");
    let date = raw.strip_prefix("t:").and_then(|t| t.parse::<f64>().ok());
    let mut anchors = vec![(String::new(), format!("Auto ({})", if intraday { "Session" } else { "Year" }))];
    anchors.extend(pairs(&[("D", "Session (Day)"), ("W", "Week"), ("M", "Month"), ("3M", "Quarter"), ("6M", "Half Year"), ("12M", "Year"),
                           ("visible", "Bars in View"), ("date", "From a Date…")]));
    let mut rows = vec![marked(choice("vwap:anchor", "Anchor", if date.is_some() { "date" } else { raw }, &anchors), &["redraw"])];
    if let Some(t) = date {
        let shown = |t: f64| crate::timezones::same_clock(t, tz, crate::timezones::local_zone());
        rows.push(crate::date_presets::row("vwap:date", "From", shown(t), intraday, Some(FIRST_DATE), shown(crate::names::now().t)));
    }
    let bands: Vec<Value> = (0..3)
        .map(|k| {
            let t = format!("±{}σ", num(v["multiples"][k].as_f64().unwrap_or(k as f64 + 1.0)));
            json!({"id": format!("vwap:band:{k}"), "title": t, "long": format!("Band {t}"), "value": v["bands"][k] == true})
        })
        .collect();
    rows.push(json!({"kind": "toggles", "id": "vwap:bands", "label": "Bands", "items": bands}));
    rows.push(json!({"kind": "toggle", "id": "vwap:fill", "label": "Band Fill", "detail": "Inner Band", "value": v["fill"] != false}));
    rows.push(marked(json!({"kind": "caption", "id": "vwap:hint", "label": "Right-click the chart for a VWAP anchored at that bar."}), &["pointer"]));
    rows
}

/// Net dollar volume: what is added up, a coin's venues and the wash-trade filter, and which venues were counted.
fn net_volume_rows(v: &Value, venues: Option<&str>) -> Vec<Value> {
    let o = crate::net_volume::NetVolumeOptions::from_json(v);
    let toggle = |id: &str, label: &str, on: bool| marked(json!({"kind": "toggle", "id": format!("nv:{id}"), "label": label, "value": on}), &["loads"]);
    let mut rows = vec![
        choice("nv:mode", "Show", o.mode.name(), &pairs(&[("net", "Net (Long − Short)"), ("gross", "Gross"), ("holdings", "By Holding")])),
        marked(toggle("allVenues", "Crypto: Add Up Every Venue", o.all_venues), &["redraw"]),
    ];
    if o.all_venues {
        rows.push(toggle("perps", "Include Perpetuals", o.perps));
        rows.push(toggle("dropOutliers", "Filter Wash Trading (Outlier Venues)", o.drop_outliers));
        rows.push(json!({"kind": "heading", "id": "nv:venues", "label": "Venues"}));
        for x in Venue::ALL {
            rows.push(toggle(&format!("venue:{}", x.code()), x.title(), !o.excluded.iter().any(|e| e == x.code())));
        }
    }
    if let Some(t) = venues.filter(|t| !t.is_empty()) {
        rows.push(json!({"kind": "caption", "id": "nv:counted", "label": t}));
    }
    rows.push(json!({"kind": "caption", "id": "nv:about", "label": "Dollar volume = volume × typical price. A venue's bar is filtered when its volume per unit of price range is far above the other venues' (3 robust standard deviations)."}));
    rows
}

/// What a row's control sent, as the edit takes it: a number typed or stepped within the row's range (whole where the row
/// shows whole numbers). None: it is no number.
pub fn clamped(page: &Value, row: &str, field: Option<&str>, value: &Value) -> Option<Value> {
    let rows = page["sections"].as_array().into_iter().flatten().flat_map(|s| s["rows"].as_array().into_iter().flatten());
    let Some(r) = rows.into_iter().find(|r| r["id"] == row) else { return Some(value.clone()) };
    let (lo, hi) = if field == Some("width") { ("minWidth", "maxWidth") } else { ("min", "max") };
    let ranged = field == Some("width") || field.is_none() && matches!(r["kind"].as_str(), Some("number" | "percent" | "stepper" | "date"));
    let (true, Some(lo), Some(hi)) = (ranged, r[lo].as_f64(), r[hi].as_f64()) else { return Some(value.clone()) };
    let v = value.as_f64().or_else(|| crate::format::typed_number(value.as_str()?))?;
    Some(json!(if field.is_none() && r["digits"] == 0 { v.round() } else { v }.clamp(lo, hi)))
}

/// A row's edit as `Session::update_study` takes it: `id` the row's id, `value` what the control holds (a number,
/// the choice's value, the levels' text, true / false), `field` for a line row ("shown", "color", "width", "dashed").
/// `tz`: the chart's time zone. `now`: the indicator as it is (an input replaces one of its params, a band one of its
/// three, a venue one of those left out).
pub fn edit(row: &str, value: &Value, field: Option<&str>, now: &StudyRecord, tz: chrono_tz::Tz) -> Value {
    let (head, arg) = row.split_once(':').unwrap_or((row, ""));
    match head {
        "param" => {
            let mut p = now.study.params.clone();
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
        "period" => json!({"period": value}),
        "vp" => match arg {
            "placement" => json!({"vp": {"left": value == "left"}}),
            "style" => json!({"vp": {"style": value, "outline": value != "filled"}}),
            k => json!({"vp": { k: value }}),
        },
        "vwap" => match arg {
            "anchor" => json!({"vwap": {"anchor": if value == "" { &Value::Null } else { value }}}),
            "date" => json!({"vwap": {"anchor": value.as_f64().map(|t| format!("t:{}", crate::timezones::same_clock(t, crate::timezones::local_zone(), tz) as i64))}}),
            "fill" => json!({"vwap": {"fill": value}}),
            _ => {
                let mut b = now.study.vwap_options().bands;
                b.resize(3, false);
                if let Some(x) = arg.strip_prefix("band:").and_then(|k| k.parse::<usize>().ok()).and_then(|k| b.get_mut(k)) {
                    *x = value.as_bool().unwrap_or(false);
                }
                json!({"vwap": {"bands": b}})
            }
        },
        "nv" => match arg.strip_prefix("venue:") {
            Some(code) => {
                let mut left = now.net_volume_options().excluded;
                left.retain(|x| x != code);
                if value == false {
                    left.push(code.to_string());
                }
                json!({"nv": {"excluded": left}})
            }
            None => json!({"nv": { arg: value }}),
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

/// "From a Date…" as the date it starts with: `day` (seconds).
pub fn from_date(mut e: Value, day: i64) -> Value {
    if e["vwap"]["anchor"] == "date" {
        e["vwap"]["anchor"] = json!(format!("t:{day}"));
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_for_saved(study: &Value, mine: Option<bool>, at: Interval, venues: Option<&str>) -> Option<Value> {
        let r = StudyRecord::from_json(study)?;
        let bars = crate::session::demo_bars(120, 1, at);
        Some(page(&r.describe(&bars, at.is_intraday()), mine, at, tz(), venues))
    }

    fn edit_saved(study: &Value, row: &str, value: &Value, field: Option<&str>, day: i64) -> Option<Value> {
        let mut r = StudyRecord::from_json(study)?;
        let e = edit(row, value, field, &r, tz());
        r.update(&from_date(e, day));
        Some(r.to_json())
    }

    /// (The device's own: dates pass through.)
    fn tz() -> chrono_tz::Tz {
        crate::timezones::local_zone()
    }

    fn rec(params: &[f64]) -> StudyRecord {
        StudyRecord::from_json(&json!({"id": "x", "kind": "RSI", "params": params, "colorHex": "#112233"})).unwrap()
    }

    /// Each panel's rows, and that every row's edit comes back in the next page.
    #[test]
    fn panels_take_their_edits() {
        let labels = |p: &Value, k: usize| p["sections"][k]["rows"].as_array().unwrap().iter().map(|r| r["label"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let find = |p: &Value, id: &str| p["sections"].as_array().unwrap().iter().flat_map(|s| s["rows"].as_array().unwrap()).find(|r| r["id"] == id).cloned().unwrap_or_default();
        let start = |kind: &str| StudyRecord::new(crate::indicators::StudyKind::from_name(kind).unwrap(), "s".into()).to_json();
        let go = |st: &Value, row: &str, v: Value| edit_saved(st, row, &v, None, 432_000).unwrap();
        let pg = |st: &Value, at: Interval| page_for_saved(st, None, at, Some("2 venues")).unwrap();

        let mut st = start("Volume Profile (Fixed Period)");
        assert_eq!(find(&pg(&st, Interval::D1), "period")["options"][0]["title"], format!("Auto ({})", Interval::W1.long_name()));
        assert_eq!(find(&pg(&st, Interval::D1), "vp:outlineWidth"), Value::Null);
        st = go(&st, "vp:style", json!("outline"));
        st = go(&st, "vp:placement", json!("left"));
        st = go(&st, "vp:stats", json!(true));
        st = go(&st, "period", json!("M"));
        let p = pg(&st, Interval::D1);
        assert_eq!((find(&p, "vp:style")["value"].clone(), find(&p, "vp:placement")["value"].clone(), find(&p, "vp:stats")["value"].clone(), find(&p, "period")["value"].clone()),
                   (json!("outline"), json!("left"), json!(true), json!("M")));
        assert_eq!(find(&p, "vp:outlineWidth")["text"], "1 pt");
        assert!(st["vp"]["poc"] == true && st["vp"]["split"] == true, "every option is saved with the first edit");
        assert_eq!(labels(&p, 1).len(), 14);

        let mut st = start("VWAP");
        st = go(&st, "vwap:anchor", json!("date"));
        st = go(&st, "vwap:band:2", json!(true));
        let p = pg(&st, Interval::H1);
        let from = find(&p, "vwap:date");
        assert_eq!((from["value"].clone(), from["time"].clone(), from["min"].as_f64()), (json!(432_000.0), json!(true), Some(FIRST_DATE)));
        // On the device's clock what the chart's shows, and back.
        let (utc, day) = (chrono_tz::UTC, 1_767_571_200);
        let d = page(&StudyRecord::from_json(&edit_saved(&st, "vwap:anchor", &json!("date"), None, day).unwrap()).unwrap().describe(&[], true), None, Interval::H1, utc, None);
        let shown = find(&d, "vwap:date")["value"].clone();
        assert_eq!(crate::model::day_start_at(shown.as_f64().unwrap(), tz()), shown.as_f64().unwrap() as i64);
        assert_eq!(edit("vwap:date", &shown, None, &rec(&[]), utc)["vwap"]["anchor"], format!("t:{day}"));
        assert_eq!(find(&p, "vwap:bands")["items"][2]["value"], true);
        st = go(&st, "vwap:anchor", json!(""));
        assert_eq!(find(&pg(&st, Interval::H1), "vwap:anchor")["options"][0]["title"], "Auto (Session)");
        assert_eq!(find(&pg(&st, Interval::H1), "vwap:date"), Value::Null);

        let mut st = start("Net Dollar Volume");
        let was = find(&pg(&st, Interval::D1), "nv:venue:KRAKEN")["value"] == true;
        st = go(&st, "nv:venue:KRAKEN", json!(!was));
        st = go(&st, "nv:mode", json!("gross"));
        let p = pg(&st, Interval::D1);
        assert_eq!((find(&p, "nv:venue:KRAKEN")["value"].clone(), find(&p, "nv:mode")["value"].clone()), (json!(!was), json!("gross")));
        assert_eq!(find(&p, "nv:counted")["label"], "2 venues");
        st = go(&st, "nv:allVenues", json!(false));
        assert_eq!(find(&pg(&st, Interval::D1), "nv:perps"), Value::Null);
    }

    #[test]
    fn rsi_page_and_edits() {
        let d = json!({"kind": "RSI", "params": [{"name": "Length", "value": 21.0, "default": 14.0, "integer": true}],
                       "source": "close", "lines": [{"name": "RSI", "color": "#7E57C2", "width": 1.5, "dashable": true, "sized": true}],
                       "levels": [30.0, 70.0], "shippedLevels": [30.0, 70.0], "showLevels": true, "levelFill": true});
        let p = page(&d, None, Interval::D1, tz(), None);
        let rows = p["sections"][0]["rows"].as_array().unwrap();
        assert_eq!(rows[0]["hint"], "Default 14");
        assert_eq!(rows[1]["label"], "Source");
        let style = p["sections"][1]["rows"].as_array().unwrap();
        assert_eq!(style.iter().map(|r| r["label"].as_str().unwrap()).collect::<Vec<_>>(), ["RSI", "Levels", "Level Fill", "Decimals"]);
        assert_eq!(style[1]["text"], "30, 70");
        assert_eq!((p["defaults"]["resets"].as_array().unwrap().len(), p["defaults"]["canSave"] == true), (1, true));
        assert_eq!(edit("param:0", &json!(9.0), None, &rec(&[21.0]), tz()), json!({"params": [9.0]}));
        assert_eq!(edit("line:RSI", &json!(false), Some("shown"), &rec(&[]), tz()), json!({"lines": {"RSI": {"hidden": true}}}));
        assert_eq!(edit("levels", &json!("20, 80"), None, &rec(&[]), tz()), json!({"levels": [20.0, 80.0]}));
        assert_eq!(edit("precision", &json!("auto"), None, &rec(&[]), tz()), json!({"precision": null}));
    }
}
