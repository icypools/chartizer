//! The watchlist commands, as the Mac runs them (Control.swift's watchlist runners): the lists and the shown one are
//! the shell's watchlists.json (`state.watchlists`), edited with the Store's own edits (`watchlist::Lists`, the
//! section edits of `Watchlist::swift_edit`) and handed back as `changes.watchlists`. They need no chart.

use super::*;
use chartizer_core::watchlist::{self as wl, Lists};

const NAMES: [&str; 23] = [
    "list_watchlists",
    "select_watchlist",
    "create_watchlist",
    "rename_watchlist",
    "delete_watchlist",
    "move_watchlist",
    "watchlist_add",
    "watchlist_remove",
    "watchlist_move_symbol",
    "watchlist_set_contract",
    "add_section",
    "rename_section",
    "remove_section",
    "collapse_section",
    "list_flags",
    "flag_symbol",
    "unflag_all",
    "add_flag_color",
    "remove_flag_color",
    "get_timeframes",
    "add_timeframe",
    "remove_timeframe",
    "fold_timeframe_group",
];

/// One of these commands (they run without a chart).
pub(super) fn handles(name: &str) -> bool {
    NAMES.contains(&name)
}

pub(super) fn run(ctx: &mut Ctx, name: &str, a: &Args) -> Option<R> {
    handles(name).then(|| exec(ctx, name, a))
}

/// The lists as the request (or an earlier edit in it) has them; the shipped ones when there are none.
pub(super) fn load(ctx: &Ctx) -> Lists {
    let text = ctx.changes.get("watchlists").and_then(Value::as_str).or_else(|| ctx.state["watchlists"].as_str()).unwrap_or("");
    match wl::parse_swift(text) {
        Some((lists, selected)) => Lists { lists, selected },
        None => Lists { lists: wl::defaults(wl::new_id()), selected: None },
    }
}

fn save(ctx: &mut Ctx, l: &Lists) {
    ctx.changes.insert("watchlists".into(), json!(wl::file_text(&l.lists, l.selected.as_deref())));
}

const TIMEFRAME_NAMES: [&str; 4] = ["get_timeframes", "add_timeframe", "remove_timeframe", "fold_timeframe_group"];

/// The timeframe picker (chartizer_core::timeframes): the added timeframes, the stars and the folded groups are
/// prefs.json's; the chart's session, when there is one, takes the new lists at once.
fn timeframes(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    use chartizer_core::timeframes as tf;
    let mut text = more::prefs_text(ctx);
    // A shell whose chart session keeps the preferences (Linux, Windows): its values are the newest, the file may
    // not have them yet. The Mac hands its own prefs.json over.
    if !ctx.state["prefsFile"].is_string() {
        if let Some(s) = ctx.s.as_ref() {
            text = s.prefs.merge_into(&text);
        }
    }
    let current = ctx.interval().name();
    let op = match name {
        "get_timeframes" => return Ok(tf::view(&text, current)),
        "add_timeframe" => json!({"op": "add", "interval": a.need("timeframe")?}),
        "remove_timeframe" => json!({"op": "remove", "interval": a.need("timeframe")?}),
        _ => json!({"op": "fold", "group": a.need("group")?, "folded": a.bool("folded")}),
    };
    let next = tf::edit(&text, &op)?;
    if next != text {
        let v = tf::view(&next, current);
        if let Some(s) = ctx.s.as_mut() {
            s.apply_prefs(&json!({"tf.custom": v["custom"], "tf.collapsed": v["collapsed"], "tf.favorites": v["favorites"]}));
            ctx.prefs_changed();
        }
        more::set_prefs_text(ctx, next.clone());
    }
    Ok(tf::view(&next, current))
}

const FLAG_NAMES: [&str; 5] = ["list_flags", "flag_symbol", "unflag_all", "add_flag_color", "remove_flag_color"];

/// Symbol flags (chartizer_core::flags): kept in prefs.json, the same in every list.
fn flags(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    use chartizer_core::flags as fl;
    let text = more::prefs_text(ctx);
    let op = match name {
        "list_flags" => return Ok(fl::view(&text)),
        "flag_symbol" => {
            let sym = ctx.symbol(a);
            match a.str("color").map(|c| c.trim().to_lowercase()).as_deref() {
                Some("none") => json!({"op": "clear", "symbol": sym}),
                c => json!({"op": "set", "symbol": sym, "color": c}),
            }
        }
        "unflag_all" => json!({"op": "clearAll"}),
        "add_flag_color" => json!({"op": "addColor", "color": a.need("color")?}),
        _ => json!({"op": "removeColor", "color": a.need("color")?}),
    };
    let next = fl::edit(&text, &op)?;
    if next != text {
        more::set_prefs_text(ctx, next.clone());
    }
    Ok(fl::view(&next))
}

/// The list a command is about: `list` by name (any case), else the shown one.
fn index(l: &Lists, a: &Args) -> Result<usize, String> {
    match a.str("list") {
        Some(n) => l.lists.iter().position(|w| w.name.to_lowercase() == n.to_lowercase()).ok_or_else(|| format!("No watchlist named {n}")),
        None => l.current().ok_or_else(|| "No watchlist".to_string()),
    }
}

