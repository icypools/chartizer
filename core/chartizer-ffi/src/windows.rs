//! The open windows with their charts, for every app: which charts a window has and how they are arranged, what each
//! shows, its zoom, what is loaded and when, what is saved and what is one step to undo. An app makes a native window for
//! each one here, draws its charts (`cz_chart_draw`) and hands on what the person does; what changed by itself (bars
//! that arrived, a price, an agent, a sync) comes with `wait`.
//!
//! - `windowSaved` → {"front","windows": [{"id","frame","tabGroup","tabShown"}]}: the windows to open at start, the first alone
//!   for a first start (a phone has one), and the id of the one in front last.
//! - `windowOpen` {"window"?, "from"?, "tab"?, "symbol"?, "start"?} → the view: the saved window with that id, else
//!   a new one that starts with a copy of the active chart of `from` (`tab`: as a tab beside it). Null for an id that was
//!   closed before the app came to show it: there is no window to make. `start` {"symbol","interval","grid","sizes",
//!   "studies","settings"}: a debug hook for the first window (else CHARTIZER_SYMBOL, …).
//! - `windowClose` {"window"} → {"last", "show"?}: the last one stays saved for the next start; `show` is the tab that
//!   comes to the front in its place.
//! - `windowSize` {"width","height": the screen's room, in points} → {"width","height"}: how large a window without a place
//!   of its own opens.
//! - `windowPlace` {"window","frame"?,"tabs"?,"tabShown"?,"front"?,"visible"?,"rows"?,"cardClosed"?} → {"front": the window in
//!   front last}: what the app knows of it: where it is, the tabs beside it in the order the person dragged them into (their
//!   ids; it alone: a window by itself), whether it is the one of them that shows, is in front, can be seen and shows its
//!   watchlist, and the event card ({"kind","time"}) that closed by itself.
//! - `watchlistWidth` {"total","to"?} → {"width","min","max"}: how wide the watchlist is beside the charts of a window
//!   `total` wide; `to`: as the person dragged it, for every window of this device.
//! - `watchlistColumns` {"width","column"?,"to"?} → {"widths": [symbol, last, change]}: its columns in a list with
//!   `width` for them; `to`: column 1 or 2 as the person dragged it, null for the shipped width.
//! - `strategyWidth`: the same for the strategy beside the option chain; `to` null: the shipped width.
//! - `windowShow` {"window"}: its tab comes to the front of its group → the view.
//! - `windowDo` {"window","op",…}: an edit (window.rs `Window::run`) → the view, with "ask" (a name to ask for) or
//!   "result"; or {"error"}.
//! - `windowRead` {"window","op",…} → {"result"} (window.rs `Window::read`).
//! - `windowView` {"window"} → {"id","number","count","title","charts": [{"chart","id","symbol","interval","loading",
//!   "failed"}],"canUndo","canRedo","panels": which panels apply to its symbol and their menu items,"card": the event
//!   whose card is open ({"kind", "time"}; pages.rs `eventCard`) or null, and the window as saved}. A chart's "chart"
//!   is what the `cz_chart_…` calls take.
//! - `windowFrames` {"window","w","h","tools": the box of the drawing tools floating over them, {x, y, w, h} or null} →
//!   {"frames": [[x, y, w, h]], "dividers": [{"vertical","frame"}]}: the charts laid out in that room, which everything
//!   else about their places goes by from then on (the pointer, what starts clear of the tools).
//! - `screenLayout` {"window","width","height"} → screen.rs `layout`: what a phone's or tablet's window has room for.
//! - `windowPointer`: windows/pointer.rs. `windowMenu` and `windowRun`: windows/menu.rs.
//! - `windowSync` {"window"} → {"again","follow"}: before drawing, the charts that follow each other's pointer or dates do
//!   (`again`: draw once more; `follow`: whether they do at all, so that one moved asks for drawing the others).
//! - `woke` {}: the device was asleep: its sockets are opened anew.
//! - `wait` {"ms","anew"?} → what changed since the last answer: "charts" (the ones to draw), "windows" (ids whose view
//!   changed), "open" (`windowSaved`'s shape: the windows there are now, when that changed), "rows" (pages.rs `rows`: the
//!   watchlist's rows that read otherwise) with "flash" {"SYM": "up" | "down"} in the look of "style", "files" (the
//!   person's files that changed), "undo" {"can_undo","can_redo"}, "notice" {"text","seconds","undo"?} (a line to show
//!   for so long, with an Undo button after an agent's change), "pages", "images" and "logos" (pages.rs), "secrets",
//!   "brokers", "sync" and "notices" (watch.rs), "control" and "asks" (serve.rs). The app takes them in this order of
//!   things: "open" before "asks". `anew`: the app's first, everything there is. Blocks: call it in a loop off the UI
//!   thread.

use chartizer_core::lock;
use crate::charts::{self, hold, with, Chart};
use crate::{docs_call, load, pages, watch};
use chartizer_core::chart::Rect;
use chartizer_core::docs::{self, Doc};
use chartizer_core::layouts::{GridDivider, GridPreset, GridShares};
use chartizer_core::saved_windows as saved;
use chartizer_core::session::{sync_grid, Session};
use chartizer_core::watchlist::{new_id, shown_rows, WatchlistFile};
use chartizer_core::window::{ChartCell, Window};
use chartizer_data::stream;
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Condvar, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

/// Between the charts of a grid, in points.
const GAP: f64 = if cfg!(target_vendor = "apple") { 1.0 } else { 4.0 };
/// A change is saved, and is a step to undo, when nothing followed it for `REST`; `AT_LAST` after the first at the latest.
const REST: Duration = Duration::from_millis(400);
const AT_LAST: Duration = Duration::from_secs(2);

struct Open {
    id: String,
    win: Window,
    charts: Vec<Chart>,
    frame: Value,
    group: Option<String>,
    /// The tab of its group in front.
    shown: bool,
    front: bool,
    visible: bool,
    /// Its watchlist is on the screen when the window shows one (a phone has it on another page).
    rows: bool,
    card: Value,
    /// The charts' room as last laid out, and the drawing tools' box over it.
    size: (f64, f64),
    tools: Option<Rect>,
    /// A phone's or tablet's window with room for the watchlist beside the chart.
    beside: bool,
    /// The line being dragged, and where the pointer took it last.
    drag: Option<(GridDivider, f64)>,
    press: Option<pointer::Press>,
    fingers: Option<pointer::Fingers>,
    synced: Option<f64>,
}

#[derive(Default)]
struct All {
    open: Vec<Open>,
    /// The window that was in front last.
    last: String,
}

mod menu;
mod pointer;
pub(crate) use menu::settings;
pub(crate) use pointer::{card, card_now};

static ALL: Mutex<All> = Mutex::new(All { open: vec![], last: String::new() });

