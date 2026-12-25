//! A window's menus and what their items do, for every app:
//! - `windowMenu` {"window","menu",…} → {"items"} (menus.rs): "chart" {"x","y" as `windowPointer`'s; without them at the
//!   crosshair}: the chart under a right click, which becomes the active one; "legend" {"key","chart"?}: a line of its
//!   legend; "layouts"; "more" (a narrow toolbar's); "main" (Linux's); "phone": everything of the phones' chart screen.
//! - `windowRun` {"window","id","key"?: the legend line it is of,"chart"?,"name"?} → {"open"?: the page to show ("ma", "st:<id>",
//!   "indicators", "studies" (the settings of all of them), "style", "search", "compare", "portfolio", "screener",
//!   "options", "curve", "financials", "arrange", "settings", "shortcuts"), "ask"?: a name to ask for (then the same
//!   with "name"), "window"?: the one a step undone was in}. "settings:<section>": Settings on that page from then on;
//!   "foldLegend", "foldTools": the legend's rows and the drawing tools, folded or not. Why nothing was done comes as a
//!   `notice`.
//! A chart is meant by its id, and becomes the active one when an item runs on it; without an id the active chart.

use super::*;
use chartizer_core::layouts::LayoutFile;
use chartizer_core::menus;

fn chart_of(id: &str, v: &Value) -> Option<usize> {
    v["chart"].as_u64().map(|c| c as usize).or_else(|| all().at(id).map(|o| o.active()))
}

pub(super) fn menu(id: &str, v: &Value) -> Value {
    let _held = hold();
    let Some(mut chart) = chart_of(id, v) else { return json!({"items": []}) };
    let mut q = json!({"cmd": "chartMenu"});
    let file = || LayoutFile::parse(&docs::text(Doc::Layouts));
    let (undo, platform) = (undo_now(), chartizer_core::platform(v));
    match v["menu"].as_str().unwrap_or("") {
        "layouts" => {
            let mut m = all().at(id).map_or(json!({"items": []}), |o| o.win.layout_menu(&o.charts, &file()));
            if let (Some(items), "windows") = (m["items"].as_array_mut(), platform) {
                items.extend(menus::main(platform, &Value::Null, vec![], undo.0, undo.1).as_array().cloned().unwrap_or_default());
            }
            return m;
        }
        "main" => {
            let symbol = with(chart, |s| s.symbol.clone()).unwrap_or_default();
            let more = all().at(id).map_or(vec![], |o| o.win.more_menu());
            return json!({"items": menus::main(platform, &crate::panels_for(&json!({"symbol": symbol}))["items"], more, undo.0, undo.1)});
        }
        "more" => return json!({"items": all().at(id).map(|o| o.win.more_menu())}),
        "legend" => q = json!({"cmd": "legendMenu", "key": v["key"]}),
        "chart" => {
            if v["x"].is_number() {
                let (under, x, y) = pointer::at(id, v);
                chart = under;
                (q["x"], q["y"]) = (json!(x), json!(y));
            }
            // (Elsewhere they are always in sight.)
            if platform == "windows" {
                (q["undo"], q["redo"]) = (json!(undo.0), json!(undo.1));
            }
        }
        _ => {}
    }
    let mut items = command(chart, &q).unwrap_or_default()["items"].take();
    if platform == "android" {
        // Arrange All is a page of its own there ("arrangePage"): three menus deep is too many for a finger.
        for it in items.as_array_mut().into_iter().flatten().filter(|i| i["id"] == "arrange") {
            *it = json!({"id": "arrange", "label": it["label"], "icon": "layers"});
        }
    }
    if v["menu"] != "phone" {
        return json!({"items": items});
    }
    let (note, symbol) = with(chart, |s| (s.command(&json!({"cmd": "chartType"}))["note"].take(), s.symbol.clone())).unwrap_or_default();
    let view = json!({"platform": platform, "wide": all().at(id).map(|o| o.beside), "note": note, "chart": items, "undo": undo.0, "redo": undo.1,
                      "panels": crate::panels_for(&json!({"symbol": symbol}))});
    json!({"items": all().at(id).map(|o| o.win.phone_menu(&o.charts, &file(), &view))})
}

/// The page that shows a section of the settings, which it opens on. (Windows has the data sources in a dialog of their own.)
pub(crate) fn settings(section: &str) -> &'static str {
    docs_call::set_prefs(&json!({"settings.section": section}));
    if cfg!(windows) && section == "data" { "data" } else { "settings" }
}

pub(super) fn run(id: &str, v: &Value) -> Value {
    let _held = hold();
    let item = v["id"].as_str().unwrap_or("");
    match item {
        "undo" | "redo" => return crate::agent::step(id, item == "redo"),
        "reload" => {
            reload();
            return json!({});
        }
        "newWindow" | "newTab" => {
            open(&json!({"from": id, "tab": item == "newTab"}));
            return json!({});
        }
        "foldLegend" | "foldTools" | "showLocalTime" => {
            let key = match item {
                "foldLegend" => "chart.legendFolded",
                "foldTools" => "draw.railCollapsed",
                _ => "chart.showLocalTime",
            };
            docs_call::set_prefs(&json!({key: docs::pref(key) != true}));
            return json!({});
        }
        "stopDrawing" => {
            chart_of(id, v).and_then(|c| command(c, &json!({"cmd": "setTool"})));
            return json!({});
        }
        // (A legend line's "settings" are its own.)
        "settings" if !v["key"].as_str().unwrap_or("").is_empty() => {}
        "search" | "settings" | "shortcuts" | "studies" | "closeTab" => return json!({"open": item}),
        // A panel that doesn't apply to the chart's symbol stays closed.
        "financials" | "options" | "curve" => {
            let symbol = chart_of(id, v).and_then(|c| with(c, |s| s.symbol.clone()));
            if crate::panels_for(&json!({"symbol": symbol}))[item] == false {
                return json!({});
            }
        }
        _ => {}
    }
    if let Some(zone) = item.strip_prefix("timeZone:") {
        docs_call::set_prefs(&json!({"chart.timeZone": zone}));
        return json!({});
    }
    if let Some(section) = item.strip_prefix("settings:") {
        return json!({"open": settings(section)});
    }
    if chartizer_core::window::is_item(item) {
        let r = edit(id, &json!({"op": "menu", "id": item, "name": v["name"]}));
        if let Some(e) = r["error"].as_str() {
            say(e);
        }
        return json!({"ask": r["ask"]});
    }
    let on = v["chart"].as_u64().and_then(|c| all().of(c as usize).map(|(_, k)| k));
    if let Some(k) = on {
        pointer::activate(id, k);
    }
    chart_of(id, v).and_then(|c| command(c, &json!({"cmd": "runMenu", "id": item, "key": v["key"]}))).unwrap_or_default()
}
