//! The time axis keeps its times on a narrow intraday chart: fewer than two day boundaries in view and too
//! many hours for one label each still leave a level to show.

use chartizer_core::axis::{time_labels, MIN_GAP};
use chartizer_core::chart::{ChartOptions, Frame, Rect};
use chrono::{TimeZone, Timelike};

fn frame(n: usize, w: f64) -> Frame {
    let plot = Rect { x: 0.0, y: 0.0, w, h: 400.0 };
    Frame { start: 0, end: n, last_index: n as f64 - 1.0, per_bar: w / n as f64, lo: 0.0, hi: 1.0, plot, opts: ChartOptions::default(), base: 1.0 }
}

#[test]
fn narrow_intraday_chart_shows_hours() {
    let ny = chrono_tz::America::New_York;
    // AAPL 15m with extended hours, 04:00 to 20:00 of one day then 04:00 to 12:00 of the next: one day boundary.
    let d1 = ny.with_ymd_and_hms(2026, 12, 14, 4, 0, 0).unwrap().timestamp() as f64;
    let d2 = ny.with_ymd_and_hms(2026, 12, 15, 4, 0, 0).unwrap().timestamp() as f64;
    let times: Vec<f64> = (0..64).map(|k| d1 + k as f64 * 900.0).chain((0..32).map(|k| d2 + k as f64 * 900.0)).collect();
    for w in [300.0, 340.0, 420.0] {
        let f = frame(times.len(), w);
        let l = time_labels(times.len(), |i| times[i], ny, &f, f.plot);
        assert!(l.len() >= 2, "w {w}: {l:?}");
        assert!(l.iter().any(|x| x.level == 1), "w {w}: hour labels");
        for p in l.windows(2) {
            assert!(p[1].x - p[0].x >= MIN_GAP, "w {w}: {l:?}");
        }
        // On whole steps of hours.
        let hours: Vec<u32> = l.iter().filter(|x| x.level == 1).map(|x| chrono::Utc.timestamp_opt(times[x.index] as i64, 0).unwrap().with_timezone(&ny).hour()).collect();
        let step = hours.windows(2).map(|h| (h[1] + 24 - h[0]) % 24).min().unwrap_or(2);
        assert!(hours.iter().all(|h| h % step.max(1) == 0 || step == 1), "w {w}: {hours:?}");
    }
    // Wide enough for every bar: every bar labelled.
    let f = frame(32, 2000.0);
    let l = time_labels(32, |i| times[i], ny, &f, f.plot);
    assert_eq!(l.len(), 32);
}

/// The iPhone's case as seen: 128 15m bars (04:00–20:00 ET, two days), plot 298 points wide, the last 64 in view; the
/// day boundary sits about 6 points from the plot's left edge, where its label is left out.
#[test]
fn phone_15m_with_day_boundary_at_the_edge() {
    let ny = chrono_tz::America::New_York;
    let d1 = ny.with_ymd_and_hms(2026, 12, 14, 4, 0, 0).unwrap().timestamp() as f64;
    let d2 = ny.with_ymd_and_hms(2026, 12, 15, 4, 0, 0).unwrap().timestamp() as f64;
    let times: Vec<f64> = (0..64).map(|k| d1 + k as f64 * 900.0).chain((0..64).map(|k| d2 + k as f64 * 900.0)).collect();
    let w = 298.0;
    let per = w / 64.0;
    let plot = Rect { x: 0.0, y: 0.0, w, h: 400.0 };
    // Bar 64 (the day's first) about 6 points in: the right edge half a bar short of the last.
    let f = Frame { start: 64, end: 128, last_index: 127.0 - (6.0 / per - 0.5) + 0.0, per_bar: per, lo: 0.0, hi: 1.0, plot, opts: ChartOptions::default(), base: 1.0 };
    assert!(f.x(64.0) < 16.0, "{}", f.x(64.0));
    let l = time_labels(times.len(), |i| times[i], ny, &f, plot);
    assert!(l.len() >= 3, "{l:?}");
    assert!(l.iter().all(|x| x.level == 1), "{l:?}");
}
