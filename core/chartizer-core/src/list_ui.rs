//! The watchlist panel and symbol search, the same on every app: what the panel shows, the menus around a list, what
//! each menu item does, and what a search result offers. The shells draw these with their own controls.

use crate::menus::{contract_items, section_title};
use crate::watchlist::{self, is_collapsed, section, Watchlist, WatchlistFile};
use crate::words::{named, w};
use serde_json::{json, Value};

/// The lists a call is about, watchlists.json's text: "file", or "lists" beside a file of the call's own.
pub fn lists_of(v: &Value) -> WatchlistFile {
    let none = WatchlistFile { version: watchlist::FILE_VERSION, watchlists: vec![], selected_list_id: None };
    v["lists"].as_str().or(v["file"].as_str()).and_then(WatchlistFile::parse).unwrap_or(none)
}

/// The list the panel shows.
pub fn shown(f: &WatchlistFile) -> Option<&Watchlist> {
    f.watchlists.get(f.current_index())
}

/// The panel: the shown list's `id`, `name` and `readOnly` (the Portfolios list: its rows don't move), every list's
/// name for the tabs (`lists`), the `rows` that show (watchlist.rs `shown_rows`, each header with its `title` as an
/// edit prompt starts with it, each ticker with its `display` and its `flag`'s color), how many entries there are
/// (`count`), where a new symbol can go (`places`: the sections, then the end, each the `id` of the item that adds it
/// there), what its + does (`add`: a menu item's `id` and `label`) and what an empty list says (`emptyTitle`,
/// `emptyText`). `prefs`: prefs.json's text (what is folded, the flags).
pub fn view(f: &WatchlistFile, prefs: &str, platform: &str) -> Value {
    let Some(l) = shown(f) else { return json!({"rows": [], "lists": [], "places": []}) };
    let mut rows = watchlist::shown_rows(&l.symbols, &l.id, &folded(prefs));
    let flags = crate::flags::view(prefs)["flags"].take();
    for r in rows.as_array_mut().into_iter().flatten() {
        match r["section"].as_str().map(section_title) {
            Some(t) => r["title"] = json!(t),
            None => {
                let sym = r["symbol"].as_str().unwrap_or("").to_string();
                r["display"] = json!(crate::symbols::display(&sym));
                r["flag"] = flags[sym.to_uppercase()]["hex"].clone();
            }
        }
    }
    let place = |s: &str, label: String| json!({"id": format!("add:{}|{s}", l.id), "label": label});
    let mut places: Vec<Value> = l.sections().iter().map(|s| place(s, named("inNamed", &section_title(s)))).collect();
    places.push(place("", w("atTheEnd").into()));
    let (add, label) = if l.is_portfolios() { ("newPortfolio", "newPortfolioMore") } else { ("addSymbol", "addSymbolMore") };
    let empty = match platform {
        "ios" => "emptyListPhone",
        "android" => "emptyListAndroid",
        _ => "emptyList",
    };
    json!({
        "add": {"id": add, "label": w(label)}, "id": l.id, "name": l.name, "readOnly": l.is_portfolios(), "count": l.symbols.len(), "rows": rows, "places": places,
        "lists": f.watchlists.iter().map(|w| json!({"id": w.id, "name": w.name})).collect::<Vec<_>>(),
        "emptyTitle": w("noSymbolsYet"), "emptyText": named(empty, &l.name),
    })
}

/// The folded sections' saved keys.
fn folded(prefs: &str) -> Vec<String> {
    crate::texts(&crate::prefs::value(prefs, "watchlist.collapsed"))
}

/// The symbol the arrow keys go to from `symbol` in the shown list (headers and folded sections passed over): the next,
/// or the previous with `back`; None in an empty list.
fn step(f: &WatchlistFile, prefs: &str, symbol: &str, back: bool) -> Option<String> {
    let l = shown(f)?;
    let rows = watchlist::shown_rows(&l.symbols, &l.id, &folded(prefs));
    let syms: Vec<&str> = rows.as_array()?.iter().filter(|r| !r["section"].is_string()).filter_map(|r| r["symbol"].as_str()).collect();
    let at = syms.iter().position(|s| *s == symbol);
    let to = match (at, back) {
        (Some(i), true) => i.saturating_sub(1),
        (Some(i), false) => (i + 1).min(syms.len().saturating_sub(1)),
        (None, _) => 0,
    };
    syms.get(to).map(|s| s.to_string())
}

