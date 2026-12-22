//! The saved-layout commands, on layouts.json's text (`state.layouts`; `changes.layouts` the new text). A layout to
//! open comes back as `changes.applyLayout`. What save_layout saves is `state.layoutCapture`, the window's
//! `Window::capture` with the symbol and compares; without it the session's own chart.

use super::*;
use chartizer_core::layouts::default_layout;

const NAMES: [&str; 5] = ["list_layouts", "load_layout", "save_layout", "rename_layout", "delete_layout"];

pub(super) fn run(ctx: &mut Ctx, name: &str, a: &Args) -> Option<R> {
    handles(name).then(|| exec(ctx, name, a))
}

/// Whether a command is one of these (they need no chart).
pub(super) fn handles(name: &str) -> bool {
    NAMES.contains(&name)
}

/// Every layout, the built-in Default first.
pub(super) fn all(f: &LayoutFile) -> Vec<Value> {
    std::iter::once(default_layout()).chain(f.layouts.iter().cloned()).collect()
}

/// A layout by name, any case, or id.
fn find(f: &LayoutFile, n: &str) -> Result<Value, String> {
    let n = n.trim();
    all(f).into_iter().find(|l| l["id"] == n || l["name"].as_str().is_some_and(|x| x.to_lowercase() == n.to_lowercase())).ok_or_else(|| format!("No layout named {n}"))
}

fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let mut f = ctx.layouts();
    let cur = f.current_id();
    let out = match name {
        "list_layouts" => {
            return Ok(Value::Array(
                all(&f)
                    .iter()
                    .map(|l| {
                        let shorts: Vec<&str> = l["studies"].as_array().into_iter().flatten().filter_map(|x| x["kind"].as_str().and_then(StudyKind::from_name)).map(|k| k.short()).collect();
                        json!({"name": l["name"], "current": l["id"] == cur.as_str(), "timeframe": l["interval"], "chart_type": l["chartStyle"]["type"],
                               "indicators": shorts, "symbol": l["symbol"]})
                    })
                    .collect(),
            ));
        }
        "load_layout" => {
            let l = find(&f, &a.need("name")?)?;
            f.apply(&json!({"op": "select", "id": l["id"]}));
            ctx.changes.insert("applyLayout".into(), l.clone());
            ctx.chart_changed();
            l["name"].clone()
        }
        "save_layout" => {
            if let Some(b) = a.bool("include_symbol") {
                f.include_symbol = b;
            }
            let name = a.str("name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
            // Without a name: the current layout (never the built-in Default).
            let old = match &name {
                Some(n) => find(&f, n).ok().filter(|l| l["id"] != DEFAULT_LAYOUT_ID),
                None if cur == DEFAULT_LAYOUT_ID => return Err("The built-in Default can't be overwritten; pass a name".into()),
                None => f.get(&cur).cloned(),
            };
            let mut l = match &ctx.state["layoutCapture"] {
                Value::Object(o) => Value::Object(o.clone()),
                _ => ctx.s()?.capture_layout("", true),
            };
            if !f.include_symbol && !old.as_ref().is_some_and(|o| o["symbol"].is_string()) {
                if let Some(o) = l.as_object_mut() {
                    o.remove("symbol");
                    o.remove("compares");
                }
            }
            match &old {
                Some(o) => {
                    f.apply(&json!({"op": "save", "id": o["id"], "layout": l}));
                    f.apply(&json!({"op": "select", "id": o["id"]}));
                }
                None => {
                    l["id"] = json!(watchlist::new_id());
                    l["name"] = json!(name);
                    f.apply(&json!({"op": "saveAs", "layout": l}));
                }
            }
            f.layout(&f.current_id())["name"].clone()
        }
        "rename_layout" | "delete_layout" => {
            let l = find(&f, &a.need("name")?)?;
            let rename = name == "rename_layout";
            if l["id"] == DEFAULT_LAYOUT_ID {
                return Err(format!("The built-in Default can't be {}", if rename { "renamed" } else { "deleted" }));
            }
            if rename {
                f.apply(&json!({"op": "rename", "id": l["id"], "name": a.need("new_name")?}));
            } else {
                f.apply(&json!({"op": "delete", "id": l["id"]}));
            }
            json!(if rename { "renamed" } else { "deleted" })
        }
        _ => return Err(format!("Unknown command {name}")),
    };
    ctx.changes.insert("layouts".into(), json!(f.text()));
    Ok(out)
}
