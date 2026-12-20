//! The stock screener's commands (chartizer_core::screener, chartizer_data::screener): the saved screens live in
//! prefs.json ("screener.screens"), a run reads Yahoo's screener and quotes. They need no chart. Also the other read
//! that needs none: the cache's size (`get_cache_status`).

use super::*;
use chartizer_core::screener as sc;

const NAMES: [&str; 7] = ["get_cache_status", "list_screens", "list_screen_fields", "run_screen", "save_screen", "rename_screen", "delete_screen"];

pub(super) fn handles(name: &str) -> bool {
    NAMES.contains(&name)
}

pub(super) fn run(ctx: &mut Ctx, name: &str, a: &Args) -> Option<R> {
    handles(name).then(|| exec(ctx, name, a))
}

/// The screen an ad hoc call describes (`universe`, `filters`, `sort`, `desc`).
fn described(a: &Args, name: Option<String>) -> Value {
    let mut v = json!({"filters": a.0.get("filters").cloned().unwrap_or(json!([]))});
    for k in ["universe", "timeframe", "sort", "desc"] {
        if let Some(x) = a.0.get(k).filter(|x| !x.is_null()) {
            v[k] = x.clone();
        }
    }
    if let Some(n) = name {
        v["name"] = json!(n);
    }
    v
}

/// Runs a screen with the request's watchlists (a watchlist screen takes its symbols from the list it names).
pub(crate) fn run_screen(screen: &sc::Screen, lists: &[chartizer_core::watchlist::Watchlist], limit: usize, demo: bool) -> R {
    let syms = match screen.watchlist() {
        Some(n) => Some(lists.iter().find(|w| w.name.eq_ignore_ascii_case(n)).map(|w| w.symbols.clone()).ok_or_else(|| format!("No watchlist named {n}"))?),
        None => None,
    };
    if demo {
        return Ok(chartizer_data::screener::run_demo(screen, limit));
    }
    chartizer_data::screener::run(screen, syms.as_deref(), limit).map_err(|e| e.to_string())
}

fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    if name == "get_cache_status" {
        return Ok(chartizer_data::cache::status().to_json());
    }
    let text = more::prefs_text(ctx);
    // The person's lists as the shell holds them (the Mac's text, or the other shells' file).
    let wl_text = ctx.changes.get("watchlists").and_then(Value::as_str).or_else(|| ctx.state["watchlists"].as_str()).unwrap_or("");
    let lists = chartizer_core::watchlist::parse_swift(wl_text).map(|x| x.0).or_else(|| WatchlistFile::parse(wl_text).map(|f| f.watchlists)).unwrap_or_default();
    let view = |text: &str| {
        let mut v = sc::view(text, &lists.iter().map(|w| w.name.clone()).collect::<Vec<_>>());
        if let Some(o) = v.as_object_mut() {
            o.remove("fields");
            o.remove("groups");
        }
        v
    };
    let op = match name {
        "list_screens" => return Ok(view(&text)),
        "list_screen_fields" => return Ok(json!({"fields": sc::fields_json(), "groups": sc::GROUPS})),
        "run_screen" => {
            let screen = match a.str("name") {
                Some(n) => sc::find(&text, &n).ok_or_else(|| format!("No screen named {n} (see list_screens)"))?,
                None => sc::Screen::parse(&described(a, None))?,
            };
            let limit = a.f64("limit").map(|l| l.max(1.0) as usize).unwrap_or(0);
            return run_screen(&screen, &lists, limit, ctx.demo);
        }
        "save_screen" => json!({"op": "save", "screen": described(a, Some(a.need("name")?))}),
        "rename_screen" => json!({"op": "rename", "name": a.need("name")?, "to": a.need("new_name")?}),
        _ => json!({"op": "delete", "name": a.need("name")?}),
    };
    let next = sc::edit(&text, &op)?;
    if next != text {
        more::set_prefs_text(ctx, next.clone());
    }
    Ok(view(&next))
}
