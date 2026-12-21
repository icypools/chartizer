//! The stock screener window (chartizer_core::screener, chartizer_data::screener): the saved and built-in screens on
//! the left; a screen's universe, filters and sort, and the matches of its last run on the right. A click on a match
//! charts it (the window stays open); the matches can go to a watchlist. Saved screens live in prefs.json
//! ("screener.screens": the Mac's key), which AI control's screen tools write too.
//! Debug hooks: CHARTIZER_POPUP=screener opens it; CHARTIZER_SCREENER=<screen name> opens it on that screen.

use crate::{env, load, Shared, Ui};
use adw::prelude::*;
use gtk::{gio, glib, pango};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

const SIDE: u8 = 1;
const FORM: u8 = 2;
const RESULTS: u8 = 4;
const SYMBOL_W: i32 = 250;
const CELL_W: i32 = 84;

struct Ed {
    draft: Value,
    results: Option<Value>,
    running: bool,
    message: String,
    note: String,
    run_id: u64,
}

type Render = Rc<RefCell<Option<Rc<dyn Fn(u8)>>>>;

/// The screener's words from the core (screener.rs `WORDS`).
fn w(k: &str) -> String {
    chartizer_core::screener::word(k).to_string()
}

/// A word with `{name}`, `{n}` and `{m}` filled in.
fn wf(k: &str, name: &str, n: u64, m: u64) -> String {
    w(k).replace("{name}", name).replace("{n}", &n.to_string()).replace("{m}", &m.to_string())
}

fn rerender(r: &Render, what: u8) {
    let f = r.borrow().clone();
    if let Some(f) = f {
        f(what)
    }
}

fn prefs_text() -> String {
    crate::user_read(crate::config_dir().join("prefs.json")).unwrap_or_else(|| "{}".into())
}

/// The screens, the fields and the universes (this window's watchlists among them).
fn catalog(state: &Shared) -> Value {
    let names: Vec<String> = state.borrow().lists.watchlists.iter().filter(|w| !w.is_portfolios()).map(|w| w.name.clone()).collect();
    chartizer_core::screener::view(&prefs_text(), &names)
}

/// A screen of the catalog as the editor holds it: the bounds as text.
fn draft_of(v: &Value) -> Value {
    let filters: Vec<Value> = v["filters"].as_array().into_iter().flatten().map(|f| json!({"field": f["field"], "min": f["minText"], "max": f["maxText"], "values": f["values"]})).collect();
    json!({"id": v["id"], "name": v["name"], "builtin": v["builtin"], "universe": v["universe"], "timeframe": v["timeframe"], "sort": v["sort"], "desc": v["desc"], "filters": filters})
}

/// The draft as the core reads it (a built-in screen's copy gets its own id).
fn screen_json(d: &Value) -> Value {
    let mut s = d.clone();
    if d["builtin"] == true {
        s["id"] = json!("");
    }
    s
}

/// One edit of the saved screens (screener.rs `edit`), saved. The core's message when it is refused.
fn edit(op: Value) -> Result<(), String> {
    let t = chartizer_core::screener::edit(&prefs_text(), &op)?;
    let _ = std::fs::create_dir_all(crate::config_dir());
    crate::user_write(crate::config_dir().join("prefs.json"), t);
    crate::undo::changed();
    Ok(())
}

fn ask_name(parent: &adw::Dialog, title: &str, initial: &str, done: impl Fn(String) + 'static) {
    let entry = gtk::Entry::builder().text(initial).activates_default(true).build();
    let d = adw::AlertDialog::builder().heading(title).extra_child(&entry).build();
    d.add_responses(&[("cancel", &w("cancel")), ("save", &w("save"))]);
    d.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("save"));
    d.set_close_response("cancel");
    d.connect_response(None, move |_, r| {
        let t = entry.text().trim().to_string();
        if r == "save" && !t.is_empty() {
            done(t);
        }
    });
    d.present(Some(parent));
}

fn confirm(parent: &adw::Dialog, heading: &str, body: &str, action: &str, done: impl Fn() + 'static) {
    let d = adw::AlertDialog::builder().heading(heading).body(body).build();
    d.add_responses(&[("cancel", &w("cancel")), ("go", action)]);
    d.set_response_appearance("go", adw::ResponseAppearance::Destructive);
    d.set_close_response("cancel");
    d.connect_response(None, move |_, r| {
        if r == "go" {
            done();
        }
    });
    d.present(Some(parent));
}

