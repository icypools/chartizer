//! A symbol switch shows at once, over the new symbol's kept bars or none and never the last one's; its bars open at
//! home, and newer bars for the chart already shown keep its view and take the newest price.
use chartizer_core::model::{Bar, Interval};
use chartizer_core::session::{demo_bars, Session};

fn session(symbol: &str) -> Session {
    let mut s = Session::new(false);
    s.symbol = symbol.into();
    s.interval = Interval::H1;
    s
}

/// The first data state, then a newer one (one more bar, the last close moved): the view keeps its candle width and
/// its right edge counted from the latest bar, and the last price is the newer data's.
#[test]
fn newer_bars_keep_the_view_and_take_the_newest_price() {
    let mut s = session("MU");
    let old = demo_bars(300, 7, Interval::H1);
    s.set_bars(old.clone());
    s.view_set(120.0, -6.0);
    let mut new = demo_bars(301, 7, Interval::H1);
    let last = new.len() - 1;
    new[last] = Bar { close: new[last].close + 0.4, ..new[last] };
    s.set_bars(new.clone());
    assert_eq!(s.chart.visible_count, 120.0);
    assert_eq!(s.chart.right_offset, -6.0);
    assert_eq!(s.chart.bars.last().unwrap().close, new[last].close);
    // A view scrolled back stays where it is too (counted from the latest bar).
    s.view_set(f64::NAN, 40.0);
    s.set_bars(new);
    assert_eq!((s.chart.visible_count, s.chart.right_offset), (120.0, 40.0));
}

/// Another symbol or timeframe opens at home: the shipped zoom and the right margin.
#[test]
fn a_new_symbol_or_timeframe_opens_at_home() {
    let mut s = session("SNPS");
    s.set_bars(demo_bars(300, 3, Interval::H1));
    s.view_set(80.0, 25.0);
    s.symbol = "MU".into();
    s.set_bars(demo_bars(300, 7, Interval::H1));
    let home = (s.chart.visible_count, s.chart.right_offset);
    assert_ne!(home, (80.0, 25.0));
    assert_eq!(home.1, -(s.prefs.right_margin as f64));
    s.view_set(80.0, 25.0);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 7, Interval::D1));
    assert_eq!((s.chart.visible_count, s.chart.right_offset), home);
}

/// Words the chart draws, and its legend's first line.
fn said(s: &mut Session) -> (Vec<String>, String) {
    let texts = s.render(900.0, 500.0).into_iter().filter_map(|o| match o {
        chartizer_core::chart::Op::Text { text, .. } => Some(text),
        _ => None,
    });
    let texts = texts.collect();
    let head = s.command(&serde_json::json!({"cmd": "legendRows"}))["head"]["runs"].as_array().cloned().unwrap_or_default();
    (texts, head.iter().filter_map(|r| r[0].as_str()).collect::<Vec<_>>().join(" "))
}

/// Between the pick and the bars: the new name, no candle, price or number of the last symbol, and a price that comes
/// first moves nothing.
#[test]
fn a_pick_clears_the_last_chart_until_its_own_bars_come() {
    let mut s = session("MU");
    s.set_bars(demo_bars(300, 7, Interval::H1));
    s.render(900.0, 500.0);
    s.switch_to("SNPS", Interval::H1, vec![]);
    let (drawn, head) = said(&mut s);
    assert!(s.chart.bars.is_empty() && drawn.iter().any(|t| t == "loading…"), "{drawn:?}");
    assert!(head.starts_with("SNPS") && !head.contains(" C "), "{head}");
    s.set_bars(demo_bars(300, 3, Interval::H1));
    s.loading = false;
    assert_eq!(s.chart.right_offset, -(s.prefs.right_margin as f64), "opens at home");
    assert!(said(&mut s).1.contains(" C "));
}

/// The new symbol's kept bars show at once, without a price to mistake for a fresh one; its own then keep the view.
#[test]
fn kept_bars_say_they_are_loading_and_show_no_last_price() {
    let mut s = session("MU");
    let kept = demo_bars(300, 3, Interval::H1);
    let tag = format!("{:.2}", kept[299].close);
    s.switch_to("SNPS", Interval::H1, kept.clone());
    let (drawn, head) = said(&mut s);
    assert!(head.contains("loading…") && !head.contains(" C "), "{head}");
    assert!(!drawn.contains(&tag), "{drawn:?}");
    s.view_set(80.0, 25.0);
    s.loading = false;
    s.set_bars(kept);
    assert_eq!((s.chart.visible_count, s.chart.right_offset), (80.0, 25.0));
    s.view_set(80.0, -5.0);
    let (drawn, head) = said(&mut s);
    assert!(drawn.contains(&tag) && head.contains(" C "), "{drawn:?} {head}");
}

/// A session that only has the new symbol's name so far (an app's click, set_symbol, an undo) still has the last chart's
/// bars: it awaits its own until the app sends them.
#[test]
fn a_named_switch_awaits_its_bars() {
    use serde_json::json;
    let mut s = Session::new(false);
    s.mirror_bars(demo_bars(300, 7, Interval::H1), None);
    s.mirror(&json!({"symbol": "MU", "interval": "1h", "loading": false}));
    s.mirror(&json!({"symbol": "MU", "interval": "1h", "locked": false}));
    assert!(!s.awaits_bars());
    s.mirror(&json!({"symbol": "SNPS"}));
    assert!(s.awaits_bars());
    s.mirror(&json!({"symbol": "SNPS", "loading": true}));
    assert!(s.awaits_bars(), "over kept bars");
    s.mirror(&json!({"loading": false}));
    assert!(!s.awaits_bars());
    s.interval = Interval::D1;
    assert!(s.awaits_bars());
    let mut s = session("MU");
    assert!(!s.awaits_bars());
    s.set_bars(demo_bars(300, 7, Interval::H1));
    s.symbol = "SNPS".into();
    assert!(s.awaits_bars());
    s.switch_to("SNPS", Interval::H1, vec![]);
    s.loading = false;
    assert!(!s.awaits_bars(), "failed: nothing to wait for");
}
