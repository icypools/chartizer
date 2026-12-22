//! A window's charts (window.rs), on sessions and on saved setups alike.

use chartizer_core::layouts::{same_setup, LayoutFile, DEFAULT_LAYOUT_ID};
use chartizer_core::session::Session;
use chartizer_core::window::{ChartCell, Done, Window};
use serde_json::{json, Value};

fn run<C: ChartCell>(w: &mut Window, c: &mut Vec<C>, op: Value) -> Done {
    w.run(c, &op).unwrap()
}

fn intervals<C: ChartCell>(c: &[C]) -> Vec<&'static str> {
    c.iter().map(|c| c.interval().name()).collect()
}

fn symbols<C: ChartCell>(c: &[C]) -> Vec<String> {
    c.iter().map(ChartCell::symbol).collect()
}

fn grid<C: ChartCell>(first: C) {
    let (mut w, mut c) = (Window::default(), vec![first]);
    c[0].set_symbol("SPY");
    c[0].set_interval(chartizer_core::Interval::D1);
    // New charts copy the active one.
    assert_eq!(run(&mut w, &mut c, json!({"op": "preset", "preset": {"groups": [2, 1]}})).load, [1, 2]);
    assert_eq!((symbols(&c), intervals(&c)), (vec!["SPY".to_string(); 3], vec!["D"; 3]));
    // One chart's own timeframe; the shared one moves the others; back to it by chart, then all.
    assert_eq!(run(&mut w, &mut c, json!({"op": "interval", "cell": 1, "interval": "60"})).load, [1]);
    assert_eq!(run(&mut w, &mut c, json!({"op": "shared", "interval": "W"})).load, [0, 2]);
    assert_eq!((intervals(&c), w.own.clone()), (vec!["W", "1h", "W"], vec![1]));
    assert_eq!(run(&mut w, &mut c, json!({"op": "interval", "cell": 1})).load, [1]);
    assert!(w.own.is_empty());
    // A chart added later takes the shared timeframe, not the active chart's own.
    run(&mut w, &mut c, json!({"op": "interval", "cell": 0, "interval": "5m"}));
    run(&mut w, &mut c, json!({"op": "preset", "preset": {"groups": [2, 2]}}));
    assert_eq!((intervals(&c), w.own.clone()), (vec!["5m", "W", "W", "W"], vec![0]));
    assert_eq!(run(&mut w, &mut c, json!({"op": "clear"})).load, [0]);
    // The header's change: the active chart's own, or everyone's with the switches on.
    c[0].set_interval(chartizer_core::Interval::M15);
    assert_eq!(run(&mut w, &mut c, json!({"op": "follow"})).load, Vec::<usize>::new());
    assert_eq!(w.own, [0]);
    assert_eq!(run(&mut w, &mut c, json!({"op": "sync", "sync": {"interval": true}})).load, [1, 2, 3]);
    assert!(w.own.is_empty() && w.sync.crosshair, "the other switches stay");
    c[0].set_symbol("QQQ");
    assert_eq!(run(&mut w, &mut c, json!({"op": "follow"})).load, Vec::<usize>::new());
    assert_eq!(run(&mut w, &mut c, json!({"op": "sync", "sync": {"symbol": true}})).load, [1, 2, 3]);
    assert_eq!(symbols(&c), vec!["QQQ"; 4]);
    // Fewer charts: the active one stays.
    run(&mut w, &mut c, json!({"op": "sync", "sync": {"symbol": false, "interval": false}}));
    run(&mut w, &mut c, json!({"op": "symbol", "cell": 3, "symbol": "IWM"}));
    run(&mut w, &mut c, json!({"op": "activate", "cell": 3}));
    let saved = w.snapshot(&c);
    assert!(run(&mut w, &mut c, json!({"op": "preset", "preset": {"groups": [1]}})).load.is_empty());
    assert_eq!((symbols(&c), w.active), (vec!["IWM".to_string()], 0));
    // The saved window comes back, and reads back the same.
    assert_eq!(run(&mut w, &mut c, json!({"op": "restore", "snapshot": saved})).load, [0, 1, 2, 3]);
    assert_eq!((symbols(&c), w.active), (["QQQ", "QQQ", "QQQ", "IWM"].map(String::from).to_vec(), 3));
    assert_eq!(Window::from_json(&w.to_json()), w);
    let info = w.info(&c, 2);
    assert_eq!((info["window"].clone(), info["active_chart"].clone(), info["layout"].clone(), info["charts"][3]["symbol"].clone()), (json!(2), json!(4), json!("2 × 2"), json!("IWM")));
    // The grid button's panel.
    let p = w.panel(&c, &json!(["7m"]));
    assert_eq!((p["presets"][0]["count"].clone(), p["custom"]["rows"].clone(), p["custom"]["cols"].clone()), (json!(1), json!(2), json!(2)));
    assert!(p["shared"]["options"].as_array().unwrap().iter().any(|o| o["id"] == "7m"));
    assert_eq!(p["presets"].as_array().unwrap().iter().flat_map(|r| r["presets"].as_array().unwrap()).filter(|x| x["selected"] == true).count(), 1);
    // Mistakes are said, and change nothing.
    let was = w.clone();
    for (op, e) in [
        (json!({"op": "interval", "cell": 7, "interval": "D"}), "No chart 8; the window has 4"),
        (json!({"op": "shared", "interval": "fortnight"}), "Unknown timeframe"),
        (json!({"op": "command", "name": "set_grid", "args": {"rows": 9, "cols": 9}}), "Up to 32 charts"),
        (json!({"op": "command", "name": "select_chart", "args": {"chart": 0}}), "No chart 0; the window has 4"),
    ] {
        assert_eq!(w.run(&mut c, &op).unwrap_err(), e);
    }
    assert_eq!(w, was);
}