/// (Take `hold` first; nothing under it may ask for the windows again.)
fn all() -> MutexGuard<'static, All> {
    lock(&ALL)
}

impl All {
    fn at(&mut self, id: &str) -> Option<&mut Open> {
        self.open.iter_mut().find(|o| o.id == id)
    }
    fn of(&mut self, chart: usize) -> Option<(&mut Open, usize)> {
        self.open.iter_mut().find_map(|o| o.charts.iter().position(|c| c.0 == chart).map(|k| (o, k)))
    }
    /// Window `id` is one of `tabs` (alone: of none). The rest of a group it was dragged out of tell of themselves.
    fn group(&mut self, id: &str, tabs: &[String]) {
        let of = |a: &All, id: &String| a.open.iter().find(|o| o.id == *id).and_then(|o| o.group.clone());
        let group = (tabs.len() > 1).then(|| tabs.iter().find_map(|t| of(self, t)).unwrap_or_else(new_id));
        for o in self.open.iter_mut() {
            if o.id == id || tabs.contains(&o.id) {
                o.group = group.clone();
            } else if group.is_some() && o.group == group {
                o.group = None;
            }
        }
    }
    fn number(&self, id: &str) -> usize {
        self.open.iter().position(|o| o.id == id).map_or(0, |k| k + 1)
    }
}

impl Open {
    fn snapshot(&self) -> Value {
        let mut v = self.win.snapshot(&self.charts);
        v["id"] = json!(self.id);
        if self.frame.is_array() {
            v["frame"] = self.frame.clone();
        }
        if let Some(g) = &self.group {
            v["tabGroup"] = json!(g);
            v["tabShown"] = json!(self.shown);
        }
        v
    }
    fn active(&self) -> usize {
        self.charts[self.win.active].0
    }
}

// MARK: What the app is told

#[derive(Default)]
pub(crate) struct News {
    pub charts: BTreeSet<usize>,
    windows: BTreeSet<String>,
    open: bool,
    undo: bool,
    notice: Value,
    pub pages: BTreeSet<String>,
    pub images: Vec<Value>,
    pub logos: Vec<String>,
    pub secrets: Vec<Value>,
    pub brokers: bool,
    pub sync: Value,
    pub notices: Vec<String>,
    pub control: bool,
    pub asks: Vec<Value>,
}

static NEWS: Mutex<Option<News>> = Mutex::new(None);

pub(crate) fn tell(f: impl FnOnce(&mut News)) {
    f(lock(&NEWS).get_or_insert_default());
    stream::poke();
}

thread_local! {
    /// The files and pages that the call being answered on this thread changed.
    static TURNED: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
}

pub(crate) fn turned(name: &str) {
    TURNED.with_borrow_mut(|t| _ = t.insert(name.into()));
}

/// A page reads otherwise now.
pub(crate) fn tell_page(name: String) {
    turned(&name);
    tell(|n| _ = n.pages.insert(name));
}

/// `answer` with "turned": the names of the files and pages it changed, which `wait` tells too, a moment later. For a
/// view that must show at once what was just typed or switched in it.
pub(crate) fn with_turned(answer: impl FnOnce() -> Value) -> Value {
    TURNED.take();
    let mut r = answer();
    let t = TURNED.take();
    if !t.is_empty() && r.is_object() {
        r["turned"] = json!(t);
    }
    r
}

pub(crate) fn notice(v: Value) {
    tell(|n| n.notice = v);
}

/// A line about what the person did, for as long as it takes to read.
pub(crate) fn say(text: &str) {
    notice(json!({"text": text, "seconds": if text.len() > 40 { 4 } else { 2 }}));
}

/// The view of a window changed.
fn told(id: &str) {
    tell(|n| _ = n.windows.insert(id.into()));
}

/// The files that every chart is drawn from.
const DRAWN: [Doc; 3] = [Doc::Prefs, Doc::Themes, Doc::Settings];

fn wait(ms: u64, anew: bool) -> Value {
    if anew {
        pages::rows_anew();
        tell(|n| (n.open, n.undo, n.brokers, n.control) = (true, true, true, true));
    }
    let mut r = stream::wait(Duration::from_millis(ms.min(600_000)));
    let ticked = chartizer_core::texts(&r["charts"]);
    let told = std::mem::take(&mut lock(&NEWS).get_or_insert_default().brokers);
    let brokers = told.then(|| watch::brokers_changed(anew)).flatten();
    // (No app shows the windows' own file.)
    let files: Vec<&str> = docs_call::changed().into_iter().filter(|f| *f != Doc::Windows.name()).collect();
    let mut news = lock(&NEWS).take().unwrap_or_default();
    if told {
        news.pages.insert("sources".into());
    }
    news.logos.extend(chartizer_data::exchanges::news());
    news.pages.extend(docs_call::desks_of(&files).into_iter().flat_map(|page| ids().into_iter().map(move |id| format!("{page}/{id}"))));
    if files.iter().any(|f| DRAWN.iter().any(|d| d.name() == *f)) || brokers.is_some() {
        news.charts.extend(charts());
    }
    if !ticked.is_empty() {
        let _held = hold();
        for c in all().open.iter().flat_map(|o| &o.charts) {
            let shows = |s: &Session| ticked.iter().any(|t| t.eq_ignore_ascii_case(s.symbol.trim()) || s.compare_symbols.contains(t));
            if with(c.0, |s| shows(s)) == Some(true) {
                news.charts.insert(c.0);
            }
        }
    }
    r["charts"] = json!(news.charts);
    r["windows"] = json!(news.windows);
    r["rows"] = pages::rows(&stream::rows(), &r["missing"]);
    for k in ["quotes", "missing"] {
        r.as_object_mut().map(|o| o.remove(k));
    }
    r["files"] = json!(files);
    for (k, x) in [("pages", json!(news.pages)), ("images", json!(news.images)), ("logos", json!(news.logos)), ("secrets", json!(news.secrets)), ("notices", json!(news.notices)), ("asks", json!(news.asks))] {
        if x.as_array().is_some_and(|a| !a.is_empty()) {
            r[k] = x;
        }
    }
    for (k, x) in [("brokers", brokers.unwrap_or_default()), ("sync", news.sync), ("control", crate::serve::news(news.control))] {
        if !x.is_null() {
            r[k] = x;
        }
    }
    if news.open {
        r["open"] = json!({"front": target(&Value::Null), "windows": list()});
    }
    if news.undo {
        let u = undo_now();
        r["undo"] = json!({"can_undo": u.0, "can_redo": u.1});
    }
    if !news.notice.is_null() {
        r["notice"] = news.notice;
    }
    r
}

/// Whether there is something to undo, and to do again.
static UNDO: Mutex<(bool, bool)> = Mutex::new((false, false));

pub(crate) fn undo_now() -> (bool, bool) {
    *lock(&UNDO)
}

// MARK: Saving

