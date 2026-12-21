//! The Feed menu (CryptoFeedMenu.swift, IndexCFD.swift's IndexFeedLabel): where a chart's prices come from.
//! Crypto: Default (the symbol's own exchange, with older daily history from the exchange that goes back furthest) or
//! one exchange's spot market or perpetual ("crypto.feeds"). Index names (NAS100, US500, US30, US2000): Automatic, the
//! Hyperliquid perpetual, CME futures or the cash index, each with how fresh it is, and a source as its own watchlist
//! row ("index.feeds"). Saved in prefs.json, as on the Mac. A perpetual's funding and open interest show under the
//! legend, refreshed every 30 seconds. The button shows only for crypto symbols and index names.

use crate::{config_dir, load, Shared, Ui};
use adw::prelude::*;
use chartizer_core::symbols::crypto_product;
use gtk::glib;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

thread_local! {
    /// Each window's Feed button, by its state (crate::windows::key).
    static BUTTON: RefCell<HashMap<usize, gtk::MenuButton>> = RefCell::new(HashMap::new());
    /// Each window's funding / open interest line under the legend (weak, so a closed tab's line goes and its timer
    /// stops), and which symbol it is for.
    static PERP: RefCell<HashMap<usize, (glib::WeakRef<gtk::Label>, String)>> = RefCell::new(HashMap::new());
}

fn prefs_path() -> std::path::PathBuf {
    config_dir().join("prefs.json")
}

const FEED_TIP: &str = "Where the prices come from. Pick an exchange, spot or perpetual; Default joins older daily history from the exchange that goes back furthest.";

/// The source's label from the market lists already known (no network), for the button.
fn source_label(symbol: &str) -> String {
    let d = chartizer_data::crypto::directory_cached();
    let raw = chartizer_data::crypto::feed(symbol).unwrap_or_else(|| symbol.to_string());
    d.and_then(|d| d.resolve(&raw)).map(|p| p.label()).unwrap_or_else(|| "Feed".into())
}

/// The perpetual a chart shows (a crypto perp, its picked feed, or an index name's perp source), if any.
fn perp_symbol(sym: &str) -> Option<String> {
    if let Some(p) = chartizer_data::index::perp_of(sym) {
        return Some(p.to_string());
    }
    crypto_product(sym)?;
    let raw = chartizer_data::crypto::feed(sym).unwrap_or_else(|| sym.to_string());
    let p = chartizer_data::crypto::pair(&raw)?;
    p.perp.then(|| p.symbol())
}

/// Shows the button for a crypto chart or an index name, with where its prices come from; the perp line follows.
pub fn sync(state: &Shared) {
    let sym = state.borrow().s.symbol.clone();
    let key = crate::windows::key(state);
    BUTTON.with(|b| {
        if let Some(b) = b.borrow().get(&key) {
            let index = chartizer_data::index::info(&sym);
            let crypto = crypto_product(&sym).is_some();
            b.set_visible(crypto || index.is_some());
            let text = if let Some(i) = &index {
                Some(format!("{} · {}", i["in_use_source"].as_str().unwrap_or(""), i["in_use_freshness"].as_str().unwrap_or("")))
            } else {
                crypto.then(|| source_label(&sym))
            };
            if let (Some(t), Some(l)) = (text, b.child().and_downcast::<gtk::Label>()) {
                l.set_label(&t);
                b.set_tooltip_text(Some(&format!("{t}\n\n{FEED_TIP}")));
            }
        }
    });
    // The pill's plain label hides or shows with the picker.
    refresh_source(key);
    let perp = perp_symbol(&sym);
    let hit = PERP.with(|p| {
        let mut p = p.borrow_mut();
        let (l, cur) = p.get_mut(&key)?;
        let l = l.upgrade()?;
        let next = perp.clone().unwrap_or_default();
        (*cur != next).then(|| {
            *cur = next;
            l.set_visible(false);
            l.clone()
        })
    });
    if let Some(l) = hit {
        refresh_perp(key, l, perp);
    }
}