/// The watchlist's menus (menus.rs), by `menu`: "row" (`symbol`), "section" (`section`),
/// "lists" (the watchlists menu; on Android it carries `undo` and `redo`), "tab" (`list`), "area" (the panel's empty
/// part), "add" (a search result's +, `symbol`: `add_menu`), "contract" (a future's other contracts, `symbol`; the ids
/// are symbols). `prefs`: prefs.json's text (the flags, what is folded). Answers `{"items"}`; what an item does: `run`.
pub fn menu(f: &WatchlistFile, v: &Value) -> Value {
    let sym = v["symbol"].as_str().unwrap_or("");
    let (prefs, platform) = (v["prefs"].as_str().unwrap_or(""), crate::platform(v));
    if v["menu"] == "contract" {
        // The chart's: each item is the symbol it charts.
        let mut items = contract_items(sym);
        for i in items.iter_mut().filter(|i| i["symbol"].is_string()) {
            i["id"] = i["symbol"].clone();
        }
        return json!({"items": items});
    }
    let Some(l) = shown(f) else { return json!({"items": []}) };
    let names = json!(f.watchlists.iter().map(|w| json!({"id": w.id, "name": w.name})).collect::<Vec<_>>());
    let items = match v["menu"].as_str().unwrap_or("") {
        "row" => crate::menus::row(&json!({
            "symbol": sym, "list": {"id": l.id, "symbols": l.symbols},
            // (Android's rows aren't dragged; a phone's menu opens the chart too.)
            "drag": platform != "android", "open": matches!(platform, "ios" | "android"), "flags": crate::flags::view(prefs),
        })),
        "section" => {
            let folded = is_collapsed(&l.id, v["section"].as_str().unwrap_or(""), &folded(prefs));
            crate::menus::section_header(&json!({"collapsed": folded}))
        }
        "lists" => crate::menus::watchlists(&json!({"lists": names, "current": l.id, "choices": platform != "ios", "undo": v["undo"], "redo": v["redo"]})),
        "tab" => crate::menus::list_tab(&json!({"lists": names, "id": v["list"]})),
        "area" => area_menu(f),
        "add" => add_menu(f, sym),
        // A search result's own menu (right click, long press).
        "hit" => hit_menu(),
        // A screener match's: the same, and where it can be added.
        "match" => {
            let mut m = hit_menu();
            let add = add_menu(f, sym);
            if let (Some(m), Some(add)) = (m.as_array_mut(), add.as_array().filter(|a| !a.is_empty())) {
                m.push(json!({"separator": true}));
                m.extend(add.iter().cloned());
            }
            m
        }
        _ => json!([]),
    };
    json!({"items": items})
}

fn hit_menu() -> Value {
    json!([{"id": "open", "label": w("openChart"), "icon": "chart"}, {"id": "compare", "label": w("compareWithChart"), "icon": "compare"}])
}

/// The menu of the panel's empty area (right-click on the desktops).
fn area_menu(f: &WatchlistFile) -> Value {
    if shown(f).is_some_and(Watchlist::is_portfolios) {
        return json!([{"id": "newPortfolio", "label": w("newPortfolioMore")}]);
    }
    json!([
        {"id": "addSymbol", "label": w("addSymbolMore")},
        {"id": "addSection", "label": w("addSectionMore")},
        {"separator": true},
        {"id": "newList", "label": w("newWatchlistMore")},
        {"id": "renameList", "label": w("renameListMore")},
    ])
}

