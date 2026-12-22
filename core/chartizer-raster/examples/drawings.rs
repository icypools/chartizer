//! Renders every drawing tool on a demo chart to a PNG: `cargo run -p chartizer-raster --example drawings -- out.png [font.ttf]`.
use chartizer_core::drawings::DrawingTool;
use chartizer_core::model::Interval;
use chartizer_core::session::{demo_bars, Session};
use chartizer_raster::Painter;
use serde_json::json;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("/tmp/drawings.png".into());
    let font = std::fs::read(args.get(2).cloned().unwrap_or("/System/Library/Fonts/Helvetica.ttc".into())).expect("font");
    let (w, h) = (1200.0, 760.0);
    let mut s = Session::new(false);
    s.set_bars(demo_bars(260, 11, Interval::D1));
    s.render(w, h);
    let place = |s: &mut Session, tool: DrawingTool, pts: &[(f64, f64)]| {
        s.command(&json!({"cmd":"setTool","tool":tool.name()}));
        for (x, y) in pts {
            s.command(&json!({"cmd":"click","x":x,"y":y}));
        }
    };
    place(&mut s, DrawingTool::TrendLine, &[(120.0, 520.0), (420.0, 330.0)]);
    place(&mut s, DrawingTool::ParallelChannel, &[(460.0, 420.0), (760.0, 300.0), (760.0, 380.0)]);
    place(&mut s, DrawingTool::PriceRange, &[(800.0, 450.0), (950.0, 300.0)]);
    place(&mut s, DrawingTool::LongPosition, &[(980.0, 380.0), (1060.0, 300.0)]);
    place(&mut s, DrawingTool::FibRetracement, &[(160.0, 160.0), (380.0, 260.0)]);
    place(&mut s, DrawingTool::HorizontalRay, &[(600.0, 200.0)]);
    place(&mut s, DrawingTool::Rectangle, &[(520.0, 520.0), (640.0, 600.0)]);
    s.command(&json!({"cmd":"click","x":270,"y":425}));
    let ops = s.render(w, h);
    let mut p = Painter::new(w, h, 2.0, &font, None);
    p.paint(&ops);
    p.save_png(&out).unwrap();
    println!("{} ops → {out}", ops.len());
}