/// Fetches the perpetual's funding and open interest (off the main thread) into the line.
fn refresh_perp(key: usize, label: gtk::Label, perp: Option<String>) {
    let Some(perp) = perp else { return };
    let demo = crate::env("CHARTIZER_DEMO").is_some();
    glib::spawn_future_local(async move {
        let p2 = perp.clone();
        let r = crate::ci::blocking(move || chartizer_ffi::call(&serde_json::json!({"fn": "perpStats", "symbol": p2, "demo": demo}))).await.unwrap_or(Value::Null);
        // Still the chart's perpetual?
        if PERP.with(|p| p.borrow().get(&key).map(|(_, s)| s == &perp)) != Some(true) {
            return;
        }
        if let Some(line) = r["line"].as_str() {
            label.set_label(line);
            label.set_visible(true);
        }
    });
}

/// The chart's source label, bottom left of the active chart, always shown (SourceLabel on the Mac): one rule for every
/// symbol, the core's `source::label`: "Yahoo · pre-market", "E*TRADE · after hours · Yahoo history" (the live quote's
/// source, the freshest, and the session that source reports; the history's source when it differs), a crypto
/// symbol's exchange market, an index name's market in use. Hidden only for a formula or a portfolio. Above the time
/// axis and right of the drawing strip; refreshed with no network (the core keeps what served the last poll) when
/// the chart changes (symbol, bars, size, grid: `source_label_check` from its draw) and when the stream brings the
/// chart's symbol a quote (`source_label_quoted`), never on a timer.
/// `warning` (sources::reconnect_bar shows it: a broker not connected) sits left of the text.
pub fn chart_source_label(state: &Shared, warning: &gtk::Button) -> gtk::Box {
    let l = gtk::Label::builder()
        .xalign(0.0)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::End)
        .visible(false)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .max_width_chars(56)
        .css_classes(["scale-capsule", "source-label", "caption"])
        .build();
    l.set_can_target(false);
    let key = crate::windows::key(state);
    SOURCE.with(|m| m.borrow_mut().insert(key, Source { label: l.downgrade(), state: Rc::downgrade(state), seen: None, pending: false, quoted: None }));
    let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(4).halign(gtk::Align::Start).valign(gtk::Align::End).build();
    row.append(warning);
    row.append(&l);
    show_source(&l, &state.borrow());
    row
}

thread_local! {
    /// A grid's other charts' source labels by symbol, with when each was read (grid::source_tag).
    static CELL_SOURCE: RefCell<HashMap<String, (Option<String>, std::time::Instant)>> = RefCell::new(HashMap::new());
}

/// The source label of a grid's other chart (the core's `source::label`, no network: what served its last poll), read
/// at most once a second per symbol however often the grid paints.
pub fn cell_source_label(symbol: &str) -> Option<String> {
    CELL_SOURCE.with(|m| {
        let mut m = m.borrow_mut();
        let now = std::time::Instant::now();
        if let Some((t, at)) = m.get(symbol) {
            if now.duration_since(*at) < std::time::Duration::from_secs(1) {
                return t.clone();
            }
        }
        if m.len() > 64 {
            m.clear();
        }
        let t = chartizer_data::source::label(symbol);
        m.insert(symbol.to_string(), (t.clone(), now));
        t
    })
}

/// One chart's source line and what it last showed it for.
struct Source {
    label: glib::WeakRef<gtk::Label>,
    state: std::rc::Weak<RefCell<crate::State>>,
    /// (symbol, active cell's frame, area height, where the label sits above the bottom, bar count) at the last refresh.
    seen: Option<(String, Option<(f64, f64, f64, f64)>, f64, f64, usize)>,
    pending: bool,
    /// When a quote last refreshed it.
    quoted: Option<std::time::Instant>,
}

thread_local! {
    /// Each chart's source line, by its state (crate::windows::key); a closed tab's entry goes at its next check.
    static SOURCE: RefCell<HashMap<usize, Source>> = RefCell::new(HashMap::new());
}