/// The + of a search result: the shown list's sections and end, then the other lists with theirs. (Where the shown list
/// has the symbol already, the result has a check instead: `search_view`'s "inList", with "addTip" its tooltip either way.)
fn add_menu(f: &WatchlistFile, symbol: &str) -> Value {
    let sym = watchlist::normalize(symbol);
    let cur = shown(f);
    if cur.is_some_and(|l| l.has(&sym)) {
        return json!([]);
    }
    let places = |l: &Watchlist, end: &str| -> Vec<Value> {
        let id = |s: &str| format!("add:{}|{s}", l.id);
        let mut v: Vec<Value> = l.sections().iter().map(|s| json!({"id": id(s), "label": section_title(s)})).collect();
        v.push(json!({"id": id(""), "label": end}));
        v
    };
    let mut items = vec![];
    if let Some(l) = cur.filter(|l| !l.is_portfolios()) {
        items.push(json!({"section": named("addToNamed", &l.name), "items": places(l, w(if l.sections().is_empty() { "add" } else { "endOfList" }))}));
    }
    let others: Vec<Value> = f
        .watchlists
        .iter()
        .filter(|l| Some(&l.id) != cur.map(|c| &c.id) && !l.is_portfolios())
        .map(|l| match l.sections().is_empty() {
            true => json!({"id": format!("add:{}|", l.id), "label": l.name, "enabled": !l.has(&sym)}),
            false => json!({"id": format!("list:{}", l.id), "label": l.name, "enabled": !l.has(&sym), "items": places(l, w("endOfList"))}),
        })
        .collect();
    if !others.is_empty() {
        items.push(json!({"id": "others", "label": w("otherWatchlist"), "items": others}));
    }
    json!(items)
}

