//! Chartizer's core. The numbers are checked against fixed reference answers (`core/golden`): same inputs, same results,
//! to the last bit on Apple, so the order of floating-point operations matters.

pub mod axis;
pub mod bars;
pub mod calendar;
pub mod chart;
pub mod crypto;
pub mod docs;
pub mod draw_list;
pub mod drawings;
pub mod expr;
pub mod feeds;
pub mod flags;
pub mod timeframes;
pub mod fin_desk;
pub mod fin_view;
pub mod financials;
pub mod format;
pub mod futures;
pub mod indicators;
pub mod curve_view;
pub mod events;
pub mod exchanges;
pub mod layers;
pub mod layouts;
pub mod legend;
pub mod legend_rows;
pub mod list_ui;
pub mod listings;
pub mod live;
pub mod date_presets;
pub mod logo;
pub mod menus;
pub mod instrument;
pub mod model;
pub mod names;
pub mod net_volume;
pub mod option_chain;
pub mod options;
pub mod options_desk;
pub mod options_view;
pub mod panes;
pub mod portfolio;
pub mod portfolio_desk;
pub mod portfolios;
pub mod prefs;
pub mod presets;
pub mod records;
pub mod baskets;
pub mod screen;
pub mod screener;
pub mod screener_desk;
pub mod search;
pub mod session;
pub mod shortcuts;
pub mod settings_ui;
pub mod study_ui;
pub mod style_ui;
pub mod averages_ui;
pub mod symbols;
pub mod timezones;
pub mod ui_state;
pub mod userfile;
pub mod strategies;
pub mod saved_windows;
pub mod swift_json;
pub mod sync;
pub mod ta;
pub mod theme;
pub mod theme_preview;
pub mod validate;
pub mod viewport;
pub mod volume_profile;
pub mod vwap;
pub mod watchlist;
pub mod window;
pub mod words;

pub use model::{Bar, Interval, Unit};

/// A mutex's content, also after a thread panicked while it had it: what it holds is replaced whole or a cache.
pub fn lock<T: ?Sized>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The app a call comes from, "mac", "ios", "linux", "windows" or "android": this build's system unless it names another.
pub fn platform(v: &serde_json::Value) -> &str {
    v["platform"].as_str().unwrap_or(match std::env::consts::OS {
        "macos" => "mac",
        os => os,
    })
}

/// The time now, in Unix seconds.
pub fn unix_now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// The texts in a JSON list (none when it isn't one).
pub fn texts(v: &serde_json::Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}
