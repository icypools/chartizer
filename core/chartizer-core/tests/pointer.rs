//! What the mouse and the fingers do on the chart (pointer.rs), the same in every app.

use chartizer_core::model::Interval;
use chartizer_core::session::{demo_bars, Session};
use serde_json::{json, Value};

fn session() -> Session {
    let mut s = Session::new(false);
    s.set_bars(demo_bars(600, 3, Interval::D1));
    s.command(&json!({"cmd": "addStudy", "kind": "RSI"}));
    s.render(1000.0, 700.0);
    s
}

fn drag(s: &mut Session, a: (f64, f64), b: (f64, f64)) -> Value {
    s.command(&json!({"cmd": "pointerDown", "x": a.0, "y": a.1}));
    s.command(&json!({"cmd": "pointerMove", "x": b.0, "y": b.1}));
    s.command(&json!({"cmd": "pointerUp"}))
}

#[test]
fn a_drag_scrolls_and_past_a_wobble_moves_the_prices() {
    let mut s = session();
    let (o, per) = (s.chart.right_offset, s.chart.plot_rect(1000.0, 700.0).w / s.chart.visible_count);
    // Three points are still a click.
    assert_eq!(drag(&mut s, (400.0, 300.0), (402.0, 301.0))["moved"], false);
    assert_eq!(s.chart.right_offset, o);
    let r = drag(&mut s, (400.0, 300.0), (400.0 + 20.0 * per, 308.0));
    assert!((s.chart.right_offset - (o + 20.0)).abs() < 1e-9);
    assert_eq!((r["on"].as_str(), r["margin"].as_bool(), r["save"].as_bool(), s.chart.manual_range), (Some("plot"), Some(true), Some(false), None));
    let r = drag(&mut s, (400.0, 300.0), (400.0, 340.0));
    assert_eq!((r["auto"].as_bool(), r["save"].as_bool(), r["zoom"].as_bool()), (Some(false), Some(true), Some(true)));
    assert!(s.chart.manual_range.is_some());
    // A double click on the axis fits the prices again, one on the chart goes back to how it opens.
    let x = s.chart.plot_rect(1000.0, 700.0).max_x() + 5.0;
    assert_eq!(s.command(&json!({"cmd": "doubleClick", "x": x, "y": 300}))["auto"], true);
    assert!(s.chart.manual_range.is_none());
    s.command(&json!({"cmd": "wheel", "dy": 40.0, "precise": true}));
    assert!(s.chart.visible_count < 150.0);
    assert_eq!(s.command(&json!({"cmd": "doubleClick", "x": 400, "y": 300}))["on"], "plot");
    assert_eq!((s.chart.visible_count, s.chart.right_offset), (150.0, -(s.prefs.right_margin as f64)));
}

#[test]
fn an_edge_resizes_its_pane() {
    let mut s = session();
    let plot = s.chart.plot_rect(1000.0, 700.0);
    let h = s.chart.pane_heights(700.0 - s.chart.time_axis_height())[0];
    let y = 700.0 - s.chart.time_axis_height() - h;
    assert_eq!(s.command(&json!({"cmd": "cursorAt", "x": 300, "y": y}))["cursor"], "resize");
    let r = drag(&mut s, (300.0, y), (300.0, y - 50.0));
    assert_eq!((r["on"].as_str(), r["save"].as_bool()), (Some("edge"), Some(true)));
    assert_eq!(r["pane"]["height"], h + 50.0);
    assert_eq!(s.studies[0].pane_height, Some(h + 50.0));
    assert!(s.chart.plot_rect(1000.0, 700.0).h < plot.h);
}

#[test]
fn a_pinch_zooms_the_chart_or_stretches_an_axis() {
    let mut s = session();
    let n = s.chart.visible_count;
    s.command(&json!({"cmd": "pinch", "x": 400, "y": 300, "magnification": 1.5}));
    s.command(&json!({"cmd": "pinch", "x": 400, "y": 300, "magnification": 2.0}));
    assert_eq!(s.chart.visible_count, n / 2.0);
    assert_eq!(s.command(&json!({"cmd": "pinchEnd"}))["zoom"], true);
    let x = s.chart.plot_rect(1000.0, 700.0).max_x() + 5.0;
    s.command(&json!({"cmd": "pinch", "x": x, "y": 300, "magnification": 2.0}));
    assert_eq!(s.command(&json!({"cmd": "pinchEnd"}))["save"], true);
    assert!(s.chart.manual_range.is_some() && s.chart.visible_count == n / 2.0);
    s.command(&json!({"cmd": "pinch", "x": x, "y": 640, "magnification": 2.0}));
    assert_eq!(s.command(&json!({"cmd": "pinchEnd"}))["pane"]["scale"], 0.5);
}