/// What a menu item of the watchlist does, or a key or a drag on it. `v`: `{"id": the item, "symbol"?: the row's (or the
/// search result's), "section"?: the header's, "list"?: the menu's list (without one the shown list), "charted"?: the
/// chart's symbol}`. The keys are the shortcuts' ids ("previousSymbol", "nextSymbol", "flag", "removeRow") on the picked row
/// `symbol`, without one on the charted symbol where the list has it. Dragged rows: "moveRows" (`from`: the places of the
/// dragged ones among those that show, `to`: that of the row they were dropped before, or how many show); a dragged list's
/// tab: "moveList" (`list`, `to`).
///
/// The answer holds what to do, any of: `edit` (a list edit), `ask` (`{"title","name","placeholder"}`: ask for a name
/// first and put it in `edit.name`), `flag` (a flags.rs edit), `toggle` (the section to fold or unfold), `compare`,
/// `problem` (why nothing is done; what it came from stays open), `done` (the search it came from closes), `show` (the
/// symbol the chart changes to), `row` (the row a key went to), `open` (the same, and go to the chart), `panel`
/// ("search", "portfolio" (`new`: on a new one, which the core sees to), "flagColors"), `close` (it shows on the chart:
/// a panel over it closes).
pub fn run(f: &WatchlistFile, v: &Value) -> Value {
    let id = v["id"].as_str().unwrap_or("");
    let (head, arg) = id.split_once(':').unwrap_or((id, ""));
    let (sym, sec, prefs) = (&v["symbol"], &v["section"], v["prefs"].as_str().unwrap_or(""));
    let Some(l) = v["list"].as_str().and_then(|id| f.watchlists.iter().find(|l| l.id.eq_ignore_ascii_case(id))).or(shown(f)) else { return json!({}) };
    let list = json!(l.id);
    let ask = |title: &str, name: Value, placeholder: &str, edit: Value| json!({"ask": {"title": w(title), "name": name, "placeholder": w(placeholder)}, "edit": edit});
    let part = |s: &str| if s.is_empty() { Value::Null } else { json!(s) };
    let picked = || Some(if sym.is_string() { sym } else { &v["charted"] }).filter(|s| s.as_str().is_some_and(|s| l.symbols.iter().any(|x| x == s)));
    match head {
        "previousSymbol" | "nextSymbol" => match step(f, prefs, sym.as_str().or(v["charted"].as_str()).unwrap_or(""), head == "previousSymbol") {
            Some(to) => json!({"show": to, "row": to}),
            None => json!({}),
        },
        "flag" if arg.is_empty() => picked().map_or(json!({}), |s| json!({"flag": {"op": "toggle", "symbol": s}})),
        "removeRow" => picked().map_or(json!({}), |s| json!({"edit": {"op": "remove", "symbol": s}})),
        "moveRows" => {
            let rows = watchlist::shown_rows(&l.symbols, &l.id, &folded(prefs));
            let place = |k: &Value| k.as_u64().and_then(|k| rows[k as usize]["index"].as_u64());
            let from: Vec<u64> = v["from"].as_array().into_iter().flatten().filter_map(place).collect();
            json!({"edit": {"op": "move", "from": from, "to": place(&v["to"]).unwrap_or(l.symbols.len() as u64)}})
        }
        "moveList" => {
            let now = f.watchlists.iter().position(|x| x.id == l.id).unwrap_or(0) as i64;
            json!({"edit": {"op": "moveList", "id": list, "by": v["to"].as_i64().unwrap_or(now).clamp(0, f.watchlists.len() as i64 - 1) - now}})
        }
        "open" => json!({"open": sym, "close": true, "done": true}),
        "compare" => json!({"compare": sym, "close": true, "done": true}),
        "flag" => json!({"flag": {"op": "set", "symbol": sym, "color": arg}}),
        "unflag" => json!({"flag": {"op": "clear", "symbol": sym}}),
        "unflagAll" => json!({"flag": {"op": "clearAll"}}),
        "flagColors" => json!({"panel": "flagColors"}),
        "editPortfolio" => json!({"panel": "portfolio", "show": sym}),
        "newPortfolio" => json!({"panel": "portfolio", "new": true}),
        "addSymbol" => json!({"panel": "search"}),
        // The row changes in place; the chart follows when it shows that row.
        "contract" if sym == arg => json!({}),
        "contract" => {
            let mut out = json!({"edit": {"op": "replace", "symbol": sym, "with": arg}});
            if v["charted"] == *sym {
                out["show"] = json!(arg);
            }
            out
        }
        "section" => json!({"edit": {"op": "moveToSection", "symbol": sym, "section": part(arg)}}),
        "moveUp" | "moveDown" => json!({"edit": {"op": "moveStep", "symbol": sym, "by": if head == "moveUp" { -1 } else { 1 }}}),
        "addSectionAbove" => ask("newSection", json!(""), "sectionName", json!({"op": "addSection", "before": sym})),
        "remove" => json!({"edit": {"op": "remove", "symbol": sym}}),
        "toggle" => json!({"toggle": sec}),
        "rename" => ask("renameSection", json!(section_title(sec.as_str().unwrap_or(""))), "sectionName", json!({"op": "renameSection", "old": sec})),
        "addSection" => ask("newSection", json!(""), "sectionName", json!({"op": "addSection"})),
        "removeSection" | "deleteSection" => json!({"edit": {"op": head, "name": sec}}),
        "list" => json!({"edit": {"op": "select", "id": arg}}),
        "newList" => ask("newWatchlist", json!(""), "watchlistName", json!({"op": "newList", "id": watchlist::new_id()})),
        "renameList" => ask("renameWatchlist", json!(l.name), "watchlistName", json!({"op": "renameList", "id": list})),
        "deleteList" => json!({"edit": {"op": "deleteList", "id": list}}),
        "moveLeft" | "moveRight" => json!({"edit": {"op": "moveList", "id": list, "by": if head == "moveLeft" { -1 } else { 1 }}}),
        // A search result's +: into the shown list ("add" alone: at its end), which opens it too, or into another.
        "add" => {
            let (to, sec) = arg.split_once('|').unwrap_or((arg, ""));
            let to = if to.is_empty() { &l.id } else { to };
            let there = f.watchlists.iter().find(|l| l.id == to).filter(|l| l.has(&watchlist::normalize(sym.as_str().unwrap_or(""))));
            if let Some(l) = there {
                return json!({"problem": named("alreadyIn", &l.name)});
            }
            if f.watchlists.iter().any(|l| l.id == to && l.is_portfolios()) {
                return json!({"problem": w("notIntoPortfolios")});
            }
            let mut out = json!({"edit": {"op": "add", "symbol": sym, "section": part(sec), "list": part(to)}, "done": true});
            if shown(f).is_some_and(|c| c.id == to) {
                out["show"] = json!(watchlist::normalize(sym.as_str().unwrap_or("")));
            }
            out
        }
        _ => json!({}),
    }
}

