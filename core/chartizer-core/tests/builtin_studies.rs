//! The moving-average set and the volume as indicators like any other: removed and added again (commands, short
//! names, the debug hook), the volume's band given to the price, saved per chart and per layout, files from before
//! they could be removed read as they were (tests/fixtures/builtin-studies: a Mac settings.json, a port's chart.json,
//! a prefs.json with the volume hidden and a layouts.json, all in the shapes written before), the first-run check and
//! the sync merge.

use chartizer_core::layouts::{same_setup, swift_same_setup};
use chartizer_core::session::{demo_bars, Session, BUILTIN_STUDIES};
use chartizer_core::{sync, ui_state, Interval};
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/builtin-studies").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn session() -> Session {
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.size = (1000.0, 700.0);
    s.set_bars(demo_bars(400, 7, Interval::D1));
    // With the moving-average set on (a new chart has none).
    s.reset_averages();
    s
}

/// The y of the lowest low in view, and the plot's bottom.
fn lowest_y(s: &mut Session) -> (f64, f64) {
    let (w, h) = (1000.0, 700.0);
    s.render(w, h);
    let plot = s.chart.plot_rect(w, h);
    let f = s.chart.frame(plot).unwrap();
    let lo = s.chart.bars[f.start..f.end].iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
    (f.y(lo, None), plot.max_y())
}

fn builtin(s: &Session, key: &str) -> Value {
    s.builtins_json().as_array().unwrap().iter().find(|b| b["key"] == key).cloned().unwrap()
}

#[test]
fn a_new_chart_has_the_volume_only() {
    let mut s = Session::new(false);
    // Candles and volume: no moving averages until they are added.
    assert!(s.volume && s.has_builtin("volume") && !s.has_builtin("ma") && s.averages.is_empty());
    assert!(s.set_builtin("ma", true, None));
    assert_eq!(s.averages.len(), 1);
    let b = s.builtins_json();
    assert_eq!(b.as_array().unwrap().len(), BUILTIN_STUDIES.len());
    assert_eq!(builtin(&s, "ma")["title"], "1 SMA");
    assert_eq!(builtin(&s, "volume")["on"], true);
    // The shells' list: both, keyed by id.
    let l = s.builtins_json();
    assert_eq!(l.as_array().unwrap().iter().map(|x| x["id"].clone()).collect::<Vec<_>>(), [json!("ma"), json!("volume")]);
    assert_eq!(s.averages.len(), 1);
}

