//! Menus every platform shows, defined once: which items, in what order, their labels, when they show and whether
//! they're enabled or checked. The shells draw them natively (SwiftUI menus, GTK popovers, WinUI flyouts, Compose
//! dropdowns) and run an item by its `id`.
//!
//! An item is `{"id","label"}` with optional `"enabled": false`, `"checked"` (with `"choice": true` one of several, else a switch), `"swatch": "#RRGGBB"` (a color
//! dot), `"icon"` (a name the shells map to their own symbol: chart, compare, flag, flag.slash, portfolio, calendar, section, addSection,
//! removeSection, rename, expand, collapse, newList, trash, layers, save, saveAs, revert, indicators, charts, layouts, dataSource,
//! screener, options, curve, financials, and a chart type's saved name as "chartType:<name>"), `"confirm": {"title","message","button"}` (ask first), `"destructive": true`
//! and `"items": [...]` (a submenu); `{"separator": true}` divides; `{"section": title, "items": [...]}` is a titled group. Ids carry their argument after a colon
//! ("flag:red", "contract:GC2!", "section:STOCKS", "section:" for the end of the list).

use crate::watchlist::{is_header, section};
use serde_json::{json, Value};

fn item(id: &str, label: impl Into<String>) -> Value {
    json!({"id": id, "label": label.into()})
}

/// One of several items of which one is checked.
fn choice(id: String, label: impl Into<String>, on: bool) -> Value {
    json!({"id": id, "label": label.into(), "checked": on, "choice": true})
}

fn sep() -> Value {
    json!({"separator": true})
}

