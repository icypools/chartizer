//! Light or dark, and the themes. Dark is what the system says, over it what the person picked (prefs.json "appearance"),
//! and over both the variant the theme editor shows, which is neither saved nor synced. The charts and pages draw with
//! what is here; the apps are told of a change by the page "theme".
//!
//! - `systemDark` {"on"}: the system's (or the app's own window's) mode, at the start and whenever it changes.
//! - `themeNow` → {"id","dark","background","text","hover","showsDark","appearance"}: the chart theme in use, whether the
//!   app shows dark, and "system" | "light" | "dark", what the app's windows are set to.
//! - `themes` → the picker (theme.rs `picker`). `themePreview` {"id","w","h"} → {"ops"}: a variant's sample chart.
//! - `themeEditor` {"id"} → the editor's page (theme.rs `editor`), or {"gone": text}. While it is open the charts show the
//!   variant it is on; `themeClose` {"id"} when it leaves the screen.
//! - `themeDo` {"op","id"?,…}: "appearance" {"value"}; "use"; "new" {"from"?} (a family, the one in use) and "import"
//!   {"text"}; the menus' "edit", "duplicate", "export", "reset", "delete"; in the editor "variant" {"value"}, "rename"
//!   {"name"}, "color" {"key","color"} and "monospaced" {"on"} of the variant shown. The answer says what is next:
//!   {"edit": id} the editor to open, {"ask"} to confirm and send again with "sure", {"export": {"name","text"}} to save,
//!   {"said"} to tell, {"error"}. A theme that is made or edited is the one in use, so the charts show it.

use crate::charts::with;
use crate::docs_call;
use crate::windows;
use chartizer_core::docs::{self, text, Doc};
use chartizer_core::prefs::{self, Prefs};
use chartizer_core::theme::{self, CustomTheme, CustomThemes};
use chartizer_core::{lock, words};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

static SYSTEM_DARK: AtomicBool = AtomicBool::new(false);
/// What was told last: the theme's id and whether it is dark.
static TOLD: Mutex<Option<(String, bool)>> = Mutex::new(None);
/// The theme in the editor.
static EDITED: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn system_dark() -> bool {
    SYSTEM_DARK.load(Relaxed)
}

fn prefs() -> Prefs {
    let mut p = Prefs::default();
    p.apply(&prefs::whole(&text(Doc::Prefs)));
    p
}

/// Whether the app shows dark.
pub(crate) fn dark() -> bool {
    prefs().is_dark(system_dark())
}

/// The mode, a pick or the themes may have changed: who draws with it is told (`edited`: a theme's colors changed, its id
/// may be the same). The charts take the files' changes by themselves.
pub(crate) fn follow(edited: bool) {
    let p = prefs();
    let now = (p.theme_id(system_dark()).to_string(), p.is_dark(system_dark()));
    {
        let mut told = lock(&TOLD);
        if !edited && told.as_ref() == Some(&now) {
            return;
        }
        *told = Some(now);
    }
    let desks = windows::ids();
    windows::tell(|n| {
        n.pages.extend(["theme", "financials", "curve"].map(String::from));
        n.pages.extend(desks.iter().map(|d| format!("options/{d}")));
    });
}

fn redraw() {
    let charts = windows::charts();
    charts.iter().for_each(|c| _ = with(*c, |s| s.set_dark(system_dark())));
    windows::tell(|n| n.charts.extend(charts));
    follow(false);
}

/// The variant shown whatever is picked (None: as picked).
fn show(dark: Option<bool>) {
    prefs::show(dark);
    redraw();
}

/// Changes the custom themes and saves them.
fn edit<R>(f: impl FnOnce(&mut CustomThemes) -> R) -> R {
    let (r, file) = theme::edit_custom(|c| {
        let r = f(c);
        (r, c.to_json())
    });
    docs_call::put(Doc::Themes, file);
    r
}

fn uses(light: &Value, dark: &Value) {
    docs_call::set_prefs(&json!({"lightTheme": light, "darkTheme": dark}));
}

fn made(t: &CustomTheme) -> Value {
    uses(&json!(t.light.id), &json!(t.dark.id));
    json!({"edit": t.id})
}

/// The sample theme for captures.
fn demo() -> CustomTheme {
    theme::edit_custom(|c| c.theme("Sunset").cloned().unwrap_or_else(|| c.demo()))
}

/// CHARTIZER_THEME_DEMO: the sample theme picked, neither saved.
pub(crate) fn stand_in_demo() {
    let t = demo();
    docs::stand_in(Doc::Themes, theme::custom().to_json());
    docs::stand_in(Doc::Prefs, prefs::edit(&text(Doc::Prefs), &json!({"lightTheme": t.light.id, "darkTheme": t.dark.id})));
}

