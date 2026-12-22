//! What a phone's or tablet's screen has room for: an open foldable and a tablet show the watchlist beside the chart,
//! as the desktops do. By the window's size alone, so folding, turning and split screen all follow one rule.

use serde_json::{json, Value};

/// The window (points / dp) → `{"beside": the watchlist fits beside the chart, "listWidth"}`. `beside` also means charts
/// may sit side by side (menus.rs `phone_chart`'s "wide"). A phone on its side is wide but too low: the chart needs it.
pub fn layout(width: f64, height: f64) -> Value {
    json!({"beside": width >= 600.0 && height >= 480.0, "listWidth": (width * 0.45).clamp(300.0, 340.0)})
}

#[cfg(test)]
mod tests {
    use super::layout;

    #[test]
    fn beside_only_with_room() {
        let beside = |w, h| layout(w, h)["beside"] == true;
        // Phones upright and on their side, a foldable's outer screen, a tablet's narrow split.
        assert!(!beside(402.0, 874.0) && !beside(874.0, 402.0) && !beside(360.0, 780.0) && !beside(375.0, 1024.0));
        // Foldables open (either way up) and tablets.
        assert!(beside(673.0, 841.0) && beside(841.0, 673.0) && beside(820.0, 1180.0) && beside(1280.0, 800.0));
        // iPhone Duo: one panel closed, the list beside the chart open, either way up.
        assert!(!beside(466.0, 678.0) && !beside(678.0, 466.0) && beside(669.0, 951.0) && beside(951.0, 669.0));
        assert_eq!(layout(600.0, 841.0)["listWidth"], 300.0);
        assert_eq!(layout(1280.0, 800.0)["listWidth"], 340.0);
    }
}
