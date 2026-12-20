//! Chartizer's core, ported from the Swift app (`apps/apple/Sources/ChartizerCore`). Every module is checked against golden files
//! written by the Swift code (`core/golden`, see `apps/apple/Tests/ChartizerTests/GoldenExportTests.swift`): same inputs, same
//! numbers. Order of floating-point operations follows the Swift code so results match to the last bit.

pub mod axis;
pub mod bars;
pub mod calendar;
pub mod chart;
pub mod crypto;
pub mod drawings;
pub mod expr;
pub mod feeds;
pub mod flags;
pub mod timeframes;
pub mod fin_view;
pub mod financials;
pub mod format;
pub mod futures;
pub mod indicators;
pub mod curve_view;
pub mod events;
pub mod layers;
pub mod layouts;
pub mod legend;
pub mod live;
pub mod date_presets;
pub mod logo;
pub mod instrument;
pub mod model;
pub mod names;
pub mod net_volume;
pub mod option_chain;
pub mod options;
pub mod options_view;
pub mod panes;
pub mod portfolio;
pub mod portfolios;
pub mod prefs;
pub mod presets;
pub mod records;
pub mod screener;
pub mod search;
pub mod session;
pub mod symbols;
pub mod timezones;
pub mod ui_state;
pub mod userfile;
pub mod strategies;
pub mod swift_json;
pub mod sync;
pub mod ta;
pub mod theme;
pub mod validate;
pub mod viewport;
pub mod volume_profile;
pub mod vwap;
pub mod watchlist;

pub use model::{Bar, Interval, Unit};
