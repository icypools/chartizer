//! The second row of times in this device's zone (validation 2026-12-16: Linux and Windows drew none with the chart in
//! Asia/Tokyo and "Also show my time zone" on): the session works it out itself.
use chartizer_core::chart::Op;
use chartizer_core::session::{demo_bars, Session};
use chartizer_core::timezones::{local_zone, second_zone};
use chartizer_core::Interval;
use chrono_tz::{America, Asia, Europe};
use serde_json::json;

const NOW: f64 = 1_765_828_800.0;

#[test]
fn the_rule() {
    assert_eq!(second_zone(Asia::Tokyo, America::New_York, true, true, NOW), Some(America::New_York));
    assert_eq!(second_zone(Asia::Tokyo, Asia::Tokyo, true, true, NOW), None, "same zone");
    assert_eq!(second_zone(Asia::Tokyo, Asia::Seoul, true, true, NOW), None, "same offsets all year");
    assert_eq!(second_zone(Europe::London, Europe::Lisbon, true, true, NOW), None, "same offsets and rules");
    // Same offset in December, different from March (US and European clocks change on different days).
    assert_eq!(second_zone(America::New_York, America::Toronto, true, true, NOW), None);
    assert_eq!(second_zone(Europe::London, chrono_tz::Africa::Abidjan, true, true, NOW), Some(chrono_tz::Africa::Abidjan), "UTC+0 in winter only");
    assert_eq!(second_zone(Asia::Tokyo, America::New_York, false, true, NOW), None, "switched off");
    assert_eq!(second_zone(Asia::Tokyo, America::New_York, true, false, NOW), None, "daily and longer");
}

fn texts(ops: &[Op]) -> Vec<String> {
    ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

#[test]
fn a_session_draws_the_second_row() {
    let mine = local_zone();
    // A chart zone that differs from this machine's whatever it is.
    let chart_zone = if mine == chrono_tz::Pacific::Kiritimati { "Pacific/Pago_Pago" } else { "Pacific/Kiritimati" };
    let mut s = Session::new(false);
    s.apply_prefs(&json!({"chart.timeZone": chart_zone, "chart.showLocalTime": true}));
    s.symbol = "AAPL".into();
    s.interval = Interval::M15;
    s.set_bars(demo_bars(200, 3, Interval::M15));
    let ops = s.render(900.0, 500.0);
    assert_eq!(s.chart.second_zone, Some(mine));
    assert_eq!(s.chart.time_axis_height(), 36.0);
    let one_row = texts(&ops).len();

    // Every time on the axis, in both rows and at the crosshair reads one way: 14:30, or 2:30 PM once that is picked.
    let clocks = |s: &mut Session| {
        s.chart.hover = Some((400.0, 100.0));
        let all: Vec<String> = texts(&s.render(900.0, 500.0)).into_iter().filter(|t| t.contains(':')).collect();
        s.chart.hover = None;
        assert!(all.len() > 8, "{all:?}");
        let marked = all.iter().filter(|t| t.contains(" AM") || t.contains(" PM")).count();
        (marked, all.len())
    };
    assert_eq!(clocks(&mut s).0, 0);
    s.apply_prefs(&json!({"clock": "12"}));
    let (marked, all) = clocks(&mut s);
    assert_eq!(marked, all);
    s.apply_prefs(&json!({"clock": "24"}));
    assert_eq!(clocks(&mut s).0, 0);

    // Off: one row.
    s.apply_prefs(&json!({"chart.showLocalTime": false}));
    let ops = s.render(900.0, 500.0);
    assert_eq!(s.chart.second_zone, None);
    assert!(texts(&ops).len() < one_row, "the second row's times are gone");

    // Daily: none.
    s.apply_prefs(&json!({"chart.showLocalTime": true}));
    s.interval = Interval::D1;
    s.set_bars(demo_bars(200, 3, Interval::D1));
    s.render(900.0, 500.0);
    assert_eq!(s.chart.second_zone, None);

    // Its dates stay the session's own: the exchange's zone, whatever the setting.
    assert_eq!(s.chart.tz, America::New_York);
}