/// What the person or an agent changed in a window and isn't noted yet.
struct Moved {
    first: Instant,
    last: Instant,
    /// The charts whose view was moved.
    views: BTreeSet<usize>,
}

#[derive(Default)]
struct Keep {
    moved: BTreeMap<String, Moved>,
    /// A finger or button is down on a chart: what it does isn't done yet.
    pressed: bool,
    woken: bool,
}

static KEEP: Mutex<Keep> = Mutex::new(Keep { moved: BTreeMap::new(), pressed: false, woken: false });
static WAKE: Condvar = Condvar::new();

fn kept() -> MutexGuard<'static, Keep> {
    lock(&KEEP)
}

/// Something the keeper sleeps for may be due sooner.
pub(crate) fn wake() {
    kept().woken = true;
    WAKE.notify_all();
}

fn moved(id: &str, view: Option<usize>) {
    let now = Instant::now();
    let mut k = kept();
    let m = k.moved.entry(id.into()).or_insert_with(|| Moved { first: now, last: now, views: BTreeSet::new() });
    m.last = now;
    m.views.extend(view);
    WAKE.notify_all();
}

/// Saves what came to rest, and loads the bars that have come due, for as long as the app runs.
fn keeper() {
    let mut next = Duration::ZERO;
    loop {
        let ready: Vec<String> = {
            let mut k = kept();
            let mut rest = next;
            if !k.pressed {
                rest = k.moved.values().map(|m| REST.saturating_sub(m.last.elapsed()).min(AT_LAST.saturating_sub(m.first.elapsed()))).fold(rest, Duration::min);
            }
            if !k.woken && !rest.is_zero() {
                k = WAKE.wait_timeout(k, rest).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0);
            }
            k.woken = false;
            let held = k.pressed;
            k.moved.iter().filter(|(_, m)| !held && (m.last.elapsed() >= REST || m.first.elapsed() >= AT_LAST)).map(|(id, _)| id.clone()).collect()
        };
        ready.iter().for_each(|id| note(id));
        next = due();
    }
}

/// Loads the bars, and asks for the lines under perpetuals' charts, that have come due in the windows that can be seen;
/// how long until the next are.
fn due() -> Duration {
    let ids: Vec<usize> = {
        let _held = hold();
        let a = all();
        a.open.iter().filter(|o| o.visible).flat_map(|o| o.charts.iter().map(|c| c.0)).collect()
    };
    let line = |c: usize| with(c, |s| s.symbol.trim().to_string()).filter(|s| !s.is_empty()).and_then(|s| pages::perp_due(&s));
    let next = ids.into_iter().flat_map(|c| [load::again(c, true), line(c)]).flatten().fold(3600.0, f64::min);
    Duration::from_secs_f64(next.max(0.25))
}

/// Something is on the screen, or is about to be; `until_seen` waits for it.
static SEEN: Condvar = Condvar::new();
static VISIBLE: Mutex<bool> = Mutex::new(false);

pub(crate) fn until_seen() {
    let mut v = lock(&VISIBLE);
    while !*v {
        v = SEEN.wait(v).unwrap_or_else(|e| e.into_inner());
    }
}

/// Waits `d`, or less when a window comes back to the screen meanwhile.
pub(crate) fn pause(d: Duration) {
    let v = lock(&VISIBLE);
    let was = *v;
    let _ = SEEN.wait_timeout_while(v, d, |v| *v || !was);
}

pub(crate) fn visible() -> bool {
    *lock(&VISIBLE)
}

fn seen() {
    let now = all().open.iter().any(|o| o.visible);
    if std::mem::replace(&mut *lock(&VISIBLE), now) != now {
        SEEN.notify_all();
    }
}

pub(crate) fn ids() -> Vec<String> {
    let _held = hold();
    all().open.iter().map(|o| o.id.clone()).collect()
}

/// Every chart there is.
pub(crate) fn charts() -> Vec<usize> {
    let _held = hold();
    all().open.iter().flat_map(|o| o.charts.iter().map(|c| c.0)).collect()
}

/// The active chart of its window.
pub(crate) fn is_active(chart: usize) -> bool {
    let _held = hold();
    all().of(chart).is_some_and(|(o, k)| o.win.active == k)
}

/// The charts of `symbol` are drawn again.
pub(crate) fn redraw(symbol: &str) {
    let of: Vec<usize> = charts().into_iter().filter(|c| with(*c, |s| s.symbol.trim() == symbol) == Some(true)).collect();
    tell(|n| n.charts.extend(of));
}

/// Another symbol on a chart, as when the person picks it.
pub(crate) fn show_symbol(chart: usize, symbol: &str) {
    let _held = hold();
    let at = all().of(chart).map(|(o, k)| (o.id.clone(), k));
    if let Some((id, k)) = at {
        edit(&id, &json!({"op": "symbol", "cell": k, "symbol": symbol}));
    }
}

/// Every price and every chart is asked for again (Reload, or the sources aren't the same any more).
pub(crate) fn reload() {
    pages::forget_perps();
    stream::refresh();
    charts().into_iter().for_each(|c| _ = load::again(c, false));
}

/// The person changed a file or a page of this window, which is a step to undo.
pub(crate) fn edited(id: &str) {
    moved(id, None);
}

/// Notes what changed in a window since the last time: a step of the edit history, the zooms, the margin right of the
/// newest bar, the chart's settings and the window as the next start opens it.
fn note(id: &str) {
    let _held = hold();
    let Some(m) = kept().moved.remove(id) else { return };
    let Some((chart, first, views)) = ({
        let mut a = all();
        let first = a.open.first().is_some_and(|o| o.id == id);
        a.at(id).map(|o| (o.active(), first, o.charts.iter().zip(&o.win.ids).filter(|(c, _)| m.views.contains(&c.0)).map(|(c, i)| (c.0, i.clone())).collect::<Vec<_>>()))
    }) else { return };
    history(id, true);
    let mut zoom = Value::Null;
    let mut margin = None;
    for (c, cell) in views {
        let now = if zoom.is_null() { zooms() } else { zoom.clone() };
        with(c, |s| {
            let z = s.command(&json!({"cmd": "candleWidth", "chart": cell, "zoom": now}));
            if z["zoom"].is_object() {
                zoom = z["zoom"].clone();
            }
            margin = s.keep_margin().or(margin);
        });
    }
    if let Some(m) = margin {
        docs_call::set_prefs(&json!({"chart.rightMargin": m}));
        history(id, false);
    }
    // The first window's chart is the one a start opens with, and the one other devices get.
    let mut set = if first { with(chart, |s| s.settings_json()).unwrap_or_default() } else { json!({}) };
    if zoom.is_object() {
        set["zoom"] = zoom;
    }
    if first || set["zoom"].is_object() {
        docs_call::set_settings(&set);
    }
    save(id);
}