// MARK: - Symbol search

/// What a search shows for `hits` (chartizer_data::search on `q`): {"hits","searching","note": the one line with the rows,
/// "formula": {"symbol","label"} of a typed formula, or null}. `v`: the lists (`lists_of`), `q`, `online` (these are the
/// final results), `down` (why there are none, when a source couldn't be asked), `field` ("panel": a panel's symbol
/// switcher, which shows the list before typing; "form": a form's field; without it the search of the chart), `compare`
/// (opened to pick a compare), `platform`.
pub fn search_view(hits: &[crate::search::SearchHit], f: &WatchlistFile, v: &Value) -> Value {
    let q = v["q"].as_str().unwrap_or("").trim();
    let cur = shown(f);
    let mut rows: Vec<Value> = hits.iter().map(|h| h.to_json()).collect();
    let listed = v["field"] == "panel" && q.is_empty();
    if let Some(l) = cur.filter(|_| listed) {
        let now = crate::names::now();
        rows = l
            .symbols
            .iter()
            .filter(|s| section(s).is_none())
            .map(|s| json!({"symbol": s, "display": crate::symbols::display(s), "name": crate::names::describe(s, now).map(|d| d.0).unwrap_or_default(), "exchange": "", "kind": ""}))
            .collect();
    }
    for r in &mut rows {
        let s = r["symbol"].as_str().unwrap_or("").to_string();
        let both: Vec<&str> = [r["exchange"].as_str(), r["kind"].as_str()].into_iter().flatten().filter(|t| !t.is_empty()).collect();
        let place = both.join(" · ");
        // The flag it starts with apart, for a system without flags among its emoji.
        r["flag"] = json!(crate::exchanges::flag_code(&place));
        r["place"] = json!(if r["flag"].is_null() { &place } else { place.split_once(' ').map_or("", |p| p.1) });
        r["where"] = json!(place);
        let inside: Vec<&str> = f.watchlists.iter().filter(|l| l.has(&s)).map(|l| l.name.as_str()).collect();
        let there = cur.filter(|l| l.has(&s));
        r["inList"] = json!(there.is_some());
        r["addTip"] = json!(there.map_or_else(|| w("addToTheWatchlist").to_string(), |l| named("alreadyIn", &l.name)));
        r["lists"] = json!(if inside.is_empty() { String::new() } else { named("inYourWatchlists", &inside.join(", ")) });
    }
    let formula = crate::expr::Expr::parse(&crate::search::typed(q)).is_some();
    let note = match (rows.is_empty(), v["online"] == true) {
        // What a formula is, the list's name, or how the search stands.
        _ if formula => w("formulaHint"),
        _ if listed => cur.map_or("", |l| &l.name),
        _ if q.is_empty() => "",
        (false, _) if v["field"].is_string() => "",
        (_, false) => w("searching"),
        (true, true) => v["down"].as_str().unwrap_or(w("noMatches")),
        _ => match crate::platform(v) {
            "ios" | "android" => "",
            "mac" if v["compare"] == true => w("searchKeysCompare"),
            "mac" => w("searchKeysMac"),
            _ => w("searchKeys"),
        },
    };
    json!({
        "hits": rows, "searching": !q.is_empty() && v["online"] != true, "note": note,
        "formula": formula.then(|| json!({"symbol": crate::search::typed(q), "label": named("chartFormula", &q.to_uppercase())})),
    })
}