#[test]
fn a_locked_chart_stays_put() {
    let mut s = session();
    s.command(&json!({"cmd": "lock", "on": true}));
    let was = (s.chart.visible_count, s.chart.right_offset);
    drag(&mut s, (400.0, 300.0), (500.0, 400.0));
    s.command(&json!({"cmd": "wheel", "dx": 90, "precise": true}));
    s.command(&json!({"cmd": "wheel", "dy": 3}));
    s.command(&json!({"cmd": "pinch", "x": 400, "y": 300, "magnification": 2.0}));
    s.command(&json!({"cmd": "doubleClick", "x": 400, "y": 300}));
    assert_eq!((s.chart.visible_count, s.chart.right_offset, s.chart.manual_range), (was.0, was.1, None));
}

#[test]
fn a_click_selects_a_pane_or_a_series() {
    let mut s = session();
    let key = s.command(&json!({"cmd": "click", "x": 300, "y": 640}))["series"].as_str().unwrap().to_string();
    assert!(key.starts_with("st:"));
    // A grid's other chart on the Mac selects nothing.
    assert!(s.command(&json!({"cmd": "click", "x": 300, "y": 640, "editable": false}))["series"].is_null());
    let card = json!({"kind": "earnings", "time": 1.0});
    let r = s.command(&json!({"cmd": "click", "x": 300, "y": 300, "card": card}));
    assert_eq!((r["on"].as_str(), r["closeCard"].as_bool()), (Some("card"), Some(true)));
}

/// A hand-set price scale is saved as a stretch and a shift of the fitted one, with the zoom, and comes back for the
/// prices the chart shows then.
#[test]
fn a_price_scale_is_kept_with_the_zoom() {
    let mut s = session();
    drag(&mut s, (400.0, 300.0), (400.0, 340.0));
    let range = s.chart.manual_range.unwrap();
    let zoom = s.command(&json!({"cmd": "candleWidth", "chart": "A1", "zoom": {}}))["zoom"].clone();
    assert!(zoom["A1|ps"].is_number() && zoom["A1|w"].is_number());
    let mut t = session();
    let mut saved = s.settings_json();
    saved["autoScale"] = json!(false);
    t.apply_settings(&saved);
    t.command(&json!({"cmd": "setCandleWidth", "chart": "A1", "zoom": zoom}));
    t.render(1000.0, 700.0);
    let f = t.chart.frame(t.chart.plot_rect(1000.0, 700.0)).unwrap();
    assert!((f.lo - range.0).abs() < 0.05 * (range.1 - range.0) && (f.hi - range.1).abs() < 0.05 * (range.1 - range.0), "{:?} {range:?}", (f.lo, f.hi));
    // Fitted again: nothing kept.
    t.command(&json!({"cmd": "setScale", "autoScale": true}));
    assert!(t.command(&json!({"cmd": "candleWidth", "chart": "A1", "zoom": zoom}))["zoom"].get("A1|ps").is_none());
}

/// A saved zoom outlives new bars: a save that comes between the bars and their first draw keeps the width, and so does
/// the chart when nobody hands the saved zooms over again.
#[test]
fn a_saved_zoom_survives_another_timeframe() {
    let mut s = session();
    s.command(&json!({"cmd": "setCandleWidth", "chart": "A1", "zoom": {"A1|w": 12.0}}));
    s.render(1000.0, 700.0);
    s.interval = Interval::W1;
    s.set_bars(demo_bars(500, 3, Interval::W1));
    let r = s.command(&json!({"cmd": "candleWidth", "chart": "A1", "zoom": {"A1|w": 12.0, "*|w": 12.0}}));
    assert!(r["zoom"].is_null(), "{r}");
    s.render(1000.0, 700.0);
    assert!((s.candle_width().unwrap() - 12.0).abs() < 1e-6);
}

/// A zoom an agent saves while the chart has a save of its own waiting (auto scale turned on just before) is kept and
/// shown; a pinch after it goes before it.
#[test]
fn a_waiting_save_keeps_a_zoom_set_meanwhile() {
    let mut s = session();
    s.command(&json!({"cmd": "setCandleWidth", "chart": "A1", "zoom": {}}));
    s.command(&json!({"cmd": "setScale", "autoScale": true}));
    let agent = json!({"A1|w": 12.0, "*|w": 12.0});
    assert!(s.command(&json!({"cmd": "candleWidth", "chart": "A1", "zoom": agent}))["zoom"].is_null());
    s.render(1000.0, 700.0);
    assert!((s.candle_width().unwrap() - 12.0).abs() < 1e-6);
    s.chart.zoom(2.0, 900.0);
    let mine = s.candle_width().unwrap();
    let r = s.command(&json!({"cmd": "candleWidth", "chart": "A1", "zoom": {"A1|w": 20.0, "*|w": 20.0}}));
    assert!((r["zoom"]["A1|w"].as_f64().unwrap() - mine).abs() < 0.01, "{r}");
    // Another chart's zoom is not this one's.
    assert!((s.candle_width().unwrap() - mine).abs() < 1e-6);
}
