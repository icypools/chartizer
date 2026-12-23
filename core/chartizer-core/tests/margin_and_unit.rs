//! The right margin follows the person's scroll (session.rs `keep_margin`), and what the price axis says its prices are.
use chartizer_core::chart::Op;
use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use serde_json::json;

fn session(symbol: &str) -> Session {
    let mut s = Session::new(false);
    s.symbol = symbol.into();
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 7, Interval::D1));
    s
}

fn texts(s: &mut Session) -> Vec<String> {
    s.render(1000.0, 600.0).into_iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text) } else { None }).collect()
}

#[test]
fn a_scroll_becomes_the_margin_of_the_next_chart() {
    let mut s = session("SPY");
    s.view_set(f64::NAN, -14.3);
    assert_eq!(s.command(&json!({"cmd": "keepMargin"})), json!({"prefs": {"chart.rightMargin": 14}}));
    assert_eq!(s.command(&json!({"cmd": "keepMargin"})), json!({}), "nothing new to save");
    s.symbol = "QQQ".into();
    s.set_bars(demo_bars(300, 9, Interval::D1));
    assert_eq!(s.chart.right_offset, -14.0);
    // Scrolled back into the history: the margin stays.
    s.view_set(f64::NAN, 40.0);
    assert_eq!(s.command(&json!({"cmd": "keepMargin"})), json!({}));
    assert_eq!(s.prefs.right_margin, 14);
}

#[test]
fn the_axis_says_its_unit() {
    // The currency is the one the source gave, however the ticker is written.
    for (symbol, currency) in [("SPY", "USD"), ("KRX:000660", "KRW"), ("000660.KS", "KRW")] {
        assert!(!texts(&mut session(symbol)).contains(&currency.into()), "{symbol} before its source said");
        chartizer_core::names::note_currency(symbol, currency);
        assert!(texts(&mut session(symbol)).contains(&currency.into()), "{symbol}");
    }
    // An index is in points when its source says it is one.
    chartizer_core::names::note_currency("DXY", "USD");
    chartizer_core::names::note_kind("DXY", "INDEX");
    assert!(texts(&mut session("DXY")).contains(&"pts".into()));
    assert!(texts(&mut session("^GSPC")).contains(&"pts".into()));
    let mut s = session("SPY");
    s.chart.options.percent = true;
    assert!(texts(&mut s).contains(&"%".into()));
}

#[test]
fn a_timeframe_right_after_a_zoom_keeps_it() {
    let mut s = session("SPY");
    s.render(1000.0, 600.0);
    s.chart.zoom(0.5, 900.0);
    let w = s.candle_width().unwrap();
    // The shell saves a zoom a moment later: the new bars come first, with the old zoom in its file.
    s.interval = Interval::from_name("W").unwrap();
    s.set_bars(demo_bars(300, 7, s.interval));
    s.command(&json!({"cmd": "setCandleWidth", "chart": 0, "zoom": {"0|w": 3.0, "*|w": 3.0}}));
    assert!((s.candle_width().unwrap() - w).abs() < 0.01, "already before the next render");
    s.render(1000.0, 600.0);
    assert!((s.candle_width().unwrap() - w).abs() < 0.01);
    // Saved: from now on the file counts.
    assert!(s.command(&json!({"cmd": "candleWidth", "chart": 0, "zoom": {}}))["zoom"]["0|w"].is_number());
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 7, Interval::D1));
    s.command(&json!({"cmd": "setCandleWidth", "chart": 0, "zoom": {"0|w": 8.0}}));
    s.render(1000.0, 600.0);
    assert!((s.candle_width().unwrap() - 8.0).abs() < 0.01);
}
