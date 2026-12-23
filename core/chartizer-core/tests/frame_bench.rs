//! Frame timings for a 2 × 2 grid of charts with studies (no criterion): the recompute after new bars, a frame's draw
//! list, that list as the numbers the apps take each frame, and a pan frame.
//!
//!   cargo test --release -p chartizer-core --test frame_bench -- --ignored --nocapture
use chartizer_core::draw_list::DrawList;
use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn time(n: usize, mut f: impl FnMut()) -> f64 {
    f();
    median((0..n).map(|_| {
        let t = Instant::now();
        f();
        t.elapsed().as_secs_f64() * 1e6
    }).collect())
}

#[test]
#[ignore]
fn frame_bench() {
    let studies = ["BB,RSI,MACD", "EMA,VWAP,STOCH", "BB,ATR", "RSI,MACD,OBV"];
    let mut grid: Vec<Session> = (0..4)
        .map(|i| {
            let mut s = Session::new(i % 2 == 0);
            s.set_bars(demo_bars(5000, 7 + i as u64, Interval::D1));
            s.set_studies(studies[i]);
            s.recompute();
            s
        })
        .collect();
    let (w, h) = (720.0, 450.0);
    let recompute = time(50, || grid.iter_mut().for_each(|s| s.recompute()));
    let render = time(200, || grid.iter_mut().for_each(|s| drop(s.render(w, h))));
    let list = time(200, || grid.iter_mut().for_each(|s| drop(DrawList::new(&s.render(w, h)))));
    let mut dx = 3.0;
    let pan = time(200, || {
        dx = -dx;
        grid.iter_mut().for_each(|s| {
            s.wheel(dx, 0.0, true);
            drop(s.render(w, h));
        })
    });
    let tick = time(200, || {
        grid.iter_mut().for_each(|s| {
            let mut b = s.chart.bars.clone();
            if let Some(l) = b.last_mut() {
                l.close += 0.01;
            }
            s.set_bars(b); // recomputes
            drop(s.render(w, h));
        })
    });
    println!("2x2 grid, 5000 daily bars each, median µs for all four charts:");
    println!("  recompute {recompute:.0}  render {render:.0}  render+list {list:.0}  pan frame {pan:.0}  tick (bars, recompute, render) {tick:.0}");
}
