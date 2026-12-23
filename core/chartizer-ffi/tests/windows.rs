//! The open windows held by the core: what an app opens, edits, closes and finds again at the next start, with nothing
//! passed but the window's id. (One test: the windows and files are the process's own.)

use chartizer_ffi::{call, charts};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

fn window(op: &str, id: &str, more: Value) -> Value {
    let mut v = more;
    v["fn"] = json!(op);
    v["window"] = json!(id);
    call(&v)
}

/// Waits until `f` holds, up to 8 s.
fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(8), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn chart(v: &Value, k: usize) -> usize {
    v["charts"][k]["chart"].as_u64().unwrap_or_else(|| panic!("no chart {k} in {v}")) as usize
}

/// A command as an app sends one to a chart.
fn command(chart: usize, v: Value) -> Value {
    let text = std::ffi::CString::new(v.to_string()).unwrap();
    let p = chartizer_ffi::cz_chart_command(chart, text.as_ptr());
    let r = serde_json::from_str(unsafe { std::ffi::CStr::from_ptr(p) }.to_str().unwrap()).unwrap();
    chartizer_ffi::cz_free(p);
    r
}

fn agent(name: &str, args: Value) -> Value {
    call(&json!({"fn": "control", "command": name, "args": args}))
}

#[test]
fn windows_are_the_cores() {
    let dir = std::env::temp_dir().join(format!("chartizer-windows-call-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = |n: &str| -> Value { serde_json::from_str(&std::fs::read_to_string(dir.join(n)).unwrap_or_default()).unwrap_or_default() };
    call(&json!({"fn": "open", "dir": dir, "cacheDir": dir.join("cache"), "demo": true}));

    // A first start: one window with the shipped chart, which loads by itself.
    let saved = call(&json!({"fn": "windowSaved"}));
    assert_eq!(saved["windows"].as_array().unwrap().len(), 1, "{saved}");
    let main = saved["windows"][0]["id"].as_str().unwrap().to_string();
    let v = window("windowOpen", &main, json!({"dark": false}));
    assert_eq!((&v["charts"][0]["symbol"], &v["charts"][0]["interval"], &v["number"]), (&json!("SPY"), &json!("W"), &json!(1)), "{v}");
    let a = chart(&v, 0);
    let bars = |c: usize| charts::with(c, |s| s.chart.bars.len()).unwrap_or(0);
    let loaded = |c: usize| charts::with(c, |s| !s.loading && !s.chart.bars.is_empty()) == Some(true);
    until("the first chart loads", || loaded(a));
    let news = call(&json!({"fn": "wait", "ms": 2000}));
    assert!(news["charts"].as_array().unwrap().contains(&json!(a)), "{news}");
    // (Nothing was changed yet: a fresh install shows what is shipped.)
    let fresh = call(&json!({"fn": "firstRun", "window": main}));
    assert_eq!(fresh["ok"], true, "{fresh}");
    // The Swift apps' draw list, and none for a chart that is gone.
    let mut n = 0;
    let list = chartizer_ffi::cz_chart_draw(a, 800.0, 500.0);
    assert!(!chartizer_ffi::cz_drawlist_nums(list, &mut n).is_null() && n > 100);
    chartizer_ffi::cz_drawlist_free(list);
    assert!(chartizer_ffi::cz_chart_draw(9_999, 800.0, 500.0).is_null());
    // The key held turns the magnet the other way, without changing the setting.
    assert_eq!(command(a, json!({"cmd": "magnetHeld", "on": true})), json!({"snaps": true}));
    let d = command(a, json!({"cmd": "drawState"}));
    assert_eq!((&d["magnet"], &d["snaps"]), (&json!(false), &json!(true)));
    assert_eq!(command(a, json!({"cmd": "magnetHeld", "on": false})), json!({"snaps": false}));
    // The list's columns: as shipped, dragged within their limits, back, and narrower in a narrow list.
    let columns = |v: Value| {
        let mut v = v;
        v["fn"] = json!("watchlistColumns");
        call(&v)["widths"].clone()
    };
    assert_eq!(columns(json!({"width": 280})), json!([130.0, 84.0, 66.0]));
    assert_eq!(columns(json!({"width": 280, "column": 1, "to": 20})), json!([178.0, 36.0, 66.0]));
    assert_eq!(columns(json!({"width": 280, "column": 1, "to": null})), json!([130.0, 84.0, 66.0]));
    assert_eq!(columns(json!({"width": 180})), json!([73.0, 57.0, 50.0]));
    // (Its window's "loading" reads otherwise too.)
    assert!(news["windows"].as_array().unwrap().contains(&json!(main)), "{news}");
    assert!(bars(a) > 100);

    // Another symbol: asked for, told, saved, and one step to undo.
    let v = window("windowDo", &main, json!({"op": "symbol", "cell": 0, "symbol": "AAPL"}));
    assert_eq!(v["charts"][0]["symbol"], "AAPL");
    until("the new symbol loads", || loaded(a));
    until("the change can be undone", || window("windowView", &main, json!({}))["canUndo"] == true);
    until("the change is saved", || file("grid.json")["windows"][0]["cells"][0]["symbol"] == "AAPL");
    assert_eq!(call(&json!({"fn": "undo", "window": main}))["window"], json!(main));
    assert_eq!(window("windowView", &main, json!({}))["charts"][0]["symbol"], "SPY");
    assert_eq!(call(&json!({"fn": "undo", "window": main, "redo": true}))["window"], json!(main));
    assert_eq!(window("windowView", &main, json!({}))["charts"][0]["symbol"], "AAPL");

    // A grid: every chart loads, the lines between them can be dragged and made even.
    let v = window("windowDo", &main, json!({"op": "preset", "preset": {"groups": [2], "columns": false}}));
    assert_eq!(v["charts"].as_array().unwrap().len(), 2, "{v}");
    let b = chart(&v, 1);
    until("the second chart loads", || loaded(b));
    let size = json!({"w": 1000.0, "h": 500.0});
    let frames = || window("windowFrames", &main, size.clone());
    let width = || frames()["frames"][0][2].as_f64().unwrap();
    let even = width();
    let at = |phase: &str, x: f64| window("windowPointer", &main, json!({"phase": phase, "x": x, "y": 250.0, "w": 1000.0, "h": 500.0}));
    assert_eq!(at("move", 500.0)["divider"], json!({"vertical": true}));
    assert_eq!((&at("move", 800.0)["divider"], &at("move", 800.0)["chart"]), (&Value::Null, &json!(1)));
    assert_eq!(at("down", 500.0)["dragging"], true);
    at("move", 600.0);
    assert_eq!(at("up", 600.0)["dragging"], false);
    assert!((width() - even - 100.0).abs() < 1.0, "{} after {even}", width());
    at("double", 600.0);
    assert!((width() - even).abs() < 1.0);
    let near = |touch: bool| window("windowPointer", &main, json!({"phase": "move", "x": 510.0, "y": 250.0, "w": 1000.0, "h": 500.0, "touch": touch}))["divider"].is_null();
    assert_eq!((near(false), near(true)), (true, false), "a finger holds the line from farther away");

    // A timeframe picked for the active chart is its own; for the only chart, or with the same one for all, it is shared.
    let own = || window("windowRead", &main, json!({"op": "marks"}))["result"].clone();
    let shown = || window("windowView", &main, json!({}))["charts"].as_array().unwrap().iter().map(|c| c["interval"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let was = shown();
    window("windowDo", &main, json!({"op": "activate", "cell": 0}));
    window("windowDo", &main, json!({"op": "interval", "interval": "1W"}));
    assert_eq!(shown(), ["W".to_string(), was[1].clone()], "{}", own());
    window("windowDo", &main, json!({"op": "sync", "sync": {"interval": true}}));
    window("windowDo", &main, json!({"op": "interval", "interval": was[0]}));
    assert_eq!(shown(), [was[0].clone(), was[0].clone()]);
    window("windowDo", &main, json!({"op": "sync", "sync": {"interval": false}}));

    // Charts that share a symbol follow each other.
    window("windowDo", &main, json!({"op": "sync", "sync": {"symbol": true}}));
    window("windowDo", &main, json!({"op": "activate", "cell": 1}));
    window("windowDo", &main, json!({"op": "symbol", "cell": 1, "symbol": "MSFT"}));
    let symbols = |id: &str| window("windowView", id, json!({}))["charts"].as_array().unwrap().iter().map(|c| c["symbol"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(symbols(&main), ["MSFT", "MSFT"]);

    // A zoom is each chart's own, saved when it has come to rest.
    until("both load", || loaded(a) && loaded(b));
    let zoom = |c: usize| charts::with(c, |s| s.candle_width()).unwrap().unwrap();
    charts::with(a, |s| s.render(500.0, 400.0));
    let was = zoom(a);
    command(a, json!({"cmd": "wheel", "x": 250.0, "y": 100.0, "dx": 0.0, "dy": 80.0, "zoom": true, "w": 500.0, "h": 400.0}));
    let zoomed = zoom(a);
    assert_ne!(was, zoomed);
    until("the zoom is saved", || file("chart.json")["zoom"].as_object().is_some_and(|z| !z.is_empty()));

    // A second window starts with a copy of the active chart; a tab shares its place.
    let w2 = call(&json!({"fn": "windowOpen", "from": main, "dark": false}));
    let id2 = w2["id"].as_str().unwrap().to_string();
    assert_eq!((w2["charts"].as_array().unwrap().len(), &w2["number"], &w2["count"]), (1, &json!(2), &json!(2)));
    assert_eq!(symbols(&id2), ["MSFT"]);
    let t = call(&json!({"fn": "windowOpen", "from": id2, "tab": true, "dark": false}));
    let id3 = t["id"].as_str().unwrap().to_string();
    assert!(t["tabGroup"].is_string() && t["tabGroup"] == window("windowView", &id2, json!({}))["tabGroup"]);
    assert_eq!(window("windowView", &id2, json!({}))["tabShown"], false);
    // Dragged into another order, and back: the windows are numbered, saved and opened again in it.
    let tab = t["id"].as_str().unwrap();
    let number = |id: &str| window("windowView", id, json!({}))["number"].as_u64().unwrap();
    let was = (number(&id2), number(tab));
    window("windowPlace", tab, json!({"tabs": [tab, id2]}));
    assert_eq!((number(&id2), number(tab)), (was.1, was.0));
    assert_eq!(call(&json!({"fn": "windowSaved"}))["windows"][was.0 as usize - 1]["id"], json!(tab));
    window("windowPlace", tab, json!({"tabs": [id2, tab]}));
    assert_eq!((number(&id2), number(tab)), was);

    // The watchlist's width: the shipped share of the window, then as dragged, within what the window leaves the charts.
    let width = |v: Value| call(&v)["width"].as_f64().unwrap();
    assert_eq!(width(json!({"fn": "watchlistWidth", "total": 1500.0})), 360.0);
    assert_eq!(width(json!({"fn": "watchlistWidth", "total": 1500.0, "to": 420.0})), 420.0);
    assert_eq!(width(json!({"fn": "watchlistWidth", "total": 800.0})), 300.0);
    let news = call(&json!({"fn": "wait", "ms": 2000}));
    assert_eq!(news["open"].as_array().map(Vec::len), Some(3), "{news}");

    // AI control: a window, a grid, a chart's settings, and each one undone.
    window("windowPlace", &main, json!({"front": true}));
    assert_eq!(agent("list_windows", json!({}))["result"].as_array().map(Vec::len), Some(3));
    let r = agent("new_window", json!({}));
    assert_eq!(r, json!({"ok": true, "result": {"window": 4}}));
    assert_eq!(agent("undo", json!({}))["ok"], true);
    assert_eq!(agent("list_windows", json!({}))["result"].as_array().map(Vec::len), Some(3));
    let before = symbols(&main);
    let r = agent("set_symbol", json!({"symbol": "IBM"}));
    assert_eq!(r["ok"], true, "{r}");
    assert!(symbols(&main).contains(&"IBM".to_string()));
    let news = call(&json!({"fn": "wait", "ms": 2000}));
    assert!(news["notice"]["text"].as_str().is_some_and(|t| t.contains("set symbol")), "{news}");
    assert_eq!(agent("undo", json!({}))["ok"], true);
    assert_eq!(symbols(&main), before);
    let r = agent("close_window", json!({"window": 2}));
    assert_eq!(r, json!({"ok": true, "result": {"windows": 2}}));
    assert_eq!(window("windowView", &id3, json!({}))["tabGroup"], Value::Null, "a tab alone is a window");
    assert_eq!(agent("undo", json!({}))["ok"], true);
    assert_eq!(symbols(&id2), ["MSFT"]);
    // What needs a native window is the app's.
    let r = agent("open_settings", json!({}));
    assert_eq!((&r["ok"], &r["app"]["command"], &r["app"]["window"]), (&json!(true), &json!("open_settings"), &json!(main)), "{r}");
    assert_eq!(agent("no_such_tool", json!({}))["ok"], false);

    // The bubble meant is found here; the card is the app's to show, and what it says of it is what an agent reads.
    let v = window("windowView", &main, json!({}));
    let shown = chart(&v, v["active"].as_u64().unwrap() as usize);
    charts::with(shown, |s| s.size = (1200.0, 700.0));
    command(shown, json!({"cmd": "demoEvents"}));
    let last = command(shown, json!({"cmd": "eventSpots", "last": "earnings"}));
    let day = chrono::DateTime::from_timestamp(last["time"].as_f64().unwrap() as i64, 0).unwrap().format("%Y-%m-%d").to_string();
    let r = agent("show_event_card", json!({"date": day, "type": "earnings"}));
    let spot = r["app"]["args"]["spot"].clone();
    assert_eq!((&spot["time"], &r["result"]), (&last["time"], &json!(format!("earnings {day}"))), "{r}");
    let open = || agent("get_state", json!({}))["result"]["event_card"].clone();
    window("windowPlace", &main, json!({"card": spot}));
    assert_eq!(open(), r["result"]);
    // Another one's card closing says nothing of this one.
    window("windowPlace", &main, json!({"cardClosed": {"kind": "earnings", "time": 0.0}}));
    assert_eq!(open(), r["result"]);
    window("windowPlace", &main, json!({"cardClosed": spot}));
    assert!(open().is_null());
    assert_eq!(agent("show_event_card", json!({"hide": true}))["app"]["args"], json!({"spot": null}));

    // Closing: a window is forgotten, the last one stays for the next start, with everything it had.
    assert_eq!(window("windowClose", &id3, json!({}))["last"], false);
    assert_eq!(window("windowClose", &id2, json!({}))["last"], false);
    window("windowPlace", &main, json!({"frame": [10.0, 20.0, 1200.0, 800.0]}));
    let was = window("windowView", &main, json!({}));
    assert_eq!(window("windowClose", &main, json!({}))["last"], true);
    assert!(charts::with(a, |_| ()).is_none(), "its charts went with it");
    let saved = call(&json!({"fn": "windowSaved"}));
    assert_eq!(saved["windows"], json!([{"id": main, "frame": [10.0, 20.0, 1200.0, 800.0], "tabGroup": null, "tabShown": true}]));
    let v = window("windowOpen", &main, json!({"dark": false}));
    for k in ["preset", "active", "sync", "frame", "showWatchlist", "cellIDs", "sharedInterval"] {
        assert_eq!(v[k], was[k], "{k}");
    }
    assert_eq!(symbols(&main), ["MSFT", "MSFT"]);
    let a = chart(&v, 0);
    until("the chart loads again", || loaded(a));
    charts::with(a, |s| s.render(500.0, 400.0));
    assert!((zoom(a) - zoomed).abs() < 1.0, "the zoom came back: {} for {zoomed}", zoom(a));
    window("windowClose", &main, json!({}));
    std::fs::remove_dir_all(&dir).unwrap();
}
