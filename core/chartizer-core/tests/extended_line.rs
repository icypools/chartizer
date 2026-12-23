//! The extended-hours price line on daily and longer charts (symbols.rs `extended_price`, chart.rs, session.rs): a
//! dotted line and a tag ("Extended" over the price, inside the axis) beside the last close when the quote's newest price is a pre-market,
//! after-hours or overnight one; the candle, studies and legend stay as they are. Synthetic quotes, no clock times.
use chartizer_core::chart::{Op, Rgba};
use chartizer_core::session::{demo_bars, Session};
use chartizer_core::symbols::{extended_price, LiveQuote};
use chartizer_core::Interval;
use serde_json::json;

/// A regular close of 349.95 traded at `T`, an extended-hours trade at 350.50 an hour later, in `session`.
const T: f64 = 1_765_828_800.0;

fn quote(session: Option<&str>) -> LiveQuote {
    LiveQuote { price: 349.95, time: Some(T), ext: Some(350.5), ext_time: Some(T + 3600.0), session: session.map(str::to_string) }
}

#[test]
fn the_rule() {
    for s in ["pre", "post", "overnight"] {
        assert_eq!(extended_price(false, &quote(Some(s))), Some((350.5, Some(s.to_string()))), "{s}");
    }
    // No session from the source: the trade times decide.
    assert_eq!(extended_price(false, &quote(None)), Some((350.5, None)));
    assert_eq!(extended_price(false, &quote(Some("closed"))), Some((350.5, None)), "weekend: the last after-hours trade");
    // Intraday charts: never (their newest bar is the extended-hours bar).
    assert_eq!(extended_price(true, &quote(Some("post"))), None);
    // In the regular session: never.
    assert_eq!(extended_price(false, &quote(Some("regular"))), None);
    // No extended-hours price, or a bad one, or the same as the close.
    assert_eq!(extended_price(false, &LiveQuote { ext: None, ..quote(Some("post")) }), None);
    assert_eq!(extended_price(false, &LiveQuote { ext: Some(f64::NAN), ..quote(Some("post")) }), None);
    assert_eq!(extended_price(false, &LiveQuote { ext: Some(0.0), ..quote(Some("post")) }), None);
    assert_eq!(extended_price(false, &LiveQuote { ext: Some(349.95), ..quote(Some("post")) }), None);
    // The extended trade is older than the regular one: the regular price is the newest.
    assert_eq!(extended_price(false, &LiveQuote { ext_time: Some(T - 60.0), ..quote(Some("post")) }), None);
    assert_eq!(extended_price(false, &LiveQuote { ext_time: Some(T - 60.0), ..quote(None) }), None);
    // No times and no session: nothing says the price is an extended-hours one.
    assert_eq!(extended_price(false, &LiveQuote { time: None, ext_time: None, ..quote(None) }), None);
}

/// A chart of `iv` bars whose last close is the quote's regular price.
fn session(iv: Interval) -> Session {
    let mut s = Session::new(false);
    s.symbol = "AVGO".into();
    s.interval = iv;
    s.chart.interval = iv;
    let mut b = demo_bars(300, 7, iv);
    let k = 349.95 / b.last().unwrap().close;
    for x in b.iter_mut() {
        x.open *= k;
        x.high *= k;
        x.low *= k;
        x.close *= k;
    }
    b.last_mut().unwrap().close = 349.95;
    s.set_bars(b);
    s.recompute();
    s
}

fn texts(ops: &[Op]) -> Vec<(String, f64, Rgba)> {
    ops.iter()
        .filter_map(|o| match o {
            Op::Text { text, y, color, .. } => Some((text.clone(), *y, *color)),
            _ => None,
        })
        .collect()
}

fn ext_tag(ops: &[Op]) -> Option<(String, f64)> {
    // "Extended", then the price under it; the tag's middle.
    let t = texts(ops);
    let i = t.iter().position(|t| t.0 == "Extended")?;
    Some((t[i + 1].0.clone(), t[i].1 + 8.0))
}

fn render(s: &mut Session) -> Vec<Op> {
    s.render(1000.0, 600.0)
}

#[test]
fn shown_on_daily_weekly_monthly_in_extended_sessions() {
    for iv in [Interval::D1, Interval::from_name("W").unwrap(), Interval::from_name("M").unwrap()] {
        for sess in ["pre", "post", "overnight"] {
            let mut s = session(iv);
            let before = render(&mut s);
            let legend = s.legend();
            let bars = s.chart.bars.clone();
            s.set_live_quote("avgo", Some(quote(Some(sess))));
            let after = render(&mut s);
            let (label, _) = ext_tag(&after).unwrap_or_else(|| panic!("{} {sess}: no tag", iv.name()));
            assert_eq!(label, "350.50");
            // The candle, its OHLC, studies and legend values don't change.
            assert_eq!(s.chart.bars, bars);
            assert_eq!(s.legend(), legend);
            // The draw list is the old one plus the dotted line, the tag's box and its two texts.
            let dotted = after.iter().filter(|o| matches!(o, Op::Stroke { dash, .. } if dash == &vec![1.0, 3.0])).count();
            assert_eq!(dotted, 1);
            assert_eq!(after.len(), before.len() + 4, "{} {sess}", iv.name());
            assert_eq!(s.extended_json(), json!({"price": 350.5, "session": sess, "shown": true}));
        }
    }
}