fn show_source(l: &gtk::Label, s: &crate::State) {
    let text = chartizer_data::source::label(&s.s.symbol);
    // The active chart's bottom left (a grid's active cell); clear of the drawing strip at the area's left edge.
    let (w, h) = s.grid.size;
    let (left, bottom, cw, ch) = match s.grid.frames.get(s.grid.active) {
        Some(f) if s.grid.frames.len() > 1 => (f.0.max(0.0), (h - f.1 - f.3).max(0.0), f.2, f.3),
        _ => (0.0, 0.0, w, h),
    };
    // The row holding the label (and the broker warning) carries the place.
    let row = l.parent().unwrap_or_else(|| l.clone().upcast());
    row.set_margin_start(if left < 1.0 { 60 } else { left as i32 + 10 });
    // On the price chart (above any indicator pane and the time axis), clear of the lowest row of event bubbles.
    row.set_margin_bottom((bottom + s.s.chart.source_label_bottom(cw, ch)) as i32);
    if l.label().as_str() != text.as_deref().unwrap_or("") {
        l.set_label(text.as_deref().unwrap_or(""));
    }
    // A symbol with sources to pick (crypto, an index name): the picker's button shows the text instead.
    let mut menu = false;
    let mut c = row.first_child();
    while let Some(w) = c {
        if let Some(b) = w.downcast_ref::<gtk::MenuButton>().filter(|b| b.is_visible()) {
            menu = true;
            if let (Some(t), Some(bl)) = (&text, b.child().and_downcast::<gtk::Label>()) {
                if bl.label().as_str() != t {
                    bl.set_label(t);
                }
            }
        }
        c = w.next_sibling();
    }
    l.set_visible(text.is_some() && !menu);
}

/// Refreshes a chart's source line on the next idle (once, however many asks come before it).
fn refresh_source(key: usize) {
    let due = SOURCE.with(|m| m.borrow_mut().get_mut(&key).is_some_and(|e| !std::mem::replace(&mut e.pending, true)));
    if !due {
        return;
    }
    glib::idle_add_local_once(move || {
        let found = SOURCE.with(|m| {
            let mut m = m.borrow_mut();
            let e = m.get_mut(&key)?;
            e.pending = false;
            Some((e.label.upgrade(), e.state.upgrade()))
        });
        match found {
            Some((Some(l), Some(st))) => {
                if let Ok(s) = st.try_borrow() {
                    show_source(&l, &s);
                }
            }
            Some(_) => {
                SOURCE.with(|m| m.borrow_mut().remove(&key));
            }
            None => {}
        }
    });
}

/// From the chart's draw: refreshes the source line when what it depends on changed (no work per frame otherwise).
pub fn source_label_check(state: &crate::State, key: usize) {
    let f = state.grid.frames.get(state.grid.active).filter(|_| state.grid.frames.len() > 1).map(|f| (f.0, f.1, f.2, f.3));
    let (cw, ch) = f.map(|f| (f.2, f.3)).unwrap_or(state.grid.size);
    let now = (state.s.symbol.clone(), f, state.grid.size.1, state.s.chart.source_label_bottom(cw, ch), state.s.chart.bars.len());
    let changed = SOURCE.with(|m| {
        let mut m = m.borrow_mut();
        let Some(e) = m.get_mut(&key) else { return false };
        if e.seen.as_ref() == Some(&now) {
            return false;
        }
        e.seen = Some(now);
        true
    });
    if changed {
        refresh_source(key);
    }
}

/// The stream brought new quotes: each chart showing one of these symbols refreshes its source line (the quote's
/// source and session), at most once a second.
pub fn source_label_quoted(symbols: &[String]) {
    let keys: Vec<usize> = SOURCE.with(|m| {
        let mut m = m.borrow_mut();
        let now = std::time::Instant::now();
        m.iter_mut()
            .filter(|(_, e)| e.state.upgrade().is_some_and(|st| st.try_borrow().is_ok_and(|s| symbols.contains(&s.s.symbol))))
            .filter(|(_, e)| e.quoted.is_none_or(|t| now.duration_since(t) >= std::time::Duration::from_secs(1)))
            .map(|(k, e)| {
                e.quoted = Some(now);
                *k
            })
            .collect()
    });
    for k in keys {
        refresh_source(k);
    }
}

/// The line under the legend; refreshed every 30 seconds while a perpetual is shown.
pub fn perp_label(state: &Shared) -> gtk::Label {
    let l = gtk::Label::builder().xalign(0.0).halign(gtk::Align::Start).margin_start(10).visible(false).css_classes(["caption", "dim-label", "numeric"]).build();
    l.set_can_target(false);
    let key = crate::windows::key(state);
    PERP.with(|p| p.borrow_mut().insert(key, (l.downgrade(), String::new())));
    sync(state);
    let l2 = l.downgrade();
    glib::timeout_add_seconds_local(30, move || {
        // Until the window closes.
        let Some(l2) = l2.upgrade() else {
            // Unless a newer tab took over the key (the state's address) and has its own line.
            let gone = PERP.with(|p| {
                let mut p = p.borrow_mut();
                let dead = p.get(&key).is_some_and(|(w, _)| w.upgrade().is_none());
                if dead {
                    p.remove(&key);
                }
                dead
            });
            if gone {
                BUTTON.with(|b| b.borrow_mut().remove(&key));
            }
            return glib::ControlFlow::Break;
        };
        let perp = PERP.with(|p| p.borrow().get(&key).map(|(_, s)| s.clone())).filter(|s| !s.is_empty());
        refresh_perp(key, l2, perp);
        glib::ControlFlow::Continue
    });
    l
}

