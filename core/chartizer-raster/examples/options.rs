//! The Options window's payoff chart on the demo chain: `cargo run -p chartizer-raster --example options -- out.png
//! ["Iron Condor"] [dark] [font]`.
use chartizer_core::chart::{Op, Rect, Rgba, Seg};
use chartizer_core::{options_view as ov, presets};
use chartizer_raster::Painter;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("/tmp/payoff.png".into());
    let preset = args.get(2).cloned().unwrap_or("Iron Condor".into());
    let dark = args.get(3).is_some_and(|d| d == "dark");
    let font = std::fs::read(args.get(4).cloned().unwrap_or("/System/Library/Fonts/Helvetica.ttc".into())).expect("font");
    let now = 1.797e9;
    let c = ov::demo("SPY", None, now);
    let p = presets::named(&preset).expect("preset");
    let next = ov::later_expiry(p, &c).map(|e| ov::demo("SPY", Some(e), now));
    let s = ov::build_preset(p, &c, next.as_ref(), 1, now);
    let (w, h) = (420.0, 250.0);
    let (stats, ops) = ov::payoff(&s, c.underlying, now, now + 10.0 * 86400.0, 0.0, w, h, dark, Some(260.0));
    println!("{}", serde_json::to_string_pretty(&stats["rows"]).unwrap());
    println!("breakevens {}", stats["breakevensText"]);
    let bg = Op::Fill { path: vec![Seg::Rect(Rect { x: 0.0, y: 0.0, w, h })], color: Rgba::hex(if dark { "#131722" } else { "#FFFFFF" }) };
    let mut p = Painter::new(w, h, 2.0, &font, None);
    p.paint(&[bg]);
    p.paint(&ops);
    p.save_png(&out).unwrap();
}