#[test]
fn absent_intraday_in_regular_hours_and_without_an_extended_quote() {
    for name in ["1m", "5m", "15m", "1h", "4h"] {
        let mut s = session(Interval::from_name(name).unwrap());
        s.set_live_quote("AVGO", Some(quote(Some("post"))));
        assert!(ext_tag(&render(&mut s)).is_none(), "{name}");
        assert_eq!(s.extended_json(), serde_json::Value::Null);
    }
    let mut s = session(Interval::D1);
    let plain = render(&mut s);
    s.set_live_quote("AVGO", Some(quote(Some("regular"))));
    assert_eq!(render(&mut s), plain);
    s.set_live_quote("AVGO", Some(LiveQuote { ext: None, ext_time: None, ..quote(None) }));
    assert_eq!(render(&mut s), plain);
    s.set_live_quote("AVGO", None);
    assert_eq!(render(&mut s), plain);
    // Another symbol's quote doesn't count.
    s.set_live_quote("MSFT", Some(quote(Some("post"))));
    assert_eq!(render(&mut s), plain);
}

#[test]
fn the_setting_hides_it() {
    let mut s = session(Interval::D1);
    let plain = render(&mut s);
    s.set_live_quote("AVGO", Some(quote(Some("post"))));
    s.apply_prefs(&json!({"chart.extPriceLine": false}));
    assert_eq!(render(&mut s), plain);
    assert_eq!(s.extended_json()["shown"], json!(false), "AI control still reads the price");
    assert_eq!(s.prefs.to_json()["chart.extPriceLine"], json!(false));
    s.command(&json!({"cmd": "resetPrefs"}));
    assert!(s.prefs.ext_price_line, "Reset to defaults turns it back on");
    assert!(ext_tag(&render(&mut s)).is_some());
}

#[test]
fn close_tags_keep_apart() {
    let mut s = session(Interval::D1);
    s.set_live_quote("AVGO", Some(quote(Some("post"))));
    let ops = render(&mut s);
    let (_, ey) = ext_tag(&ops).unwrap();
    let last = texts(&ops).into_iter().find(|t| t.0 == "349.95").expect("last close tag");
    // 0.55 apart in price is a few points on screen: the extended tag moves clear of the last close's tag (20 and 30 tall), above (its price
    // is higher).
    assert!((ey - (last.1 - 25.0)).abs() < 1e-9, "{ey} vs {}", last.1);
    // Far apart: each at its own price.
    s.set_live_quote("AVGO", Some(LiveQuote { ext: Some(330.0), ..quote(Some("post")) }));
    let ops = render(&mut s);
    let (label, ey) = ext_tag(&ops).unwrap();
    assert_eq!(label, "330.00");
    assert!(ey - last.1 > 25.0);
}

#[test]
fn theme_colors_and_the_debug_hook() {
    // Every built-in theme has its own color, different from its last-price color.
    for t in chartizer_core::theme::builtin() {
        assert!(!t.extended.is_empty(), "{}", t.id);
        assert_ne!(t.extended.to_uppercase(), t.line.to_uppercase(), "{}", t.id);
    }
    // A theme without one (custom themes made before it): a fallback.
    let mut t = chartizer_core::theme::named("paper").clone();
    t.extended.clear();
    assert_eq!(t.extended_color(), "#E07B00");
    let mut s = session(Interval::D1);
    let r = s.command(&json!({"cmd": "demoExtended"}));
    assert_eq!(r["session"], json!("post"));
    // Kept over live quotes until the hook is gone.
    s.set_live_quote("AVGO", None);
    assert!(ext_tag(&render(&mut s)).is_some());
    // The Mac's mirror hands the quote over in its state.
    let mut m = session(Interval::D1);
    m.mirror(&json!({"quote": {"price": 349.95, "time": T, "ext": 350.5, "extTime": T + 60.0, "session": "pre"}}));
    assert_eq!(m.extended_json()["session"], json!("pre"));
    m.mirror(&json!({"quote": null}));
    assert_eq!(m.extended_json(), serde_json::Value::Null);
    // The mirrored chart draws the theme its prefs pick; a file without a pick is back at the shipped one.
    let classic = serde_json::to_value(chartizer_core::theme::named("classic")).unwrap();
    assert!(classic.get("extended").is_none(), "not written: theme answers and custom themes keep their shape");
    m.mirror(&json!({"systemDark": false, "prefs": {"lightTheme": "classic"}}));
    assert_eq!(m.chart.theme.extended_color(), "#FF9800");
    m.mirror(&json!({"prefs": {}}));
    assert_eq!(m.chart.theme.id, "paper");
}

