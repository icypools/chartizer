//! The stock screener's commands (chartizer_core::screener, chartizer_data::screener): the saved screens live in
//! prefs.json ("screener.screens"), a run reads Yahoo's screener and quotes. They need no chart. Also the other read
//! that needs none: the cache's size (`get_cache_status`).

use super::*;
use chartizer_core::screener as sc;

pub(super) const NAMES: [&str; 7] = ["get_cache_status", "list_screens", "list_screen_fields", "run_screen", "save_screen", "rename_screen", "delete_screen"];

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

pub(super) fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    if name == "get_cache_status" {
        return Ok(chartizer_data::cache::status().to_json());
    }
    if !ctx.demo {
        chartizer_data::screener::know_sectors();
    }
    let text = more::prefs_text(ctx);
    let lists = ctx.lists();
    let view = |text: &str| sc::view(text, &lists.watchlists.iter().map(|w| w.name.clone()).collect::<Vec<_>>());
    let op = match name {
        "list_screens" => return Ok(view(&text)),
        "list_screen_fields" => return Ok(json!({"fields": sc::fields_json(), "groups": sc::GROUPS})),
        "run_screen" => {
            let screen = match a.str("name") {
                Some(n) => sc::find(&text, &n).ok_or_else(|| format!("No screen named {n} (see list_screens)"))?,
                None => sc::Screen::parse(&described(a, None))?,
            };
            let limit = a.f64("limit").map(|l| l.max(1.0) as usize).unwrap_or(0);
            // (A watchlist screen takes its symbols from the list it names.)
            let list = screen.watchlist().map(|n| lists.find(n).ok_or_else(|| format!("No watchlist named {n}"))).transpose()?;
            return chartizer_data::screener::run(&screen, list.map(|i| &lists.watchlists[i].symbols[..]), limit, ctx.demo).map_err(|e| e.to_string());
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