/// An index name's source picked (None: automatic), saved in prefs.json.
fn choose_index(state: &Shared, ui: &Rc<Ui>, symbol: &str, feed: Option<&str>) {
    let old = crate::user_read(prefs_path()).unwrap_or_default();
    let r = chartizer_ffi::call(&serde_json::json!({"fn": "indexFeedSet", "prefs": old, "symbol": symbol, "feed": feed.unwrap_or("automatic")}));
    let Some(next) = r["prefs"].as_str() else { return };
    let _ = std::fs::create_dir_all(config_dir());
    crate::user_write(prefs_path(), next);
    crate::undo::changed();
    chartizer_data::crypto::load_feeds(next);
    sync(state);
    load(state, ui);
}

/// The index name's menu: Automatic, each source with its freshness, and a source as its own watchlist row.
fn index_menu(body: &gtk::Box, pop: &gtk::Popover, state: &Shared, ui: &Rc<Ui>, sym: &str, i: &Value) {
    let choice = i["choice"].as_str().unwrap_or("automatic").to_string();
    body.append(&gtk::Label::builder().label(i["index"].as_str().unwrap_or("")).xalign(0.0).css_classes(["heading"]).build());
    let first = gtk::CheckButton::builder().label(format!("Automatic: {}", i["automatic_source"].as_str().unwrap_or(""))).active(choice == "automatic").build();
    {
        let (state, ui, pop, sym) = (state.clone(), ui.clone(), pop.clone(), sym.to_string());
        first.connect_toggled(move |c| {
            if c.is_active() {
                pop.popdown();
                choose_index(&state, &ui, &sym, None);
            }
        });
    }
    body.append(&first);
    let feeds = i["feeds"].as_array().cloned().unwrap_or_default();
    for f in &feeds {
        let feed = f["feed"].as_str().unwrap_or("").to_string();
        let c = gtk::CheckButton::builder().label(format!("{} · {}", f["source"].as_str().unwrap_or(""), f["freshness"].as_str().unwrap_or(""))).group(&first).active(choice == feed).build();
        let (state, ui, pop, sym) = (state.clone(), ui.clone(), pop.clone(), sym.to_string());
        c.connect_toggled(move |c| {
            if c.is_active() {
                pop.popdown();
                choose_index(&state, &ui, &sym, Some(&feed));
            }
        });
        body.append(&c);
    }
    let rows = feeds.iter().filter_map(|f| Some((f["source"].as_str().unwrap_or("").to_string(), f["row"].as_str()?.to_string()))).collect();
    if let Some(e) = row_adder(pop, state, ui, rows) {
        body.append(&e);
    }
}

/// "Add one source as its own watchlist row" (the Mac's submenu): folded, each source a button that adds its own
/// symbol to the open list; one already there, or a portfolios list, can't take it. In every source menu, whenever the
/// symbol has more than one source.
fn row_adder(pop: &gtk::Popover, state: &Shared, ui: &Rc<Ui>, rows: Vec<(String, String)>) -> Option<gtk::Expander> {
    if rows.len() < 2 {
        return None;
    }
    let inner = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_start(12).build();
    let (listed, portfolios) = {
        let st = state.borrow();
        (st.lists.current().symbols.clone(), st.lists.current().is_portfolios())
    };
    for (label, s) in rows {
        let b = gtk::Button::builder().label(label).css_classes(["flat"]).sensitive(!portfolios && !listed.contains(&s)).build();
        if let Some(l) = b.child().and_downcast::<gtk::Label>() {
            l.set_xalign(0.0);
        }
        let (state, ui, pop) = (state.clone(), ui.clone(), pop.clone());
        b.connect_clicked(move |_| {
            pop.popdown();
            crate::lists::edit(&state, &ui, serde_json::json!({"op": "add", "symbol": s}));
        });
        inner.append(&b);
    }
    Some(gtk::Expander::builder().label("Add one source as its own watchlist row").child(&inner).margin_top(8).build())
}

