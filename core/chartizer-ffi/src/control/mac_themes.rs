//! The theme and appearance commands for a shell that keeps its custom themes and theme picks in the Swift app's
//! shape (the Mac's CustomThemes and Store), sent as `state.macThemes` = `{custom, light, dark, appearance,
//! systemDark, systemIsDark}`: `custom` themes.json's themes (Swift CustomTheme values), `systemDark` the dark mode
//! the app last saw, `systemIsDark` the system's now (taken when the mode goes back to Match system). What changed
//! comes back as `changes.macThemes` (`custom` when the themes changed, the picks, `resetColors`). Without
//! `state.macThemes` the commands use the core's themes (control.rs).

use super::*;
use crate::swift_files::{apply_colors, theme_colors, theme_export, theme_normalize, theme_unique_name};

const NAMES: [&str; 10] =
    ["list_themes", "create_theme", "get_theme", "update_theme", "delete_theme", "export_theme", "import_theme", "get_appearance", "set_appearance", "set_theme"];

/// Whether a command is one of these and the shell keeps the Swift shape (they need no chart then).
pub(super) fn handles(name: &str, state: &Value) -> bool {
    NAMES.contains(&name) && state["macThemes"].is_object()
}

pub(super) fn run(ctx: &mut Ctx, name: &str, a: &Args) -> Option<R> {
    handles(name, ctx.state).then(|| exec(ctx, name, a))
}

/// A theme family: its id, name and two variants (Swift ChartTheme values).
struct Family {
    id: String,
    name: String,
    light: Value,
    dark: Value,
    custom: bool,
}

struct Themes {
    custom: Vec<Value>,
    light: String,
    dark: String,
    appearance: String,
    system_dark: bool,
    system_is_dark: bool,
    custom_changed: bool,
    reset_colors: bool,
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

impl Themes {
    fn families(&self) -> Vec<Family> {
        let built: Vec<Value> = theme::builtin().iter().filter_map(|t| serde_json::to_value(t).ok()).collect();
        let by_id = |id: &str| built.iter().find(|t| s(&t["id"]) == id).cloned().unwrap_or(Value::Null);
        let mut v: Vec<Family> = theme::families().iter().map(|f| Family { id: f.id.clone(), name: f.name.clone(), light: by_id(&f.light), dark: by_id(&f.dark), custom: false }).collect();
        v.extend(self.custom.iter().map(|t| Family { id: s(&t["id"]).into(), name: s(&t["name"]).into(), light: t["light"].clone(), dark: t["dark"].clone(), custom: true }));
        v
    }

    /// ChartTheme.named: a theme by id or name (any case), built-in or custom.
    fn named(&self, id: &str) -> Option<Value> {
        let k = id.to_lowercase();
        self.families().into_iter().flat_map(|f| [f.light, f.dark]).find(|t| s(&t["id"]) == k || s(&t["name"]).to_lowercase() == k)
    }

    /// ChartTheme.family: by family id or name, else the family of the theme with that id or name.
    fn family(&self, id: &str) -> Option<Family> {
        let k = id.to_lowercase();
        let fs = self.families();
        if let Some(i) = fs.iter().position(|f| f.id == k || f.name.to_lowercase() == k) {
            return fs.into_iter().nth(i);
        }
        let t = self.named(id)?;
        fs.into_iter().find(|f| s(&f.light["id"]) == s(&t["id"]) || s(&f.dark["id"]) == s(&t["id"]))
    }

    /// CustomThemes.theme: a custom theme by id, name or a variant's id.
    fn custom_index(&self, k: &str) -> Result<usize, String> {
        let l = k.to_lowercase();
        self.custom
            .iter()
            .position(|t| s(&t["id"]) == l || s(&t["name"]).to_lowercase() == l || s(&t["light"]["id"]) == l || s(&t["dark"]["id"]) == l)
            .ok_or_else(|| format!("No custom theme {k}; list_themes shows them (custom: true)"))
    }

    fn shows_dark(&self) -> bool {
        match self.appearance.as_str() {
            "light" => false,
            "dark" => true,
            _ => self.system_dark,
        }
    }

    fn showing(&self) -> String {
        if self.shows_dark() { self.dark.clone() } else { self.light.clone() }
    }

    fn appearance_info(&self) -> Value {
        json!({"mode": self.appearance, "light_theme": self.light, "dark_theme": self.dark, "system_dark": self.system_dark,
               "showing": self.showing(), "dark": self.shows_dark()})
    }

    /// Store.pickFamily.
    fn pick_family(&mut self, id: &str) {
        if let Some(f) = self.family(id) {
            self.light = s(&f.light["id"]).into();
            self.dark = s(&f.dark["id"]).into();
        }
    }

