use chartizer_core::chart::{Op, Seg};
use chartizer_core::drawings::{DrawingTool, SWIFT_EPOCH};
use chartizer_core::model::Interval;
use chartizer_core::session::{demo_bars, Session};
use serde_json::json;

/// The drawings on the chart, as they are saved.
fn drawings(s: &mut Session) -> serde_json::Value {
    s.command(&json!({"cmd":"drawState"}));
    json!(s.chart.drawings.iter().map(|d| d.to_json()).collect::<Vec<_>>())
}

fn session() -> Session {
    let mut s = Session::new(false);
    s.symbol = "SPY".into();
    s.set_bars(demo_bars(300, 3, Interval::D1));
    s.render(1000.0, 700.0);
    s
}

fn finite(ops: &[Op]) -> bool {
    format!("{ops:?}").find("NaN").is_none() && format!("{ops:?}").find("inf").is_none()
}

#[test]
fn place_select_drag_delete() {
    let mut s = session();
    let n0 = s.render(1000.0, 700.0).len();
    s.command(&json!({"cmd":"setTool","tool":"Trend line"}));
    s.command(&json!({"cmd":"click","x":300,"y":300}));
    assert_eq!(s.chart.pending.len(), 1);
    s.command(&json!({"cmd":"click","x":600,"y":200}));
    let id = s.chart.selected.clone();
    assert_eq!(id.as_deref(), drawings(&mut s)[0]["id"].as_str());
    assert!(s.render(1000.0, 700.0).len() > n0);
    assert_eq!(s.command(&json!({"cmd":"drawState"}))["tool"], serde_json::Value::Null);
    // Deselect by tapping empty space, select by tapping the line's middle.
    s.command(&json!({"cmd":"click","x":900,"y":600}));
    assert_eq!(s.chart.selected, None);
    s.command(&json!({"cmd":"click","x":450,"y":250}));
    assert_eq!(s.chart.selected, id);
    // Drag the second handle.
    let before = drawings(&mut s)[0]["b"]["price"].as_f64().unwrap();
    assert_eq!(s.command(&json!({"cmd":"pointerDown","x":600,"y":200}))["on"], "drawing");
    s.command(&json!({"cmd":"pointerMove","x":600,"y":120}));
    s.command(&json!({"cmd":"pointerUp"}));
    let after = drawings(&mut s)[0]["b"]["price"].as_f64().unwrap();
    assert!(after > before);
    // Body drag moves both points by the same price.
    let d0 = drawings(&mut s)[0].clone();
    assert_eq!(s.command(&json!({"cmd":"pointerDown","x":450,"y":210}))["on"], "drawing");
    s.command(&json!({"cmd":"pointerMove","x":450,"y":310}));
    s.command(&json!({"cmd":"pointerUp"}));
    let d1 = drawings(&mut s)[0].clone();
    let da = d1["a"]["price"].as_f64().unwrap() - d0["a"]["price"].as_f64().unwrap();
    let db = d1["b"]["price"].as_f64().unwrap() - d0["b"]["price"].as_f64().unwrap();
    assert!(da < 0.0 && (da - db).abs() < 1e-9);
    // Not on the drawing: the chart moves.
    assert_eq!(s.command(&json!({"cmd":"pointerDown","x":900,"y":650}))["on"], "plot");
    s.command(&json!({"cmd":"setDrawingColor","color":"#FF9800"}));
    assert_eq!(drawings(&mut s)[0]["colorHex"], "#FF9800");
    s.command(&json!({"cmd":"deleteSelected"}));
    assert_eq!(drawings(&mut s), json!([]));
}

/// Lock chart in place: no tool, no drag of a drawing or the price axis; saved with the chart's settings.
#[test]
fn a_locked_chart_refuses_the_gestures() {
    let mut s = session();
    s.command(&json!({"cmd":"setTool","tool":"Horizontal line"}));
    assert_eq!(s.command(&json!({"cmd":"lock","on":true})), json!({"locked": true}));
    let ds = s.command(&json!({"cmd":"drawState"}));
    assert_eq!((ds["locked"].clone(), ds["tool"].clone()), (json!(true), json!(null)));
    assert_eq!(s.command(&json!({"cmd":"setTool","tool":"Horizontal line"}))["tool"], json!(null));
    let x = s.size.0 - 20.0;
    assert_eq!(s.command(&json!({"cmd":"pointerDown","x":x,"y":300}))["on"], "none");
    assert_eq!(s.settings_json()["locked"], true);
    let mut other = session();
    other.apply_settings(&s.settings_json());
    assert!(other.locked);
    s.command(&json!({"cmd":"lock","on":false}));
    assert_eq!(s.command(&json!({"cmd":"setTool","tool":"Horizontal line"}))["tool"], "Horizontal line");
    assert_eq!(s.command(&json!({"cmd":"pointerDown","x":x,"y":300}))["on"], "none", "a picked tool places points");
    s.command(&json!({"cmd":"setTool","tool":null}));
    assert_eq!(s.command(&json!({"cmd":"pointerDown","x":x,"y":300}))["on"], "scale");
}

#[test]
fn magnet_snaps_to_ohlc() {
    let mut s = session();
    s.command(&json!({"cmd":"magnet","on":true}));
    s.command(&json!({"cmd":"setTool","tool":"Horizontal line"}));
    s.command(&json!({"cmd":"click","x":500,"y":333}));
    let d = &drawings(&mut s)[0];
    let (t, p) = (d["a"]["time"].as_f64().unwrap() + SWIFT_EPOCH, d["a"]["price"].as_f64().unwrap());
    let b = s.chart.bars.iter().find(|b| b.time == t).expect("snapped to a bar's time");
    assert!([b.open, b.high, b.low, b.close].contains(&p));
}

