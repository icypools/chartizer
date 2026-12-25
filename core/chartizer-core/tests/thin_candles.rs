//! Thin candles show their body colors: a body narrower than its 1-point border isn't drawn as the border
//! alone (black by default), which would hide the Style settings' body colors.
use chartizer_core::chart::{Op, Rgba};
use chartizer_core::session::{demo_bars, Session};
use chartizer_core::Interval;
use serde_json::json;

fn ops(bars: usize, style: serde_json::Value) -> Vec<Op> {
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(bars, 1, Interval::D1));
    s.apply_settings(&json!({"chartStyle": style}));
    s.render(900.0, 600.0)
}

/// The paths filled in `color`, and whether any of them is also stroked (a border drawn over it).
fn filled_and_bordered(ops: &[Op], color: &str) -> (bool, bool) {
    let c = Rgba::hex(color);
    let filled: Vec<_> = ops.iter().filter_map(|o| match o { Op::Fill { path, color } if *color == c => Some(path.clone()), _ => None }).collect();
    // A body's outline (its first corner and edge) stroked too: a border over it.
    let outline = |p: &Vec<chartizer_core::chart::Seg>| p.get(..2).map(|s| s.to_vec());
    let bordered = ops.iter().any(|o| match o {
        Op::Stroke { path, .. } => filled.iter().filter_map(outline).any(|first| path.windows(2).any(|w| w == &first[..])),
        _ => false,
    });
    (!filled.is_empty(), bordered)
}

#[test]
fn thin_bodies_show_their_color() {
    let thin = ops(600, json!({"type":"Candles","thickness":0.2,"upBody":"#2962FF","downBody":"#FF9800"}));
    assert_eq!(filled_and_bordered(&thin, "#2962FF"), (true, false));
    assert_eq!(filled_and_bordered(&thin, "#FF9800"), (true, false));
    // Wide bodies keep their borders.
    let wide = ops(40, json!({"type":"Candles","thickness":0.9,"upBody":"#2962FF","downBody":"#FF9800"}));
    assert_eq!(filled_and_bordered(&wide, "#2962FF"), (true, true));
}
