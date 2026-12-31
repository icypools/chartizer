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
    sent(v, |text| chartizer_ffi::cz_chart_command(chart, text))
}

/// Through the C functions, whose answers tell what they changed too.
fn sent(v: Value, to: impl Fn(*const std::ffi::c_char) -> *mut std::ffi::c_char) -> Value {
    let text = std::ffi::CString::new(v.to_string()).unwrap();
    let p = to(text.as_ptr());
    let r = serde_json::from_str(unsafe { std::ffi::CStr::from_ptr(p) }.to_str().unwrap()).unwrap();
    unsafe { chartizer_ffi::cz_free(p) };
    r
}

fn agent(name: &str, args: Value) -> Value {
    chartizer_ffi::agent::control(&json!({"command": name, "args": args}))
}

/// The mouse and fingers on the two charts beside each other.
fn pointer(main: &str, charts: &[usize; 2]) {
    let size = json!({"w": 1000.0, "h": 500.0});
    let at = |phase: &str, x: f64, y: f64, more: Value| {
        let mut v = json!({"phase": phase, "x": x, "y": y, "w": 1000.0, "h": 500.0});
        v.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        window("windowPointer", main, v)
    };
    let mouse = |phase: &str, x: f64| at(phase, x, 200.0, Value::Null);
    let finger = |phase: &str, x: f64| at(phase, x, 200.0, json!({"touch": true}));
    let active = || window("windowView", main, json!({}))["active"].clone();
    let of = |k: usize| charts::with(charts[k], |s| (s.chart.hover, s.chart.right_offset, s.chart.visible_count)).unwrap();
    for k in 0..2 {
        charts::with(charts[k], |s| s.size = (498.0, 500.0));
    }
    let left = window("windowFrames", main, size.clone())["frames"][1][0].as_f64().unwrap();
    window("windowDo", main, json!({"op": "activate", "cell": 0}));

    // The crosshair is on the chart under the pointer, in its coordinates, and on none after it left.
    mouse("move", 700.0);
    assert_eq!((of(0).0, of(1).0), (None, Some((700.0 - left, 200.0))));
    mouse("move", 100.0);
    assert_eq!((of(0).0.is_some(), of(1).0), (true, None));
    mouse("leave", 0.0);
    assert_eq!((of(0).0, active()), (None, json!(0)));

    // A press makes its chart the active one and a drag moves it, also over the other chart.
    let was = of(1).1;
    mouse("down", 800.0);
    assert_eq!(active(), json!(1));
    assert_eq!(mouse("move", 802.0)["moved"], true);
    mouse("move", 300.0);
    mouse("up", 300.0);
    assert_ne!(of(1).1, was);
    assert!(charts::with(charts[1], |s| s.chart.selected_series.clone()).unwrap().is_none(), "a drag is no click");
    let r = at("wheel", 100.0, 200.0, json!({"dx": 0.0, "dy": 3.0, "precise": false}));
    assert_eq!((r["moved"].clone(), active()), (json!(true), json!(0)));

    // A finger held still shows the crosshair, moves it, and leaves it there until a tap; one that moved first pans.
    assert_eq!(finger("down", 100.0)["hold"], 400);
    assert_eq!(finger("move", 101.0)["moved"], false);
    assert_eq!((finger("hold", 101.0)["held"].clone(), of(0).0), (json!(true), Some((101.0, 200.0))));
    let was = of(0).1;
    finger("move", 160.0);
    finger("up", 160.0);
    assert_eq!((of(0).0, of(0).1), (Some((160.0, 200.0)), was));
    finger("tap", 200.0);
    assert_eq!(of(0).0, None);
    // A tap that is told while the next drag is under way doesn't end it.
    finger("down", 100.0);
    finger("move", 200.0);
    let was = of(0).1;
    finger("tap", 800.0);
    finger("move", 260.0);
    assert_ne!(of(0).1, was);
    assert_eq!(finger("hold", 260.0)["held"], false);
    finger("up", 260.0);
    finger("tap", 100.0);

    // Two fingers zoom from where they began, and the one that stays goes on without a jump.
    let was = of(0);
    finger("down", 200.0);
    let two = |a: f64, b: f64| at("pinch", a, 200.0, json!({"touch": true, "fingers": [[a, 200.0], [b, 200.0]]}));
    two(200.0, 300.0);
    assert_eq!((of(0).1, of(0).2), (was.1, was.2));
    two(150.0, 350.0);
    assert!((of(0).2 - was.2 / 2.0).abs() < 1.0, "{} of {}", of(0).2, was.2);
    let offset = of(0).1;
    at("pinchEnd", 150.0, 200.0, json!({"touch": true}));
    finger("move", 350.0);
    assert!((of(0).1 - offset).abs() < 1e-9);
    finger("up", 350.0);

    // The menu is of the chart under the click; what it does is run by its id, and pages are the app's.
    let menu = |v: Value| window("windowMenu", main, v)["items"].as_array().cloned().unwrap_or_default();
    let ids = |m: &[Value]| m.iter().filter_map(|i| i["id"].as_str().map(String::from)).collect::<Vec<_>>();
    let run = |id: &str| window("windowRun", main, json!({"id": id}));
    let m = menu(json!({"menu": "chart", "x": 800.0, "y": 200.0, "w": 1000.0, "h": 500.0, "platform": "linux"}));
    assert_eq!(active(), json!(1));
    assert!(ids(&m).contains(&"resetView".into()) && !ids(&m).contains(&"undo".into()));
    let m = menu(json!({"menu": "main", "platform": "linux"}));
    assert!(m.iter().any(|i| i["id"] == "newTab"), "{m:?}");
    // What a narrow toolbar has no button for.
    let m = menu(json!({"menu": "more"}));
    let grids = m[0]["items"].as_array().unwrap();
    assert!(ids(grids).contains(&"grid:columns:1,2".into()) && grids.iter().filter(|g| g["checked"] == true).count() == 1, "{m:?}");
    let shown = || window("windowView", main, json!({}))["showWatchlist"].clone();
    let was = shown();
    run("watchlist");
    assert_ne!(shown(), was);
    run("watchlist");
    assert_eq!(shown(), was);
    assert_eq!(menu(json!({"menu": "layouts", "platform": "windows"})).last().unwrap()["id"], "shortcuts");
    // A phone's menu offers charts side by side once the window has room for the list beside the chart.
    let grids = |w: f64, h: f64| {
        window("screenLayout", main, json!({"width": w, "height": h}));
        let m = menu(json!({"menu": "phone", "platform": "android"}));
        m.iter().find(|i| i["id"] == "charts").unwrap()["items"].as_array().unwrap().iter().filter(|i| i["id"].as_str().is_some_and(|s| s.starts_with("grid:"))).count()
    };
    let (narrow, wide) = (grids(402.0, 874.0), grids(820.0, 1180.0));
    assert!(narrow > 0 && narrow < wide, "{narrow} {wide}");
    let m = menu(json!({"menu": "phone", "platform": "android"}));
    let arrange = m.iter().find(|i| i["id"] == "arrange").unwrap();
    assert!(arrange["items"].is_null() && ids(&m).contains(&"undo".into()), "{m:?}");
    assert_eq!((run("arrange"), run("style"), run("studies")), (json!({"open": "arrange"}), json!({"open": "style"}), json!({"open": "studies"})));
    // A panel the chart's symbol has no use for stays closed.
    assert_eq!((run("options"), run("curve")), (json!({"open": "options"}), json!({})));
    // A list's "New Portfolio…" opens the page on a new one, once.
    assert_eq!(window("listRun", main, json!({"id": "newPortfolio"})), json!({"panel": "portfolio"}));
    let page = |op: &str| window("portfolioDo", main, json!({"desk": main, "op": op}));
    assert_eq!((page("open")["editing"].clone(), page("open")["editing"].clone()), (json!(true), Value::Null));
    page("close");
    let hides = |m: &[Value]| m.iter().find(|i| i["id"] == "toggleHidden").unwrap()["label"].clone();
    assert_eq!(hides(&menu(json!({"menu": "legend", "key": "volume"}))), "Hide");
    window("windowRun", main, json!({"id": "toggleHidden", "key": "volume"}));
    assert_eq!(hides(&menu(json!({"menu": "legend", "key": "volume"}))), "Show");
    window("windowRun", main, json!({"id": "toggleHidden", "key": "volume"}));
    // A legend line's "settings" are its own, the window's the app's.
    assert_eq!(window("windowRun", main, json!({"id": "settings", "key": "ma:x"})), json!({"open": "ma"}));
    assert_eq!(run("settings"), json!({"open": "settings"}));
    assert!(run("saveAs")["ask"].is_object());
    window("windowDo", main, json!({"op": "activate", "cell": 0}));
}