fn run(op: &str, v: &Value) -> Value {
    let families = theme::all_families_json();
    let current = || theme::picker(&prefs(), system_dark())["families"].as_array().and_then(|f| f.iter().find(|f| f["current"] == true).map(|f| f["id"].clone()));
    let word = |k: &str| v[k].as_str().unwrap_or("");
    let error = |e: String| json!({"error": e});
    match op {
        "appearance" => {
            prefs::show(None);
            docs_call::set_prefs(&json!({"appearance": v["value"]}));
            return json!({});
        }
        "new" => {
            let from = v["from"].as_str().map(String::from).or_else(|| current()?.as_str().map(String::from));
            return made(&edit(|c| c.create(words::w("themes.defaultName"), from.as_deref().unwrap_or("paper"))));
        }
        "import" => {
            return match edit(|c| c.import(word("text"))) {
                Ok(t) => {
                    let mut r = made(&t);
                    r["said"] = json!(words::named("themes.imported", &t.name));
                    r
                }
                Err(e) => error(e),
            }
        }
        _ => {}
    }
    // (A capture opens the editor without naming a theme.)
    let own = theme::custom();
    let id = match v["id"].as_str() {
        Some(id) => id.to_string(),
        None => current().and_then(|c| own.theme(c.as_str()?)).or(own.themes.first()).map_or_else(|| demo().id, |t| t.id.clone()),
    };
    let missing = || error(words::w("themes.deleted").into());
    let Some(f) = families.iter().find(|f| f["id"] == id.as_str()) else { return missing() };
    let dark = prefs().is_dark(system_dark());
    let done = |t: Option<CustomTheme>| t.map_or_else(missing, |_| json!({}));
    match op {
        "use" => {
            uses(&f["light"], &f["dark"]);
            json!({})
        }
        "edit" => {
            uses(&f["light"], &f["dark"]);
            json!({"edit": id})
        }
        "duplicate" => edit(|c| c.duplicate(&id)).map_or_else(missing, |t| made(&t)),
        "export" => theme::custom().export(&id).map_or_else(missing, |t| json!({"export": {"name": f["name"], "text": t}})),
        "reset" | "delete" if v["sure"] != true => own.theme(&id).and_then(|t| t.ask(op)).map_or_else(missing, |a| json!({"ask": a})),
        "reset" => done(edit(|c| c.reset(&id))),
        "delete" => {
            edit(|c| c.delete(&id));
            json!({})
        }
        "variant" => {
            show(Some(v["value"] == "dark"));
            json!({})
        }
        "rename" => done(edit(|c| c.rename(&id, word("name")))),
        "color" => match edit(|c| c.set_colors(&id, dark, &[(word("key").to_string(), v["color"].clone())].into_iter().collect())) {
            Ok(_) => json!({}),
            Err(e) => error(e),
        },
        "monospaced" => done(edit(|c| c.set_monospaced(&id, dark, v["on"] == true))),
        _ => error(format!("unknown op {op}")),
    }
}

/// None: not one of these.
pub(crate) fn call(name: &str, v: &Value) -> Option<Value> {
    let id = v["id"].as_str().unwrap_or("");
    Some(match name {
        "systemDark" => {
            SYSTEM_DARK.store(v["on"] == true, Relaxed);
            redraw();
            json!({})
        }
        "themeNow" => {
            let mut p = prefs();
            let t = p.theme(system_dark());
            json!({"id": t.id, "dark": t.dark, "background": t.background, "text": t.text, "hover": t.hover, "showsDark": p.is_dark(system_dark()), "appearance": p.shown_appearance()})
        }
        "themes" => theme::picker(&prefs(), system_dark()),
        "themePreview" => {
            let size = |k: &str| v[k].as_f64().unwrap_or(0.0);
            let ops = theme::lookup(id).map(|t| chartizer_core::session::ops_json(&chartizer_core::theme_preview::ops(&t, size("w"), size("h"))));
            json!({"ops": ops.unwrap_or_else(|| "[]".into())})
        }
        "themeEditor" => {
            let own = theme::custom();
            let Some(t) = own.theme(id) else { return Some(json!({"gone": words::w("themes.deleted")})) };
            let dark = prefs().is_dark(system_dark());
            if lock(&EDITED).replace(t.id.clone()).as_ref() != Some(&t.id) {
                show(Some(dark));
            }
            t.editor(dark)
        }
        "themeClose" => {
            let mine = lock(&EDITED).take_if(|e| e == id).is_some();
            if mine {
                show(None);
            }
            json!({})
        }
        "themeDo" => run(v["op"].as_str().unwrap_or(""), v),
        _ => return None,
    })
}
