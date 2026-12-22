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
    // The Mac's session is told the setting.
    s.view_set(f64::NAN, -14.0);
    assert_eq!(s.command(&json!({"cmd": "keepMargin", "margin": 6})), json!({"prefs": {"chart.rightMargin": 14}}));
}

#[test]
fn the_axis_says_its_unit() {
    assert!(texts(&mut session("SPY")).contains(&"USD".into()));
    let won = texts(&mut session("000660.KS"));
    assert!(won.contains(&"KRW".into()) && !won.iter().any(|t| t.ends_with(".00")), "{won:?}");
    assert!(texts(&mut session("^GSPC")).contains(&"pts".into()));
    let mut s = session("SPY");
    s.chart.options.percent = true;
    assert!(texts(&mut s).contains(&"%".into()));
}