    /// Store.pickTheme: the light or the dark theme by its kind; a forced mode of the other kind switches.
    fn pick_theme(&mut self, id: &str) {
        let Some(t) = self.named(id) else { return };
        let dark = t["dark"].as_bool().unwrap_or(false);
        if dark { self.dark = s(&t["id"]).into() } else { self.light = s(&t["id"]).into() }
        if self.appearance == "light" && dark {
            self.appearance = "dark".into();
        }
        if self.appearance == "dark" && !dark {
            self.appearance = "light".into();
        }
    }

    /// CustomThemes.create: a new theme copying a family's two variants.
    fn create(&mut self, name: &str, base: &Family) -> usize {
        let names: Vec<String> = self.custom.iter().map(|t| s(&t["name"]).to_string()).collect();
        let id = format!("custom-{}", watchlist::new_id()[..8].to_lowercase());
        let mut t = json!({"id": id, "name": theme_unique_name(&names, name), "light": base.light, "dark": base.dark});
        theme_normalize(&mut t);
        self.custom.push(t);
        self.custom_changed = true;
        self.custom.len() - 1
    }

    /// The color edits a command asks for (CustomTheme.apply); the keys it couldn't use.
    fn apply(&mut self, i: usize, a: &Args) -> Vec<String> {
        let mut unknown = vec![];
        for k in ["light", "dark"] {
            let pairs: Vec<(String, String)> = a.0[k].as_object().into_iter().flatten().filter_map(|(c, v)| Some((c.clone(), v.as_str()?.to_string()))).collect();
            if !pairs.is_empty() {
                unknown.extend(apply_colors(&mut self.custom[i][k], &pairs));
                self.custom_changed = true;
            }
        }
        unknown
    }

