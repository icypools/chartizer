//! The Financials window's charts on demo data:
//! `cargo run -p chartizer-raster --example financials -- out.png [font] [eps|estimates|dividends]`.
use chartizer_core::fin_view;
use chartizer_raster::Painter;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("/tmp/fin.png".into());
    let font = std::fs::read(args.get(2).cloned().unwrap_or("/System/Library/Fonts/Helvetica.ttc".into())).expect("font");
    let now = 1.765e9;
    let (dividends, splits) = fin_view::demo_dividends(now);
    let c = fin_view::Company { fin: fin_view::demo(now), dividends, splits };
    let look = fin_view::Look { w: 760.0, x: Some(620.0), ..Default::default() };
    let mut pick = fin_view::Pick::default();
    let card = match args.get(3).map(String::as_str).unwrap_or("eps") {
        "estimates" => fin_view::estimates(&c.fin, pick, look),
        "dividends" => fin_view::dividends(&c, &mut pick, look, now),
        _ => fin_view::metric(&c.fin, false, &mut pick, look),
    };
    let ops = chartizer_core::draw_list::DrawList::read(card["ops"].as_str().unwrap_or("")).ops();
    let mut p = Painter::new(look.w, card["height"].as_f64().unwrap_or(0.0), 2.0, &font, None);
    p.paint(&ops);
    p.save_png(&out).unwrap();
}