fn save(id: &str) {
    let now = all().at(id).map(|o| o.snapshot());
    if let Some(s) = now {
        docs_call::change(Doc::Windows, |t| Some(saved::put(t, s)));
    }
}

/// Everything that waits is noted now.
pub(crate) fn note_all() {
    let ids: Vec<String> = kept().moved.keys().cloned().collect();
    ids.iter().for_each(|id| note(id));
}

fn zooms() -> Value {
    Some(docs::setting("zoom")).filter(Value::is_object).unwrap_or(json!({}))
}

/// The edit history's look at a window: a `step` of what changed, or where the next one starts from.
pub(crate) fn history(id: &str, step: bool) {
    let Some((chart, state)) = chart_state(id) else { return };
    let r = with(chart, |s| crate::control::run(Some(s), &json!({"command": if step { "edit_changed" } else { "edit_base" }, "state": state})));
    let Some(r) = r else { return };
    let now = (r["result"]["can_undo"] == true, r["result"]["can_redo"] == true);
    let was = std::mem::replace(&mut *lock(&UNDO), now);
    if was != now {
        tell(|n| n.undo = true);
    }
}

/// A window's active chart, and what AI control and the edit history are told of it.
pub(crate) fn chart_state(id: &str) -> Option<(usize, Value)> {
    let _held = hold();
    let mut a = all();
    let o = a.at(id)?;
    let chart = o.active();
    let (symbol, interval) = with(chart, |s| (s.symbol.clone(), s.interval.name().to_string()))?;
    Some((chart, json!({"desk": id, "demo": crate::demo(), "symbol": symbol, "interval": interval, "grid": {"active": o.win.active, "cells": o.charts.len()}})))
}

// MARK: Charts

/// Commands that only read.
const READS: &[&str] = &[
    "arrangePage", "builtins", "candleWidth", "chartMenu", "chartType", "compares", "cursorAt", "drawState", "eventSpots", "failedLoad", "icons",
    "indicatorPicker", "keepouts", "layers", "layout", "legendInset", "legendLines", "legendMenu", "legendRows", "parts", "prefs", "scale", "selection",
    "seriesSpot", "setCandleWidth", "spoken", "studies", "studyPage", "stylePage", "timeZones", "timeframes", "tools",
];

/// A command on a chart (`Session::command`), and what follows from it in its window.
pub fn command(chart: usize, v: &Value) -> Option<Value> {
    let name = v["cmd"].as_str().unwrap_or("");
    let _held = hold();
    let shows = |s: &Session| (s.symbol.clone(), s.interval);
    let was = with(chart, |s| shows(s))?;
    let turn = docs::prefs_turn();
    let mut q = v.clone();
    match name {
        // (A grid's other charts have no buttons beside their legends.)
        "legendRows" => q["editable"] = json!(all().of(chart).is_none_or(|(o, k)| o.win.active == k)),
        // Clear of the drawing tools, where they are over this chart.
        "legendInset" | "legendLines" | "keepouts" => {
            let mut a = all();
            if let Some((r, (o, k))) = a.of(chart).and_then(|(o, k)| Some((o.tools?, (o, k)))) {
                let at = o.frames().get(k).map_or((0.0, 0.0), |f| (f[0], f[1]));
                q["tools"] = json!({"x": r.x - at.0, "y": r.y - at.1, "w": r.w, "h": r.h});
            }
        }
        _ => {}
    }
    let r = with(chart, |s| s.command(&q))?;
    // (A menu's item that only shows a page changes nothing.)
    if READS.contains(&name) || r["open"].is_string() {
        return Some(r);
    }
    match name {
        "pointerDown" | "pinch" => kept().pressed = true,
        "pointerUp" | "pinchEnd" => kept().pressed = false,
        _ => {}
    }
    match name {
        // (On the way: what follows, follows at the end.)
        "pointerDown" | "pointerMove" | "pinch" | "wheel" => {
            let of = all().of(chart).map(|(o, _)| o.id.clone());
            if let Some(id) = of {
                moved(&id, Some(chart));
            }
        }
        _ => {
            let switched = with(chart, |s| shows(s)) != Some(was);
            if switched || name == "setTool" {
                if let Some(o) = all().of(chart).map(|(o, _)| o) {
                    o.card = Value::Null;
                }
            }
            touched(chart, switched, true);
        }
    }
    docs_call::kept(turn);
    Some(r)
}

/// A chart was changed: `switched` to another symbol or timeframe, which linked charts follow; `view`: its view may have
/// moved. What it needs now is loaded, and the change is noted when it has come to rest.
pub(crate) fn touched(chart: usize, switched: bool, view: bool) {
    let _held = hold();
    let Some((id, charts)) = ({
        let mut a = all();
        a.of(chart).map(|(o, k)| {
            if switched {
                let _ = o.win.run(&mut o.charts, &json!({"op": "follow", "cell": k}));
            }
            (o.id.clone(), o.charts.iter().map(|c| c.0).collect::<Vec<_>>())
        })
    }) else { return };
    charts.into_iter().for_each(|c| load::see_to(c, false));
    moved(&id, view.then_some(chart));
    streams();
    told(&id);
}

/// A chart shows another symbol or timeframe from now on: with the zoom saved for it.
pub(crate) fn switched(chart: usize) {
    let _held = hold();
    let cell = all().of(chart).map(|(o, k)| o.win.ids[k].clone());
    if let Some(cell) = cell {
        with(chart, |s| s.command(&json!({"cmd": "setCandleWidth", "chart": cell, "zoom": zooms()})));
    }
}

/// A part of a chart's load is in: what its window says of it (loading, failed) and reads off it is asked for again.
pub(crate) fn loaded(chart: usize) {
    let _held = hold();
    let id = all().of(chart).map(|(o, _)| o.id.clone());
    tell(|n| {
        n.charts.insert(chart);
        n.windows.extend(id);
    });
}

/// What each window needs kept live: the rows of its watchlist and what its charts show.
pub(crate) fn streams() {
    let _held = hold();
    let a = all();
    if a.open.is_empty() {
        return;
    }
    let lists = WatchlistFile::stored(&docs::text(Doc::Watchlists));
    stream::set_flash_enabled(docs::pref("flashTicks") != false);
    let l = lists.current();
    let was = stream::rows();
    let rows: Vec<String> = shown_rows(&l.symbols, &l.id, &chartizer_core::texts(&docs::pref("watchlist.collapsed")))
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["section"].is_null())
        .filter_map(|r| r["symbol"].as_str().map(String::from))
        .collect();
    for o in &a.open {
        let rows = if o.rows && o.win.show_watchlist { rows.clone() } else { vec![] };
        let mut shown: Vec<String> = vec![];
        for c in &o.charts {
            with(c.0, |s| shown.extend(std::iter::once(s.symbol.trim().to_uppercase()).chain(s.compare_symbols.iter().cloned())));
        }
        stream::set_symbols(&o.id, &rows, &shown, o.front, o.visible, crate::demo());
        if crate::demo() {
            stream::demo_quotes(&rows, &std::env::var("CHARTIZER_DEMO_EXT").unwrap_or_default());
        }
    }
    if stream::rows() != was {
        stream::poke();
    }
}