fn choose(state: &Shared, ui: &Rc<Ui>, symbol: &str, feed: Option<&str>) {
    let old = crate::user_read(prefs_path()).unwrap_or_default();
    let next = chartizer_core::crypto::set_feed_in_prefs(&old, symbol, feed);
    let _ = std::fs::create_dir_all(config_dir());
    crate::user_write(prefs_path(), &next);
    crate::undo::changed();
    chartizer_data::crypto::load_feeds(&next);
    sync(state);
    load(state, ui);
}

/// The header button; reads the saved choices.
pub fn button(state: &Shared, ui: &Rc<Ui>) -> gtk::MenuButton {
    chartizer_data::crypto::load_feeds(&crate::user_read(prefs_path()).unwrap_or_default());
    let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build();
    let scroll = gtk::ScrolledWindow::builder().child(&body).propagate_natural_height(true).max_content_height(520).hscrollbar_policy(gtk::PolicyType::Never).build();
    let pop = gtk::Popover::builder().child(&scroll).build();
    // In the chart's source pill, in place of its plain label (show_source): the source's text and a chevron.
    let text = gtk::Label::builder().label("Feed").ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(56).build();
    let b = gtk::MenuButton::builder().child(&text).always_show_arrow(true).has_frame(false).css_classes(["scale-capsule", "source-label", "caption"]).valign(gtk::Align::End).tooltip_text(FEED_TIP).popover(&pop).visible(false).build();
    let (state2, ui2) = (state.clone(), ui.clone());
    pop.connect_show(move |pop| {
        while let Some(c) = body.first_child() {
            body.remove(&c);
        }
        body.append(&gtk::Label::builder().label("Loading the exchanges' markets…").css_classes(["dim-label"]).build());
        let sym = state2.borrow().s.symbol.clone();
        if let Some(i) = chartizer_data::index::info(&sym) {
            while let Some(c) = body.first_child() {
                body.remove(&c);
            }
            index_menu(&body, pop, &state2, &ui2, &sym, &i);
            return;
        }
        let (body, pop, state, ui) = (body.clone(), pop.clone(), state2.clone(), ui2.clone());
        glib::spawn_future_local(async move {
            let s2 = sym.clone();
            let m: Value = crate::ci::blocking(move || chartizer_data::crypto::feed_menu(&s2)).await.unwrap_or(Value::Null);
            while let Some(c) = body.first_child() {
                body.remove(&c);
            }
            let current = m["current"].as_str().map(str::to_string);
            let def = m["default"].as_str().unwrap_or("first exchange that lists it");
            let first = gtk::CheckButton::builder().label(format!("Default: {def}, longest history")).active(current.is_none()).build();
            {
                let (state, ui, pop, sym) = (state.clone(), ui.clone(), pop.clone(), sym.clone());
                first.connect_toggled(move |c| {
                    if c.is_active() {
                        pop.popdown();
                        choose(&state, &ui, &sym, None);
                    }
                });
            }
            body.append(&first);
            for (key, title) in [("spot", "Spot"), ("perp", "Perpetual Futures")] {
                let items = m[key].as_array().cloned().unwrap_or_default();
                if items.is_empty() {
                    continue;
                }
                body.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["heading"]).margin_top(6).build());
                for it in items {
                    let feed = it["symbol"].as_str().unwrap_or("").to_string();
                    let c = gtk::CheckButton::builder().label(it["label"].as_str().unwrap_or("")).group(&first).active(current.as_deref() == Some(feed.as_str())).build();
                    let (state, ui, pop, sym) = (state.clone(), ui.clone(), pop.clone(), sym.clone());
                    c.connect_toggled(move |c| {
                        if c.is_active() {
                            pop.popdown();
                            choose(&state, &ui, &sym, Some(&feed));
                        }
                    });
                    body.append(&c);
                }
            }
            let rows = ["spot", "perp"].iter().flat_map(|k| m[*k].as_array().cloned().unwrap_or_default())
                .filter_map(|it| Some((it["label"].as_str()?.to_string(), it["symbol"].as_str()?.to_string()))).collect::<Vec<_>>();
            if let Some(e) = row_adder(&pop, &state, &ui, rows) {
                body.append(&e);
            }
        });
    });
    BUTTON.with(|x| x.borrow_mut().insert(crate::windows::key(state), b.clone()));
    sync(state);
    b
}