#[test]
fn removing_the_volume_frees_its_band_and_adding_it_back_takes_it_again() {
    let mut s = session();
    let (y_on, bottom) = lowest_y(&mut s);
    assert!(s.chart.show_volume);
    let r = s.command(&json!({"cmd": "removeStudy", "id": "volume"}));
    assert!(r.is_array());
    assert!(!s.volume && !s.chart.show_volume);
    let (y_off, _) = lowest_y(&mut s);
    // The lowest candle moves down into the band the volume had (bottom 18% of the plot).
    assert!(y_off > y_on + 50.0, "{y_on} → {y_off} (plot bottom {bottom})");
    // Its layer goes from the visual order and the layer list.
    assert!(!s.resolved_layers().contains(&"volume".to_string()));
    let items = s.command(&json!({"cmd": "layers"}))["items"].as_array().unwrap().iter().map(|i| i["key"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert!(!items.contains(&"volume".into()), "{items:?}");
    // Nothing to hit there.
    let plot = s.chart.plot_rect(1000.0, 700.0);
    assert_ne!(s.command(&json!({"cmd": "seriesAt", "x": plot.x + plot.w / 2.0, "y": plot.max_y() - 1.0}))["key"], "volume");
    // Back from the picker (by name or short name): the band again.
    let r = s.command(&json!({"cmd": "addStudy", "kind": "Volume"}));
    assert_eq!((r["id"].as_str(), r["added"].as_bool()), (Some("volume"), Some(true)));
    assert_eq!(s.command(&json!({"cmd": "addStudy", "kind": "Vol"}))["added"], false, "one per chart");
    assert!(s.chart.show_volume);
    assert_eq!(lowest_y(&mut s).0, y_on);
    // The shells' pickers switch a built-in by its key.
    assert!(s.set_builtin("volume", false, None));
    assert!(!s.volume);
    assert!(s.set_builtin("volume", true, None));
    assert!(s.volume);
}

#[test]
fn removing_the_averages_removes_their_row_and_adding_them_back_gives_the_set() {
    let mut s = session();
    s.prefs.set_hidden("ma", true);
    let first = s.averages[0].id.clone();
    s.prefs.set_hidden(&format!("ma:{first}"), true);
    s.command(&json!({"cmd": "selectSeries", "key": format!("ma:{first}")}));
    let r = s.command(&json!({"cmd": "removeSeries", "key": "ma"}));
    assert_eq!((r["removed"].as_bool(), r["prefs"].as_bool()), (Some(true), Some(true)));
    assert!(s.averages.is_empty() && s.chart.averages.is_empty() && !s.has_builtin("ma"));
    assert!(s.chart.selected_series.is_none());
    // Its hidden state goes with it, as with any indicator removed.
    assert!(!s.prefs.is_hidden("ma") && !s.prefs.is_hidden(&format!("ma:{first}")));
    assert!(!s.resolved_layers().contains(&"ma".to_string()));
    assert!(!s.has_builtin("ma") && s.has_builtin("volume"), "only the volume left");
    // Added back: a given set (the person's saved one), else the shipped one.
    let mine = json!([{"id": "", "kind": "SMA", "length": 30, "colorHex": "#123456"}]);
    let r = s.command(&json!({"cmd": "addStudy", "kind": "Moving Averages", "averages": mine}));
    assert_eq!(r["id"], "ma");
    assert_eq!(s.averages.len(), 1);
    assert_eq!(s.averages[0].length, 30);
    assert_eq!(builtin(&s, "ma")["title"], "1 SMA");
    s.command(&json!({"cmd": "removeStudy", "id": "ma"}));
    assert!(s.averages.is_empty());
    assert!(s.set_builtin("ma", true, None));
    assert_eq!(s.averages.len(), 1);
    assert_eq!(s.chart.averages.len(), 1);
    // Taking the last average out in the editor takes the set off, as before.
    s.command(&json!({"cmd": "setAverages", "averages": []}));
    assert!(!s.has_builtin("ma"));
}

#[test]
fn the_debug_hook_names_them_with_a_minus_to_take_them_off() {
    let mut s = session();
    s.set_studies("RSI");
    assert!(s.volume && !s.averages.is_empty(), "left as they are unless named");
    s.set_studies("-Vol,RSI,-MA");
    assert!(!s.volume && s.averages.is_empty());
    assert_eq!(s.studies.len(), 1);
    s.set_studies("Vol,MA");
    assert!(s.volume && s.averages.len() == 1 && s.studies.is_empty());
}

#[test]
fn saved_per_chart_with_the_key_only_when_removed() {
    let mut s = session();
    // On: chart.json as before (no key), as the Mac writes settings.json.
    let on = sync::overlay("", &s.settings_json());
    assert!(!on.contains("\"volume\""), "{on}");
    s.set_builtin("volume", false, None);
    s.set_builtin("ma", false, None);
    let saved = s.settings_json();
    assert_eq!(saved["volume"], false);
    assert_eq!(saved["movingAverages"], json!([]));
    let text = sync::overlay(&on, &saved);
    assert!(text.contains("\"volume\" : false"), "{text}");
    // Read as the Mac reads settings.json, and by another port.
    let mac = ui_state::settings_load(&text).unwrap();
    assert_eq!(mac["volume"], false);
    let mut t = Session::new(false);
    t.apply_settings(&serde_json::from_str(&text).unwrap());
    assert!(!t.volume && t.averages.is_empty());
    // Put back on, the key leaves the file again.
    t.set_builtin("volume", true, None);
    assert!(!sync::overlay(&text, &t.settings_json()).contains("\"volume\""));
    // A partial settings object (no studies) leaves the volume as it is.
    s.apply_settings(&json!({"drawings": {}}));
    assert!(!s.volume);
}

#[test]
fn files_from_before_read_as_they_looked() {
    // A Mac settings.json from before: read as Swift's decoder reads it, then by the session.
    let mac = fixture("mac-settings.json");
    let state = ui_state::settings_load(&mac).expect("reads");
    assert!(state.get("volume").is_none());
    let mut s = Session::new(false);
    s.apply_settings(&state);
    assert!(s.volume && s.chart.show_volume);
    assert_eq!(s.averages.len(), 2);
    assert_eq!(s.studies.len(), 1);
    // Written again unchanged by the volume (still no key).
    assert!(!sync::overlay(&mac, &s.settings_json()).contains("\"volume\""));
    // A port's chart.json from before, over a chart whose volume had been removed: on again.
    let mut p = Session::new(false);
    p.set_builtin("volume", false, None);
    p.apply_settings(&serde_json::from_str(&fixture("port-chart.json")).unwrap());
    assert!(p.volume);
    assert_eq!(p.averages.len(), 1);
    // The Mac's mirror of the same file (cz_mirror_state's settings).
    let mut m = Session::new(false);
    m.volume = false;
    m.mirror(&json!({"settings": state}));
    assert!(m.volume);
}

#[test]
fn a_volume_hidden_before_stays_on_and_hidden() {
    // prefs.json "chart.hidden": ["volume"] (the only way to take it off before): the indicator is on, hidden, so the
    // chart looks as it did (its band free); the legend shows it greyed with its eye, and Remove takes it off.
    let mut s = session();
    let (y_shown, _) = lowest_y(&mut s);
    s.apply_prefs(&serde_json::from_str(&fixture("prefs-hidden-volume.json")).unwrap());
    s.recompute();
    assert!(s.volume && !s.chart.show_volume);
    let b = builtin(&s, "volume");
    assert_eq!((b["on"].as_bool(), b["hidden"].as_bool()), (Some(true), Some(true)));
    let (y_hidden, _) = lowest_y(&mut s);
    assert!(y_hidden > y_shown + 50.0);
    // Removed (Remove on its row): the same look, no longer hidden.
    s.command(&json!({"cmd": "removeSeries", "key": "volume"}));
    assert!(!s.volume && !s.prefs.is_hidden("volume"));
    assert_eq!(lowest_y(&mut s).0, y_hidden);
}

#[test]
fn removal_is_saved_per_layout() {
    // An old layout (no key): the volume on, whatever the chart had.
    let file: Value = serde_json::from_str(&fixture("layouts.json")).unwrap();
    let old = &file["layouts"][0];
    let mut s = session();
    s.set_builtin("volume", false, None);
    s.apply_layout(old);
    assert!(s.volume);
    assert_eq!(s.averages.len(), 1);
    // The Mac's "modified" check: a layout without the key matches a chart with the volume on.
    let mut mac = old.clone();
    mac["movingAverages"] = json!(s.averages_json());
    assert!(swift_same_setup(&mac, &mac));
    let mut off = mac.clone();
    off["volume"] = json!(false);
    assert!(!swift_same_setup(&mac, &off));
    let mut on = mac.clone();
    on["volume"] = json!(true);
    assert!(swift_same_setup(&mac, &on));
    // Captured with the volume and averages removed, applied elsewhere: removed there too.
    s.set_builtin("volume", false, None);
    s.set_builtin("ma", false, None);
    let l = s.capture_layout("Bare", false);
    assert_eq!(l["volume"], false);
    let mut t = session();
    assert!(!same_setup(&t.capture_layout("", false), &l));
    t.apply_layout(&l);
    assert!(!t.volume && t.averages.is_empty());
    assert!(same_setup(&t.capture_layout("", false), &l));
    // With the volume on, no key (as the Mac saves it).
    assert!(Session::new(false).capture_layout("x", false).get("volume").is_none());
}

#[test]
fn first_run_checks_the_volume() {
    let p = chartizer_core::prefs::shipped();
    assert_eq!(p["volume"], true);
    let lists: Vec<Vec<String>> = vec![];
    let base = json!({"symbol": p["symbol"], "interval": p["interval"], "movingAverages": p["movingAverages"], "studies": [],
                      "watchlists": [], "appearance": p["appearance"], "lightTheme": p["lightTheme"], "darkTheme": p["darkTheme"],
                      "chartStyle": ui_state::chart_style_default(), "logScale": false, "percentScale": false, "inverted": false,
                      "autoScale": true, "extendedHours": p["extendedHours"], "chartTimeZone": p["chartTimeZone"],
                      "showLocalTime": p["showLocalTime"], "rightMargin": p["rightMargin"], "layerOrder": []});
    assert_eq!(ui_state::first_run_report(&base, &lists)["ok"], true);
    let mut on = base.clone();
    on["volume"] = json!(true);
    assert_eq!(ui_state::first_run_report(&on, &lists)["ok"], true);
    let mut off = base.clone();
    off["volume"] = json!(false);
    let r = ui_state::first_run_report(&off, &lists);
    assert_eq!(r["differences"], json!(["volume: false"]));
}

#[test]
fn the_sync_merge_keeps_a_removal_from_either_side() {
    let mut s = session();
    let base = sync::overlay("", &s.settings_json());
    // This device removed the volume; the other turned the log scale on.
    s.set_builtin("volume", false, None);
    let local = sync::overlay(&base, &s.settings_json());
    let remote = base.replace("\"logScale\" : false", "\"logScale\" : true");
    let m: Value = serde_json::from_str(&sync::merge_json(Some(&base), &local, &remote, false, &[]).unwrap()).unwrap();
    assert_eq!((m["volume"].as_bool(), m["logScale"].as_bool()), (Some(false), Some(true)));
    let m: Value = serde_json::from_str(&sync::merge_json(Some(&base), &remote, &local, true, &[]).unwrap()).unwrap();
    assert_eq!((m["volume"].as_bool(), m["logScale"].as_bool()), (Some(false), Some(true)));
    // Put back on one side (no key) while the other still has it removed from before: on.
    let back = base.clone();
    let m: Value = serde_json::from_str(&sync::merge_json(Some(&local), &back, &local, true, &[]).unwrap()).unwrap();
    assert!(m.get("volume").is_none());
    let mut t = Session::new(false);
    t.volume = false;
    t.apply_settings(&m);
    assert!(t.volume);
}