fn run(state: &Shared, ed: &Rc<RefCell<Ed>>, render: &Render) {
    let (screen, id) = {
        let mut e = ed.borrow_mut();
        e.run_id += 1;
        e.running = true;
        e.message.clear();
        e.note.clear();
        (screen_json(&e.draft), e.run_id)
    };
    let mut req = json!({"fn": "screenerRun", "screen": screen, "limit": 200, "demo": env("CHARTIZER_DEMO").is_some()});
    if let Some(name) = screen["universe"].as_str().and_then(|u| u.strip_prefix("watchlist:")) {
        let st = state.borrow();
        req["symbols"] = json!(st.lists.watchlists.iter().find(|w| w.name.eq_ignore_ascii_case(name.trim())).map(|w| w.symbols.clone()).unwrap_or_default());
    }
    rerender(render, RESULTS);
    let (ed, render) = (ed.clone(), render.clone());
    glib::spawn_future_local(async move {
        let r = crate::ci::blocking(move || chartizer_ffi::call(&req)).await.unwrap_or(Value::Null);
        {
            let mut e = ed.borrow_mut();
            if e.run_id != id {
                return;
            }
            e.running = false;
            if r["rows"].is_array() {
                e.results = Some(r);
            } else {
                e.message = r["error"].as_str().unwrap_or("The screen couldn't be run. Check the connection and try again.").to_string();
            }
        }
        rerender(&render, RESULTS);
    });
}

pub fn open(state: &Shared, ui: &Rc<Ui>) {
    open_on(state, ui, env("CHARTIZER_SCREENER"));
}