// MARK: Windows

fn list() -> Value {
    let _held = hold();
    let a = all();
    json!(a.open.iter().map(|o| place(&o.snapshot())).collect::<Vec<_>>())
}

fn place(w: &Value) -> Value {
    json!({"id": w["id"], "frame": w["frame"], "tabGroup": w["tabGroup"], "tabShown": w["tabShown"] != false})
}

/// The saved windows (a phone has one); of each group one tab is in front.
fn to_open() -> Value {
    let mut all = saved::parse(&docs::text(Doc::Windows));
    all.retain(|w| w["id"].as_str().is_some_and(|s| !s.is_empty()));
    if crate::phone() {
        all.truncate(1);
    }
    if all.is_empty() {
        return json!([{"id": saved::MAIN, "frame": null, "tabGroup": null, "tabShown": true}]);
    }
    let mut out: Vec<Value> = all.iter().map(place).collect();
    for k in 0..out.len() {
        let g = out[k]["tabGroup"].clone();
        let mates: Vec<usize> = (0..out.len()).filter(|j| g.is_string() && out[*j]["tabGroup"] == g).collect();
        if mates.first() == Some(&k) {
            let front = mates.iter().copied().find(|j| out[*j]["tabShown"] == true).unwrap_or(k);
            mates.iter().for_each(|j| out[*j]["tabShown"] = json!(*j == front));
        }
    }
    json!(out)
}

/// A debug hook's value: what the app was started with, or the environment's.
fn hook(v: &Value, key: &str) -> Option<String> {
    let given = v["start"][key].as_str().map(String::from);
    given.or_else(|| std::env::var(format!("CHARTIZER_{}", if key == "sizes" { "GRID_SIZES".into() } else { key.to_uppercase() })).ok()).filter(|s| !s.is_empty())
}

pub(crate) fn open(v: &Value) -> Value {
    static KEEPER: Once = Once::new();
    let _held = hold();
    let given = v["window"].as_str().filter(|s| !s.is_empty());
    if let Some(id) = given.filter(|id| all().at(id).is_some()) {
        return view(id);
    }
    let from = v["from"].as_str().unwrap_or("");
    let tab = v["tab"] == true;
    let first = all().open.is_empty();
    let id = given.map_or_else(|| if first { saved::MAIN.into() } else { new_id() }, String::from);
    let mut start = saved::parse(&docs::text(Doc::Windows)).into_iter().find(|w| w["id"] == id.as_str()).unwrap_or(Value::Null);
    if start.is_null() && given.is_some() && !first {
        return Value::Null;
    }
    if start.is_null() {
        // A copy of the active chart it came from, a little lower and to the right; a tab in its place.
        let mut a = all();
        if let Some(o) = a.at(from) {
            let single = GridPreset::single();
            let mut w = Window { shares: GridShares::even(&single), preset: single, show_watchlist: o.win.show_watchlist, ids: vec![new_id()], ..Window::default() };
            w.shared = Some(o.charts[o.win.active].interval());
            start = w.to_json();
            start["cells"] = json!([o.charts[o.win.active].setup()]);
            let by = if tab { 0.0 } else { 32.0 };
            start["frame"] = o.frame.clone();
            for k in 0..2 {
                if let Some(x) = o.frame[k].as_f64() {
                    start["frame"][k] = json!(x + by);
                }
            }
            if tab {
                let g = o.group.get_or_insert_with(new_id).clone();
                o.shown = false;
                start["tabGroup"] = json!(g);
            }
        }
    }
    if let Some(s) = v["symbol"].as_str().map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty()) {
        if !start["cells"].is_array() {
            start["cells"] = json!([{}]);
        }
        start["cells"][0]["symbol"] = json!(s);
    }
    let mut s = Session::new(crate::look::system_dark());
    s.take_prefs();
    let hooks = first.then_some(v).filter(|_| start["cells"].is_null() || hook(v, "symbol").or(hook(v, "interval")).is_some() || hook(v, "grid").is_some());
    if first {
        let settings = docs::settings();
        s.apply_settings(&settings);
        if start["cells"].is_null() && settings["symbol"].is_string() {
            // (Files from before the windows were saved.)
            start["cells"] = json!([{"symbol": settings["symbol"], "interval": settings["interval"]}]);
        }
        if let Some(k) = hook(v, "studies") {
            s.set_studies(&k);
        }
        if let Some(t) = hook(v, "settings").and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            s.apply_settings(&t);
            if t["zoom"].is_object() {
                docs_call::set_settings(&json!({"zoom": t["zoom"]}));
            }
        }
        if let (true, symbol, interval) = (hook(v, "symbol").or(hook(v, "interval")).is_some(), hook(v, "symbol"), hook(v, "interval")) {
            start = json!({"cells": [{"symbol": symbol.unwrap_or_default().to_uppercase(), "interval": interval}], "frame": start["frame"]});
        }
    }
    let mut o = Open {
        win: Window::default(), charts: vec![Chart(charts::add(s))], frame: start["frame"].clone(), group: start["tabGroup"].as_str().map(String::from),
        shown: start["tabShown"] != false, front: false, visible: true, rows: v["rows"] != false, card: Value::Null, size: (0.0, 0.0), tools: None, beside: false, drag: None, press: None, fingers: None, synced: None, id: id.clone(),
    };
    if start["cells"].is_array() {
        // (The first window's chart has its setup in the settings; they may have come from another device since.)
        let op = if first { "start" } else { "restore" };
        let _ = o.win.run(&mut o.charts, &json!({"op": op, "snapshot": start}));
    }
    if let Some(g) = hooks.and_then(|v| hook(v, "grid")) {
        let l = WatchlistFile::stored(&docs::text(Doc::Watchlists));
        let symbols: Vec<&String> = l.current().symbols.iter().filter(|s| !chartizer_core::watchlist::is_header(s)).collect();
        let _ = o.win.run(&mut o.charts, &json!({"op": "demo", "name": g, "sizes": hook(v, "sizes"), "symbols": symbols}));
    }
    let ids: Vec<usize> = o.charts.iter().map(|c| c.0).collect();
    {
        let mut a = all();
        if first {
            a.last = id.clone();
        }
        a.open.push(o);
    }
    let _ = chartizer_core::session::HOURS_CHANGED.set(|| {
        stream::tick_charts();
        wake();
    });
    ids.into_iter().for_each(|c| load::see_to(c, false));
    streams();
    save(&id);
    if tab {
        // It is a tab of that window's now.
        save(from);
    }
    history(&id, false);
    tell(|n| n.open = true);
    seen();
    KEEPER.call_once(|| {
        std::thread::spawn(keeper);
    });
    wake();
    view(&id)
}