/// "STOCKS" → "Stocks", "US TECH" → "Us Tech" as the Mac shows a section (Swift's `capitalized`).
pub fn section_title(name: &str) -> String {
    name.split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A watchlist row's menu (right-click on the desktops, long-press on the phones).
/// `v`: `{"symbol", "list": {"id", "symbols": [...] (with "###SECTION" headers)}, "drag": bool (rows can be dragged:
/// no Move Up / Move Down), "open": bool (a phone, where the menu also opens the chart), "flags": flags.rs `view`}`.
pub fn row(v: &Value) -> Value {
    let sym = v["symbol"].as_str().unwrap_or("");
    let rows: Vec<&str> = v["list"]["symbols"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let portfolios = v["list"]["id"].as_str() == Some(crate::watchlist::PORTFOLIOS_ID);
    let mut out = vec![];
    if v["open"].as_bool() == Some(true) {
        out.push(json!({"id": "open", "label": "Open Chart", "icon": "chart"}));
    }
    out.push(json!({"id": "compare", "label": crate::words::w("compareWithChart"), "icon": "compare"}));

    // Flag: the colors (the current one checked), "Flag Colors…"; Unflag and Unflag All beside it when they apply.
    let flags = &v["flags"];
    let cur = flags["flags"][sym]["color"].as_str();
    let mut colors: Vec<Value> = flags["colors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let id = c["id"].as_str().unwrap_or("");
            let mut it = choice(format!("flag:{id}"), c["name"].as_str().unwrap_or(""), cur == Some(id));
            it["swatch"] = c["hex"].clone();
            it
        })
        .collect();
    colors.push(sep());
    colors.push(item("flagColors", "Flag Colors…"));
    out.push(json!({"id": "flag", "label": "Flag", "icon": "flag", "items": colors}));
    if cur.is_some() {
        out.push(json!({"id": "unflag", "label": "Unflag", "icon": "flag.slash"}));
    }
    if flags["count"].as_u64().unwrap_or(0) > 0 {
        out.push(json!({"id": "unflagAll", "label": crate::words::w("unflagAll"), "icon": "flag.slash"}));
    }

    // The Portfolios list follows the saved portfolios: its rows are edited in their panel.
    if portfolios {
        out.push(json!({"id": "editPortfolio", "label": "Edit Portfolio…", "icon": "portfolio"}));
        return Value::Array(out);
    }

    let items = contract_items(sym);
    if !items.is_empty() {
        out.push(json!({"id": "contract", "label": "Contract", "icon": "calendar", "items": items}));
    }

    // Where rows can't be dragged, they move one step at a time.
    if v["drag"].as_bool() != Some(true) {
        let tickers: Vec<&str> = rows.iter().copied().filter(|s| !is_header(s)).collect();
        let i = tickers.iter().position(|s| *s == sym);
        out.push(json!({"id": "moveUp", "label": "Move Up", "enabled": i.is_some_and(|i| i > 0)}));
        out.push(json!({"id": "moveDown", "label": "Move Down", "enabled": i.is_some_and(|i| i + 1 < tickers.len())}));
    }
    let sections: Vec<&str> = rows.iter().filter_map(|s| section(s)).collect();
    if !sections.is_empty() {
        let at = rows.iter().position(|s| *s == sym).and_then(|i| rows[..i].iter().rev().find(|s| is_header(s)).map(|s| &s[3..]));
        let mut items: Vec<Value> = sections
            .iter()
            .map(|s| json!({"id": format!("section:{s}"), "label": section_title(s), "enabled": at != Some(*s)}))
            .collect();
        items.push(sep());
        items.push(json!({"id": "section:", "label": crate::words::w("endOfList"), "enabled": at.is_some()}));
        out.push(json!({"id": "moveToSection", "label": "Move to Section", "icon": "section", "items": items}));
    }
    out.push(json!({"id": "addSectionAbove", "label": "Add Section Above…", "icon": "addSection"}));
    out.push(sep());
    out.push(json!({"id": "remove", "label": format!("Remove {}", crate::symbols::display(sym)), "icon": "trash", "destructive": true}));
    Value::Array(out)
}

/// The contracts a future can be switched to (futures.rs `contract_choices`): the front, next and third month, then the
/// dated ones, the symbol's own checked. Empty for anything else.
pub fn contract_items(sym: &str) -> Vec<Value> {
    let choices = crate::futures::contract_choices(sym, crate::names::now());
    let pick = |c: &crate::futures::ContractChoice| {
        let label = format!("{}{} ({})", c.label, c.detail.as_ref().map(|d| format!(" · {d}")).unwrap_or_default(), c.symbol);
        let mut it = choice(format!("contract:{}", c.symbol), label, c.current);
        it["symbol"] = json!(c.symbol);
        it
    };
    if choices.is_empty() {
        return vec![];
    }
    let (counted, dated): (Vec<_>, Vec<_>) = choices.iter().partition(|c| c.continuous);
    let mut items: Vec<Value> = counted.into_iter().map(pick).collect();
    if !dated.is_empty() {
        items.push(sep());
    }
    items.extend(dated.into_iter().map(pick));
    items
}

/// A watchlist section header's menu. `v`: `{"collapsed": bool}`.
pub fn section_header(v: &Value) -> Value {
    let folded = v["collapsed"].as_bool() == Some(true);
    json!([
        {"id": "toggle", "label": if folded { "Expand" } else { "Collapse" }, "icon": if folded { "expand" } else { "collapse" }},
        {"id": "rename", "label": "Rename…", "icon": "rename"},
        {"id": "addSection", "label": "Add Section…", "icon": "addSection"},
        {"separator": true},
        {"id": "removeSection", "label": "Remove Section (Keep Tickers)", "icon": "removeSection"},
        {"id": "deleteSection", "label": "Delete Section and Its Tickers", "icon": "trash", "destructive": true},
    ])
}

/// Deleting a watchlist asks first, on every platform.
fn delete_list(label: &str, name: &str, enabled: bool) -> Value {
    json!({"id": "deleteList", "label": label, "icon": "trash", "destructive": true, "enabled": enabled,
           "confirm": {"title": format!("Delete “{name}”?"), "message": "Its symbols are removed with it.", "button": "Delete"}})
}

/// The watchlists menu (the Mac's ellipsis menu beside the list's name, the phones' title or actions menu).
/// `v`: `{"lists": [{"id","name"}], "current": id, "choices": bool (list the watchlists to pick from: false where a
/// picker of their own shows them)}`.
pub fn watchlists(v: &Value) -> Value {
    let lists: Vec<&Value> = v["lists"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let cur = v["current"].as_str().unwrap_or("");
    let name = lists.iter().find(|l| l["id"] == cur).and_then(|l| l["name"].as_str()).unwrap_or("");
    let mut out = undo(v["undo"] == true, v["redo"] == true);
    // The Portfolios list follows the saved portfolios: it has no sections of its own.
    if cur != crate::watchlist::PORTFOLIOS_ID {
        out.push(json!({"id": "addSection", "label": "Add Section…", "icon": "addSection"}));
        out.push(sep());
    }
    if v["choices"].as_bool() == Some(true) {
        out.extend(lists.iter().map(|l| choice(format!("list:{}", l["id"].as_str().unwrap_or("")), l["name"].as_str().unwrap_or(""), l["id"] == cur)));
        out.push(sep());
    }
    out.push(json!({"id": "newList", "label": "New Watchlist…", "icon": "newList"}));
    out.push(json!({"id": "renameList", "label": "Rename Watchlist…", "icon": "rename"}));
    out.push(delete_list("Delete This Watchlist", name, lists.len() > 1));
    Value::Array(out)
}

/// A watchlist tab's menu (the strip of lists above the rows). `v`: `{"lists": [{"id","name"}], "id"}`.
pub fn list_tab(v: &Value) -> Value {
    let lists: Vec<&Value> = v["lists"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let id = v["id"].as_str().unwrap_or("");
    let i = lists.iter().position(|l| l["id"] == id);
    let name = i.and_then(|i| lists[i]["name"].as_str()).unwrap_or("");
    json!([
        {"id": "moveLeft", "label": "Move Left", "enabled": i.is_some_and(|i| i > 0)},
        {"id": "moveRight", "label": "Move Right", "enabled": i.is_some_and(|i| i + 1 < lists.len())},
        {"separator": true},
        {"id": "renameList", "label": "Rename…", "icon": "rename"},
        delete_list("Delete", name, lists.len() > 1),
    ])
}

/// The Layouts menu (the Mac's and the desktops' toolbar button, the phones' overflow menu).
/// `v`: `{"layouts": [{"id","name"}] (layouts.rs `menu`, the built-in Default first), "current": id, "modified": bool
/// (the chart differs from the saved layout), "includeSymbol": bool}`. "save" on the built-in layout names a new one
/// ("saveAs"), as the Mac does.
pub fn layouts(v: &Value) -> Value {
    let cur = v["current"].as_str().unwrap_or(crate::layouts::DEFAULT_LAYOUT_ID);
    let built_in = cur == crate::layouts::DEFAULT_LAYOUT_ID;
    let ls: Vec<&Value> = v["layouts"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let name = ls.iter().find(|l| l["id"] == cur).and_then(|l| l["name"].as_str()).unwrap_or("");
    let mut out: Vec<Value> = ls
        .iter()
        .map(|l| choice(format!("layout:{}", l["id"].as_str().unwrap_or("")), l["name"].as_str().unwrap_or(""), l["id"] == cur))
        .collect();
    out.push(sep());
    out.push(json!({"id": if built_in { "saveAs" } else { "save" }, "label": "Save Layout", "icon": "save"}));
    out.push(json!({"id": "saveAs", "label": "Save As…", "icon": "saveAs", "name": crate::layouts::copy_name(cur, name)}));
    out.push(json!({"id": "rename", "label": "Rename…", "icon": "rename", "enabled": !built_in}));
    out.push(json!({"id": "revert", "label": "Revert Changes", "icon": "revert", "enabled": v["modified"].as_bool() == Some(true)}));
    out.push(json!({"id": "delete", "label": if built_in { "Delete".to_string() } else { format!("Delete “{name}”") }, "icon": "trash",
                    "destructive": true, "enabled": !built_in,
                    "confirm": {"title": format!("Delete “{name}”?"), "message": "The layout is removed; your charts stay as they are.", "button": "Delete"}}));
    out.push(sep());
    out.push(json!({"id": "includeSymbol", "label": "Include Symbol and Compares", "checked": v["includeSymbol"].as_bool() == Some(true)}));
    Value::Array(out)
}

/// The chart type menu (the Mac's toolbar control, the desktops' and phones' type menus): every type, the current
/// one checked, then Style Settings…. `v`: `{"type": saved name, "note": what `chart_type_button` says, if anything}`.
pub fn chart_type(v: &Value) -> Value {
    let cur = v["type"].as_str().unwrap_or("Candles");
    let note = v["note"].as_str().map(|n| json!({"id": "", "label": n, "enabled": false}));
    let mut out: Vec<Value> = note
        .into_iter()
        .chain(crate::theme::ChartType::ALL.iter().map(|t| {
            let mut it = choice(format!("type:{}", t.name()), t.label(), t.name() == cur);
            it["icon"] = json!(format!("chartType:{}", t.name()));
            it
        }))
        .collect();
    out.push(sep());
    out.push(item("style", "Style Settings…"));
    Value::Array(out)
}

/// The chart type button: the type, its menu, what it says on hover, and the note while a series that only has closing
/// prices (`close_only`) is drawn as a line whatever the type.
pub fn chart_type_button(ty: crate::theme::ChartType, close_only: bool) -> Value {
    let note = (close_only && !ty.uses_line()).then_some("Line (Close-Only Data)");
    let tip = match note {
        Some(_) => "This series only has closing prices, so it's drawn as a line. Your chart type is unchanged.".into(),
        None => format!("Chart Type: {}", ty.label()),
    };
    json!({"type": ty.name(), "tip": tip, "note": note, "items": chart_type(&json!({"type": ty.name()}))})
}

/// A window's or tab's title: what its active chart shows ("NVDA · D"), or the app's name.
pub fn window_title(symbol: &str, interval: &str) -> String {
    if symbol.is_empty() {
        return "Chartizer".into();
    }
    format!("{} · {interval}", crate::symbols::display(symbol))
}

/// The panels a chart opens, in the toolbars' order: `applies` (lib.rs `panels_for` its symbol) greys out Financials
/// and Options and hides the futures curve ("shown") where they don't apply. "label" is short, for a button; "title" is
/// the window's name, for a menu. "onChart": it is about the chart's symbol itself (the phone's buttons over the chart).
pub fn panels(applies: &Value) -> Value {
    use crate::words::w;
    json!([("financials", "financials", "financials", "financialsHelp"), ("options", "options", "options", "optionsHelp"),
           ("portfolios", "portfolio", "portfolios", "portfoliosHelp"), ("screener", "screener", "screener", "screenerHelp"),
           ("curve", "curve", "futuresCurve", "curveHelp")]
        .iter()
        .map(|(id, label, title, tip)| {
            let on = applies[id] != false;
            json!({"id": id, "label": w(label), "title": w(title), "tip": crate::words::here(tip), "icon": if *id == "portfolios" { "portfolio" } else { id }, "enabled": on, "shown": *id != "curve" || on,
                   "onChart": if *id == "portfolios" { applies["portfolio"] == true } else { on && *id != "screener" }, "sheet": if *id == "portfolios" { "portfolio" } else { id }})
        })
        .collect::<Vec<_>>())
}

/// What a desktop's toolbar folds in a window too narrow for all of it, step by step; the first step that fits is the one to
/// show. Each names everything folded: "tight" (closer together), "labels" (Indicators and the panels are icons, the chart
/// type's note is gone), "layout" (the layout's name is an icon), "buttons" (the grid, the watchlist and the settings are in
/// a menu, `Window::more_menu`), "quoteExt" and "quoteMove" (the quote's extended hours, then its change), "timeframes" (the
/// starred ones, as many as don't fit). The Mac's own overflow takes the rest; elsewhere the panels go, by id, from the
/// last, then "chartType" and "timeframe" (the chart's own, which the picker names then).
pub fn toolbar_steps(mac: bool) -> Vec<Vec<String>> {
    let first = ["tight", "labels", "layout", "buttons", "quoteExt", "quoteMove"].map(String::from);
    let mut steps: Vec<Vec<String>> = (0..=first.len()).map(|n| first[..n].to_vec()).collect();
    // (Without the timeframes there may be room for the quote's change again.)
    steps.push([&first[..5], &["timeframes".into()]].concat());
    let mut all = [&first[..], &["timeframes".into()]].concat();
    steps.push(all.clone());
    let panels = panels(&Value::Null);
    let rest = panels.as_array().into_iter().flatten().rev().filter_map(|p| p["id"].as_str()).chain(["chartType", "timeframe"]);
    for id in rest.filter(|_| !mac) {
        all.push(id.into());
        steps.push(all.clone());
    }
    steps
}

/// The Linux app's main menu, and what Windows' Layouts menu has after the layouts (the Mac's menu bar): `panels`, those
/// that fit the chart; `more`, what a narrow toolbar has no button for (`Window::more_menu`); another window; undo; the
/// settings and the keys.
pub fn main(platform: &str, panels: &Value, more: Vec<Value>, can_undo: bool, can_redo: bool) -> Value {
    use crate::words::w;
    let keyed = |id: &str, word: &str| json!({"id": id, "label": w(word), "keys": crate::shortcuts::text(id)});
    let windows = [keyed("newWindow", "newWindow"), keyed("newTab", "newTab"), sep()];
    if platform == "windows" {
        return json!([vec![sep()], windows.to_vec(), vec![keyed("shortcuts", "keyboardShortcuts")]].concat());
    }
    let shown = panels.as_array().into_iter().flatten().filter(|p| p["shown"] == true);
    let mut m: Vec<Value> = shown.map(|p| json!({"id": p["id"], "label": p["title"], "enabled": p["enabled"], "keys": crate::shortcuts::text(p["id"].as_str().unwrap_or(""))})).collect();
    m.push(sep());
    m.extend(more);
    m.push(sep());
    m.extend(windows);
    let mut steps = undo(true, true);
    (steps[0]["enabled"], steps[1]["enabled"]) = (json!(can_undo), json!(can_redo));
    m.extend(steps);
    m.extend([keyed("settings", "settings"), keyed("shortcuts", "keyboardShortcuts")]);
    Value::Array(m)
}

/// The phone chart grid presets: name, groups (charts per row), and whether only a wide screen (a tablet) offers it.
const PHONE_GRIDS: [(&str, &[usize], bool); 6] = [
    ("1 Chart", &[1], false),
    ("2 Stacked", &[1, 1], false),
    ("3 Stacked", &[1, 1, 1], false),
    ("4 (2 × 2)", &[2, 2], false),
    ("2 Side by Side", &[2], true),
    ("6 (3 × 2)", &[2, 2, 2], true),
];

/// The phones' chart menu (the iPhone's chart menu button, Android's overflow): what the Mac's toolbar holds, in one
/// list, then the chart's own menu. `v`: `{"type": saved chart type, "grid": {"groups": [..], "wide": bool, "sync":
/// {"symbol","interval","crosshair","time"} (several charts)}, "layout": {"name", "modified"}, "layouts": the `layouts`
/// menu's input, "note": the chart type button's, "panels": {"options","financials","curve"} (lib.rs `panels_for`),
/// "inverted": bool, "undo", "redo" (as `chart`), "chart": the items of `chart`, "platform": "ios" | "android"}`: what
/// the phone shows elsewhere, as a toolbar button or a chip, is left out.
pub fn phone_chart(v: &Value) -> Value {
    let omit: &[&str] = match v["platform"].as_str() {
        Some("ios") => &["options", "curve", "financials"],
        Some("android") => &["indicators", "chartType", "invert"],
        _ => &[],
    };
    let mut out = undo(v["undo"] == true, v["redo"] == true);
    let mut push = |it: Value| {
        if it["separator"] == true || !omit.contains(&it["id"].as_str().unwrap_or("")) {
            out.push(it);
        }
    };
    push(json!({"id": "indicators", "label": "Indicators", "icon": "indicators"}));
    let ty = v["type"].as_str().unwrap_or("Candles");
    let label = crate::theme::ChartType::from_name(ty).map(|t| t.label()).unwrap_or(ty);
    push(json!({"id": "chartType", "label": format!("Chart Type: {label}"), "icon": format!("chartType:{ty}"), "items": chart_type(v)}));
    let groups: Vec<u64> = v["grid"]["groups"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_else(|| vec![1]);
    let n: u64 = groups.iter().sum();
    let wide = v["grid"]["wide"].as_bool() == Some(true);
    let mut grid: Vec<Value> = PHONE_GRIDS
        .iter()
        .filter(|(_, _, w)| !w || wide)
        .map(|(name, g, _)| {
            let id = g.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            choice(format!("grid:{id}"), *name, g.iter().map(|x| *x as u64).eq(groups.iter().copied()))
        })
        .collect();
    if n > 1 {
        grid.push(sep());
        grid.extend(grid_sync(&v["grid"]["sync"]).as_array().cloned().unwrap_or_default());
    }
    push(json!({"id": "charts", "label": if n > 1 { format!("Charts: {n}") } else { "Charts".into() }, "icon": "charts", "items": grid}));
    let lname = v["layout"]["name"].as_str().unwrap_or("Default");
    let changed = if v["layout"]["modified"].as_bool() == Some(true) { " (Changed)" } else { "" };
    push(json!({"id": "layouts", "label": format!("Layout: {lname}{changed}"), "icon": "layouts", "items": layouts(&v["layouts"])}));
    push(sep());
    push(json!({"id": "compare", "label": "Compare With…", "icon": "compare"}));
    push(json!({"id": "portfolios", "label": "Portfolios", "icon": "portfolio"}));
    push(json!({"id": "screener", "label": "Screener", "icon": "screener"}));
    push(sep());
    push(json!({"id": "options", "label": "Options", "icon": "options", "enabled": v["panels"]["options"].as_bool() != Some(false)}));
    if v["panels"]["curve"].as_bool() == Some(true) {
        push(json!({"id": "curve", "label": "Futures Curve", "icon": "curve"}));
    }
    push(json!({"id": "financials", "label": "Financials", "icon": "financials", "enabled": v["panels"]["financials"].as_bool() != Some(false)}));
    push(sep());
    push(json!({"id": "reload", "label": crate::words::w("reload"), "icon": "reload"}));
    push(json!({"id": "invert", "label": "Invert", "checked": v["inverted"].as_bool() == Some(true)}));
    push(sep());
    v["chart"].as_array().into_iter().flatten().for_each(|i| push(i.clone()));
    // No separator first, last or twice in a row (what an omitted group leaves).
    let mut tidy: Vec<Value> = vec![];
    for it in out {
        if it["separator"] == true && tidy.last().is_none_or(|l| l["separator"] == true) {
            continue;
        }
        tidy.push(it);
    }
    if tidy.last().is_some_and(|l| l["separator"] == true) {
        tidy.pop();
    }
    Value::Array(tidy)
}

/// "Add One Source as Its Own Watchlist Row", in every source menu whenever the symbol has more than one source:
/// `rows` (label, symbol), each "addRow:<symbol>", enabled unless the open list is the portfolios list (`v["listId"]`)
/// or has it already (`v["inList"]`).
fn source_rows(rows: &[(String, String)], v: &Value) -> Vec<Value> {
    let in_list = list_of(v);
    let can_add = v["listId"].as_str().is_some_and(|id| !id.eq_ignore_ascii_case(crate::watchlist::PORTFOLIOS_ID));
    if rows.len() < 2 {
        return vec![];
    }
    let items: Vec<Value> = rows
        .iter()
        .map(|(l, s)| json!({"id": format!("addRow:{s}"), "label": l, "enabled": can_add && !in_list.contains(&s.as_str())}))
        .collect();
    vec![sep(), json!({"id": "addRow", "label": "Add One Source as Its Own Watchlist Row", "items": items})]
}

fn list_of(v: &Value) -> Vec<&str> {
    v["inList"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default()
}

/// A crypto symbol's Data Source menu: the default (the symbol's own exchange, older history from the one that goes
/// back furthest), then each exchange's spot market and perpetual in sections, then the sources as rows. `v`:
/// `{"menu": chartizer_data's feed_menu ({"default","current","spot":[{symbol,label}],"perp":[..]}), "listId": the
/// open list's id, "inList": [its symbols]}`. "feed:" picks the default, "feed:<market symbol>" a market.
pub fn crypto_feed(v: &Value) -> Value {
    let m = &v["menu"];
    let current = m["current"].as_str();
    let def = m["default"].as_str().unwrap_or("first exchange that lists it");
    let mut out = vec![choice("feed:".into(), format!("Default: {def}, Longest History"), current.is_none())];
    let mut rows = vec![];
    for (key, title) in [("spot", "Spot"), ("perp", "Perpetual Futures")] {
        let items: Vec<Value> = m[key]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| {
                let (sym, label) = (p["symbol"].as_str().unwrap_or(""), p["label"].as_str().unwrap_or(""));
                rows.push((label.to_string(), sym.to_string()));
                choice(format!("feed:{sym}"), label, current == Some(sym))
            })
            .collect();
        if !items.is_empty() {
            out.push(json!({"section": title, "items": items}));
        }
    }
    out.extend(source_rows(&rows, v));
    Value::Array(out)
}

/// An index or commodity name's source menu: Automatic, each source with its freshness, then the sources as rows.
/// `v`: `{"info": chartizer_data's index::info ({"choice","automatic_source","feeds":[{feed,source,freshness,row}]}),
/// "listId", "inList"}`. "indexFeed:<feed>" picks one ("automatic" too).
pub fn index_feed(v: &Value) -> Value {
    let i = &v["info"];
    let on = i["choice"].as_str().unwrap_or("automatic");
    let automatic = format!("Automatic: {}", i["automatic_source"].as_str().unwrap_or(""));
    let mut out = vec![choice("indexFeed:automatic".into(), automatic, on == "automatic"), sep()];
    let mut rows = vec![];
    for f in i["feeds"].as_array().into_iter().flatten() {
        let (feed, source) = (f["feed"].as_str().unwrap_or(""), f["source"].as_str().unwrap_or(""));
        out.push(choice(format!("indexFeed:{feed}"), f["freshness"].as_str().filter(|x| !x.is_empty()).map_or(source.to_string(), |x| format!("{source} · {x}")), on == feed));
        if let Some(r) = f["row"].as_str().filter(|r| !r.is_empty()) {
            rows.push((source.to_string(), r.to_string()));
        }
    }
    out.extend(source_rows(&rows, v));
    Value::Array(out)
}

/// The title over what the charts of a window follow from each other (the desktops' grid menu).
pub const GRID_SYNC_TITLE: &str = "Sync Between Charts";

/// What the charts of a window follow from each other, as toggles ("sync:<key>", checked): `v` is the window's sync
/// (`{"symbol","interval","crosshair","time"}`). Every app's grid menu shows these.
pub fn grid_sync(v: &Value) -> Value {
    let on = |k: &str| v[k].as_bool() == Some(true);
    json!([
        {"id": "sync:symbol", "label": "Same Symbol", "checked": on("symbol"), "help": "On: changing the symbol changes every chart. Off: it changes only the active chart."},
        {"id": "sync:interval", "label": "Same Timeframe", "checked": on("interval"), "help": "On: changing the timeframe changes every chart. Off: it changes only the active chart."},
        {"id": "sync:crosshair", "label": "Crosshair", "checked": on("crosshair"), "help": "The other charts show a line at the time under the pointer."},
        {"id": "sync:time", "label": "Time Range", "checked": on("time"), "help": "Scrolling or zooming one chart shows the same dates on the others."},
    ])
}

/// The four visual-order moves with their labels, front first.
const LAYER_MOVES: [(&str, &str); 4] = [("front", "Bring to Front"), ("forward", "Bring Forward"), ("backward", "Send Backward"), ("back", "Send to Back")];

/// A layer's moves ("layer:<move>:<key>", the ones it can't make disabled), with Reset Order when the order is custom.
fn layer_moves(key: &str, moves: &Value, custom: bool) -> Vec<Value> {
    let mut out: Vec<Value> = LAYER_MOVES
        .iter()
        .map(|(m, label)| json!({"id": format!("layer:{m}:{key}"), "label": label, "enabled": moves[*m] == true}))
        .collect();
    if custom {
        out.push(sep());
        out.push(item("layerReset", "Reset Order"));
    }
    out
}

/// The chart's menu (right-click on the desktops; on the phones, long-press or the overflow menu, at the crosshair).
/// `v`: `{"drawing": bool (a drawing is
/// selected), "target": layer key under the pointer ("price" when none, "drawings" with a drawing selected),
/// "layers": the session's "layers" answer or null (pointer off the price chart), "remove": {"key","title"} | null
/// (the series under the pointer), "anchor": {"time","label"} | null (the bar under the pointer on the price chart),
/// "panes": {"above","below"} (indicator panes around the price chart), "compares": bool, "undo", "redo": whether there
/// is a change to undo or redo (for an app without another menu for them; none: neither item)}`.
pub fn chart(v: &Value) -> Value {
    let mut top = undo(v["undo"] == true, v["redo"] == true);
    if v["drawing"] == true {
        top.push(json!({"id": "deleteDrawing", "label": "Delete Drawing", "icon": "trash", "destructive": true}));
    }
    let target = v["target"].as_str().unwrap_or("price");
    top.extend(order_items(target, &v["layers"]));
    if let Some(key) = v["remove"]["key"].as_str() {
        top.push(json!({"id": format!("remove:{key}"), "label": format!("Remove {}", v["remove"]["title"].as_str().unwrap_or(key)), "icon": "trash", "destructive": true}));
    }
    let mut rest = vec![item("resetView", "Reset Chart View")];
    if let Some(t) = v["anchor"]["time"].as_f64() {
        rest.push(item(&format!("anchorVwap:{}", t as i64), format!("Anchor VWAP Here ({})", v["anchor"]["label"].as_str().unwrap_or(""))));
    }
    let (above, below) = (v["panes"]["above"].as_u64().unwrap_or(0), v["panes"]["below"].as_u64().unwrap_or(0));
    if above + below > 0 {
        rest.push(json!({"id": "priceUp", "label": "Move Price Chart Up", "enabled": above > 0}));
        rest.push(json!({"id": "priceDown", "label": "Move Price Chart Down", "enabled": below > 0}));
    }
    if v["compares"] == true {
        rest.push(item("clearCompares", "Remove All Compares"));
    }
    if top.last().is_some_and(|i| i["separator"] != true) {
        top.push(sep());
    }
    top.extend(rest);
    Value::Array(top)
}

/// A saved screen's menu in the screener's list, or a portfolio's: `first` runs or charts it.
pub fn saved_item(first: (&str, &str), edit: bool, own: bool) -> Value {
    let more = |id: &str, key: &str| item(id, crate::words::w(key));
    let mut m = vec![item(first.0, first.1)];
    if edit {
        m.push(more("edit", "edit"));
    }
    m.push(item("duplicate", if edit { crate::words::w("duplicate").to_string() } else { format!("{}…", crate::words::w("duplicate")) }));
    if own {
        if !edit {
            m.push(more("rename", "renameMore"));
        }
        m.push(sep());
        m.push(json!({"id": "delete", "label": crate::words::w("deleteMore"), "icon": "trash", "destructive": true}));
    }
    Value::Array(m)
}

/// What can be done with the open screen or portfolio, each a menu item run through its desk's `menu` op; a button shows
/// one of them where it is wanted most. `save`: its word and whether there is something to save; `own`: it is saved among
/// the person's; `reset`: there are saved ones to give up.
pub fn open_item(save: (&str, bool), changed: bool, own: bool, rename: bool, reset: bool) -> Value {
    let it = |id: &str, word: &str, icon: &str| json!({"id": id, "label": crate::words::w(word), "icon": icon});
    let mut m = vec![it("save", save.0, "save")];
    m[0]["enabled"] = json!(save.1);
    if changed {
        m.push(it("revert", "revert", "revert"));
    }
    m.push(it("duplicate", if rename { "screener.duplicate" } else { "duplicate" }, "duplicate"));
    if own {
        if rename {
            m.push(it("rename", "renameMore", "rename"));
        }
        m.push(it("delete", "deleteMore", "trash"));
    }
    if reset {
        m.push(sep());
        m.push(it("reset", "resetToDefaultsMore", "reset"));
    }
    for i in m.iter_mut().filter(|i| i["id"] == "delete" || i["id"] == "reset") {
        i["destructive"] = json!(true);
    }
    Value::Array(m)
}

/// Undo and Redo with a line after them, while there is something to undo or redo.
pub fn undo(can_undo: bool, can_redo: bool) -> Vec<Value> {
    if !can_undo && !can_redo {
        return vec![];
    }
    let it = |id: &str, on: bool| json!({"id": id, "label": crate::words::w(id), "icon": id, "enabled": on, "keys": crate::shortcuts::text(id)});
    vec![it("undo", can_undo), it("redo", can_redo), sep()]
}

/// The visual-order submenus for `key` (Visual Order: <it>, Arrange All with `key` marked), when it is drawn on the
/// price chart (in `layers`, the session's "layers" answer).
fn order_items(key: &str, layers: &Value) -> Vec<Value> {
    let items: Vec<&Value> = layers["items"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let custom = layers["custom"] == true;
    let Some(t) = items.iter().find(|i| i["key"] == key) else { return vec![] };
    let title = t["title"].as_str().unwrap_or("");
    let mut all: Vec<Value> = items
        .iter()
        .map(|i| {
            let k = i["key"].as_str().unwrap_or("");
            let mark = if k == key { "✓ " } else { "" };
            json!({"id": format!("arrange:{k}"), "label": format!("{mark}{}", i["title"].as_str().unwrap_or(k)), "items": layer_moves(k, &i["moves"], false)})
        })
        .collect();
    if custom {
        all.push(sep());
        all.push(item("layerReset", "Reset Order"));
    }
    vec![
        json!({"id": "visualOrder", "label": format!("Visual Order: {title}"), "icon": "layers", "items": layer_moves(key, &t["moves"], custom)}),
        json!({"id": "arrange", "label": crate::words::w("arrangeAll"), "items": all}),
    ]
}

/// Arrange All as a page (Android's; elsewhere the chart menu's submenu), of the session's "layers" answer: {"title","rows":
/// [{"title","moves": [{"id","label","icon": "front" | "forward" | "backward" | "back","enabled"}]}],"reset": {"id","label"} |
/// null}. The ids are `run_menu`'s.
pub fn arrange_page(layers: &Value) -> Value {
    let rows: Vec<Value> = layers["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|i| {
            let mut moves = layer_moves(i["key"].as_str().unwrap_or(""), &i["moves"], false);
            for (m, icon) in moves.iter_mut().zip(crate::layers::MOVES) {
                m["icon"] = json!(icon);
            }
            json!({"title": i["title"], "moves": moves})
        })
        .collect();
    json!({"title": crate::words::w("arrangeAll"), "rows": rows, "reset": (layers["custom"] == true).then(|| item("layerReset", "Reset Order"))})
}

/// A legend line's menu (right-click on the desktops, long-press on the iPhone; Android's selection bar).
/// `v`: `{"key": "st:<id>" | "ma" | "volume" | "cmp:<symbol>", "hidden": bool, "short": the
/// indicator's short name, "pane": {"up","down"} | null (an indicator in a pane of its own), "layers": the session's
/// "layers" answer}`.
pub fn legend(v: &Value) -> Value {
    let key = v["key"].as_str().unwrap_or("");
    let mut out = vec![];
    if v["pane"].is_object() {
        out.push(json!({"id": "paneUp", "label": "Move Pane Up", "enabled": v["pane"]["up"] == true}));
        out.push(json!({"id": "paneDown", "label": "Move Pane Down", "enabled": v["pane"]["down"] == true}));
        out.push(sep());
    }
    if key.starts_with("st:") || key == "ma" {
        out.push(item("settings", "Settings…"));
    }
    out.push(item("toggleHidden", if v["hidden"] == true { "Show" } else { "Hide" }));
    out.extend(order_items(key, &v["layers"]));
    let what = match key {
        k if k.starts_with("st:") => v["short"].as_str().unwrap_or("").to_string(),
        k => crate::layers::title(k, &[]),
    };
    out.push(json!({"id": format!("remove:{key}"), "label": format!("Remove {what}"), "icon": "trash", "destructive": true}));
    Value::Array(out)
}

/// The buttons a legend line shows under the pointer (the desktops), with the legend menu's ids: hide or show, a pane's
/// moves, settings, remove. `v`: `key`, `editable`, `hidden` and `pane` as `legend` takes them. `icon`: eye, eye.slash,
/// up, down, gear, remove; each shell draws its own system's.
pub fn legend_buttons(v: &Value) -> Value {
    let key = v["key"].as_str().unwrap_or("");
    let editable = v["editable"].as_bool() != Some(false);
    let b = |id: &str, icon: &str, tip: &str| json!({"id": id, "icon": icon, "tip": tip});
    let mut out = vec![if v["hidden"] == true { b("toggleHidden", "eye.slash", "Show") } else { b("toggleHidden", "eye", "Hide") }];
    if editable && v["pane"]["up"] == true {
        out.push(b("paneUp", "up", "Move Pane Up"));
    }
    if editable && v["pane"]["down"] == true {
        out.push(b("paneDown", "down", "Move Pane Down"));
    }
    if key.starts_with("st:") || key == "ma" {
        out.push(b("settings", "gear", "Settings"));
    }
    if editable {
        out.push(b(&format!("remove:{key}"), "remove", "Remove"));
    }
    Value::Array(out)
}

/// The indicator picker's rows, filtered by `v["query"]`: the moving averages' editor while
/// they're on, then sections "Moving Averages, Volume and Events" (each switched on or off: "builtin:<key>"), "On the
/// Price Chart" and "Below the Chart" (each adds one more: "study:<name>", "added" once one is on). A row runs its "id"
/// with its "key", as a legend line's menu does. `v`: query, studies (the kind names on the chart), builtins (the keys on: ma,
/// volume, events), maCount. The phones list what's on the chart in a first section, "On the Chart", from onChart [{id, title,
/// overlay}]: a row with a "key" opens those settings, a swipe runs "remove", and a built-in shows below only to add back.
/// The line under the Mac's picker naming what's on the chart, or None.
pub fn indicator_picker_footer(v: &Value) -> Option<String> {
    let titles: Vec<&str> = v["onChart"].as_array()?.iter().filter_map(|s| s["title"].as_str()).collect();
    (!titles.is_empty()).then(|| format!("On the Chart: {}", titles.join(", ")))
}

pub fn indicator_picker(v: &Value) -> Value {
    use crate::indicators::StudyKind;
    let q = v["query"].as_str().unwrap_or("").trim().to_lowercase();
    let on = |k: &str| v["builtins"].as_array().is_some_and(|a| a.iter().any(|x| x == k));
    let phone = matches!(crate::platform(v), "ios" | "android");
    let touch = if phone { "Tap" } else { "Click" };
    let mut out = vec![];
    if q.is_empty() && phone {
        let mut items: Vec<Value> = v["onChart"].as_array().into_iter().flatten()
            .map(|s| {
                let key = format!("st:{}", s["id"].as_str().unwrap_or(""));
                json!({"id": "settings", "key": key, "label": s["title"], "detail": if s["overlay"] == true { "Price Chart" } else { "Pane" }, "remove": format!("remove:{key}")})
            })
            .collect();
        if on("ma") {
            items.push(json!({"id": "settings", "key": "ma", "label": "Moving Averages", "detail": v["maCount"].as_i64().unwrap_or(0).to_string(), "remove": "remove:ma"}));
        }
        if on("volume") {
            items.push(json!({"label": "Volume", "detail": "Price Chart", "remove": "remove:volume"}));
        }
        if on("events") {
            items.push(json!({"label": "Earnings & Dividends", "detail": "Bubbles", "remove": "remove:events"}));
        }
        if !items.is_empty() {
            out.push(json!({"section": "On the Chart", "items": items}));
        }
    }
    if q.is_empty() && on("ma") && !phone {
        out.push(json!({"id": "settings", "key": "ma", "label": "Moving Averages…", "detail": format!("{} on Chart", v["maCount"].as_i64().unwrap_or(0))}));
    }
    let builtins: Vec<Value> = [("ma", "Moving Averages", "MA"), ("volume", "Volume", "Vol"), ("events", "Earnings & Dividends", "Events")]
        .into_iter()
        .filter(|(_, n, sh)| q.is_empty() || n.to_lowercase().contains(&q) || sh.to_lowercase().contains(&q))
        // The averages' editor row above stands for them while they're on; the iPhone lists those on the chart itself.
        .filter(|(k, _, _)| !(on(k) && (phone || (*k == "ma" && q.is_empty()))))
        .map(|(k, n, sh)| json!({"id": format!("builtin:{k}"), "label": n, "checked": on(k),
                                 "detail": if on(k) { format!("Added · {touch} to Remove") } else { sh.to_string() }}))
        .collect();
    if !builtins.is_empty() {
        out.push(json!({"section": "Moving Averages, Volume and Events", "items": builtins}));
    }
    let added = |k: StudyKind| v["studies"].as_array().map_or(0, |a| a.iter().filter(|x| x.as_str() == Some(k.name())).count());
    for (title, overlay) in [("On the Price Chart", true), ("Below the Chart", false)] {
        let items: Vec<Value> = StudyKind::ALL
            .iter()
            .copied()
            .filter(|k| k.overlay() == overlay)
            .filter(|k| q.is_empty() || k.name().to_lowercase().contains(&q) || k.short().to_lowercase().contains(&q) || k.keywords().contains(q.as_str()))
            .map(|k| {
                let n = added(k);
                let detail = match n {
                    0 if k.short() == k.name() => String::new(),
                    0 => k.short().to_string(),
                    1 => "Added".to_string(),
                    n => format!("{n} Added"),
                };
                json!({"id": format!("study:{}", k.name()), "label": k.name(), "detail": detail, "added": n})
            })
            .collect();
        if !items.is_empty() {
            out.push(json!({"section": title, "items": items}));
        }
    }
    Value::Array(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(m: &Value) -> Vec<String> {
        m.as_array().unwrap().iter().map(|i| if i["separator"] == true { "-".into() } else { i["id"].as_str().unwrap().into() }).collect()
    }

    #[test]
    fn a_toolbar_folds_a_little_more_each_step() {
        let (mac, other) = (toolbar_steps(true), toolbar_steps(false));
        assert!(mac[0].is_empty() && other.starts_with(&mac));
        assert_eq!(other.last().unwrap().iter().rev().take(3).collect::<Vec<_>>(), ["timeframe", "chartType", "financials"]);
        // Only the quote's change comes back, once the timeframes gave up their room.
        for s in other.windows(2) {
            let back: Vec<_> = s[0].iter().filter(|f| !s[1].contains(f)).collect();
            assert!(back.is_empty() || (back == ["quoteMove"] && s[1].last().unwrap() == "timeframes"), "{s:?}");
        }
    }

    #[test]
    fn row_menu_items_and_order() {
        let flags = crate::flags::view("{}");
        let list = json!({"id": "x", "symbols": ["###INDICES", "SPY", "QQQ", "###STOCKS", "AAPL"]});
        let m = row(&json!({"symbol": "QQQ", "list": list, "drag": true, "flags": flags}));
        assert_eq!(ids(&m), ["compare", "flag", "moveToSection", "addSectionAbove", "-", "remove"]);
        let secs = &m[2]["items"];
        assert_eq!(secs[0], json!({"id": "section:INDICES", "label": "Indices", "enabled": false}));
        assert_eq!(secs[1]["label"], "Stocks");
        assert_eq!(secs[3]["id"], "section:");
        assert_eq!(m[5]["label"], "Remove QQQ");
        // No drag: Move Up / Move Down, the last row can't go further down.
        let m = row(&json!({"symbol": "AAPL", "list": list, "drag": false, "flags": flags}));
        assert_eq!(ids(&m)[2..4], ["moveUp", "moveDown"]);
        assert_eq!(m[3]["enabled"], false);
    }

    #[test]
    fn watchlists_and_tab_menus() {
        let lists = json!([{"id": "a", "name": "Main"}, {"id": "b", "name": "Crypto"}]);
        let m = watchlists(&json!({"lists": lists, "current": "a", "choices": true}));
        assert_eq!(ids(&m), ["addSection", "-", "list:a", "list:b", "-", "newList", "renameList", "deleteList"]);
        assert_eq!(m[2]["checked"], true);
        assert_eq!(m[7]["confirm"]["title"], "Delete “Main”?");
        let one = watchlists(&json!({"lists": [{"id": "a", "name": "Main"}], "current": "a"}));
        assert_eq!(ids(&one), ["addSection", "-", "newList", "renameList", "deleteList"]);
        assert_eq!(one[4]["enabled"], false);
        let t = list_tab(&json!({"lists": lists, "id": "b"}));
        assert_eq!(ids(&t), ["moveLeft", "moveRight", "-", "renameList", "deleteList"]);
        assert_eq!((t[0]["enabled"].clone(), t[1]["enabled"].clone()), (json!(true), json!(false)));
    }

    #[test]
    fn chart_menu() {
        let layers = json!({"items": [
            {"key": "drawings", "title": "Drawings", "moves": {"front": false, "forward": false, "backward": true, "back": true}},
            {"key": "price", "title": "Price", "moves": {"front": true, "forward": true, "backward": true, "back": true}},
        ], "custom": true});
        let m = chart(&json!({"target": "price", "layers": layers, "remove": {"key": "volume", "title": "Volume"},
            "anchor": {"time": 1.5e9, "label": "Fri, Jul 14, 17"}, "panes": {"above": 0, "below": 1}, "compares": true}));
        assert_eq!(ids(&m), ["visualOrder", "arrange", "remove:volume", "-", "resetView", "anchorVwap:1500000000", "priceUp", "priceDown", "clearCompares"]);
        assert_eq!(m[0]["label"], "Visual Order: Price");
        assert_eq!(ids(&m[0]["items"]), ["layer:front:price", "layer:forward:price", "layer:backward:price", "layer:back:price", "-", "layerReset"]);
        assert_eq!(m[1]["items"][1]["label"], "✓ Price");
        assert_eq!(m[1]["items"][0]["items"][0]["enabled"], false);
        assert_eq!(m[2]["label"], "Remove Volume");
        assert_eq!(m[5]["label"], "Anchor VWAP Here (Fri, Jul 14, 17)");
        assert_eq!((m[6]["enabled"].clone(), m[7]["enabled"].clone()), (json!(false), json!(true)));
        // A drawing selected.
        let d = chart(&json!({"drawing": true, "target": "drawings", "layers": layers}));
        assert_eq!(ids(&d)[..3], ["deleteDrawing", "visualOrder", "arrange"]);
    }

    #[test]
    fn phone_chart_menu() {
        let d = crate::layouts::DEFAULT_LAYOUT_ID;
        let v = json!({"type": "Line", "grid": {"groups": [1, 1], "sync": {"symbol": true}}, "layout": {"name": "Default", "modified": true},
                       "layouts": {"layouts": [{"id": d, "name": "Default"}], "current": d}, "panels": {"options": false, "curve": false, "financials": true},
                       "inverted": false, "platform": "android", "chart": [{"id": "resetView"}]});
        let m = phone_chart(&v);
        let ids: Vec<&str> = m.as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap_or("-")).collect();
        assert_eq!(ids, ["charts", "layouts", "-", "compare", "portfolios", "screener", "-", "options", "financials", "-", "reload", "-", "resetView"]);
        assert_eq!(m[0]["label"], "Charts: 2");
        let grid = m[0]["items"].as_array().unwrap();
        assert_eq!(grid.len(), 4 + 1 + 4);
        assert_eq!(grid[1]["checked"], true);
        assert_eq!(grid[5]["id"], "sync:symbol");
        assert_eq!(grid[5]["checked"], true);
        assert_eq!(m[1]["label"], "Layout: Default (Changed)");
        assert_eq!(m[7]["enabled"], false);
        let all = phone_chart(&json!({"type": "Hollow candles", "grid": {"wide": true}}));
        assert_eq!(all[1]["label"], "Chart Type: Hollow Candles");
        assert_eq!(all[2]["label"], "Charts");
        assert_eq!(all[2]["items"].as_array().unwrap().len(), 6);
    }

    #[test]
    fn source_menus() {
        let menu = json!({"default": "Coinbase · BTC/USD · spot", "current": "KRAKEN:BTCUSD",
            "spot": [{"symbol": "COINBASE:BTCUSD", "label": "Coinbase · BTC/USD · spot"}, {"symbol": "KRAKEN:BTCUSD", "label": "Kraken · BTC/USD · spot"}],
            "perp": [{"symbol": "HYPERLIQUID:BTCUSD.P", "label": "Hyperliquid · BTC/USD · perp"}]});
        let m = crypto_feed(&json!({"menu": menu, "listId": "L1", "inList": ["KRAKEN:BTCUSD"]}));
        assert_eq!(m[0]["label"], "Default: Coinbase · BTC/USD · spot, Longest History");
        assert_eq!(m[0]["checked"], false);
        assert_eq!(m[1]["section"], "Spot");
        assert_eq!(m[1]["items"][1]["checked"], true);
        assert_eq!(m[2]["section"], "Perpetual Futures");
        assert_eq!(m[4]["label"], "Add One Source as Its Own Watchlist Row");
        assert_eq!(m[4]["items"][1]["enabled"], false);
        assert_eq!(m[4]["items"][2]["id"], "addRow:HYPERLIQUID:BTCUSD.P");
        let info = json!({"choice": "automatic", "automatic_source": "Hyperliquid perp", "feeds": [
            {"feed": "perp", "source": "Hyperliquid perp", "freshness": "live", "row": "HL:NAS100"},
            {"feed": "cash", "source": "Nasdaq 100 index", "freshness": "15 min delayed", "row": "^NDX"}]});
        let i = index_feed(&json!({"info": info, "listId": crate::watchlist::PORTFOLIOS_ID}));
        assert_eq!(i[0]["label"], "Automatic: Hyperliquid perp");
        assert_eq!(i[3]["label"], "Nasdaq 100 index · 15 min delayed");
        assert_eq!(i[5]["items"][0]["enabled"], false);
    }

    #[test]
    fn chart_type_menu() {
        let m = chart_type(&json!({"type": "Hollow candles"}));
        let a = m.as_array().unwrap();
        assert_eq!(a.len(), crate::theme::ChartType::ALL.len() + 2);
        let hollow = a.iter().find(|i| i["id"] == "type:Hollow candles").unwrap();
        assert_eq!(hollow["label"], "Hollow Candles");
        assert_eq!(hollow["checked"], true);
        assert_eq!(a.iter().filter(|i| i["checked"] == true).count(), 1);
        assert_eq!(a.last().unwrap()["id"], "style");
    }

    #[test]
    fn the_main_menu() {
        let m = main("linux", &panels(&json!({"curve": false, "options": false})), vec![json!({"id": "watchlist"})], true, false);
        assert_eq!(ids(&m), ["financials", "options", "portfolios", "screener", "-", "watchlist", "-", "newWindow", "newTab", "-", "undo", "redo", "-", "settings", "shortcuts"]);
        assert_eq!((&m[0]["enabled"], &m[1]["enabled"]), (&json!(true), &json!(false)));
        let redo = m.as_array().unwrap().iter().find(|i| i["id"] == "redo").unwrap();
        assert_eq!(redo["enabled"], false);
        assert_eq!(ids(&main("windows", &Value::Null, vec![], true, true)), ["-", "newWindow", "newTab", "-", "shortcuts"]);
    }

    #[test]
    fn what_the_open_one_offers() {
        assert_eq!(ids(&open_item(("save", false), false, false, true, false)), ["save", "duplicate"]);
        let m = open_item(("save", true), true, true, true, true);
        assert_eq!(ids(&m), ["save", "revert", "duplicate", "rename", "delete", "-", "reset"]);
        assert_eq!((&m[0]["enabled"], &m[4]["destructive"]), (&json!(true), &json!(true)));
    }

    #[test]
    fn layouts_menu() {
        let d = crate::layouts::DEFAULT_LAYOUT_ID;
        let ls = json!([{"id": d, "name": "Default"}, {"id": "a", "name": "Swing"}]);
        let m = layouts(&json!({"layouts": ls, "current": d, "modified": false, "includeSymbol": true}));
        let ids: Vec<&str> = m.as_array().unwrap().iter().filter_map(|i| i["id"].as_str()).collect();
        assert_eq!(ids, [&format!("layout:{d}") as &str, "layout:a", "saveAs", "saveAs", "rename", "revert", "delete", "includeSymbol"]);
        assert_eq!(m[0]["checked"], true);
        assert_eq!(m[3]["label"], "Save Layout");
        assert_eq!(m[5]["enabled"], false);
        assert_eq!(m[7]["enabled"], false);
        assert_eq!(m[9]["checked"], true);
        let m = layouts(&json!({"layouts": ls, "current": "a", "modified": true}));
        assert_eq!(m[3]["id"], "save");
        assert_eq!(m[6]["enabled"], true);
        assert_eq!(m[7]["label"], "Delete “Swing”");
        assert_eq!(m[7]["confirm"]["title"], "Delete “Swing”?");
    }

    #[test]
    fn legend_menu() {
        let layers = json!({"items": [{"key": "st:b", "title": "Bollinger Bands", "moves": {"front": false, "forward": false, "backward": true, "back": true}}], "custom": false});
        let bb = legend(&json!({"key": "st:b", "short": "BB", "layers": layers}));
        assert_eq!(ids(&bb), ["settings", "toggleHidden", "visualOrder", "arrange", "remove:st:b"]);
        assert_eq!(bb[4]["label"], "Remove BB");
        let rsi = legend(&json!({"key": "st:r", "short": "RSI", "hidden": true, "pane": {"up": true, "down": false}, "layers": layers}));
        assert_eq!(ids(&rsi), ["paneUp", "paneDown", "-", "settings", "toggleHidden", "remove:st:r"]);
        assert_eq!(rsi[4]["label"], "Show");
        assert_eq!(rsi[1]["enabled"], false);
        assert_eq!(ids(&legend(&json!({"key": "cmp:MSFT"}))), ["toggleHidden", "remove:cmp:MSFT"]);
        assert_eq!(legend(&json!({"key": "ma"}))[2]["label"], "Remove Moving Averages");
    }

    #[test]
    fn section_header_menu() {
        let m = section_header(&json!({"name": "STOCKS", "collapsed": true}));
        assert_eq!(ids(&m), ["toggle", "rename", "addSection", "-", "removeSection", "deleteSection"]);
        assert_eq!(m[0]["label"], "Expand");
        assert_eq!(section_header(&json!({"name": "STOCKS"}))[0]["label"], "Collapse");
    }

    #[test]
    fn flags_portfolios_and_contracts() {
        let f = crate::flags::edit("{}", &json!({"op": "set", "symbol": "SPY", "color": "red"})).unwrap();
        let flags = crate::flags::view(&f);
        let m = row(&json!({"symbol": "SPY", "list": {"id": "x", "symbols": ["SPY"]}, "drag": true, "flags": flags}));
        assert_eq!(ids(&m)[..4], ["compare", "flag", "unflag", "unflagAll"]);
        assert!(m[1]["items"].as_array().unwrap().iter().any(|c| c["id"] == "flag:red" && c["checked"] == true));
        let p = row(&json!({"symbol": "PF:X", "list": {"id": crate::watchlist::PORTFOLIOS_ID, "symbols": ["PF:X"]}, "flags": flags}));
        assert_eq!(ids(&p).last().unwrap(), "editPortfolio");
        let gc = row(&json!({"symbol": "GC1!", "list": {"id": "x", "symbols": ["GC1!"]}, "drag": true, "flags": flags}));
        let c = gc.as_array().unwrap().iter().find(|i| i["id"] == "contract").unwrap();
        assert_eq!(c["items"][0]["checked"], true);
        assert!(c["items"][0]["label"].as_str().unwrap().ends_with("(GC1!)"));
    }

    #[test]
    fn indicator_picker_rows() {
        let all = indicator_picker(&json!({"builtins": ["ma", "volume"], "maCount": 1, "studies": ["RSI", "RSI"]}));
        assert_eq!(all[0]["label"], "Moving Averages…");
        assert_eq!(all[0]["detail"], "1 on Chart");
        let b = &all[1]["items"];
        assert_eq!(b.as_array().unwrap().len(), 2);
        assert_eq!(b[0]["detail"], "Added · Click to Remove");
        assert_eq!(b[1]["id"], "builtin:events");
        let below = all.as_array().unwrap().iter().find(|s| s["section"] == "Below the Chart").unwrap();
        assert!(below["items"].as_array().unwrap().iter().any(|i| i["label"] == "RSI" && i["detail"] == "2 Added"));
        let phone = indicator_picker(&json!({"builtins": ["ma", "volume", "events"], "platform": "ios", "onChart": [{"id": "x", "title": "RSI 14", "overlay": false}]}));
        assert_eq!(phone[0]["section"], "On the Chart");
        assert_eq!(phone[0]["items"][0]["detail"], "Pane");
        assert_eq!(phone[0]["items"][3]["detail"], "Bubbles");
        assert_ne!(phone[1]["section"], "Moving Averages, Volume and Events");
        let q = indicator_picker(&json!({"query": "vol"}));
        assert_eq!(q[0]["items"][0]["label"], "Volume");
    }
}