/// The last-price and extended tags stay inside the price axis, whatever the chart's width: they never cover a candle,
/// nor end past the right edge (the shells show the whole draw list only when their chart view is as wide
/// as the size they render it at; a Linux window laid out wider than itself cut both tags).
#[test]
fn tags_stay_inside_the_axis() {
    use chartizer_core::chart::{measure_text, Anchor, Seg, AXIS_WIDTH};
    let mut s = session(Interval::D1);
    s.set_live_quote("AVGO", Some(quote(Some("post"))));
    for w in [1360.0, 1098.0, 760.0, 420.0] {
        let ops = s.render(w, 600.0);
        let (mut tags, mut right) = (0, 0.0f64);
        for o in &ops {
            match o {
                Op::Fill { path, .. } => {
                    for g in path {
                        if let Seg::Rect(r) = g {
                            right = right.max(r.x + r.w);
                        }
                    }
                }
                Op::Text { text, x, size, weight, face, anchor: Anchor::Leading, .. } if ["Extended", "350.50", "349.95"].contains(&text.as_str()) => {
                    tags += 1;
                    let end = x + measure_text(text, *size, *weight, *face).0;
                    assert!(end <= w - 6.0 + 1e-9, "{w}: {text} ends at {end}");
                    assert!(*x >= w - AXIS_WIDTH, "{w}: {text} starts at {x}, over the candles");
                }
                _ => {}
            }
        }
        assert_eq!(tags, 3, "{w}: both tags drawn");
        assert!(right <= w + 1e-9, "{w}: a fill ends at {right}");
    }
}

/// The earnings and dividend bubbles are switched like an indicator: prefs.json "chart.events".
#[test]
fn event_bubbles_switch_off_and_back() {
    use chartizer_core::events::{ChartEvent, EventKind};
    let mut s = Session::new(false);
    s.symbol = "AAPL".into();
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 7, Interval::D1));
    let t = s.chart.bars[s.chart.bars.len() - 30].time;
    s.set_events("AAPL", vec![ChartEvent { time: t, kind: EventKind::Dividend, value: Some(0.25), estimate: None }], None);
    assert!(!s.chart.event_index.is_empty());
    s.apply_prefs(&serde_json::json!({"chart.events": false}));
    assert!(s.chart.event_index.is_empty(), "no bubbles while off");
    assert_eq!(s.prefs.to_json()["chart.events"], serde_json::json!(false));
    s.apply_prefs(&serde_json::json!({"chart.events": true}));
    assert!(!s.chart.event_index.is_empty());
}

/// The chart's newest bar follows its live quote between reloads, and takes the size traded since the last look; bars
/// of another timeframe wait for their own.
#[test]
fn the_newest_bar_follows_the_quote() {
    use chartizer_core::live::Rules;
    let mut s = session(Interval::H1);
    let last = *s.chart.bars.last().unwrap();
    let q = |p: f64| LiveQuote { price: p, time: Some(last.time + 60.0), ext: None, ext_time: None, session: None };
    let r = Rules { extended: false, regular_rolls: true, untimed_is_now: true };
    s.set_live_quote("AVGO", Some(q(360.0)));
    assert!(s.apply_live(last.time + 61.0, r, 500.0));
    let b = *s.chart.bars.last().unwrap();
    assert_eq!((b.close, b.high), (360.0, last.high.max(360.0)));
    assert_eq!(b.volume, last.volume, "the bars just loaded hold the volume until now");
    s.set_live_quote("AVGO", Some(q(359.0)));
    assert!(s.apply_live(last.time + 62.0, r, 512.5));
    let b = *s.chart.bars.last().unwrap();
    assert_eq!((b.close, b.volume), (359.0, last.volume + 12.5));
    assert!(!s.apply_live(last.time + 63.0, r, 512.5), "nothing new");
    // A trade in the next hour starts the next bar.
    let n = s.chart.bars.len();
    s.set_live_quote("AVGO", Some(LiveQuote { time: Some(last.time + 3700.0), ..q(361.0) }));
    assert!(s.apply_live(last.time + 3701.0, r, 512.5));
    assert_eq!(s.chart.bars.len(), n + 1);
    s.interval = Interval::M5;
    s.set_live_quote("AVGO", Some(q(300.0)));
    assert!(!s.apply_live(last.time + 64.0, r, 512.5), "the bars are still the old timeframe's");
}