pub(crate) fn close(id: &str) -> Value {
    let _held = hold();
    note(id);
    let gone = {
        let mut a = all();
        let Some(k) = a.open.iter().position(|o| o.id == id) else { return json!({}) };
        let o = a.open.remove(k);
        if a.last == id {
            a.last.clear();
        }
        o
    };
    gone.charts.iter().for_each(|c| load::forget(c.0));
    stream::close_window(id);
    if all().open.is_empty() {
        seen();
        // (Its place in the file stays: the next start opens it again.)
        return json!({"last": true});
    }
    docs_call::change(Doc::Windows, |t| saved::forget(t, id));
    let (mut show, mut left) = (Value::Null, vec![]);
    {
        let mut a = all();
        let mates: Vec<usize> = (0..a.open.len()).filter(|k| gone.group.is_some() && a.open[*k].group == gone.group).collect();
        if gone.shown && !mates.iter().any(|k| a.open[*k].shown) {
            if let Some(k) = mates.first() {
                a.open[*k].shown = true;
                a.open[*k].frame = gone.frame.clone();
                show = json!(a.open[*k].id);
                left.push(a.open[*k].id.clone());
            }
        }
        // A tab alone is a window.
        if let [k] = mates[..] {
            a.open[k].group = None;
            left.push(a.open[k].id.clone());
        }
        // Its chart is the one a start opens with now.
        left.push(a.open[0].id.clone());
    }
    left.iter().for_each(|w| moved(w, None));
    note_all();
    seen();
    tell(|n| n.open = true);
    json!({"last": false, "show": show})
}

pub(crate) fn placed(v: &Value) -> Value {
    let _held = hold();
    let id = v["window"].as_str().unwrap_or("").to_string();
    let mut a = all();
    let places = |a: &All| a.open.iter().map(|o| (o.id.clone(), o.frame.clone(), o.group.clone(), o.shown)).collect::<Vec<_>>();
    let was = places(&a);
    let told = |a: &All| (a.last.clone(), a.open.iter().map(|o| json!([o.id, o.frame, o.group, o.shown, o.rows, o.visible, o.front, o.card])).collect::<Vec<_>>());
    let before = told(&a);
    let Some(o) = a.at(&id) else { return json!({}) };
    if v["frame"].is_array() {
        o.frame = v["frame"].clone();
    }
    o.shown = v["tabShown"].as_bool().unwrap_or(o.shown);
    o.rows = v["rows"].as_bool().unwrap_or(o.rows);
    o.visible = v["visible"].as_bool().unwrap_or(o.visible);
    if v["cardClosed"].is_object() && ["kind", "time"].iter().all(|k| v["cardClosed"][k] == o.card[k]) {
        o.card = Value::Null;
    }
    let tabs = chartizer_core::texts(&v["tabs"]);
    o.front = v["front"].as_bool().unwrap_or(o.front);
    if o.front {
        a.last = id.clone();
    }
    let front = a.open.iter().any(|o| o.front);
    if v["tabs"].is_array() {
        a.group(&id, &tabs);
    }
    // (Its tabs join or leave the group with it.)
    let new: Vec<String> = places(&a).into_iter().filter(|p| !was.contains(p)).map(|p| p.0).collect();
    // The tabs keep the places the group has among the windows.
    let slots: Vec<usize> = (0..a.open.len()).filter(|k| tabs.contains(&a.open[*k].id)).collect();
    for (k, tab) in slots.into_iter().zip(tabs.iter().filter(|t| a.number(t) > 0).cloned().collect::<Vec<_>>()) {
        if let Some(at) = a.open.iter().position(|o| o.id == tab) {
            a.open.swap(k, at);
        }
    }
    let order: Vec<String> = a.open.iter().map(|o| o.id.clone()).collect();
    let same = told(&a) == before;
    drop(a);
    if !tabs.is_empty() {
        docs_call::change(Doc::Windows, |t| saved::order(t, &order));
    }
    // (An app says it again whenever its system does.)
    if same {
        return json!({"front": all().last});
    }
    if front && !stream::front() {
        watch::front();
    }
    new.iter().for_each(|w| moved(w, None));
    seen();
    streams();
    wake();
    json!({"front": all().last})
}

/// What the keys pressed run (shortcuts.rs `asked`); a "window" given with "at": "chart" has its chart asked first: with
/// nothing selected and no tool in hand they are not its keys.
pub(crate) fn shortcut(v: &Value) -> Value {
    let idle = |id| chart_state(id).and_then(|(c, _)| with(c, |s| s.chart.active_tool.is_none() && s.chart.selected.is_none() && s.chart.selected_series.is_none())) != Some(false);
    if v["at"] == "chart" && v["window"].as_str().is_some_and(idle) {
        return json!({});
    }
    chartizer_core::shortcuts::asked(v)
}

fn list_width(v: &Value) -> Value {
    use chartizer_core::ui_state::{list_limits, list_width, saved_width};
    let total = v["total"].as_f64().unwrap_or(0.0);
    let platform = chartizer_core::platform(v);
    let (min, max) = list_limits(platform, total);
    if let Some(to) = v["to"].as_f64() {
        docs_call::set_settings(&json!({"watchlistWidth": to.clamp(min, max)}));
    }
    json!({"min": min, "max": max, "width": list_width(platform, total, saved_width(docs::setting("watchlistWidth").as_f64()))})
}

fn strategy_width(v: &Value) -> Value {
    const KEY: &str = "options.strategyWidth";
    let (min, max) = chartizer_core::ui_state::strategy_limits(v["total"].as_f64().unwrap_or(0.0));
    if let Some(to) = v.get("to") {
        docs_call::set_prefs(&json!({ KEY: to.as_f64().map(|w| w.clamp(min, max)) }));
    }
    let width = docs::pref(KEY).as_f64().unwrap_or(min);
    json!({"min": min, "max": max, "width": width.clamp(min, max)})
}

fn list_columns(v: &Value) -> Value {
    use chartizer_core::prefs;
    const KEY: &str = "watchlist.colWidths";
    let mut saved: Vec<f64> = serde_json::from_value(docs::pref(KEY)).unwrap_or_default();
    if let (Some(to), Some(w)) = (v.get("to"), v["column"].as_u64().and_then(|c| saved.get_mut(c as usize))) {
        *w = to.as_f64().map_or(prefs::defaults::COL_WIDTHS[v["column"].as_u64().unwrap_or(0) as usize], |w| w.clamp(36.0, 220.0));
        docs_call::set_prefs(&json!({ KEY: saved }));
    }
    json!({"widths": chartizer_core::ui_state::list_columns(v["width"].as_f64().unwrap_or(0.0), saved.get(1).copied().unwrap_or(0.0), saved.get(2).copied().unwrap_or(0.0))})
}

