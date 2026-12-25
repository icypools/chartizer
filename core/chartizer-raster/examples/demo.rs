//! Renders a demo chart to a PNG: `cargo run -p chartizer-raster --example demo -- out.png [theme] [type] [font.ttf]`.
use chartizer_core::chart::{moving_average, Chart, Pane, SeriesLine};
use chartizer_core::indicators::{MaKind, PriceSource, Study, StudyKind};
use chartizer_core::session::demo_bars;
use chartizer_core::theme::{self, ChartType};
use chartizer_core::Interval;
use chartizer_raster::Painter;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("/tmp/chart.png".into());
    let th = theme::named(args.get(2).map(String::as_str).unwrap_or("paper")).clone();
    let font_path = args.get(4).cloned().unwrap_or("/System/Library/Fonts/Helvetica.ttc".into());
    let font = std::fs::read(&font_path).expect("font");
    let mut ch = Chart::new(th);
    if let Some(t) = args.get(3).and_then(|t| ChartType::from_name(t)) {
        ch.style.kind = t;
    }
    ch.bars = demo_bars(400, 42, Interval::D1);
    for (k, (kind, len)) in [(MaKind::Ema, 20), (MaKind::Ema, 50), (MaKind::Sma, 200)].into_iter().enumerate() {
        ch.averages.push(SeriesLine {
            name: format!("{len}"),
            values: moving_average(&ch.bars, kind, len, PriceSource::Close, 0),
            color: theme::palette::MOVING_AVERAGES[[0, 1, 7][k]].into(),
            width: 1.2,
            dashed: false,
        });
    }
    ch.overlays.push(Study::new(StudyKind::Bb).compute(&ch.bars, false));
    for kind in [StudyKind::Rsi, StudyKind::Macd] {
        let st = Study::new(kind);
        ch.panes.push(Pane { out: st.compute(&ch.bars, false), color: st.color.clone(), height: Some(110.0), scale: 1.0, precision: None, level_fill: None });
    }
    ch.hover = Some((700.0, 200.0));
    let (w, h) = (1100.0, 720.0);
    let ops = ch.render(w, h);
    let mut p = Painter::new(w, h, 2.0, &font, None);
    p.paint(&ops);
    p.save_png(&out).unwrap();
    println!("{} ops → {out}", ops.len());
}
