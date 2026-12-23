//! The draw list for every chart type and scale mode: no NaN or infinite coordinates, text where expected.
use chartizer_core::chart::{Chart, ChartOptions, Op, Pane, Seg};
use chartizer_core::indicators::{Study, StudyKind};
use chartizer_core::theme::{self, ChartType};
use chartizer_core::Bar;

fn bars(n: usize) -> Vec<Bar> {
    (0..n)
        .map(|i| {
            let c = 100.0 + (i as f64 * 0.3).sin() * 10.0 + i as f64 * 0.05;
            Bar { time: 1_700_000_000.0 + i as f64 * 3600.0, open: c - 0.5, high: c + 1.0, low: c - 1.2, close: c + (i % 3) as f64 * 0.4 - 0.4, volume: (i % 7) as f64 * 1000.0 }
        })
        .collect()
}

fn finite(ops: &[Op]) -> bool {
    let seg_ok = |s: &Seg| match s {
        Seg::Move(x, y) | Seg::Line(x, y) => x.is_finite() && y.is_finite(),
        Seg::Rect(r) | Seg::Ellipse(r) => r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite(),
        Seg::RoundRect(r, k) => r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite() && k.is_finite(),
        Seg::Close => true,
    };
    ops.iter().all(|o| match o {
        Op::Fill { path, .. } | Op::Stroke { path, .. } | Op::Gradient { path, .. } => path.iter().all(seg_ok),
        Op::Text { x, y, .. } => x.is_finite() && y.is_finite(),
        _ => true,
    })
}

#[test]
fn every_type_and_mode_renders() {
    for th in theme::builtin() {
        for t in ChartType::ALL {
            for (log, percent, inverted) in [(false, false, false), (true, false, false), (false, true, false), (true, true, true)] {
                let mut ch = Chart::new(th.clone());
                ch.bars = bars(300);
                ch.interval = chartizer_core::Interval::H1;
                ch.style.kind = t;
                ch.options = ChartOptions { log, percent, inverted, auto_scale: true };
                let st = Study::new(StudyKind::Macd);
                ch.panes.push(Pane { out: st.compute(&ch.bars, true), color: st.color.clone(), height: Some(100.0), scale: 1.0, precision: None, level_fill: None });
                ch.overlays.push(Study::new(StudyKind::Bb).compute(&ch.bars, true));
                ch.hover = Some((300.0, 200.0));
                let ops = ch.render(900.0, 600.0);
                assert!(finite(&ops), "{} {:?} log {log} pct {percent}", th.id, t);
                let texts = ops.iter().filter(|o| matches!(o, Op::Text { .. })).count();
                assert!(texts >= 6, "{} {:?}: only {texts} labels", th.id, t);
            }
        }
    }
}

#[test]
fn empty_and_tiny_charts() {
    let mut ch = Chart::new(theme::named("paper").clone());
    assert_eq!(ch.render(500.0, 300.0).len(), 1); // background only
    ch.bars = bars(1);
    assert!(finite(&ch.render(500.0, 300.0)));
    ch.bars = bars(3);
    assert!(finite(&ch.render(20.0, 20.0)));
    ch.bars[1].low = -5.0; // log of a negative price
    ch.options.log = true;
    assert!(finite(&ch.render(500.0, 300.0)));
}

#[test]
fn pan_and_zoom_stay_in_range() {
    let mut ch = Chart::new(theme::named("paper").clone());
    ch.bars = bars(500);
    ch.zoom(100.0, 800.0);
    assert!(ch.visible_count <= 800.0);
    ch.zoom(0.0001, 800.0);
    assert!(ch.visible_count >= 5.0);
    let pan = |dx| chartizer_core::viewport::scroll_pan(ch.right_offset, dx, 800.0, ch.visible_count, 500);
    assert!(pan(1e9) <= 495.0);
    assert!(pan(-1e9) >= -ch.visible_count * 0.8 - 1e-9);
}

