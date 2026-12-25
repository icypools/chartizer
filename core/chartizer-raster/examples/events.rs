//! Earnings / dividend bubbles on a demo chart, one hovered: `cargo run -p chartizer-raster --example events -- out.png
//! [font.ttf]`.
use chartizer_core::model::Interval;
use chartizer_core::session::{demo_bars, Session};
use chartizer_raster::Painter;
use serde_json::json;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("/tmp/events.png".into());
    let font = std::fs::read(args.get(2).cloned().unwrap_or("/System/Library/Fonts/Helvetica.ttc".into())).expect("font");
    let (w, h) = (1200.0, 700.0);
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(400, 11, Interval::D1));
    s.render(w, h);
    s.command(&json!({"cmd":"demoEvents"}));
    let spots = s.command(&json!({"cmd":"eventSpots"}));
    let hot = &spots.as_array().unwrap()[2];
    s.chart.hover = Some((hot["x"].as_f64().unwrap(), hot["y"].as_f64().unwrap()));
    let ops = s.render(w, h);
    let mut p = Painter::new(w, h, 2.0, &font, None);
    p.paint(&ops);
    p.save_png(&out).unwrap();
    println!("{} spots → {out}", spots.as_array().unwrap().len());
}
