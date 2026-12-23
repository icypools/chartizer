//! The app on the core (chartizer-ffi: windows.rs, docs_call.rs, pages.rs). A tab's `view` is the core's last word on it
//! and its charts; what the person does goes to the core (`does`, `cmd`, a call), which saves, loads and notes it, and
//! `listen` brings everything that reads otherwise from then on, whoever changed it.

use crate::{control, env, lists, logos, menus, windows, Ui};
use adw::prelude::*;
use chartizer_core::session::Session;
use chartizer_ffi::{charts, windows::command};
use gtk::{gio, glib};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// The core reads the person's files, before anything is asked of it. A capture's chart shows generated bars where the
/// network gives none.
pub fn open() {
    if env("CHARTIZER_SCREENSHOT").is_some() {
        std::env::set_var("CHARTIZER_DEMO_FALLBACK", "1");
    }
    chartizer_ffi::call(&json!({"fn": "open", "dir": crate::config_dir(), "demo": demo(), "clock12": clock12()}));
}

/// Whether the desktop's clock shows 12 hours.
fn clock12() -> bool {
    const DESKTOP: &str = "org.gnome.desktop.interface";
    let known = gio::SettingsSchemaSource::default().and_then(|s| s.lookup(DESKTOP, true)).is_some_and(|s| s.has_key("clock-format"));
    known && gio::Settings::new(DESKTOP).string("clock-format") == "12h"
}

/// Tells the core whether the app is light or dark, now and whenever that changes.
pub fn tell_dark() {
    let tell = |s: &adw::StyleManager| _ = chartizer_ffi::call(&json!({"fn": "systemDark", "on": s.is_dark()}));
    let style = adw::StyleManager::default();
    tell(&style);
    style.connect_dark_notify(tell);
}

/// Debug hook CHARTIZER_DEMO=1: generated bars, no network, no secrets.
pub fn demo() -> bool {
    env("CHARTIZER_DEMO").is_some()
}

/// A key of prefs.json: what the person chose, else the default.
pub fn pref(key: &str) -> Value {
    chartizer_ffi::call(&json!({"fn": "prefsValues", "keys": [key]}))[key].take()
}

/// Changes keys of prefs.json (null: back to the default); every window shows it once the core tells.
pub fn set_prefs(set: Value) {
    chartizer_ffi::call(&json!({"fn": "prefsEdit", "set": set}));
}

impl Ui {
    /// A call about this tab: a page of its own ("desk"), or something done on it.
    pub fn here(&self, mut v: Value) -> Value {
        (v["window"], v["desk"]) = (json!(self.id), json!(self.id));
        chartizer_ffi::call(&v)
    }

    /// An edit of the tab by its "op" (`windowDo`). Answers the new view, with a name to ask for ("ask") or a "result"; or
    /// {"error"}.
    pub fn does(self: &Rc<Self>, mut op: Value) -> Value {
        op["fn"] = json!("windowDo");
        let r = self.here(op);
        if r["error"].is_null() {
            self.show(r.clone());
        }
        r
    }

    /// Runs an item of the window's menus, a button or a shortcut by the core's id (windows/menu.rs `run`) and shows what is
    /// left to show. `about`: the legend line it is of ("key"), its chart.
    pub fn run(self: &Rc<Self>, id: &str, about: Value) {
        let mut v = about.clone();
        (v["fn"], v["id"]) = (json!("windowRun"), json!(id));
        let r = self.here(v);
        self.show_now();
        if r["ask"].is_object() {
            let (ui, id) = (self.clone(), id.to_string());
            menus::ask_name(&self.window, &r["ask"], move |n| {
                let mut about = about.clone();
                about["name"] = json!(n);
                ui.run(&id, about);
            });
        }
        if let Some(page) = r["open"].as_str() {
            self.open(page, &Value::Null);
        }
        // A step undone in another tab: that one comes forward.
        if let Some(of) = r["window"].as_str().filter(|id| *id != self.id).and_then(windows::find) {
            windows::select(&of);
        }
        if let Some(t) = r["text"].as_str() {
            self.say(t, 2);
        }
    }