/// Tab `id` comes to the front of its group.
pub(crate) fn show(id: &str) {
    let _held = hold();
    let ids = {
        let mut a = all();
        let Some((group, true)) = a.at(id).map(|o| (o.group.clone(), !o.shown)) else { return };
        let frame = a.open.iter().find(|o| o.group == group && o.shown).map(|o| o.frame.clone());
        for o in a.open.iter_mut().filter(|o| o.group == group) {
            o.shown = o.id == id;
        }
        if let (Some(f), Some(o)) = (frame, a.at(id)) {
            o.frame = f;
        }
        a.open.iter().filter(|o| o.group == group).map(|o| o.id.clone()).collect::<Vec<_>>()
    };
    ids.iter().for_each(|i| moved(i, None));
    tell(|n| n.open = true);
}

/// An edit of a window: done, saved and loaded.
pub(crate) fn edit(id: &str, op: &Value) -> Value {
    let _held = hold();
    note(id);
    let mut q = op.clone();
    let name = op["op"].as_str().unwrap_or("");
    if matches!(name, "layoutAction" | "menu") {
        q["file"] = json!(docs::text(Doc::Layouts));
    }
    let done = {
        let mut a = all();
        let number = a.number(id) as i64;
        let Some(o) = a.at(id) else { return json!({"error": chartizer_core::words::w("appNotReady")}) };
        let was = o.active();
        let r = o.win.run(&mut o.charts, &q);
        if o.active() != was {
            // The crosshair, what is selected and an event's card are the active chart's.
            with(was, |s| (s.chart.hover, s.chart.selected, s.chart.selected_series) = (None, None, None));
            o.card = Value::Null;
        }
        let info = (name == "command").then(|| o.win.info(&o.charts, number));
        r.map(|d| (d, info, o.charts.iter().map(|c| c.0).collect::<Vec<_>>()))
    };
    let (d, info, charts) = match done {
        Ok(d) => d,
        Err(e) => return json!({"error": e}),
    };
    if let Some(p) = d.prefs {
        docs_call::set_prefs(&p);
    }
    if let Some(f) = d.file {
        docs_call::put(Doc::Layouts, f.text());
    }
    charts.into_iter().for_each(|c| load::see_to(c, false));
    moved(id, None);
    streams();
    told(id);
    let mut r = view(id);
    for (k, x) in [("ask", d.ask), ("result", info)] {
        if let Some(x) = x {
            r[k] = x;
        }
    }
    r
}

impl Open {
    fn shares(&self) -> GridShares {
        self.win.shares.fit(&self.win.preset)
    }
    /// The window's room for its charts: width, height and the gap between two.
    fn room(&self) -> (f64, f64, f64) {
        (self.size.0, self.size.1, if self.charts.len() > 1 { GAP } else { 0.0 })
    }
    /// A line between charts moved by `delta` points; None: the charts beside it made even.
    fn divide(&mut self, d: GridDivider, delta: Option<f64>) {
        let (p, mut s, (w, h, gap)) = (&self.win.preset, self.shares(), self.room());
        match delta {
            Some(by) => s = p.drag_divider(&s, d, by, w, h, gap),
            None => s.even_out(p, d),
        }
        self.win.shares = s;
    }
    fn frames(&self) -> Vec<[f64; 4]> {
        let (s, (w, h, gap)) = (self.shares(), self.room());
        self.win.preset.frames(w, h, gap, &s.outer, &s.inner).iter().map(|r| [r.0, r.1, r.2.max(1.0), r.3.max(1.0)]).collect()
    }
    fn dividers(&self) -> Vec<Value> {
        let (p, (w, h, gap)) = (&self.win.preset, self.room());
        let lines = if self.charts.len() > 1 { p.dividers(w, h, gap, &self.shares()) } else { vec![] };
        lines.into_iter().map(|(d, frame)| json!({"vertical": p.divider_is_vertical(d), "frame": frame})).collect()
    }
}

pub(crate) fn view(id: &str) -> Value {
    let _held = hold();
    let mut a = all();
    let (number, count) = (a.number(id), a.open.len());
    let Some(o) = a.at(id) else { return json!({"error": chartizer_core::words::w("appNotReady")}) };
    let mut v = o.win.to_json();
    let charts: Vec<Value> = o
        .charts
        .iter()
        .zip(&o.win.ids)
        .filter_map(|(c, i)| {
            with(c.0, |s| {
                let failed = s.command(&json!({"cmd": "failedLoad"}))["text"].clone();
                json!({"chart": c.0, "id": i, "symbol": s.symbol, "interval": s.interval.name(), "loading": s.loading, "failed": failed.as_str().filter(|t| !t.is_empty())})
            })
        })
        .collect();
    let now = &charts[o.win.active];
    let undo = undo_now();
    let more = json!({
        "id": id, "number": number, "count": count, "frame": o.frame, "tabGroup": o.group, "tabShown": o.shown,
        "title": chartizer_core::menus::window_title(now["symbol"].as_str().unwrap_or(""), now["interval"].as_str().unwrap_or("")),
        "charts": charts, "canUndo": undo.0, "canRedo": undo.1, "card": o.card, "panels": crate::panels_for(&json!({"symbol": now["symbol"]})),
    });
    if let (Some(v), Value::Object(m)) = (v.as_object_mut(), more) {
        v.extend(m);
    }
    v
}

fn sync(id: &str) -> Value {
    let _held = hold();
    let mut a = all();
    let Some(o) = a.at(id).filter(|o| o.charts.len() > 1) else { return json!({"again": false, "follow": false}) };
    let mut charts: Vec<&mut Session> = o.charts.iter().filter_map(|c| charts::at(c.0)).map(|s| unsafe { &mut *s }).collect();
    let t = sync_grid(&mut charts, o.win.active, o.win.sync.crosshair, o.win.sync.time);
    // (A chart knows its times once it is drawn at its size.)
    json!({"again": std::mem::replace(&mut o.synced, t) != t, "follow": o.win.sync.crosshair || o.win.sync.time})
}

// MARK: For AI control (agent.rs)

/// The window a command is for: number `window`, else the one in front last.
pub(crate) fn target(args: &Value) -> Option<String> {
    let _held = hold();
    let a = all();
    let n = args["window"].as_f64().map(|n| n as usize).filter(|n| (1..=a.open.len()).contains(n));
    n.map(|n| &a.open[n - 1]).or_else(|| a.open.iter().find(|o| o.id == a.last)).or(a.open.first()).map(|o| o.id.clone())
}

pub(crate) fn count_open() -> usize {
    let _held = hold();
    all().open.len()
}