/// Opens the window on a screen by name (an agent's open_panel query), else on the first one, and runs it.
pub fn open_on(state: &Shared, ui: &Rc<Ui>, screen: Option<String>) {
    let cat = catalog(state);
    let all: Vec<&Value> = cat["saved"].as_array().into_iter().flatten().chain(cat["builtin"].as_array().into_iter().flatten()).collect();
    let want = screen.map(|s| s.trim().to_lowercase());
    let first = want.and_then(|w| all.iter().find(|s| s["name"].as_str().is_some_and(|n| n.to_lowercase() == w))).or(all.first()).map(|s| draft_of(s)).unwrap_or(json!({}));
    let ed = Rc::new(RefCell::new(Ed { draft: first, results: None, running: false, message: String::new(), note: String::new(), run_id: 0 }));

    let win = crate::panel_dialog(ui, &w("screener"), 1080, 740);
    let tb = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(&w("screener"), "");
    header.set_title_widget(Some(&title));
    let new_btn = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text(w("newScreen")).build();
    header.pack_start(&new_btn);
    let run_btn = gtk::Button::builder().label(w("runShort")).css_classes(["suggested-action"]).tooltip_text(w("run")).build();
    header.pack_end(&run_btn);
    let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text("Save, rename, delete, reset").build();
    let menu = gio::Menu::new();
    menu.append(Some(&w("save")), Some("sc.save"));
    menu.append(Some(&w("saveAs")), Some("sc.save-as"));
    menu.append(Some(&w("rename")), Some("sc.rename"));
    menu.append(Some(&w("delete")), Some("sc.delete"));
    let reset = gio::Menu::new();
    reset.append(Some(&w("reset")), Some("sc.reset"));
    menu.append_section(None, &reset);
    more.set_menu_model(Some(&menu));
    header.pack_end(&more);
    tb.add_top_bar(&header);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["navigation-sidebar"]).build();
    let side = gtk::ScrolledWindow::builder().child(&list).width_request(240).hscrollbar_policy(gtk::PolicyType::Never).build();
    let form = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_top(10).margin_start(14).margin_end(14).build();
    let results = gtk::Box::builder().orientation(gtk::Orientation::Vertical).vexpand(true).build();
    let right = gtk::Box::new(gtk::Orientation::Vertical, 8);
    right.append(&form);
    right.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    right.append(&results);
    let paned = gtk::Paned::builder().start_child(&side).end_child(&right).position(240).shrink_start_child(false).build();
    tb.set_content(Some(&paned));
    win.set_child(Some(&tb));

    let render: Render = Rc::new(RefCell::new(None));
    let pick: Rc<dyn Fn(Value)> = {
        let (state, ed, render) = (state.clone(), ed.clone(), render.clone());
        Rc::new(move |s: Value| {
            {
                let mut e = ed.borrow_mut();
                e.draft = draft_of(&s);
                e.results = None;
            }
            rerender(&render, SIDE | FORM);
            run(&state, &ed, &render);
        })
    };
    {
        let (state, pick) = (state.clone(), pick.clone());
        list.connect_row_activated(move |_, row| {
            let key = row.widget_name().to_string();
            let cat = catalog(&state);
            let (group, id) = if let Some(id) = key.strip_prefix("s:") { ("saved", id) } else if let Some(id) = key.strip_prefix("b:") { ("builtin", id) } else { return };
            if let Some(s) = cat[group].as_array().into_iter().flatten().find(|s| s["id"] == id) {
                pick(s.clone());
            }
        });
    }
    let r: Rc<dyn Fn(u8)> = {
        let (state, ui, ed, list, form, results, title, render2) = (state.clone(), ui.clone(), ed.clone(), list.clone(), form.clone(), results.clone(), title.clone(), render.clone());
        Rc::new(move |what: u8| {
            let cat = catalog(&state);
            if what & SIDE != 0 {
                fill_side(&list, &cat, &ed.borrow().draft);
                let d = ed.borrow().draft.clone();
                title.set_title(&d["name"].as_str().filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| w("newScreen")));
                title.set_subtitle(&if d["builtin"] == true { w("builtIn") } else { String::new() });
            }
            if what & FORM != 0 {
                fill_form(&state, &form, &cat, &ed, &render2);
            }
            if what & RESULTS != 0 {
                fill_results(&state, &ui, &results, &ed, &render2);
            }
        })
    };
    *render.borrow_mut() = Some(r);

    {
        let (state, ed, render) = (state.clone(), ed.clone(), render.clone());
        run_btn.connect_clicked(move |_| run(&state, &ed, &render));
    }
    {
        let (ed, render) = (ed.clone(), render.clone());
        new_btn.connect_clicked(move |_| {
            {
                let mut e = ed.borrow_mut();
                e.draft = json!({"id": "", "name": "", "builtin": false, "universe": "us_stocks", "sort": "change", "desc": true,
                    "filters": [{"field": "price", "min": "5", "max": "", "values": []}, {"field": "volume", "min": "500K", "max": "", "values": []}]});
                e.results = None;
                e.message.clear();
            }
            rerender(&render, SIDE | FORM | RESULTS);
        });
    }
    let actions = gio::SimpleActionGroup::new();
    let add = |name: &str, f: Box<dyn Fn()>| {
        let a = gio::SimpleAction::new(name, None);
        a.connect_activate(move |_, _| f());
        actions.add_action(&a);
    };
    // After a save: the screen as the core wrote it (its id, its bounds normalized), or the core's refusal.
    let saved: Rc<dyn Fn(Result<(), String>, String)> = {
        let (state, ed, render) = (state.clone(), ed.clone(), render.clone());
        Rc::new(move |r: Result<(), String>, name: String| {
            match r {
                Ok(()) => {
                    let cat = catalog(&state);
                    if let Some(s) = cat["saved"].as_array().into_iter().flatten().find(|s| s["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&name))) {
                        ed.borrow_mut().draft = draft_of(s);
                    }
                    ed.borrow_mut().message.clear();
                }
                Err(e) => ed.borrow_mut().message = e,
            }
            rerender(&render, SIDE | FORM | RESULTS);
        })
    };
    let save_as: Rc<dyn Fn()> = {
        let (ed, win, saved) = (ed.clone(), win.clone(), saved.clone());
        Rc::new(move || {
            let d = ed.borrow().draft.clone();
            let initial = match d["name"].as_str().unwrap_or("") {
                "" => w("listName"),
                n if d["builtin"] == true => format!("{n} copy"),
                n => n.to_string(),
            };
            let (ed, saved) = (ed.clone(), saved.clone());
            ask_name(&win, &w("saveTitle"), &initial, move |name| {
                let mut s = screen_json(&ed.borrow().draft);
                s["id"] = json!("");
                s["name"] = json!(name);
                saved(edit(json!({"op": "save", "screen": s})), name);
            });
        })
    };
    {
        let (ed, saved, save_as) = (ed.clone(), saved.clone(), save_as.clone());
        add("save", Box::new(move || {
            let d = ed.borrow().draft.clone();
            if d["builtin"] == true || d["id"].as_str().unwrap_or("").is_empty() {
                save_as();
            } else {
                saved(edit(json!({"op": "save", "screen": screen_json(&d)})), d["name"].as_str().unwrap_or("").to_string());
            }
        }));
    }
    add("save-as", Box::new(move || save_as()));
    {
        let (ed, win, saved) = (ed.clone(), win.clone(), saved.clone());
        add("rename", Box::new(move || {
            let d = ed.borrow().draft.clone();
            let id = d["id"].as_str().unwrap_or("").to_string();
            if d["builtin"] == true || id.is_empty() {
                ed.borrow_mut().message = "Save the screen first: built-in screens keep their names".into();
                saved(Ok(()), String::new());
                return;
            }
            let saved = saved.clone();
            ask_name(&win, &w("renameTitle"), d["name"].as_str().unwrap_or(""), move |name| saved(edit(json!({"op": "rename", "id": id, "to": name})), name));
        }));
    }
    {
        let (state, ed, win, render) = (state.clone(), ed.clone(), win.clone(), render.clone());
        add("delete", Box::new(move || {
            let d = ed.borrow().draft.clone();
            let id = d["id"].as_str().unwrap_or("").to_string();
            if d["builtin"] == true || id.is_empty() {
                ed.borrow_mut().message = "Built-in screens can't be deleted".into();
                rerender(&render, RESULTS);
                return;
            }
            let (state, ed, render) = (state.clone(), ed.clone(), render.clone());
            confirm(&win, &wf("deleteTitle", d["name"].as_str().unwrap_or(""), 0, 0), "", &w("deleteButton"), move || {
                if let Err(e) = edit(json!({"op": "delete", "id": id})) {
                    ed.borrow_mut().message = e;
                } else {
                    let cat = catalog(&state);
                    let next = cat["saved"].as_array().into_iter().flatten().chain(cat["builtin"].as_array().into_iter().flatten()).next().map(draft_of).unwrap_or(json!({}));
                    let mut e = ed.borrow_mut();
                    e.draft = next;
                    e.results = None;
                }
                rerender(&render, SIDE | FORM | RESULTS);
            });
        }));
    }
    {
        let (state, ed, win, render) = (state.clone(), ed.clone(), win.clone(), render.clone());
        add("reset", Box::new(move || {
            let (state, ed, render) = (state.clone(), ed.clone(), render.clone());
            confirm(&win, &w("resetTitle"), &w("resetBody"), &w("resetButton"), move || {
                let was_saved = ed.borrow().draft["builtin"] != true;
                if let Err(e) = edit(json!({"op": "reset"})) {
                    ed.borrow_mut().message = e;
                } else if was_saved {
                    let cat = catalog(&state);
                    let mut e = ed.borrow_mut();
                    e.draft = cat["builtin"].as_array().and_then(|a| a.first()).map(draft_of).unwrap_or(json!({}));
                    e.results = None;
                }
                rerender(&render, SIDE | FORM | RESULTS);
            });
        }));
    }
    win.insert_action_group("sc", Some(&actions));
    // The render closure holds itself through `render`: let go when the window closes.
    {
        let render = render.clone();
        win.connect_closed(move |_| {
            *render.borrow_mut() = None;
        });
    }
    win.present(Some(&ui.window));
    rerender(&render, SIDE | FORM | RESULTS);
    run(state, &ed, &render);
}