    /// Shows a page by the core's name for it. `how`: the "name" of a screen to run or of what to search for, "builder": the
    /// strategy an agent built.
    pub fn open(self: &Rc<Self>, page: &str, how: &Value) {
        let name = how["name"].as_str();
        match page {
            "search" => crate::toolbar::search(self, name),
            "settings" => _ = crate::prefs::open(self),
            "shortcuts" => crate::shortcuts::window(&self.window).present(),
            "newWindow" | "newTab" => windows::open(self, page == "newTab", None),
            "financials" => crate::financials::open(self),
            "curve" => crate::curve::open(self),
            "options" => crate::options::open(self, how["builder"] == true),
            "portfolio" => crate::portfolios::open(self),
            "screener" => crate::screener::open(self, name),
            _ if page == "ma" || page.starts_with("st:") => crate::settings::open(self, page),
            _ => {
                let menu = self.popups.borrow().get(page).cloned();
                if let Some(b) = menu {
                    b.popup();
                }
            }
        }
    }

    /// A line at the window's bottom for so many seconds (0: until it is closed).
    pub fn say(&self, text: &str, seconds: u32) {
        let t = crate::toast(text);
        t.set_timeout(seconds);
        self.toast.add_toast(t);
    }

    pub fn reads(&self, mut op: Value) -> Value {
        op["fn"] = json!("windowRead");
        self.here(op)["result"].take()
    }

    pub fn charts(&self) -> Vec<usize> {
        self.view.borrow()["charts"].as_array().into_iter().flatten().filter_map(|c| c["chart"].as_u64()).map(|c| c as usize).collect()
    }

    pub fn active(&self) -> usize {
        self.view.borrow()["active"].as_u64().unwrap_or(0) as usize
    }

    /// What the view says of the active chart ("chart", "symbol", "interval", "loading", "failed").
    fn now(&self, key: &str) -> Value {
        self.view.borrow()["charts"][self.active()][key].clone()
    }

    pub fn chart(&self) -> usize {
        self.now("chart").as_u64().unwrap_or(0) as usize
    }

    pub fn symbol(&self) -> String {
        self.now("symbol").as_str().unwrap_or("").to_string()
    }

    /// A command for the active chart.
    pub fn cmd(&self, v: Value) -> Value {
        command(self.chart(), &v).unwrap_or_default()
    }

    /// The active chart itself, to draw from and read off.
    pub fn with<R>(&self, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
        charts::with(self.chart(), f)
    }

    /// The tab as the core has it now.
    pub fn show(self: &Rc<Self>, v: Value) {
        self.view.replace(v);
        let (title, list, loading) = {
            let v = self.view.borrow();
            (v["title"].as_str().unwrap_or("").to_string(), v["showWatchlist"] == true, v["charts"].as_array().into_iter().flatten().any(|c| c["loading"] == true))
        };
        self.page().set_title(&title);
        if self.split.shows_sidebar() != list {
            self.split.set_show_sidebar(list);
        }
        self.show_failed();
        crate::grid::sync_ui(self);
        crate::events::show(self);
        if !loading {
            crate::hooks::loaded(self);
        }
    }

    pub fn show_now(self: &Rc<Self>) {
        let v = self.here(json!({"fn": "windowView"}));
        if v["error"].is_null() {
            self.show(v);
        }
    }

    /// The charts drawn again, with what is read off them.
    pub fn redraw(self: &Rc<Self>) {
        crate::legend::show(self);
        crate::legend::speak(self);
        crate::toolbar::quote(self);
        crate::feeds::show(self);
        self.area.queue_draw();
    }

    /// Why the active chart's bars didn't come, over the ones still drawn, until a later load works.
    fn show_failed(&self) {
        let error = self.now("failed");
        let mut up = self.failed.borrow_mut();
        if up.as_ref().and_then(|t| t.title()).as_deref() == error.as_str() {
            return;
        }
        if let Some(old) = up.take() {
            old.dismiss();
        }
        if let Some(e) = error.as_str() {
            let t = crate::toast(e);
            t.set_timeout(0);
            self.toast.add_toast(t.clone());
            *up = Some(t);
        }
    }
}

// MARK: What changes by itself

type Read = Rc<dyn Fn()>;

thread_local! {
    /// The watchlists' rows by symbol as they read now (pages.rs `rows`).
    static ROWS: RefCell<HashMap<String, Value>> = RefCell::default();
    /// Who shows a file ("prefs", "themes", …), a page ("financials", "options/<tab>") or a logo ("logo/<key>").
    static READERS: RefCell<Vec<(u64, String, Read)>> = RefCell::default();
    /// How often each name was told, for what isn't on the screen yet.
    static TOLD: RefCell<HashMap<String, u64>> = RefCell::default();
    static LAST_READER: Cell<u64> = const { Cell::new(0) };
}