#[test]
fn watchlist_file_round_trip() {
    use chartizer_core::watchlist::*;
    // As the Swift app writes it.
    let swift = r####"{
      "version" : 1,
      "watchlists" : [ { "id" : "6F9619FF-8B86-4011-B42D-00C04FC964FF", "name" : "Main", "symbols" : [ "###STOCKS", "AAPL" ] } ],
      "selectedListID" : "6F9619FF-8B86-4011-B42D-00C04FC964FF"
    }"####;
    let f = WatchlistFile::parse(swift).unwrap();
    assert_eq!(f.watchlists[0].symbols[0], "###STOCKS");
    assert_eq!(section(&f.watchlists[0].symbols[0]), Some("STOCKS"));
    // Written back as it was read, as the current version (2: GOLD and CORN are tickers, watchlist.rs).
    let back: serde_json::Value = serde_json::from_str(&f.to_json()).unwrap();
    let mut want = serde_json::from_str::<serde_json::Value>(swift).unwrap();
    want["version"] = serde_json::json!(2);
    assert_eq!(back, want);
    assert!(WatchlistFile::parse(r#"{"watchlists": []}"#).is_none());
    let id = uuid_from([0xAB; 16]);
    assert_eq!(id.len(), 36);
    assert_eq!(&id[14..15], "4");
    assert_eq!(defaults(id).first().unwrap().symbols.len(), 23);
}

#[test]
fn session_and_ops_json() {
    use chartizer_core::session::*;
    let mut s = Session::new(false);
    s.set_bars(demo_bars(400, 7, chartizer_core::Interval::D1));
    s.set_studies("BB, rsi,MACD,nope");
    assert_eq!(s.studies.len(), 3);
    assert_eq!((s.chart.overlays.len(), s.chart.panes.len(), s.chart.averages.len()), (1, 2, 0));
    s.toggle_study(StudyKind::Rsi, false);
    assert_eq!(s.chart.panes.len(), 1);
    assert!(s.legend().starts_with("SPY · W    O "));
    let ops = s.render(900.0, 600.0);
    let v: serde_json::Value = serde_json::from_str(&ops_json(&ops)).unwrap();
    assert_eq!(v.as_array().unwrap().len(), ops.len());
    assert!(v.as_array().unwrap().iter().any(|o| o["k"] == "t"));
}

/// The price chart draws its layers in the visual order (crate::layers): shipped order when none is set, the given
/// order otherwise; keys not on the chart are skipped.
#[test]
fn layers_follow_the_visual_order() {
    let mut ch = Chart::new(theme::builtin()[0].clone());
    ch.bars = bars(120);
    ch.interval = chartizer_core::Interval::H1;
    ch.overlays.push(Study::new(StudyKind::Bb).compute(&ch.bars, true));
    ch.overlay_keys.push("st:bb".into());
    let shipped = ch.render(900.0, 600.0);
    ch.layers = ["volume", "price", "ma", "st:bb", "drawings"].map(String::from).to_vec();
    assert_eq!(ch.render(900.0, 600.0), shipped, "the shipped order spelled out");
    // Volume is two fills (rising and falling bars), first inside the plot's clip.
    let n = 2;
    let clip = shipped.iter().position(|o| matches!(o, Op::Clip(_))).unwrap();
    let volume = &shipped[clip + 1..clip + 1 + n];
    // Volume to the front: its ops come last, just before the last-price line and the unclip.
    ch.layers = ["price", "st:bb", "drawings", "gone", "volume"].map(String::from).to_vec();
    let moved = ch.render(900.0, 600.0);
    assert_eq!(moved.len(), shipped.len());
    let unclip = moved.iter().position(|o| matches!(o, Op::Unclip)).unwrap();
    assert_eq!(&moved[unclip - 1 - n..unclip - 1], volume);
    assert_ne!(moved, shipped);
}

#[test]
fn draw_list_numbers_print_as_rust_prints_them() {
    // json_num skips the float formatter: it must print what `format!("{}", rounded)` prints, for every size.
    let reference = |v: f64| if v.is_finite() { format!("{}", (v * 100.0).round() / 100.0) } else { "0".into() };
    let mut vals = vec![0.0, -0.0, -0.001, 0.004, 0.005, -0.005, 0.015, 1.0, -1.0, 0.1, 0.07, 12.345, 99.995, 1e10, 1e11 - 0.005, 1e11, -1e11,
                        1e12, 3.3e13, 1e20, -7.25e15, f64::MAX, f64::MIN_POSITIVE, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 123456789.125];
    let mut s = 0x9E3779B97F4A7C15u64;
    for _ in 0..400_000 {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let u = (s >> 11) as f64 / (1u64 << 53) as f64;
        let scale = 10f64.powi(((s >> 3) % 28) as i32 - 6);
        vals.push((u - 0.5) * 2.0 * scale);
        vals.push(f64::from_bits(s));
    }
    for v in vals {
        let mut out = String::new();
        chartizer_core::session::json_num(&mut out, v);
        assert_eq!(out, reference(v), "{v:e}");
    }
}