/// A list by section (Control.swift listInfo): `{id, name, names, sections: [{name, symbols}]}`, the rows above the
/// first header as a section without a name (left out when empty), `names` the symbols' legend labels when known.
pub(super) fn info(w: &wl::Watchlist) -> Value {
    let mut sections: Vec<Value> = vec![];
    let mut cur = json!({"name": null, "symbols": []});
    for s in &w.symbols {
        if let Some(h) = s.strip_prefix("###") {
            sections.push(cur);
            cur = json!({"name": h, "symbols": []});
        } else if let Some(v) = cur["symbols"].as_array_mut() {
            v.push(json!(s));
        }
    }
    sections.push(cur);
    sections.retain(|x| x["name"].is_string() || x["symbols"].as_array().is_some_and(|v| !v.is_empty()));
    let t = chartizer_core::names::now();
    let mut names = Map::new();
    for s in w.symbols.iter().filter(|s| !s.starts_with("###")) {
        if !names.contains_key(s) {
            if let Some(n) = chartizer_core::names::legend_label(s, t) {
                names.insert(s.clone(), json!(n));
            }
        }
    }
    json!({"id": w.id, "name": w.name, "names": names, "sections": sections})
}

fn names(l: &Lists) -> Value {
    json!(l.lists.iter().map(|w| w.name.clone()).collect::<Vec<_>>())
}

fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let mut l = load(ctx);
    if name == "list_watchlists" {
        return Ok(Value::Array(l.lists.iter().map(info).collect()));
    }
    if name == "collapse_section" {
        // "<shown list id>|<SECTION>", as the watchlist's own toggle keeps it.
        let id = l.current().map(|i| l.lists[i].id.clone()).unwrap_or_default();
        let k = format!("{id}|{}", a.need("name")?.to_uppercase());
        let want = a.bool("collapsed").unwrap_or(true);
        let mut cur = more::pref_strings(&more::prefs_map(ctx), "watchlist.collapsed");
        if cur.contains(&k) != want {
            if want {
                cur.push(k);
            } else {
                cur.retain(|x| *x != k);
            }
            more::edit_prefs(ctx, |m| more::set_or_remove(m, "watchlist.collapsed", json!(cur)));
        }
        return Ok(json!("ok"));
    }
    if TIMEFRAME_NAMES.contains(&name) {
        return timeframes(ctx, name, a);
    }
    if FLAG_NAMES.contains(&name) {
        return flags(ctx, name, a);
    }
    if name == "create_watchlist" {
        let n = a.need("name")?;
        l.apply(&json!({"op": "addList", "name": n, "id": wl::new_id()}));
        let syms: Vec<String> = a.0["symbols"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|s| wl::swift_trim(s).to_string())
            .filter(|s| !s.is_empty())
            .map(|s| if s.starts_with("###") { s } else { s.to_uppercase() })
            .collect();
        if let (false, Some(w)) = (syms.is_empty(), l.lists.last_mut()) {
            w.symbols = syms;
        }
        save(ctx, &l);
        return Ok(names(&l));
    }
    let i = index(&l, a)?;
    let id = l.lists[i].id.clone();
    let out = match name {
        "select_watchlist" => {
            l.selected = Some(id);
            json!(l.lists[i].name)
        }
        "rename_watchlist" => {
            l.apply(&json!({"op": "renameList", "id": id, "name": a.need("new_name")?}));
            names(&l)
        }
        "delete_watchlist" => {
            if l.lists.len() < 2 {
                return Err("Can't delete the only watchlist".into());
            }
            l.apply(&json!({"op": "deleteList", "id": id}));
            names(&l)
        }
        "move_watchlist" => {
            let by = if a.need("direction")? == "left" { -1 } else { 1 };
            l.apply(&json!({"op": "moveList", "id": id, "by": by}));
            names(&l)
        }
        _ => {
            let w = &mut l.lists[i];
            match name {
                "watchlist_add" => {
                    let sym = a.need("symbol")?.to_uppercase().replace(' ', "");
                    if w.symbols.contains(&sym) {
                        return Ok(json!("already there"));
                    }
                    match a.str("after").and_then(|x| w.symbols.iter().position(|s| *s == x.to_uppercase())) {
                        Some(k) => w.symbols.insert(k + 1, sym),
                        None => w.swift_edit(&json!({"op": "add", "symbol": sym, "section": a.str("section")})),
                    }
                }
                "watchlist_remove" => {
                    let sym = a.need("symbol")?.to_uppercase();
                    w.symbols.retain(|s| s.to_uppercase() != sym);
                }
                "watchlist_set_contract" => {
                    let (sym, to) = (a.need("symbol")?.to_uppercase(), a.need("contract")?.to_uppercase());
                    let Some(row) = w.symbols.iter().find(|s| s.to_uppercase() == sym).cloned() else { return Err(format!("{sym} isn't in {}", w.name)) };
                    let choices = crate::control::contracts_of(&row)?;
                    let Some(pick) = choices["choices"].as_array().and_then(|c| c.iter().filter_map(|c| c["symbol"].as_str()).find(|s| *s == to)) else {
                        let all: Vec<&str> = choices["choices"].as_array().map(|c| c.iter().filter_map(|c| c["symbol"].as_str()).collect()).unwrap_or_default();
                        return Err(format!("contract: one of {}", all.join(", ")));
                    };
                    w.replace(&row, pick);
                }
                "watchlist_move_symbol" => w.swift_edit(&json!({"op": "move", "symbol": a.need("symbol")?.to_uppercase(), "section": a.str("section")})),
                "add_section" => w.swift_edit(&json!({"op": "addSection", "name": a.need("name")?, "before": a.str("before").map(|b| b.to_uppercase())})),
                "rename_section" => w.swift_edit(&json!({"op": "renameSection", "old": a.need("name")?.to_uppercase(), "name": a.need("new_name")?})),
                "remove_section" => {
                    let n = a.need("name")?.to_uppercase();
                    let op = if a.bool("with_symbols") == Some(true) { "deleteSection" } else { "removeSection" };
                    w.swift_edit(&json!({"op": op, "name": n}));
                }
                _ => return Err(format!("Unknown command {name}")),
            }
            info(w)
        }
    };
    save(ctx, &l);
    Ok(out)
}
