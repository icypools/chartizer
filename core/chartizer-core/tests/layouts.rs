use chartizer_core::layouts::*;
use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use serde_json::json;

#[test]
fn presets_and_frames() {
    let p = GridPreset::parse("2x2").unwrap();
    assert_eq!((p.count(), p.name()), (4, "2 × 2".to_string()));
    let f = p.frames(1000.0, 600.0, 4.0, &[], &[]);
    assert_eq!(f.len(), 4);
    assert_eq!(f[0], (0.0, 0.0, 498.0, 298.0));
    assert_eq!(f[3], (502.0, 302.0, 498.0, 298.0));
    let c = GridPreset::new(&[1, 2], true);
    assert_eq!(c.name(), "1 | 2");
    let f = c.frames(900.0, 600.0, 0.0, &[2.0, 1.0], &[]);
    assert_eq!(f[0], (0.0, 0.0, 600.0, 600.0));
    assert_eq!(f[2], (600.0, 300.0, 300.0, 300.0));
    assert_eq!(GridPreset::parse("1 / 2"), Some(GridPreset::new(&[1, 2], false)));
    assert_eq!(GridPreset::from_json(&p.to_json()), Some(p));
    assert_eq!(GridPreset::presets().iter().map(|(_, v)| v.len()).sum::<usize>(), 23);
}

#[test]
fn layouts_capture_apply_and_edit() {
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 1, Interval::D1));
    s.set_studies("RSI");
    s.add_compare("QQQ");
    let l = s.capture_layout("Swing", true);
    assert_eq!(l["interval"], "D");
    assert_eq!(l["percentScale"], true);
    assert_eq!(l["compares"], json!(["QQQ"]));
    assert_eq!(l["chartStyle"]["type"], "Candles");
    let mut t = Session::new(false);
    t.apply_layout(&l);
    assert_eq!((t.interval, t.symbol.as_str(), t.studies.len(), t.chart.options.percent), (Interval::D1, "SPY", 1, true));
    assert!(same_setup(&t.capture_layout("x", false), &s.capture_layout("y", false)));
    assert!(!same_setup(&Session::new(false).capture_layout("", false), &l));

    let mut f = LayoutFile::parse("");
    assert_eq!(f.current_id(), DEFAULT_LAYOUT_ID);
    assert!(f.apply(&json!({"op":"saveAs","layout": l})));
    let id = l["id"].as_str().unwrap();
    assert_eq!(f.current_id(), id);
    assert!(f.apply(&json!({"op":"rename","id": id, "name": "Swing 2"})));
    assert!(!f.apply(&json!({"op":"rename","id": id, "name": "  "})));
    let m = f.menu();
    assert_eq!(m["layouts"][1]["name"], "Swing 2");
    assert!(f.apply(&json!({"op":"select","id": DEFAULT_LAYOUT_ID})));
    let back = LayoutFile::parse(&f.to_json().to_string());
    assert_eq!(back, f);
    assert!(f.apply(&json!({"op":"delete","id": id})));
    assert!(f.layouts.is_empty());
}