    /// Store.dropMissingCustomThemes: a deleted theme's picks fall back to Paper's.
    fn drop_missing(&mut self) {
        if self.named(&self.light.clone()).is_none() {
            self.light = "paper".into();
        }
        if self.named(&self.dark.clone()).is_none() {
            self.dark = "paper-dark".into();
        }
    }
}

/// ChartTheme.builtInFamilies[0].
fn first_builtin(t: &Themes) -> Option<Family> {
    t.families().into_iter().next()
}

/// Control.swift themeInfo.
fn info(t: &Value) -> Value {
    json!({"id": t["id"], "name": t["name"], "light": theme_colors(&t["light"]), "dark": theme_colors(&t["dark"]), "monospaced": t["light"]["monospaced"]})
}

fn with_ignored(mut out: Value, unknown: Vec<String>) -> Value {
    if !unknown.is_empty() {
        out["ignored"] = json!(unknown);
    }
    out
}

fn load(m: &Value) -> Themes {
    Themes {
        custom: m["custom"].as_array().cloned().unwrap_or_default(),
        light: s(&m["light"]).into(),
        dark: s(&m["dark"]).into(),
        appearance: m["appearance"].as_str().unwrap_or("system").into(),
        system_dark: m["systemDark"].as_bool().unwrap_or(false),
        system_is_dark: m["systemIsDark"].as_bool().unwrap_or(false),
        custom_changed: false,
        reset_colors: false,
    }
}

/// ChartTheme.named over the built-in and the shell's custom themes (`state.macThemes`): its id and whether it's dark.
pub(super) fn named(state: &Value, id: &str) -> Option<(String, bool)> {
    load(&state["macThemes"]).named(id).map(|t| (s(&t["id"]).to_string(), t["dark"] == json!(true)))
}

fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let mut t = load(&ctx.state["macThemes"]);
    let before = (t.light.clone(), t.dark.clone(), t.appearance.clone());
    let out = match name {
        "list_themes" => {
            let showing = t.showing();
            return Ok(Value::Array(
                t.families()
                    .iter()
                    .map(|f| {
                        let (l, d) = (s(&f.light["id"]), s(&f.dark["id"]));
                        json!({"family": f.id, "name": f.name, "light": l, "dark": d, "picked_light": t.light == l, "picked_dark": t.dark == d,
                               "showing": showing == l || showing == d, "custom": f.custom})
                    })
                    .collect(),
            ));
        }
        "get_appearance" => return Ok(t.appearance_info()),
        "get_theme" => return Ok(info(&t.custom[t.custom_index(&a.need("theme")?)?])),
        "export_theme" => return Ok(json!(theme_export(&t.custom[t.custom_index(&a.need("theme")?)?]))),
        "create_theme" => {
            let fam = a.str("from").and_then(|f| t.family(&f)).or_else(|| t.family(&t.showing())).or_else(|| first_builtin(&t)).ok_or("No theme")?;
            let i = t.create(&a.str("name").unwrap_or_else(|| "My Theme".into()), &fam);
            let id = s(&t.custom[i]["id"]).to_string();
            t.pick_family(&id);
            let unknown = t.apply(i, a);
            theme_normalize(&mut t.custom[i]);
            with_ignored(info(&t.custom[i]), unknown)
        }
        "update_theme" => {
            let i = t.custom_index(&a.need("theme")?)?;
            if let Some(n) = a.str("name").filter(|n| !n.is_empty()) {
                t.custom[i]["name"] = json!(n);
            }
            let unknown = t.apply(i, a);
            if let Some(m) = a.bool("monospaced") {
                t.custom[i]["light"]["monospaced"] = json!(m);
                t.custom[i]["dark"]["monospaced"] = json!(m);
            }
            theme_normalize(&mut t.custom[i]);
            t.custom_changed = true;
            with_ignored(info(&t.custom[i]), unknown)
        }
        "delete_theme" => {
            let i = t.custom_index(&a.need("theme")?)?;
            t.custom.remove(i);
            t.custom_changed = true;
            t.drop_missing();
            json!(t.custom.iter().map(|x| x["name"].clone()).collect::<Vec<_>>())
        }
        "import_theme" => {
            const BAD: &str = "That file isn't a Chartizer theme (it needs \"light\" and \"dark\" color sets).";
            let o: Value = serde_json::from_str(&a.need("json")?).map_err(|_| BAD.to_string())?;
            let strings = |v: &Value| v.as_object().filter(|m| m.values().all(Value::is_string)).is_some();
            if !strings(&o["light"]) || !strings(&o["dark"]) {
                return Err(BAD.into());
            }
            let fam = first_builtin(&t).ok_or("No theme")?;
            let i = t.create(o["name"].as_str().unwrap_or("Imported theme"), &fam);
            let edits = json!({"light": o["light"], "dark": o["dark"]});
            t.apply(i, &Args(&edits));
            if let Some(m) = o["monospaced"].as_bool() {
                t.custom[i]["light"]["monospaced"] = json!(m);
                t.custom[i]["dark"]["monospaced"] = json!(m);
            }
            theme_normalize(&mut t.custom[i]);
            let id = s(&t.custom[i]["id"]).to_string();
            t.pick_family(&id);
            info(&t.custom[i])
        }
        "set_appearance" => {
            if let Some(n) = a.str("light_theme") {
                match t.named(&n) {
                    Some(th) if th["dark"] != json!(true) => t.light = s(&th["id"]).into(),
                    _ => return Err(format!("{n} isn't a light theme")),
                }
            }
            if let Some(n) = a.str("dark_theme") {
                match t.named(&n) {
                    Some(th) if th["dark"] == json!(true) => t.dark = s(&th["id"]).into(),
                    _ => return Err(format!("{n} isn't a dark theme")),
                }
            }
            if let Some(md) = a.str("mode") {
                if !["system", "light", "dark"].contains(&md.as_str()) {
                    return Err(format!("Unknown mode {md}"));
                }
                t.appearance = md;
            }
            if t.appearance == "system" && a.str("mode").is_some() {
                t.system_dark = t.system_is_dark;
            }
            t.appearance_info()
        }
        "set_theme" => {
            if let Some(n) = a.str("theme") {
                let l = n.to_lowercase();
                if let Some(v) = a.str("variant") {
                    let f = t.family(&n).ok_or_else(|| format!("Unknown theme {n}"))?;
                    let id = if v == "dark" { s(&f.dark["id"]) } else { s(&f.light["id"]) }.to_string();
                    t.pick_theme(&id);
                } else if let Some(f) = t.families().into_iter().find(|f| f.id == l || f.name.to_lowercase() == l) {
                    t.pick_family(&f.id);
                } else if t.named(&n).is_some() {
                    t.pick_theme(&n);
                } else {
                    return Err(format!("Unknown theme {n}"));
                }
            }
            t.reset_colors = a.bool("reset_colors") == Some(true);
            t.appearance_info()
        }
        _ => return Err(format!("Unknown command {name}")),
    };
    let mut ch = json!({});
    if t.custom_changed {
        ch["custom"] = json!(t.custom);
    }
    if (t.light.clone(), t.dark.clone(), t.appearance.clone()) != before || t.custom_changed {
        ch["light"] = json!(t.light);
        ch["dark"] = json!(t.dark);
        ch["appearance"] = json!(t.appearance);
    }
    if t.reset_colors {
        ch["resetColors"] = json!(true);
    }
    if ch.as_object().is_some_and(|o| !o.is_empty()) {
        ctx.changes.insert("macThemes".into(), ch);
    }
    Ok(out)
}