fn fill_side(list: &gtk::ListBox, cat: &Value, draft: &Value) {
    list.remove_all();
    let head = |t: &str| {
        let l = gtk::Label::builder().label(t).xalign(0.0).css_classes(["caption-heading", "dim-label"]).margin_top(8).margin_start(6).build();
        gtk::ListBoxRow::builder().child(&l).activatable(false).selectable(false).build()
    };
    for (group, title, prefix) in [("saved", w("myScreens"), "s:"), ("builtin", w("builtIn"), "b:")] {
        let screens: Vec<&Value> = cat[group].as_array().into_iter().flatten().collect();
        if screens.is_empty() {
            continue;
        }
        list.append(&head(&title));
        for s in screens {
            let b = gtk::Box::new(gtk::Orientation::Vertical, 1);
            b.append(&gtk::Label::builder().label(s["name"].as_str().unwrap_or("")).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build());
            b.append(&gtk::Label::builder().label(s["summary"].as_str().unwrap_or("")).xalign(0.0).ellipsize(pango::EllipsizeMode::End).css_classes(["caption", "dim-label"]).build());
            let row = gtk::ListBoxRow::builder().child(&b).tooltip_text(s["summary"].as_str().unwrap_or("")).build();
            row.set_widget_name(&format!("{prefix}{}", s["id"].as_str().unwrap_or("")));
            list.append(&row);
            if s["id"] == draft["id"] && s["builtin"] == draft["builtin"] {
                list.select_row(Some(&row));
            }
        }
    }
}