#[test]
fn divider_drag_and_shares() {
    let p = GridPreset::parse("2x2").unwrap();
    let even = GridShares::even(&p);
    // The line between the rows is at y = 300 (gap 4: 298..302); between the columns at x = 500.
    assert_eq!(p.divider_at(1000.0, 600.0, 4.0, &even, 200.0, 301.0, 4.0), Some(GridDivider::Outer(1)));
    assert_eq!(p.divider_at(1000.0, 600.0, 4.0, &even, 499.0, 100.0, 4.0), Some(GridDivider::Inner(0, 1)));
    assert_eq!(p.divider_at(1000.0, 600.0, 4.0, &even, 500.0, 450.0, 4.0), Some(GridDivider::Inner(1, 1)));
    assert_eq!(p.divider_at(1000.0, 600.0, 4.0, &even, 200.0, 100.0, 4.0), None);
    assert!(!p.divider_is_vertical(GridDivider::Outer(1)) && p.divider_is_vertical(GridDivider::Inner(0, 1)));
    // The same lines as drawn, each filling its gap; in columns the first line runs the whole height.
    let lines = p.dividers(1000.0, 600.0, 4.0, &even);
    assert_eq!(lines, [(GridDivider::Inner(0, 1), [498.0, 0.0, 4.0, 298.0]), (GridDivider::Outer(1), [0.0, 298.0, 1000.0, 4.0]), (GridDivider::Inner(1, 1), [498.0, 302.0, 4.0, 298.0])]);
    let cols = GridPreset { groups: vec![1, 2], columns: true };
    let even_cols = GridShares::even(&cols);
    assert_eq!(cols.dividers(1000.0, 600.0, 4.0, &even_cols), [(GridDivider::Outer(1), [498.0, 0.0, 4.0, 600.0]), (GridDivider::Inner(1, 1), [502.0, 298.0, 498.0, 4.0])]);
    assert!(GridPreset::single().dividers(1000.0, 600.0, 4.0, &GridShares::even(&GridPreset::single())).is_empty());
    // Dragging the row line down 119.2 points (a fifth of 596) gives the rows 70% / 30%.
    let s = p.drag_divider(&even, GridDivider::Outer(1), 119.2, 1000.0, 600.0, 4.0);
    assert!((s.outer[0] - 0.7).abs() < 1e-9 && (s.outer[1] - 0.3).abs() < 1e-9);
    // Never below 8% a side.
    let s2 = p.drag_divider(&s, GridDivider::Inner(1, 1), -5000.0, 1000.0, 600.0, 4.0);
    assert!((s2.inner[1][0] - MIN_SHARE).abs() < 1e-9);
    let f = p.frames(1000.0, 600.0, 4.0, &s2.outer, &s2.inner);
    assert!((f[0].3 - 596.0 * 0.7).abs() < 1e-9);
    assert!((f[2].2 - 996.0 * MIN_SHARE).abs() < 1e-9);
    // Saved in the GridSnapshot shape and read back; double-click evens a set out again.
    let mut snap = json!({"preset": p.to_json()});
    s2.write(&mut snap);
    assert_eq!(GridShares::from_json(&p, &snap), s2);
    let mut s3 = s2.clone();
    s3.even_out(&p, GridDivider::Inner(1, 1));
    assert_eq!(s3.inner[1], vec![0.5, 0.5]);
    assert!((s3.outer[0] - 0.7).abs() < 1e-9);
    // Mismatched shares (another preset's) are even; the debug hook's text.
    let other = GridShares::from_json(&GridPreset::new(&[1, 2], false), &snap);
    assert_eq!(other.inner[0], vec![1.0]);
    assert!((other.inner[1][0] - MIN_SHARE).abs() < 1e-9 && (other.outer[1] - 0.3).abs() < 1e-9);
    assert_eq!(GridShares::from_json(&GridPreset::new(&[3], false), &snap), GridShares::even(&GridPreset::new(&[3], false)));
    let h = GridShares::parse(&p, "0.6,0.4;0.25,0.75").unwrap();
    assert_eq!((h.outer, h.inner), (vec![0.6, 0.4], vec![vec![0.25, 0.75], vec![0.5, 0.5]]));
    assert_eq!(moved(&[0.5, 0.5], 1, 0.1), vec![0.6, 0.4]);
}

#[test]
fn shared_crosshair_time() {
    let mut a = Session::new(false);
    a.interval = Interval::D1;
    a.set_bars(demo_bars(300, 1, Interval::D1));
    let mut b = Session::new(false);
    b.interval = Interval::D1;
    b.set_bars(demo_bars(300, 2, Interval::D1));
    a.render(800.0, 500.0);
    b.render(600.0, 400.0);
    assert_eq!(a.command(&json!({"cmd": "hoverTime"}))["time"], serde_json::Value::Null);
    a.chart.hover = Some((400.0, 200.0));
    let t = a.command(&json!({"cmd": "hoverTime"}))["time"].as_f64().unwrap();
    assert!(a.chart.bars.iter().any(|b| b.time == t));
    // The other chart draws a vertical line at the same time, and only when it has no crosshair of its own.
    b.chart.sync_time = Some(t);
    let x = b.chart.time_x(t, 600.0, 400.0).unwrap();
    let dashed = |ops: &[chartizer_core::chart::Op]| ops.iter().filter(|o| matches!(o, chartizer_core::chart::Op::Stroke { dash, .. } if dash == &vec![4.0, 4.0])).count();
    let with = b.render(600.0, 400.0);
    assert_eq!(dashed(&with), 1);
    assert!(x > 0.0 && x < 600.0);
    // Between bars: the last bar at or before; before the first bar: nothing.
    assert_eq!(b.chart.sync_index(t + 3600.0), b.chart.sync_index(t));
    assert_eq!(b.chart.sync_index(b.chart.bars[0].time - 1.0), None);
    b.chart.sync_time = None;
    assert_eq!(dashed(&b.render(600.0, 400.0)), 0);
}