fn demo<C: ChartCell>(first: C) {
    let (mut w, mut c) = (Window::default(), vec![first]);
    assert_eq!(run(&mut w, &mut c, json!({"op": "demo", "grid": "1x2", "sizes": "1;0.7,0.3", "symbols": ["SPY", "QQQ", "IWM"]})).load, [1]);
    assert_eq!((c[1].symbol(), w.shares.inner[0].clone()), ("QQQ".to_string(), vec![0.7, 0.3]));
    assert!(w.panel(&c, &Value::Null)["shared"].is_object());
    assert_eq!(run(&mut w, &mut c, json!({"op": "reset"})), Done::default());
    assert!(w.panel(&c, &Value::Null)["shared"].is_null());
}

fn layouts<C: ChartCell>(first: C) {
    let (mut w, mut c) = (Window::default(), vec![first]);
    c[0].set_symbol("SPY");
    let menu = |w: &Window, c: &[C], f: &str| w.layout_menu(c, &LayoutFile::parse(f));
    assert_eq!((menu(&w, &c, "")["modified"].clone(), menu(&w, &c, "")["name"].clone()), (json!(false), json!("Default")));
    // Save on the built-in Default asks for a name; with it, the grid is saved too.
    let ask = run(&mut w, &mut c, json!({"op": "layoutAction", "id": "save", "file": ""})).ask.unwrap();
    assert_eq!((ask["id"].clone(), ask["title"].clone()), (json!("saveAs"), json!("Save Layout As")));
    c[0].restore(&json!({"hidden": ["ma"], "logScale": true}));
    assert_eq!(menu(&w, &c, "")["modified"], true);
    run(&mut w, &mut c, json!({"op": "preset", "preset": {"groups": [2]}}));
    let f = run(&mut w, &mut c, json!({"op": "layoutAction", "id": "saveAs", "name": " Pair ", "file": ""})).file.unwrap();
    let (text, l) = (f.text(), f.layouts[0].clone());
    assert_eq!((l["name"].clone(), l["hidden"].clone(), l["grid"]["cells"].as_array().unwrap().len()), (json!("Pair"), json!(["ma"]), 2));
    assert!(l["symbol"].is_null());
    assert_eq!(menu(&w, &c, &text)["modified"], false);
    // Default: back to one chart, its symbol kept, what was hidden shown and saved so.
    let d = run(&mut w, &mut c, json!({"op": "layoutAction", "id": format!("layout:{DEFAULT_LAYOUT_ID}"), "file": text}));
    assert_eq!((c.len(), c[0].symbol()), (1, "SPY".to_string()));
    assert_eq!(d.prefs.unwrap()["chart.hidden"], Value::Null);
    assert_eq!(d.file.unwrap().current_id(), DEFAULT_LAYOUT_ID);
    assert!(same_setup(&w.capture(&c, "", false), &chartizer_core::layouts::default_layout()));
    // The pair on another symbol: the chart that is there keeps it.
    c[0].set_symbol("GLD");
    let id = l["id"].as_str().unwrap();
    let d = run(&mut w, &mut c, json!({"op": "layoutAction", "id": format!("layout:{id}"), "file": text}));
    assert_eq!((symbols(&c), d.load), (vec!["GLD".to_string(), "SPY".into()], vec![0, 1]));
    // The phones' chart menu: its layout, grid and sync items run here, the rest are the app's.
    let ids: Vec<Value> = w.phone_menu(&c, &chartizer_core::layouts::LayoutFile::parse(&text), &json!({"omit": ["screener"]})).as_array().unwrap().iter().map(|i| i["label"].clone()).collect();
    assert!(ids.contains(&json!("Charts: 2")) && ids.iter().any(|l| l.as_str().unwrap_or("").starts_with("Layout: ")) && !ids.contains(&json!("Screener")));
    run(&mut w, &mut c, json!({"op": "menu", "id": "sync:symbol"}));
    assert_eq!((w.sync.symbol, symbols(&c)), (true, vec!["GLD".to_string(), "GLD".into()]));
    run(&mut w, &mut c, json!({"op": "menu", "id": "grid:1,1,1"}));
    assert_eq!((c.len(), w.sync.symbol), (3, true));
    assert!(w.run(&mut c, &json!({"op": "menu", "id": "compare"})).is_err());
    // Rename asks with the name it has; delete goes back to Default.
    assert_eq!(run(&mut w, &mut c, json!({"op": "layoutAction", "id": "rename", "file": text})).ask.unwrap()["name"], "Pair");
    assert!(run(&mut w, &mut c, json!({"op": "layoutAction", "id": "delete", "file": text})).file.unwrap().layouts.is_empty());
}

#[test]
fn sessions() {
    grid(Session::new(false));
    layouts(Session::new(false));
    demo(Session::new(false));
}

#[test]
fn saved_setups() {
    grid(Session::new(false).setup());
    layouts(Session::new(false).setup());
    demo(Session::new(false).setup());
}