fn fill_form(state: &Shared, form: &gtk::Box, cat: &Value, ed: &Rc<RefCell<Ed>>, render: &Render) {
    while let Some(c) = form.first_child() {
        form.remove(&c);
    }
    let draft = ed.borrow().draft.clone();
    let fields: Vec<Value> = cat["fields"].as_array().cloned().unwrap_or_default();
    let field = |id: &str| fields.iter().find(|f| f["id"] == id).cloned().unwrap_or(Value::Null);

    // The fields' names follow the screen's timeframe ("50-week average" on a weekly screen).
    let tf_id = draft["timeframe"].as_str().unwrap_or("1d");
    // Universe and sort.
    // Two groups side by side, one under the other in a narrow window.
    let top = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(2).column_spacing(8).row_spacing(6).build();
    let what = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let order = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).halign(gtk::Align::End).build();
    let universes: Vec<(String, String)> = cat["universes"].as_array().into_iter().flatten().map(|u| (u["id"].as_str().unwrap_or("").to_string(), u["label"].as_str().unwrap_or("").to_string())).collect();
    let uni = gtk::DropDown::from_strings(&universes.iter().map(|u| u.1.as_str()).collect::<Vec<_>>());
    uni.set_tooltip_text(Some(&w("universeHelp")));
    uni.set_selected(universes.iter().position(|u| draft["universe"] == u.0.as_str()).unwrap_or(0) as u32);
    {
        let (ed, render) = (ed.clone(), render.clone());
        uni.connect_selected_notify(move |d| {
            if let Some(u) = universes.get(d.selected() as usize) {
                ed.borrow_mut().draft["universe"] = json!(u.0);
                rerender(&render, FORM);
            }
        });
    }
    what.append(&uni);
    // The bars the technical filters are worked out on.
    use chartizer_core::screener::BAR_TIMEFRAMES as TIMEFRAMES;
    let tf = gtk::DropDown::from_strings(&TIMEFRAMES.map(|t| t.1));
    tf.set_tooltip_text(Some(&w("technicalsHelp")));
    tf.set_selected(TIMEFRAMES.iter().position(|t| draft["timeframe"] == t.0).unwrap_or(1) as u32);
    {
        let (ed, render) = (ed.clone(), render.clone());
        tf.connect_selected_notify(move |d| {
            if let Some(t) = TIMEFRAMES.get(d.selected() as usize) {
                ed.borrow_mut().draft["timeframe"] = json!(t.0);
                rerender(&render, FORM);
            }
        });
    }
    what.append(&tf);
    order.append(&gtk::Label::builder().label(w("sortBy")).css_classes(["dim-label"]).build());
    let sortable: Vec<(String, String)> = fields.iter().filter(|f| f["sortable"] == true).map(|f| (f["id"].as_str().unwrap_or("").to_string(), f["labels"][tf_id].as_str().unwrap_or("").to_string())).collect();
    let sort = gtk::DropDown::from_strings(&sortable.iter().map(|u| u.1.as_str()).collect::<Vec<_>>());
    sort.set_selected(sortable.iter().position(|u| draft["sort"] == u.0.as_str()).unwrap_or(0) as u32);
    {
        let ed = ed.clone();
        sort.connect_selected_notify(move |d| {
            if let Some(u) = sortable.get(d.selected() as usize) {
                ed.borrow_mut().draft["sort"] = json!(u.0);
            }
        });
    }
    order.append(&sort);
    let dir = gtk::DropDown::from_strings(&[w("highest").as_str(), w("lowest").as_str()]);
    dir.set_selected(if draft["desc"] == false { 1 } else { 0 });
    {
        let ed = ed.clone();
        dir.connect_selected_notify(move |d| ed.borrow_mut().draft["desc"] = json!(d.selected() == 0));
    }
    order.append(&dir);
    for group in [&what, &order] {
        top.append(&gtk::FlowBoxChild::builder().child(group).focusable(false).build());
    }
    form.append(&top);

    // The filters.
    // A grid, so the boxes line up under each other and the names give way first when the window is narrow.
    let rows = gtk::Grid::builder().row_spacing(4).column_spacing(8).build();
    for (i, f) in draft["filters"].as_array().into_iter().flatten().enumerate() {
        let fd = field(f["field"].as_str().unwrap_or(""));
        let at = i as i32;
        let label = fd["labels"][tf_id].as_str().unwrap_or(f["field"].as_str().unwrap_or(""));
        rows.attach(&gtk::Label::builder().label(label).xalign(0.0).width_request(90).ellipsize(pango::EllipsizeMode::End).tooltip_text(label).build(), 0, at, 1, 1);
        if fd["unit"] == "choice" {
            let picked: Vec<String> = f["values"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
            let mb = gtk::MenuButton::builder().label(picked.join(", ")).tooltip_text(w("choose")).build();
            let pb = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
            for c in fd["choices"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                let cb = gtk::CheckButton::builder().label(c).active(picked.iter().any(|p| p == c)).build();
                let (ed, mb, c) = (ed.clone(), mb.clone(), c.to_string());
                cb.connect_toggled(move |b| {
                    let mut e = ed.borrow_mut();
                    let mut vals: Vec<String> = e.draft["filters"][i]["values"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
                    vals.retain(|v| *v != c);
                    if b.is_active() {
                        vals.push(c.clone());
                    }
                    mb.set_label(&vals.join(", "));
                    e.draft["filters"][i]["values"] = json!(vals);
                });
                pb.append(&cb);
            }
            mb.set_popover(Some(&gtk::Popover::builder().child(&pb).build()));
            mb.set_halign(gtk::Align::Start);
            rows.attach(&mb, 1, at, 2, 1);
        } else {
            let bounds = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            for key in ["min", "max"] {
                let e = gtk::Entry::builder().text(f[key].as_str().unwrap_or("")).placeholder_text(w(key)).width_chars(7).max_width_chars(9).tooltip_text(w(&format!("{key}Help"))).build();
                {
                    let ed = ed.clone();
                    e.connect_changed(move |e| ed.borrow_mut().draft["filters"][i][key] = json!(e.text().to_string()));
                }
                {
                    let (state, ed, render) = (state.clone(), ed.clone(), render.clone());
                    e.connect_activate(move |_| run(&state, &ed, &render));
                }
                bounds.append(&e);
                if key == "min" {
                    bounds.append(&gtk::Label::builder().label(w("to")).css_classes(["dim-label"]).build());
                }
            }
            rows.attach(&bounds, 1, at, 1, 1);
            let hint = match fd["unit"].as_str() {
                Some("percent") => "%",
                Some("amount") => "1.5B, 500M, 20K",
                _ => "",
            };
            rows.attach(&gtk::Label::builder().label(hint).xalign(0.0).ellipsize(pango::EllipsizeMode::End).tooltip_text(hint).css_classes(["caption", "dim-label"]).build(), 2, at, 1, 1);
        }
        let rm = gtk::Button::builder().icon_name("list-remove-symbolic").css_classes(["flat"]).tooltip_text(w("removeFilter")).hexpand(true).halign(gtk::Align::End).build();
        {
            let (ed, render) = (ed.clone(), render.clone());
            rm.connect_clicked(move |_| {
                if let Some(a) = ed.borrow_mut().draft["filters"].as_array_mut() {
                    a.remove(i);
                }
                rerender(&render, FORM);
            });
        }
        rows.attach(&rm, 3, at, 1, 1);
    }
    let n = draft["filters"].as_array().map_or(0, Vec::len) as i32;
    form.append(&gtk::ScrolledWindow::builder().child(&rows).hscrollbar_policy(gtk::PolicyType::Never).min_content_height((n * 38).clamp(0, 230)).propagate_natural_height(true).max_content_height(230).build());

    // Add a filter: the fields not used yet, by group.
    let add = gtk::MenuButton::builder().label(w("addFilter")).halign(gtk::Align::Start).tooltip_text(w("addFilterHelp")).build();
    let pb = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let pop = gtk::Popover::builder().child(&gtk::ScrolledWindow::builder().child(&pb).hscrollbar_policy(gtk::PolicyType::Never).min_content_height(380).min_content_width(360).build()).build();
    let used: Vec<String> = draft["filters"].as_array().into_iter().flatten().filter_map(|f| f["field"].as_str().map(String::from)).collect();
    for g in cat["groups"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        pb.append(&gtk::Label::builder().label(g).xalign(0.0).css_classes(["caption-heading", "dim-label"]).margin_top(6).margin_start(8).build());
        for f in fields.iter().filter(|f| f["group"] == g && !used.iter().any(|u| f["id"] == u.as_str())) {
            let b = gtk::Button::builder().css_classes(["flat"]).child(&gtk::Label::builder().label(f["labels"][tf_id].as_str().unwrap_or("")).xalign(0.0).build()).build();
            let (ed, render, pop, f) = (ed.clone(), render.clone(), pop.clone(), f.clone());
            b.connect_clicked(move |_| {
                pop.popdown();
                let values: Vec<Value> = if f["unit"] == "choice" { f["choices"].as_array().and_then(|c| c.first().cloned()).into_iter().collect() } else { vec![] };
                if let Some(a) = ed.borrow_mut().draft["filters"].as_array_mut() {
                    a.push(json!({"field": f["id"], "min": "", "max": "", "values": values}));
                }
                rerender(&render, FORM);
            });
            pb.append(&b);
        }
    }
    add.set_popover(Some(&pop));
    form.append(&add);
}

fn fill_results(state: &Shared, ui: &Rc<Ui>, root: &gtk::Box, ed: &Rc<RefCell<Ed>>, render: &Render) {
    while let Some(c) = root.first_child() {
        root.remove(&c);
    }
    let (res, running, message, note, draft) = {
        let e = ed.borrow();
        (e.results.clone(), e.running, e.message.clone(), e.note.clone(), e.draft.clone())
    };
    let status = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(10).margin_start(14).margin_end(14).margin_bottom(6).build();
    let count = res.as_ref().map(|r| {
        let (n, m) = (r["count"].as_u64().unwrap_or(0), r["matched"].as_u64().unwrap_or(0));
        if m > n { wf("matchesOf", "", n, m) } else if n == 1 { w("match") } else { wf("matches", "", n, 0) }
    });
    status.append(&gtk::Label::builder().label(count.unwrap_or_else(|| w(if running { "screening" } else { "idle" }))).css_classes(["heading"]).build());
    if running {
        status.append(&gtk::Spinner::builder().spinning(true).build());
    }
    if !message.is_empty() {
        status.append(&gtk::Label::builder().label(&message).xalign(0.0).wrap(true).css_classes(["error"]).build());
    } else if !note.is_empty() {
        status.append(&gtk::Label::builder().label(&note).xalign(0.0).ellipsize(pango::EllipsizeMode::End).css_classes(["dim-label"]).build());
    }
    let symbols: Vec<String> = res.as_ref().and_then(|r| r["symbols"].as_array()).into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
    let to_list = gtk::MenuButton::builder().label(w("addToWatchlist")).hexpand(true).halign(gtk::Align::End).sensitive(!symbols.is_empty()).tooltip_text(w("addToHelp")).build();
    {
        let pb = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
        let pop = gtk::Popover::builder().child(&pb).build();
        let name = draft["name"].as_str().filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| w("listName"));
        let lists: Vec<(Option<String>, String)> = std::iter::once((None, wf("newWatchlist", &name, 0, 0)))
            .chain(state.borrow().lists.watchlists.iter().filter(|w| !w.is_portfolios()).map(|w| (Some(w.id.clone()), w.name.clone())))
            .collect();
        for (id, label) in lists {
            let b = gtk::Button::builder().css_classes(["flat"]).child(&gtk::Label::builder().label(&label).xalign(0.0).build()).build();
            let (state, ui, ed, render, pop, symbols, name) = (state.clone(), ui.clone(), ed.clone(), render.clone(), pop.clone(), symbols.clone(), name.clone());
            b.connect_clicked(move |_| {
                pop.popdown();
                let (n, list) = add_to_list(&state, &ui, &symbols, id.clone(), &name);
                ed.borrow_mut().note = if n == 0 { wf("allThere", &list, 0, 0) } else { wf("added", &list, n as u64, 0) };
                rerender(&render, RESULTS);
            });
            pb.append(&b);
        }
        to_list.set_popover(Some(&pop));
    }
    status.append(&to_list);
    root.append(&status);
    let Some(res) = res else { return };

    // The column headers: a click sorts by that column and runs the screen again.
    let cell = |text: &str, w: i32, x: f32| gtk::Label::builder().label(text).xalign(x).width_request(w).ellipsize(pango::EllipsizeMode::End).build();
    let head = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).margin_start(14).margin_end(14).build();
    let sym_head = cell(&w("symbol"), SYMBOL_W, 0.0);
    sym_head.add_css_class("caption-heading");
    sym_head.add_css_class("dim-label");
    head.append(&sym_head);
    for c in res["columns"].as_array().into_iter().flatten() {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let on = draft["sort"] == id.as_str();
        let arrow = if !on { "" } else if draft["desc"] == false { " ▲" } else { " ▼" };
        let l = cell(&format!("{}{arrow}", c["label"].as_str().unwrap_or("")), CELL_W - 8, 1.0);
        l.add_css_class("caption-heading");
        let b = gtk::Button::builder().child(&l).css_classes(["flat"]).width_request(CELL_W).tooltip_text(wf("sortHelp", c["title"].as_str().unwrap_or(""), 0, 0)).build();
        let (state, ed, render) = (state.clone(), ed.clone(), render.clone());
        b.connect_clicked(move |_| {
            {
                let mut e = ed.borrow_mut();
                let desc = if e.draft["sort"] == id.as_str() { e.draft["desc"] == false } else { true };
                e.draft["sort"] = json!(id);
                e.draft["desc"] = json!(desc);
            }
            rerender(&render, FORM);
            run(&state, &ed, &render);
        });
        head.append(&b);
    }
    // The headers and rows scroll sideways together when the columns need more than the window has.
    let table = gtk::Box::new(gtk::Orientation::Vertical, 0);
    table.append(&head);

    let dark = adw::StyleManager::default().is_dark();
    let (up, down) = if dark { ("#26A69A", "#EF5350") } else { ("#089981", "#F23645") };
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    for r in res["rows"].as_array().into_iter().flatten() {
        let sym = r["symbol"].as_str().unwrap_or("").to_string();
        let row = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).margin_start(14).margin_end(14).margin_top(3).margin_bottom(3).build();
        let who = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(8).width_request(SYMBOL_W).build();
        who.append(&gtk::Label::builder().label(&sym).xalign(0.0).css_classes(["heading"]).build());
        who.append(&gtk::Label::builder().label(r["name"].as_str().unwrap_or("")).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).css_classes(["caption", "dim-label"]).build());
        row.append(&who);
        for (i, c) in r["cells"].as_array().into_iter().flatten().enumerate() {
            let l = cell("", CELL_W, 1.0);
            l.add_css_class("numeric");
            let text = crate::esc(c.as_str().unwrap_or(""));
            match r["tones"][i].as_i64().unwrap_or(0) {
                t if t > 0 => l.set_markup(&format!("<span foreground=\"{up}\">{text}</span>")),
                t if t < 0 => l.set_markup(&format!("<span foreground=\"{down}\">{text}</span>")),
                _ => l.set_markup(&text),
            }
            row.append(&l);
        }
        let plus = gtk::Button::builder().icon_name("list-add-symbolic").css_classes(["flat"]).hexpand(true).halign(gtk::Align::End).tooltip_text(wf("addOneHelp", &sym, 0, 0)).build();
        {
            let (state, ui, sym) = (state.clone(), ui.clone(), sym.clone());
            plus.connect_clicked(move |_| crate::lists::edit(&state, &ui, json!({"op": "add", "symbol": sym})));
        }
        row.append(&plus);
        let lr = gtk::ListBoxRow::builder().child(&row).tooltip_text(wf("chartHelp", &sym, 0, 0)).build();
        lr.set_widget_name(&sym);
        list.append(&lr);
    }
    {
        let (state, ui) = (state.clone(), ui.clone());
        list.connect_row_activated(move |_, row| {
            state.borrow_mut().s.symbol = row.widget_name().to_string();
            load(&state, &ui);
        });
    }
    if res["count"].as_u64() == Some(0) {
        root.append(&adw::StatusPage::builder().icon_name("edit-find-symbolic").title(w("empty")).description(w("emptyBody")).vexpand(true).build());
    } else {
        table.append(&gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
        root.append(&gtk::ScrolledWindow::builder().child(&table).vscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
    }
    let notes: Vec<&str> = res["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !notes.is_empty() {
        root.append(&gtk::Label::builder().label(notes.join("  ")).xalign(0.0).wrap(true).css_classes(["caption", "dim-label"]).margin_start(14).margin_end(14).margin_top(6).margin_bottom(8).build());
    }
}

/// Puts the matches in a watchlist (a new one named after the screen without `id`), skipping the ones already there,
/// and shows that list. Returns how many were added and the list's name.
fn add_to_list(state: &Shared, ui: &Rc<Ui>, symbols: &[String], id: Option<String>, screen: &str) -> (usize, String) {
    let mut ops: Vec<Value> = vec![];
    let id = match id {
        Some(id) => id,
        None => {
            let taken: Vec<String> = state.borrow().lists.watchlists.iter().map(|w| w.name.to_lowercase()).collect();
            let mut name = screen.to_string();
            let mut k = 2;
            while taken.contains(&name.to_lowercase()) {
                name = format!("{screen} {k}");
                k += 1;
            }
            let id = chartizer_core::watchlist::uuid_from(crate::random_bytes());
            ops.push(json!({"op": "newList", "name": name, "id": id}));
            id
        }
    };
    let have: Vec<String> = state.borrow().lists.watchlists.iter().find(|w| w.id == id).map(|w| w.symbols.clone()).unwrap_or_default();
    let new: Vec<&String> = symbols.iter().filter(|s| !have.contains(s)).collect();
    ops.extend(new.iter().map(|s| json!({"op": "add", "symbol": s, "list": id})));
    ops.push(json!({"op": "select", "id": id}));
    crate::lists::edit_many(state, ui, &ops);
    let name = state.borrow().lists.watchlists.iter().find(|w| w.id == id).map(|w| w.name.clone()).unwrap_or_default();
    (new.len(), name)
}
