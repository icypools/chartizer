//! The small chart that shows a theme in the pickers and the editor: candles, volume and two moving averages.

use crate::chart::{Op, Rect, Rgba, Seg};
use crate::theme::{palette, ChartStyle, ChartTheme};

const CLOSES: [f64; 14] = [10.0, 11.0, 10.5, 12.0, 13.0, 12.4, 14.0, 13.2, 12.5, 13.6, 15.0, 14.2, 15.6, 16.4];

/// `theme`'s preview at `w` × `h` points, its background included.
pub fn ops(theme: &ChartTheme, w: f64, h: f64) -> Vec<Op> {
    let rect = |x, y, w, h| vec![Seg::Rect(Rect { x, y, w, h })];
    let color = |hex: &str| Rgba::hex(hex);
    let mut out = vec![Op::Fill { path: rect(0.0, 0.0, w, h), color: color(&theme.background) }];
    let y = |v: f64| h * 0.78 * (1.0 - (v - 8.5) / 9.0) + 2.0;
    let step = w / (CLOSES.len() + 1) as f64;
    let st = theme.apply(&ChartStyle::default());
    for (i, &close) in CLOSES.iter().enumerate() {
        let open = if i > 0 { CLOSES[i - 1] } else { close - 0.5 };
        let (up, x) = (close >= open, step * (i + 1) as f64);
        let (top, bottom) = (y(open.max(close)), y(open.min(close)));
        let (wick, body, border, volume) = if up { (&st.up_wick, &st.up_body, &st.up_border, &theme.vol_up) } else { (&st.down_wick, &st.down_body, &st.down_border, &theme.vol_down) };
        out.push(Op::Stroke { path: vec![Seg::Move(x, top - 3.0), Seg::Line(x, bottom + 3.0)], color: color(wick), width: 1.0, dash: vec![] });
        let candle = rect(x - step * 0.3, top, step * 0.6, (bottom - top).max(1.0));
        out.push(Op::Fill { path: candle.clone(), color: color(body) });
        out.push(Op::Stroke { path: candle, color: color(border), width: 0.8, dash: vec![] });
        let vh = h * 0.16 * (0.4 + ((i * 37) % 10) as f64 / 16.0);
        out.push(Op::Fill { path: rect(x - step * 0.3, h - vh, step * 0.6, vh), color: color(volume).opacity(theme.vol_opacity) });
    }
    for (bars, ma) in [(3, 0), (6, 5)] {
        let path = (0..CLOSES.len())
            .map(|i| {
                let past = &CLOSES[(i + 1).saturating_sub(bars)..=i];
                let at = (step * (i + 1) as f64, y(past.iter().sum::<f64>() / past.len() as f64));
                if i == 0 { Seg::Move(at.0, at.1) } else { Seg::Line(at.0, at.1) }
            })
            .collect();
        out.push(Op::Stroke { path, color: color(&theme.resolve(palette::MOVING_AVERAGES[ma])), width: 1.2, dash: vec![] });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_has_a_preview_in_its_own_colors() {
        for t in crate::theme::builtin() {
            let ops = ops(t, 62.0, 44.0);
            assert_eq!(ops.len(), 1 + 4 * CLOSES.len() + 2, "{}", t.id);
            assert!(matches!(&ops[0], Op::Fill { color, .. } if *color == Rgba::hex(&t.background)));
        }
    }
}