/// The crosshair's price line and dot are where a click would put the point, for each price of the bar as the pointer
/// goes down it; with the magnet off, at the pointer.
#[test]
fn the_crosshair_shows_where_the_magnet_snaps() {
    let mut s = session();
    let (w, h) = s.size;
    let f = s.chart.frame(s.chart.plot_rect(w, h)).unwrap();
    let dots = |s: &mut Session| {
        let of = |o: &Op| match o {
            Op::Fill { path, .. } => match path[..] {
                [Seg::Ellipse(r)] if (r.w, r.h) == (6.0, 6.0) => Some((r.x + 3.0, r.y + 3.0)),
                _ => None,
            },
            _ => None,
        };
        s.render(w, h).iter().filter_map(of).collect::<Vec<_>>()
    };
    let i = f.index(500.0) as usize;
    let b = s.chart.bars[i];
    s.chart.hover = Some((500.0, f.y(b.high, None) - 4.0));
    let without = dots(&mut s);
    assert!(s.hold_magnet(true));
    for p in [b.high, b.open.max(b.close), b.open.min(b.close), b.low] {
        let y = f.y(p, None);
        s.chart.hover = Some((500.0, y));
        assert_eq!(s.chart.chart_point(500.0, y, &f).price, p);
        let now = dots(&mut s);
        assert_eq!((now.len(), now.last()), (without.len() + 1, Some(&(f.x(i as f64), y))));
        let line = |o: &Op| matches!(o, Op::Stroke { path, .. } if matches!(path[..], [Seg::Move(_, a), Seg::Line(_, b), Seg::Move(..), Seg::Line(..)] if a == y && b == y));
        assert!(s.render(w, h).iter().any(line), "the line at {p}");
    }
    s.hold_magnet(false);
    assert_eq!(dots(&mut s).len(), without.len());
}

#[test]
fn every_tool_renders_and_saves_per_symbol() {
    let mut s = session();
    for (k, t) in DrawingTool::ALL.iter().enumerate() {
        s.command(&json!({"cmd":"setTool","tool":t.name()}));
        for i in 0..t.clicks() {
            s.command(&json!({"cmd":"click","x":200 + 60 * i + 5 * k,"y":220 + 40 * i}));
        }
        // A preview with the pointer over the plot, mid-placement.
        s.command(&json!({"cmd":"setTool","tool":t.name()}));
        if t.clicks() > 1 {
            s.command(&json!({"cmd":"click","x":250,"y":300}));
        }
        s.chart.hover = Some((520.0, 260.0));
        assert!(finite(&s.render(1000.0, 700.0)), "{}", t.name());
        s.command(&json!({"cmd":"setTool","tool":null}));
    }
    assert_eq!(drawings(&mut s).as_array().unwrap().len(), 11);
    for touch in [false, true] {
        s.chart.hover = None;
        assert!(finite(&s.render(400.0, 300.0)), "touch {touch}");
    }
    // Another symbol has its own (none); switching back restores them; settings carry them in Swift's shape.
    s.symbol = "AAPL".into();
    s.set_bars(demo_bars(200, 5, Interval::D1));
    assert_eq!(drawings(&mut s).as_array().unwrap().len(), 0);
    let saved = s.settings_json();
    assert_eq!(saved["drawings"]["SPY"].as_array().unwrap().len(), 11);
    assert!(saved["drawings"]["SPY"][0]["a"]["time"].as_f64().unwrap() < 1e9, "seconds since 2001");
    let mut t = Session::new(false);
    t.apply_settings(&saved);
    t.symbol = "SPY".into();
    t.set_bars(demo_bars(300, 3, Interval::D1));
    assert_eq!(drawings(&mut t), s.settings_json()["drawings"]["SPY"]);
}

#[test]
fn tool_icons_are_path_data() {
    let mut s = Session::new(false);
    let tools = s.command(&json!({"cmd":"tools"}));
    assert_eq!(tools.as_array().unwrap().len(), 11);
    for t in tools.as_array().unwrap() {
        let p = t["icon"].as_str().unwrap();
        assert!(p.starts_with('M') && p.ends_with('Z') && !p.contains("NaN"), "{p}");
    }
    assert!(s.command(&json!({"cmd":"icons"}))["magnet"].as_str().unwrap().starts_with('M'));
}

/// Validation 2026-12-16 (Windows drawings.png): a Fib retracement near the chart's left edge had its level labels
/// under the drawing tools' strip. Labels that would reach into the strip go just inside the levels instead.
#[test]
fn fib_labels_clear_the_drawing_strip() {
    use chartizer_core::chart::Anchor;
    use chartizer_core::chart::LEFT_STRIP;
    let labels = |s: &mut Session| -> Vec<(f64, Anchor)> {
        s.render(1000.0, 700.0)
            .iter()
            .filter_map(|o| match o {
                Op::Text { text, x, anchor, .. } if text.starts_with("0.618 (") || text.starts_with("1 (") => Some((*x, *anchor)),
                _ => None,
            })
            .collect()
    };
    for (x0, inside) in [(40.0, true), (90.0, true), (500.0, false)] {
        let mut s = session();
        s.command(&json!({"cmd":"setTool","tool":"Fib retracement"}));
        s.command(&json!({"cmd":"click","x":x0,"y":200}));
        s.command(&json!({"cmd":"click","x":x0 + 200.0,"y":300}));
        let l = labels(&mut s);
        assert_eq!(l.len(), 2, "{x0}: {l:?}");
        for (x, a) in l {
            if inside {
                assert_eq!(a, Anchor::Leading, "{x0}");
                assert!(x > x0 && x >= LEFT_STRIP, "{x0}: {x}");
            } else {
                assert_eq!(a, Anchor::Trailing, "{x0}");
                assert!(x < x0);
            }
        }
    }
}