/// The symbol Enter opens for the typed text `q`: the formula typed, else the picked row (`picked`, when the list has
/// caught up with the typing), else the text's own first match, else the text as a symbol. None for no text and no row.
pub fn search_choice(q: &str, picked: Option<&str>, first: impl FnOnce() -> Option<String>) -> Option<String> {
    let t = crate::search::typed(q);
    if !t.is_empty() && crate::expr::Expr::parse(&t).is_some() {
        return Some(t);
    }
    picked.map(String::from).or_else(|| if t.is_empty() { None } else { first() }).or(Some(t)).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "AAAAAAAA-2222-4333-8444-555555555555";
    const B: &str = "BBBBBBBB-2222-4333-8444-555555555555";
    const C: &str = "CCCCCCCC-2222-4333-8444-555555555555";

    fn file() -> WatchlistFile {
        lists_of(&json!({"file": json!({"version": 2, "selectedListID": B, "watchlists": [
            {"id": A, "name": "Tech", "symbols": ["AAPL"]},
            {"id": B, "name": "Mine", "symbols": ["SPY", "###US STOCKS", "MSFT", "NVDA"]},
            {"id": C, "name": "Deep", "symbols": ["###RATES", "US10Y"]}]}).to_string()}))
    }

    #[test]
    fn panel() {
        let v = view(&file(), &json!({"watchlist.collapsed": [format!("{B}|US STOCKS")], "watchlist.flags": {"SPY": "red"}}).to_string(), "linux");
        assert_eq!((&v["name"], &v["count"], &v["readOnly"]), (&json!("Mine"), &json!(4), &json!(false)));
        assert_eq!(v["rows"].as_array().unwrap().len(), 2);
        assert_eq!((&v["rows"][0]["flag"], &v["rows"][1]["title"]), (&json!("#F23645"), &json!("Us Stocks")));
        assert_eq!(v["places"], json!([{"id": format!("add:{B}|US STOCKS"), "label": "In Us Stocks"}, {"id": format!("add:{B}|"), "label": "At the End"}]));
        assert!(v["emptyText"].as_str().unwrap().contains("Mine"));
    }

    #[test]
    fn adding_a_search_result() {
        let mut f = file();
        assert_eq!(add_menu(&f, "msft"), json!([]));
        let m = add_menu(&f, "aapl");
        assert_eq!(m[0]["section"], "Add to Mine");
        assert_eq!(m[0]["items"][0]["id"], format!("add:{B}|US STOCKS"));
        // Tech has it already; Deep offers its section.
        assert_eq!(m[1]["items"][0]["enabled"], false);
        assert_eq!(m[1]["items"][1]["items"][0]["id"], format!("add:{C}|RATES"));
        let a = run(&f, &json!({"id": format!("add:{B}|US STOCKS"), "symbol": "aapl"}));
        assert_eq!(a["show"], "AAPL");
        assert!(f.apply(&a["edit"]));
        assert_eq!(f.current().symbols[4], "AAPL");
        assert_eq!(run(&f, &json!({"id": "add", "symbol": "aapl"})), json!({"problem": "Already in Mine"}));
        assert_eq!(menu(&f, &json!({"menu": "match", "symbol": "TLT"}))["items"][3]["section"], "Add to Mine");
        let a = run(&f, &json!({"id": format!("add:{C}|"), "symbol": "TLT"}));
        assert!(a["show"].is_null() && f.apply(&a["edit"]));
        assert_eq!(f.watchlists[2].symbols.last().unwrap(), "TLT");
    }

    #[test]
    fn row_items() {
        let mut f = file();
        assert!(f.apply(&run(&f.clone(), &json!({"id": "moveUp", "symbol": "MSFT"}))["edit"]));
        assert_eq!(f.current().symbols, ["MSFT", "SPY", "###US STOCKS", "NVDA"]);
        assert!(f.apply(&run(&f.clone(), &json!({"id": "moveDown", "symbol": "SPY"}))["edit"]));
        assert_eq!(f.current().symbols, ["MSFT", "###US STOCKS", "NVDA", "SPY"]);
        assert!(!f.apply(&run(&f.clone(), &json!({"id": "moveDown", "symbol": "SPY"}))["edit"]));
        let c = run(&f, &json!({"id": "contract:GC2!", "symbol": "GC1!", "charted": "GC1!"}));
        assert_eq!((&c["show"], &c["edit"]["with"]), (&json!("GC2!"), &json!("GC2!")));
        assert!(run(&f, &json!({"id": "contract:GC2!", "symbol": "GC1!", "charted": "SPY"}))["show"].is_null());
        let r = run(&f, &json!({"id": "rename", "section": "US STOCKS"}));
        assert_eq!(r["ask"]["name"], "Us Stocks");
        let mut e = r["edit"].clone();
        e["name"] = json!("Big");
        assert!(f.apply(&e));
        assert_eq!(f.current().symbols[1], "###BIG");
    }

    #[test]
    fn keys_and_drags() {
        let mut f = file();
        let folded = json!({"watchlist.collapsed": [format!("{B}|US STOCKS")]}).to_string();
        let ask = |f: &WatchlistFile, mut v: Value| {
            v["prefs"] = json!(folded);
            run(f, &v)
        };
        // Folded rows are passed over; without a picked row the chart's symbol, where the list has it.
        assert_eq!(ask(&f, json!({"id": "nextSymbol", "charted": "SPY"}))["row"], "SPY");
        assert_eq!(run(&f, &json!({"id": "nextSymbol", "charted": "SPY"}))["show"], "MSFT");
        assert_eq!(ask(&f, json!({"id": "flag", "charted": "SPY"}))["flag"]["op"], "toggle");
        assert_eq!((ask(&f, json!({"id": "flag", "charted": "AAPL"})), ask(&f, json!({"id": "removeRow", "symbol": "AAPL"}))), (json!({}), json!({})));
        // SPY dropped below the folded section goes behind its rows.
        assert!(f.apply(&ask(&f, json!({"id": "moveRows", "from": [0], "to": 2}))["edit"]));
        assert_eq!(f.current().symbols, ["###US STOCKS", "MSFT", "NVDA", "SPY"]);
        assert!(f.apply(&ask(&f, json!({"id": "moveList", "list": C, "to": 0}))["edit"]));
        assert_eq!((f.watchlists[0].name.as_str(), f.current().name.as_str()), ("Deep", "Mine"));
    }

    #[test]
    fn searching() {
        let hit = |s: &str| crate::search::SearchHit { symbol: s.into(), name: String::new(), exchange: "NYSE".into(), kind: "stock".into() };
        let v = search_view(&[hit("AAPL"), hit("MSFT")], &file(), &json!({"q": "a", "online": true, "platform": "linux"}));
        assert_eq!((&v["hits"][1]["inList"], &v["hits"][0]["where"]), (&json!(true), &json!("NYSE · stock")));
        assert_eq!(v["hits"][0]["lists"], "In your watchlists: Tech");
        assert_eq!((&v["note"], &v["hits"][0]["flag"], &v["hits"][0]["place"]), (&json!(w("searchKeys")), &Value::Null, &json!("NYSE · stock")));
        let mut tokyo = hit("7203.T");
        tokyo.exchange = "🇯🇵 Tokyo".into();
        let v = search_view(&[tokyo], &file(), &json!({"q": "7203", "online": true, "field": "form"}));
        assert_eq!((&v["note"], &v["hits"][0]["flag"], &v["hits"][0]["place"]), (&json!(""), &json!("jp"), &json!("Tokyo · stock")));
        assert_eq!(menu(&file(), &json!({"menu": "contract", "symbol": "GC1!"}))["items"][1]["id"], "GC2!");
        let v = search_view(&[], &file(), &json!({"q": "", "field": "panel"}));
        assert_eq!((&v["note"], v["hits"].as_array().unwrap().len()), (&json!("Mine"), 3));
        assert_eq!(search_choice("aapl / msft", Some("QQQ"), || None).unwrap(), "AAPL/MSFT");
        assert_eq!(search_choice("app", Some("AAPL"), || None).unwrap(), "AAPL");
        assert_eq!(search_choice("app", None, || Some("APP".into())).unwrap(), "APP");
        assert_eq!(search_choice("zz z", None, || None).unwrap(), "ZZZ");
        assert_eq!(search_choice(" ", None, || None), None);
    }
}
