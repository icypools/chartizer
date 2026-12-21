//! Menus every platform shows, defined once: which items, in what order, their labels, when they show and whether
//! they're enabled or checked. The shells draw them natively (SwiftUI menus, GTK popovers, WinUI flyouts, Compose
//! dropdowns) and run an item by its `id`.
//!
//! An item is `{"id","label"}` with optional `"enabled": false`, `"checked": true`, `"swatch": "#RRGGBB"` (a color
//! dot), `"icon"` (a name the shells map to their own symbol: chart, compare, flag, flag.slash, portfolio, calendar, section, addSection,
//! removeSection, rename, expand, collapse, newList, trash), `"confirm": {"title","message","button"}` (ask first), `"destructive": true`
//! and `"items": [...]` (a submenu); `{"separator": true}` divides. Ids carry their argument after a colon
//! ("flag:red", "contract:GC2!", "section:STOCKS", "section:" for the end of the list).

use crate::watchlist::{is_header, section};
use serde_json::{json, Value};

fn item(id: &str, label: impl Into<String>) -> Value {
    json!({"id": id, "label": label.into()})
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
    out.push(json!({"id": "compare", "label": "Compare with Current Chart", "icon": "compare"}));

    // Flag: the colors (the current one checked), "Flag Colors…"; Unflag and Unflag All beside it when they apply.
    let flags = &v["flags"];
    let cur = flags["flags"][sym]["color"].as_str();
    let mut colors: Vec<Value> = flags["colors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let id = c["id"].as_str().unwrap_or("");
            json!({"id": format!("flag:{id}"), "label": c["name"], "swatch": c["hex"], "checked": cur == Some(id)})
        })
        .collect();
    colors.push(sep());
    colors.push(item("flagColors", "Flag Colors…"));
    out.push(json!({"id": "flag", "label": "Flag", "icon": "flag", "items": colors}));
    if cur.is_some() {
        out.push(json!({"id": "unflag", "label": "Unflag", "icon": "flag.slash"}));
    }
    if flags["count"].as_u64().unwrap_or(0) > 0 {
        out.push(json!({"id": "unflagAll", "label": "Unflag All", "icon": "flag.slash"}));
    }

    // The Portfolios list follows the saved portfolios: its rows are edited in their panel.
    if portfolios {
        out.push(json!({"id": "editPortfolio", "label": "Edit Portfolio…", "icon": "portfolio"}));
        return Value::Array(out);
    }

    let choices = crate::futures::contract_choices(sym, crate::names::now());
    if !choices.is_empty() {
        let pick = |c: &crate::futures::ContractChoice| {
            let label = format!("{}{} ({})", c.label, c.detail.as_ref().map(|d| format!(" · {d}")).unwrap_or_default(), c.symbol);
            json!({"id": format!("contract:{}", c.symbol), "label": label, "checked": c.current})
        };
        let mut items: Vec<Value> = choices.iter().filter(|c| c.continuous).map(pick).collect();
        items.push(sep());
        items.extend(choices.iter().filter(|c| !c.continuous).map(pick));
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
        items.push(json!({"id": "section:", "label": "End of List", "enabled": at.is_some()}));
        out.push(json!({"id": "moveToSection", "label": "Move to Section", "icon": "section", "items": items}));
    }
    out.push(json!({"id": "addSectionAbove", "label": "Add Section Above…", "icon": "addSection"}));
    out.push(sep());
    out.push(json!({"id": "remove", "label": format!("Remove {}", crate::symbols::display(sym)), "icon": "trash", "destructive": true}));
    Value::Array(out)
}

/// A watchlist section header's menu. `v`: `{"name", "collapsed": bool}`.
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
    let mut out = vec![];
    // The Portfolios list follows the saved portfolios: it has no sections of its own.
    if cur != crate::watchlist::PORTFOLIOS_ID {
        out.push(json!({"id": "addSection", "label": "Add Section…", "icon": "addSection"}));
        out.push(sep());
    }
    if v["choices"].as_bool() == Some(true) {
        out.extend(lists.iter().map(|l| json!({"id": format!("list:{}", l["id"].as_str().unwrap_or("")), "label": l["name"], "checked": l["id"] == cur})));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(m: &Value) -> Vec<String> {
        m.as_array().unwrap().iter().map(|i| if i["separator"] == true { "-".into() } else { i["id"].as_str().unwrap().into() }).collect()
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
}
