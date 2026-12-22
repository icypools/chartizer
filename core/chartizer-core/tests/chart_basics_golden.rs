mod common;
use chartizer_core::format::*;
use chartizer_core::theme::{self, palette, ChartStyle, PriceScale};
use common::*;
use serde_json::Value;

#[test]
fn themes_and_styles_match_swift() {
    let g = golden("chart.json");
    let t = golden("themes.json");
    assert_eq!(theme::builtin().len(), t["themes"].as_array().unwrap().len());
    assert_eq!(theme::families().len(), 8);
    // Round trip: what the Rust structs write is what Swift wrote.
    // `extended` (the extended-hours price line's color) is read from themes.json but not written by ChartTheme.
    for (rt, st) in theme::builtin().iter().zip(t["themes"].as_array().unwrap()) {
        let mut w = serde_json::to_value(rt).unwrap();
        w["extended"] = Value::String(rt.extended.clone());
        assert_eq!(&w, st, "{}", rt.id);
    }
    assert_eq!(serde_json::to_value(ChartStyle::default()).unwrap(), g["style"]);
    let custom: ChartStyle = serde_json::from_value(g["custom"].clone()).unwrap();
    assert_eq!(serde_json::to_value(&custom).unwrap(), g["custom"]);
    for (th, want) in theme::builtin().iter().zip(g["applied"].as_array().unwrap()) {
        assert_eq!(&serde_json::to_value(th.apply(&custom)).unwrap(), want, "apply {}", th.id);
    }
    let mut keys: Vec<&str> = palette::SERIES.to_vec();
    keys.extend(palette::MOVING_AVERAGES);
    keys.extend([palette::UP, palette::DOWN, palette::HIST_UP, palette::HIST_DOWN, palette::HIST_UP_SOFT, palette::HIST_DOWN_SOFT, palette::GRAY, "#123456", "#2962ff"]);
    for (th, want) in theme::builtin().iter().zip(g["resolves"].as_array().unwrap()) {
        let got: Vec<String> = keys.iter().map(|k| th.resolve(k)).collect();
        let want: Vec<String> = want.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        assert_eq!(got, want, "resolve {}", th.id);
    }
    let partial = ChartStyle::from_value(&serde_json::json!({"type": "Line", "upBody": "#FF0000", "thickness": "oops"}));
    assert_eq!(serde_json::to_value(&partial).unwrap(), g["partial"]);
    let hb = theme::heikin_ashi(&bars(&g["bars"]));
    let want = bars(&g["heikin_ashi"]);
    for (a, b) in hb.iter().zip(&want) {
        assert_same("heikin-ashi", &[a.time, a.open, a.high, a.low, a.close, a.volume], &[b.time, b.open, b.high, b.low, b.close, b.volume]);
    }
    for (ps, w) in [(1.0, 0.0), (1.5, 0.1), (0.5, -0.3)].iter().zip(g["scale"].as_array().unwrap()) {
        let (lo, hi) = PriceScale { stretch: ps.0, shift: ps.1 }.apply(90.0, 110.0);
        assert_eq!((lo, hi), (num(&w[0]), num(&w[1])));
    }
}

#[test]
fn formats_match_swift() {
    let g = golden("chart.json");
    let s = |v: &Value| v.as_str().unwrap().to_string();
    for f in g["formats"].as_array().unwrap() {
        let v = num(&f["v"]);
        assert_eq!(fmt(v), s(&f["fmt"]), "fmt({v:?})");
        assert_eq!(compact(v), s(&f["compact"]), "compact({v:?})");
        assert_eq!(pct(v), s(&f["pct"]), "pct({v:?})");
        // (The core groups the thousands, which Swift's didn't.)
        assert_eq!(fmt_change("", v, 100.0).replace(',', ""), s(&f["change"]), "change({v:?})");
        assert_eq!(fmt_change("", v, 2e9), s(&f["change_big"]), "change big({v:?})");
    }
    for n in g["nice"].as_array().unwrap() {
        assert_eq!(nice_step(num(&n[0])).to_bits(), num(&n[1]).to_bits(), "nice_step({})", num(&n[0]));
    }
}
