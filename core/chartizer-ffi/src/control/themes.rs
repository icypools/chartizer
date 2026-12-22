//! The theme and appearance commands: the chart's picks (`appearance`, `lightTheme`, `darkTheme` in its prefs) and the
//! custom themes the core holds (theme.rs, loaded by "themesLoad"). An edit of the custom themes comes back as
//! `changes.themes` (themes.json's text), a pick as `changes.prefs`.

use super::*;
use chartizer_core::theme::{custom, edit_custom, ChartTheme, CustomTheme};

const NAMES: [&str; 10] =
    ["list_themes", "create_theme", "get_theme", "update_theme", "delete_theme", "export_theme", "import_theme", "get_appearance", "set_appearance", "set_theme"];

pub(super) fn run(ctx: &mut Ctx, name: &str, a: &Args) -> Option<R> {
    NAMES.contains(&name).then(|| exec(ctx, name, a))
}

/// A family's id and its variants' ids.
struct Family {
    id: String,
    name: String,
    light: String,
    dark: String,
    custom: bool,
}

fn families() -> Vec<Family> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    theme::all_families_json()
        .iter()
        .map(|f| Family { id: text(&f["id"]), name: text(&f["name"]), light: text(&f["light"]), dark: text(&f["dark"]), custom: f["custom"] == true })
        .collect()
}

/// A theme by id or name (any case), built-in or custom.
pub(super) fn named(id: &str) -> Option<ChartTheme> {
    let k = id.to_lowercase();
    theme::all_themes().into_iter().find(|t| t.id == k || t.name.to_lowercase() == k)
}

/// A family by id or name, else the one of the theme with that id or name.
fn family(id: &str) -> Option<Family> {
    let (k, t) = (id.to_lowercase(), named(id).map(|t| t.id).unwrap_or_default());
    let mut fs = families();
    let i = fs.iter().position(|f| f.id == k || f.name.to_lowercase() == k).or_else(|| fs.iter().position(|f| f.light == t || f.dark == t))?;
    Some(fs.swap_remove(i))
}

pub(super) fn appearance(s: &Session) -> Value {
    json!({"mode": s.prefs.appearance, "light_theme": s.prefs.light_theme, "dark_theme": s.prefs.dark_theme, "system_dark": s.system_dark,
           "showing": s.prefs.theme_id(s.system_dark), "dark": s.is_dark()})
}

fn info(t: &CustomTheme) -> Value {
    json!({"id": t.id, "name": t.name, "light": t.light.colors(), "dark": t.dark.colors(), "monospaced": t.light.monospaced})
}

fn picks(ctx: &mut Ctx, p: Value) -> Result<(), String> {
    ctx.s()?.apply_prefs(&p);
    ctx.prefs_changed();
    ctx.chart_changed();
    Ok(())
}

/// The light or the dark theme by its kind; a forced mode of the other kind switches.
fn pick_theme(ctx: &mut Ctx, id: &str) -> Result<(), String> {
    let t = named(id).ok_or_else(|| format!("Unknown theme {id}"))?;
    let forced = ctx.s()?.prefs.appearance != "system";
    let mut p = json!({if t.dark { "darkTheme" } else { "lightTheme" }: t.id});
    if forced {
        p["appearance"] = json!(if t.dark { "dark" } else { "light" });
    }
    picks(ctx, p)
}

/// The color edits a command asks for; the keys it couldn't use.
fn apply_colors(id: &str, a: &Args) -> Vec<String> {
    let mut ignored = vec![];
    for (dark, k) in [(false, "light"), (true, "dark")] {
        if let Some(m) = a.0[k].as_object() {
            ignored.extend(edit_custom(|c| c.apply_colors(id, dark, m)));
        }
    }
    ignored
}

fn answer(id: &str, ignored: Vec<String>) -> R {
    let mut out = info(custom().theme(id).ok_or("No such theme")?);
    if !ignored.is_empty() {
        out["ignored"] = json!(ignored);
    }
    Ok(out)
}

fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let find = || -> Result<CustomTheme, String> {
        let k = a.need("theme")?;
        custom().theme(&k).cloned().ok_or_else(|| format!("No custom theme {k}; list_themes shows them (custom: true)"))
    };
    let out = match name {
        "list_themes" => {
            let p = &ctx.s()?.prefs;
            let (light, dark) = (p.light_theme.clone(), p.dark_theme.clone());
            let showing = appearance(ctx.s()?)["showing"].clone();
            return Ok(families()
                .iter()
                .map(|f| {
                    json!({"family": f.id, "name": f.name, "light": f.light, "dark": f.dark, "picked_light": light == f.light, "picked_dark": dark == f.dark,
                           "showing": showing == f.light || showing == f.dark, "custom": f.custom})
                })
                .collect());
        }
        "get_appearance" => return Ok(appearance(ctx.s()?)),
        "set_appearance" => {
            let mut p = json!({});
            for (k, key, dark) in [("light_theme", "lightTheme", false), ("dark_theme", "darkTheme", true)] {
                if let Some(n) = a.str(k) {
                    let t = named(&n).filter(|t| t.dark == dark).ok_or_else(|| format!("{n} isn't a {} theme", if dark { "dark" } else { "light" }))?;
                    p[key] = json!(t.id);
                }
            }
            if let Some(m) = a.str("mode") {
                if !["system", "light", "dark"].contains(&m.as_str()) {
                    return Err(format!("Unknown mode {m}"));
                }
                p["appearance"] = json!(m);
            }
            picks(ctx, p)?;
            return Ok(appearance(ctx.s()?));
        }
        "set_theme" => {
            if let Some(n) = a.str("theme") {
                let l = n.to_lowercase();
                if let Some(v) = a.str("variant") {
                    let f = family(&n).ok_or_else(|| format!("Unknown theme {n}"))?;
                    pick_theme(ctx, if v == "dark" { &f.dark } else { &f.light })?;
                } else if let Some(f) = families().into_iter().find(|f| f.id == l || f.name.to_lowercase() == l) {
                    picks(ctx, json!({"lightTheme": f.light, "darkTheme": f.dark}))?;
                } else {
                    pick_theme(ctx, &n)?;
                }
            }
            if a.bool("reset_colors") == Some(true) {
                ctx.s()?.reset_colors();
                ctx.chart_changed();
            }
            return Ok(appearance(ctx.s()?));
        }
        "get_theme" => return Ok(info(&find()?)),
        "export_theme" => return custom().export(&find()?.id).map(Value::String).ok_or_else(|| "No such theme".into()),
        "create_theme" => {
            let showing = appearance(ctx.s()?)["showing"].as_str().unwrap_or("").to_string();
            let from = a.str("from").and_then(|f| family(&f)).or_else(|| family(&showing)).map_or_else(|| "paper".into(), |f| f.id);
            let t = edit_custom(|c| c.create(&a.str("name").unwrap_or_else(|| "My Theme".into()), &from));
            let ignored = apply_colors(&t.id, a);
            picks(ctx, json!({"lightTheme": t.light.id, "darkTheme": t.dark.id}))?;
            answer(&t.id, ignored)?
        }
        "update_theme" => {
            let id = find()?.id;
            if let Some(n) = a.str("name") {
                edit_custom(|c| c.rename(&id, &n));
            }
            let ignored = apply_colors(&id, a);
            if let Some(m) = a.bool("monospaced") {
                edit_custom(|c| {
                    c.set_monospaced(&id, false, m);
                    c.set_monospaced(&id, true, m)
                });
            }
            answer(&id, ignored)?
        }
        "delete_theme" => {
            let id = find()?.id;
            edit_custom(|c| c.delete(&id));
            json!(custom().themes.iter().map(|t| t.name.clone()).collect::<Vec<_>>())
        }
        _ => {
            let t = edit_custom(|c| c.import(&a.need("json")?))?;
            picks(ctx, json!({"lightTheme": t.light.id, "darkTheme": t.dark.id}))?;
            info(&t)
        }
    };
    ctx.changes.insert("themes".into(), json!(custom().to_json()));
    // The chart draws the new colors; a deleted theme's picks fall back to Paper's.
    picks(ctx, json!({}))?;
    Ok(out)
}