pub fn row(symbol: &str) -> Option<Value> {
    ROWS.with_borrow(|r| r.get(symbol).cloned())
}

fn told(name: &str) -> u64 {
    TOLD.with_borrow(|t| t.get(name).copied().unwrap_or(0))
}

/// `read` runs when `name` changed, for as long as `on` is on the screen, and as it comes there when it changed before.
pub fn follow(on: &impl IsA<gtk::Widget>, name: &str, read: impl Fn() + 'static) {
    let id = LAST_READER.replace(LAST_READER.get() + 1);
    let (name, read, seen): (String, Read, _) = (name.into(), Rc::new(read), Rc::new(Cell::new(told(name))));
    let add = {
        let (name, seen) = (name.clone(), seen.clone());
        move || {
            READERS.with_borrow_mut(|r| {
                r.retain(|x| x.0 != id);
                r.push((id, name.clone(), read.clone()));
            });
            if seen.replace(told(&name)) != told(&name) {
                let read = read.clone();
                glib::idle_add_local_once(move || read());
            }
        }
    };
    if on.is_mapped() {
        add();
    }
    on.connect_map(move |_| add());
    on.connect_unmap(move |_| {
        READERS.with_borrow_mut(|r| r.retain(|x| x.0 != id));
        seen.set(told(&name));
    });
}

fn changed(name: &str) {
    TOLD.with_borrow_mut(|t| *t.entry(name.to_string()).or_default() += 1);
    let of: Vec<Read> = READERS.with_borrow(|r| r.iter().filter(|x| x.1 == name).map(|x| x.2.clone()).collect());
    of.iter().for_each(|read| read());
}

/// Waits for the core's news (off the main loop) for as long as the app runs.
pub fn listen() {
    glib::spawn_future_local(async {
        let mut anew = true;
        loop {
            // Not counted by ci::blocking: it waits for as long as nothing changes.
            let Ok(news) = gio::spawn_blocking(move || chartizer_ffi::call(&json!({"fn": "wait", "ms": 60_000, "anew": anew}))).await else { break };
            anew = false;
            take(&news);
        }
    });
}

fn take(news: &Value) {
    let texts = |k: &str| chartizer_core::texts(&news[k]);
    let (files, pages, ids) = (texts("files"), texts("pages"), texts("windows"));
    let charts: Vec<usize> = news["charts"].as_array().into_iter().flatten().filter_map(|c| c.as_u64()).map(|c| c as usize).collect();
    let rows: Vec<String> = news["rows"].as_object().into_iter().flatten().map(|(s, r)| {
        ROWS.with_borrow_mut(|all| all.insert(s.clone(), r.clone()));
        s.clone()
    }).collect();
    if let Some(open) = news["open"]["windows"].as_array() {
        windows::arrange(open);
    }
    let has = |f: &str| files.iter().any(|x| x == f);
    let looks = pages.iter().any(|p| p == "theme");
    if looks || has("prefs") {
        crate::prefs::appearance();
    }
    for ui in windows::all() {
        if has("prefs") || has("watchlists") {
            lists::show(&ui);
        }
        if has("prefs") {
            crate::draw_tools::show_folded(&ui);
        }
        if has("settings") {
            lists::fit_width(&ui.split, None);
        }
        if looks || !rows.is_empty() {
            lists::fill_rows(&ui, (!looks).then_some(&rows));
        }
        if ids.contains(&ui.id) || has("prefs") {
            ui.show_now();
        } else if looks || rows.contains(&ui.symbol()) || ui.charts().iter().any(|c| charts.contains(c)) {
            ui.redraw();
        }
    }
    lists::flash(news);
    if !charts.is_empty() {
        changed("charts");
    }
    files.iter().chain(&pages).for_each(|n| changed(n));
    for key in texts("logos") {
        logos::forget(&key);
        changed(&format!("logo/{key}"));
    }
    if let Some(ui) = windows::front() {
        texts("notices").iter().for_each(|n| ui.say(n, 0));
        if let Some(n) = news["notice"]["text"].as_str() {
            ui.say(n, news["notice"]["seconds"].as_u64().unwrap_or(0) as u32);
        }
    }
    if news["brokers"].is_object() {
        crate::sources::show_brokers(&news["brokers"]);
    }
    // What only the app can do: decode images, keep secrets.
    crate::widgets::list(news, "images").for_each(logos::keep);
    if !demo() {
        crate::sources::keep_secrets(&news["secrets"]);
    }
    crate::widgets::list(news, "asks").for_each(control::run);
}