/// What the core keeps once it is told (the drawing tools' place, the screen's shape), and the steps an id alone runs.
fn kept(main: &str, charts: &[usize; 2]) {
    let tools = |tools: Value| window("windowFrames", main, json!({"w": 1000.0, "h": 500.0, "tools": tools}));
    let inset = |k: usize| command(charts[k], json!({"cmd": "legendInset", "base": 12.0, "top": 200.0, "height": 20.0}))["left"].as_f64().unwrap();
    tools(json!({"x": 8.0, "y": 150.0, "w": 40.0, "h": 200.0}));
    assert!(inset(0) >= 48.0 && inset(1) == 12.0, "{} {}", inset(0), inset(1));
    tools(Value::Null);
    assert_eq!((inset(0), inset(1)), (12.0, 12.0));

    let run = |id: &str| window("windowRun", main, json!({"id": id}));
    let pref = |k: &str| chartizer_core::docs::pref(k);
    for (id, key) in [("foldLegend", "chart.legendFolded"), ("foldTools", "draw.railCollapsed"), ("showLocalTime", "chart.showLocalTime")] {
        let was = pref(key) == true;
        let r = sent(json!({"fn": "windowRun", "window": main, "id": id}), |text| chartizer_ffi::cz_call(text));
        assert!(r["turned"].as_array().unwrap().contains(&json!("prefs")), "{id}: {r}");
        assert_eq!(pref(key) == true, !was, "{id}");
        run(id);
        assert_eq!(pref(key) == true, was, "{id}");
    }
    run("timeZone:Asia/Tokyo");
    assert_eq!(pref("chart.timeZone"), "Asia/Tokyo");
    run("timeZone:exchange");
    assert_eq!((run("settings:sync")["open"].clone(), pref("settings.section")), (json!("settings"), json!("sync")));
    // A page asked for without a symbol is of the active chart's.
    let symbol = window("windowView", main, json!({}))["charts"][0]["symbol"].clone();
    window("windowDo", main, json!({"op": "activate", "cell": 0}));
    let v = window("optionsDo", main, json!({"desk": main, "op": "open"}));
    assert_eq!(v["symbol"], symbol, "{v}");
    window("optionsDo", main, json!({"desk": main, "op": "close"}));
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
    unsafe { chartizer_ffi::cz_drawlist_free(list) };
    assert!(chartizer_ffi::cz_chart_draw(9_999, 800.0, 500.0).is_null());
    // The key held turns the magnet the other way, without changing the setting.
    let key = |on: bool| call(&json!({"fn": "windowPointer", "window": main, "phase": "key", "snap": on}));
    assert_eq!((key(true), key(true)), (json!({"moved": true}), json!({"moved": false})));
    let d = command(a, json!({"cmd": "drawState"}));
    assert_eq!((&d["magnet"], &d["snaps"]), (&json!(false), &json!(true)));
    assert!(d["magnetTip"].as_str().unwrap().contains(if cfg!(target_vendor = "apple") { "(hold ⌘)" } else { "(hold Ctrl)" }), "{d}");
    call(&json!({"fn": "windowPointer", "window": main, "phase": "move", "x": 5, "y": 5, "w": 800, "h": 500, "snap": false}));
    assert_eq!(command(a, json!({"cmd": "drawState"}))["snaps"], false);
    assert_eq!((key(true), key(false)["moved"].clone()), (json!({"moved": true, "chart": 0}), json!(true)));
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
    assert_eq!(call(&json!({"fn": "windowRun", "window": main, "id": "undo"}))["window"], json!(main));
    assert_eq!(window("windowView", &main, json!({}))["charts"][0]["symbol"], "SPY");
    assert_eq!(call(&json!({"fn": "windowRun", "window": main, "id": "redo"}))["window"], json!(main));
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
    assert_eq!(at("move", 500.0)["cursor"], "columns");
    assert_eq!((&at("move", 800.0)["cursor"], &at("move", 800.0)["chart"]), (&Value::Null, &json!(1)));
    at("down", 500.0);
    assert_eq!(at("move", 600.0)["cursor"], "columns");
    at("up", 600.0);
    assert!((width() - even - 100.0).abs() < 1.0, "{} after {even}", width());
    at("double", 600.0);
    assert!((width() - even).abs() < 1.0);
    let near = |touch: bool| window("windowPointer", &main, json!({"phase": "move", "x": 510.0, "y": 250.0, "w": 1000.0, "h": 500.0, "touch": touch}))["cursor"] == "columns";
    assert_eq!((near(false), near(true)), (false, true), "a finger holds the line from farther away");

    pointer(&main, &[a, b]);
    kept(&main, &[a, b]);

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
    let w2 = call(&json!({"fn": "windowOpen", "from": main}));
    let id2 = w2["id"].as_str().unwrap().to_string();
    assert_eq!((w2["charts"].as_array().unwrap().len(), &w2["number"], &w2["count"]), (1, &json!(2), &json!(2)));
    assert_eq!(symbols(&id2), ["MSFT"]);
    let t = call(&json!({"fn": "windowOpen", "from": id2, "tab": true}));
    let id3 = t["id"].as_str().unwrap().to_string();
    assert!(t["tabGroup"].is_string() && t["tabGroup"] == window("windowView", &id2, json!({}))["tabGroup"]);
    assert_eq!(window("windowView", &id2, json!({}))["tabShown"], false);
    // Both are in the file as one window's tabs, without waiting for another change to either.
    let saved_group = |id: &str| file("grid.json")["windows"].as_array().unwrap().iter().find(|w| w["id"] == id).unwrap()["tabGroup"].clone();
    assert!(saved_group(&id2) == t["tabGroup"] && saved_group(&id3) == t["tabGroup"]);
    // Dragged out of its group, and back into one.
    let group = |id: &str| window("windowView", id, json!({}))["tabGroup"].clone();
    window("windowPlace", &id2, json!({"tabs": [id2]}));
    window("windowPlace", &id3, json!({"tabs": [id3]}));
    assert_eq!((group(&id2), group(&id3)), (Value::Null, Value::Null));
    until("both are saved as windows", || saved_group(&id2).is_null() && saved_group(&id3).is_null());
    window("windowPlace", &id3, json!({"tabs": [id2, id3], "tabShown": true}));
    assert!(group(&id2).is_string() && group(&id2) == group(&id3));
    until("and as tabs again", || saved_group(&id2).is_string() && saved_group(&id2) == saved_group(&id3));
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
    assert_eq!(width(json!({"fn": "watchlistWidth", "total": 800.0, "to": 0.0, "platform": "mac"})), 210.0);
    assert_eq!(width(json!({"fn": "watchlistWidth", "total": 800.0, "platform": "windows"})), 280.0, "room for the change in larger text");
    // The strategy's beside the option chain, too.
    assert_eq!(width(json!({"fn": "strategyWidth", "total": 1200.0})), 430.0);
    assert_eq!(width(json!({"fn": "strategyWidth", "total": 1200.0, "to": 900.0})), 760.0);
    assert_eq!(width(json!({"fn": "strategyWidth", "total": 1200.0, "to": null})), 430.0);
    let news = call(&json!({"fn": "wait", "ms": 2000}));
    assert_eq!(news["open"]["windows"].as_array().map(Vec::len), Some(3), "{news}");

    // The app is told when its light or dark look changes.
    let looks = || (0..20).any(|_| call(&json!({"fn": "wait", "ms": 50}))["pages"].as_array().is_some_and(|p| p.contains(&json!("theme"))));
    looks();
    assert_eq!(agent("set_appearance", json!({"mode": "dark", "dark_theme": "midnight"}))["ok"], true);
    assert!(looks() && call(&json!({"fn": "themeNow"}))["dark"] == true);
    assert_eq!(agent("undo", json!({}))["ok"], true);
    assert!(looks() && call(&json!({"fn": "themeNow"}))["dark"] == false);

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
    assert_eq!((&r["ok"], &r["app"]), (&json!(true), &json!({"do": "open", "page": "settings", "window": main})), "{r}");
    assert_eq!(agent("no_such_tool", json!({}))["ok"], false);

    // An event's card is the window's: what an agent opens is what its view and an agent read, until it is closed.
    let v = window("windowView", &main, json!({}));
    let shown = chart(&v, v["active"].as_u64().unwrap() as usize);
    charts::with(shown, |s| s.size = (1200.0, 700.0));
    command(shown, json!({"cmd": "demoEvents"}));
    let last = command(shown, json!({"cmd": "eventSpots", "last": "earnings"}));
    let day = chrono::DateTime::from_timestamp(last["time"].as_f64().unwrap() as i64, 0).unwrap().format("%Y-%m-%d").to_string();
    let r = agent("show_event_card", json!({"date": day, "type": "earnings"}));
    assert_eq!((&r["ok"], &r["result"]), (&json!(true), &json!(format!("earnings {day}"))), "{r}");
    let open = || agent("get_state", json!({}))["result"]["event_card"].clone();
    let card = |id: &str| window("windowView", id, json!({}))["card"].clone();
    assert_eq!((open(), card(&main)), (r["result"].clone(), json!({"kind": "earnings", "time": last["time"]})));
    assert_eq!(call(&json!({"fn": "eventCard", "window": main}))["at"], json!([last["x"], last["y"]]));
    // Another one's card closing says nothing of this one.
    window("windowPlace", &main, json!({"cardClosed": {"kind": "earnings", "time": 0.0}}));
    assert_eq!(open(), r["result"]);
    window("windowPlace", &main, json!({"cardClosed": card(&main)}));
    assert!(open().is_null() && call(&json!({"fn": "eventCard", "window": main})).is_null());
    assert_eq!(agent("show_event_card", json!({"hide": true}))["result"], "closed");
    // A click on the bubble opens it, one on the paper closes it.
    let at = |phase: &str, x: &Value, y: &Value| window("windowPointer", &main, json!({"phase": phase, "cell": v["active"], "x": x, "y": y, "w": 1200.0, "h": 700.0}));
    at("tap", &last["x"], &last["y"]);
    assert_eq!(card(&main)["time"], last["time"]);
    at("tap", &json!(300.0), &json!(200.0));
    assert!(card(&main).is_null());
    // The crosshair is at the mouse, and stays there through all an app asks to draw the chart; the chart is drawn for it.
    let shown = chart(&v, v["active"].as_u64().unwrap() as usize);
    let spot = || charts::with(shown, |s| s.chart.hover).unwrap();
    assert_eq!(at("move", &json!(300.0), &json!(200.0))["moved"], true);
    for cmd in ["parts", "legendRows", "legendInset", "legendLines", "keepouts", "drawState", "selection", "cursorAt", "spoken", "eventSpots"] {
        command(shown, json!({"cmd": cmd, "size": [1200.0, 700.0], "w": 1200.0, "h": 700.0, "x": 1.0, "y": 1.0, "boxes": []}));
        assert_eq!(spot(), Some((300.0, 200.0)), "{cmd}");
    }
    assert_eq!((at("leave", &json!(0.0), &json!(0.0))["moved"].clone(), spot()), (json!(true), None));

    // Closing: a window is forgotten, the last one stays for the next start, with everything it had.
    assert_eq!(window("windowClose", &id3, json!({}))["last"], false);
    assert_eq!(window("windowClose", &id2, json!({}))["last"], false);
    // An app that comes to show it only now makes no window, and none is opened anew.
    assert!(window("windowOpen", &id2, json!({})).is_null());
    assert_eq!(call(&json!({"fn": "windowSaved"}))["windows"].as_array().unwrap().len(), 1);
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