/// A window an agent closed is there again.
pub(crate) fn reopen(id: &str, snapshot: &Value) {
    let mut s = snapshot.clone();
    s["id"] = json!(id);
    docs_call::change(Doc::Windows, |t| Some(saved::put(t, s)));
    let _held = hold();
    open(&json!({"window": id}));
    // A tab comes back behind the one in front.
    let mut a = all();
    let group = a.at(id).and_then(|o| o.group.clone());
    let front = group.is_some() && a.open.iter().any(|o| o.id != id && o.group == group && o.shown);
    if let Some(o) = a.at(id) {
        o.shown = !front;
        if !front {
            o.group = None;
        }
    }
    drop(a);
    save(id);
}

/// Every window's snapshot by its id.
pub(crate) fn snapshots() -> Value {
    let _held = hold();
    let a = all();
    Value::Object(a.open.iter().map(|o| (o.id.clone(), o.snapshot())).collect::<Map<_, _>>())
}

pub(crate) fn infos() -> Value {
    let _held = hold();
    let a = all();
    json!(a.open.iter().enumerate().map(|(k, o)| o.win.info(&o.charts, k as i64 + 1)).collect::<Vec<_>>())
}

pub(crate) fn info(id: &str) -> Value {
    let _held = hold();
    let mut a = all();
    let n = a.number(id) as i64;
    a.at(id).map_or(Value::Null, |o| o.win.info(&o.charts, n))
}

pub(crate) fn number(id: &str) -> usize {
    let _held = hold();
    all().number(id)
}

/// Chart `cell` of a window, how many it has and which one is active.
pub(crate) fn chart_at(id: &str, cell: usize) -> Option<usize> {
    let _held = hold();
    all().at(id).and_then(|o| o.charts.get(cell).map(|c| c.0))
}

pub(crate) fn capture(id: &str) -> Value {
    let _held = hold();
    all().at(id).map_or(Value::Null, |o| o.win.capture(&o.charts, "", true))
}

/// Whether a page of this window is laid out for a phone: the app is a phone's and the watchlist has no room beside the chart.
pub(crate) fn narrow(id: &str) -> bool {
    let _held = hold();
    crate::phone() && all().at(id).is_none_or(|o| !o.beside)
}

/// The symbol of a window's active chart.
pub(crate) fn symbol(id: &str) -> String {
    let _held = hold();
    let chart = all().at(id).map(|o| o.active());
    chart.and_then(|c| with(c, |s| s.symbol.clone())).unwrap_or_default()
}

/// The event whose card is open ("earnings 2026-01-29"), or null.
pub(crate) fn card_name(id: &str) -> Value {
    let _held = hold();
    json!(all().at(id).and_then(|o| crate::control::event_name(&o.card)))
}

/// The groups of tabs (a window without tabs is one of its own) and the tab in front of each.
pub(crate) fn tabs() -> Value {
    let _held = hold();
    let a = all();
    let mut groups: Vec<(Option<String>, Vec<usize>)> = vec![];
    for (k, o) in a.open.iter().enumerate() {
        match groups.iter_mut().find(|g| o.group.is_some() && g.0 == o.group) {
            Some(g) => g.1.push(k),
            None => groups.push((o.group.clone(), vec![k])),
        }
    }
    let title = |o: &Open| with(o.active(), |s| chartizer_core::menus::window_title(&s.symbol, s.interval.name()));
    json!(groups
        .iter()
        .map(|(_, g)| {
            let showing = g.iter().find(|k| a.open[**k].shown).unwrap_or(&g[0]);
            json!({"tabs": g.iter().map(|k| json!({"window": k + 1, "title": title(&a.open[*k]), "key": a.open[*k].id == a.last})).collect::<Vec<_>>(), "showing": showing + 1})
        })
        .collect::<Vec<_>>())
}

/// A sync brought files: the charts take the settings and zooms among them.
pub(crate) fn came(changed: &[Doc]) {
    if !changed.contains(&Doc::Settings) {
        return streams();
    }
    let _held = hold();
    let (first, ids) = {
        let a = all();
        (a.open.first().map(|o| (o.id.clone(), o.active())), a.open.iter().flat_map(|o| o.charts.iter().map(|c| c.0)).collect::<Vec<_>>())
    };
    if let Some((id, c)) = first {
        let v = docs::settings();
        with(c, |s| s.apply_settings(&v));
        touched(c, false, false);
        history(&id, false);
    }
    ids.iter().for_each(|c| {
        switched(*c);
        loaded(*c);
    });
    streams();
}

/// None: not one of these.
pub(crate) fn call(v: &Value) -> Option<Value> {
    let id = v["window"].as_str().unwrap_or("");
    Some(match v["fn"].as_str().unwrap_or("") {
        "windowSaved" => {
            let (open, front) = (to_open(), target(&Value::Null));
            json!({"front": front.map_or_else(|| open[0]["id"].clone(), |id| json!(id)), "windows": open})
        }
        "windowOpen" => open(v),
        "windowClose" => close(id),
        "windowPlace" => placed(v),
        "windowDo" => {
            let _held = hold();
            let r = edit(id, v);
            // (Whoever asked has the view in hand.)
            if let Some(n) = lock(&NEWS).as_mut() {
                n.windows.remove(id);
            }
            r
        }
        "windowView" => view(id),
        "windowShow" => {
            show(id);
            view(id)
        }
        "windowRead" => {
            let mut q = v.clone();
            q["timeframes"] = docs::pref("tf.custom");
            let _held = hold();
            json!({"result": all().at(id).and_then(|o| o.win.read(&o.charts, &q))})
        }
        "windowFrames" => {
            let _held = hold();
            let mut a = all();
            a.at(id).map_or(json!({"frames": [], "dividers": []}), |o| {
                o.size = (v["w"].as_f64().unwrap_or(0.0), v["h"].as_f64().unwrap_or(0.0));
                o.tools = Rect::from_json(&v["tools"]);
                json!({"frames": o.frames(), "dividers": o.dividers()})
            })
        }
        "screenLayout" => {
            let l = chartizer_core::screen::layout(v["width"].as_f64().unwrap_or(0.0), v["height"].as_f64().unwrap_or(0.0));
            let _held = hold();
            if let Some(o) = all().at(id) {
                o.beside = l["beside"] == true;
            }
            l
        }
        "windowPointer" => pointer::pointer(id, v),
        "windowMenu" => menu::menu(id, v),
        "windowRun" => menu::run(id, v),
        "windowSync" => sync(id),
        "windowSize" => {
            let (w, h) = chartizer_core::screen::window_size(v["width"].as_f64().unwrap_or(0.0), v["height"].as_f64().unwrap_or(0.0));
            json!({"width": w, "height": h})
        }
        "watchlistWidth" => list_width(v),
        "strategyWidth" => strategy_width(v),
        "woke" => {
            stream::woke();
            json!({})
        }
        "watchlistColumns" => list_columns(v),
        "wait" => wait(v["ms"].as_u64().unwrap_or(30_000), v["anew"] == true),
        _ => return None,
    })
}
