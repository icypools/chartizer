//! The numbers in the README's feature list are the core's.

use chartizer_core::{drawings::DrawingTool, indicators::MaKind, layouts, presets, theme::ChartType, Interval};

#[test]
fn the_readmes_numbers() {
    let readme = include_str!("../../../README.md");
    for (n, of) in [
        (ChartType::ALL.len(), "{} chart types"),
        (Interval::ALL.len(), "{} timeframes from 1 minute to 12 months"),
        (layouts::MAX_CELLS, "Several charts per window (up to {})"),
        (MaKind::ALL.len(), "Moving averages ({} types)"),
        (DrawingTool::ALL.len(), "{} drawing tools"),
        (presets::PRESETS.len(), "{} presets"),
    ] {
        let line = of.replace("{}", &n.to_string());
        assert!(readme.contains(&line), "README.md: {line}");
    }
}
