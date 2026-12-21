//! Ready-made strategies built around the money of a chain, in groups (Options.swift `StrategyPreset`: the Strategies
//! menu and `list_strategy_presets`). Generated from the Swift table; keep the two in step.

use crate::options::LegKind::{self, *};

/// Market view, for the menu icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarketView {
    Bullish,
    Bearish,
    BigMove,
    Range,
    Hedge,
    Time,
}

/// A leg: kind, quantity, strike offset in strike steps from the money, a later expiry, and the target delta
/// (absolute) used to pick the strike instead of the offset when the chain has greeks.
pub type PresetLeg = (LegKind, i64, i64, bool, Option<f64>);

pub struct Preset {
    pub name: &'static str,
    pub group: &'static str,
    pub view: MarketView,
    pub blurb: &'static str,
    pub legs: &'static [PresetLeg],
}

pub const GROUPS: &[&str] = &["Single Legs", "With Shares", "Vertical Spreads", "Volatility", "Butterflies and Condors", "Ratios", "Synthetics and Combos", "Time Spreads"];

pub static PRESETS: &[Preset] = &[
    Preset {
        name: "Long Call",
        group: "Single Legs",
        view: MarketView::Bullish,
        blurb: "Bullish; risk limited to the premium",
        legs: &[(Call, 1, 0, false, None)],
    },
    Preset {
        name: "Long Put",
        group: "Single Legs",
        view: MarketView::Bearish,
        blurb: "Bearish; risk limited to the premium",
        legs: &[(Put, 1, 0, false, None)],
    },
    Preset {
        name: "Short Call",
        group: "Single Legs",
        view: MarketView::Bearish,
        blurb: "Bearish to flat; collects premium, unlimited risk",
        legs: &[(Call, -1, 2, false, Some(0.30))],
    },
    Preset {
        name: "Short Put (Cash-Secured)",
        group: "Single Legs",
        view: MarketView::Bullish,
        blurb: "Bullish to flat; collects premium, may buy the shares",
        legs: &[(Put, -1, -2, false, Some(0.30))],
    },
    Preset {
        name: "Covered Call",
        group: "With Shares",
        view: MarketView::Bullish,
        blurb: "Own the shares, sell an out-of-the-money call for income",
        legs: &[(Underlying, 100, 0, false, None), (Call, -1, 2, false, Some(0.30))],
    },
    Preset {
        name: "Protective Put",
        group: "With Shares",
        view: MarketView::Hedge,
        blurb: "Own the shares, buy a put as insurance",
        legs: &[(Underlying, 100, 0, false, None), (Put, 1, -2, false, Some(0.30))],
    },
    Preset {
        name: "Collar",
        group: "With Shares",
        view: MarketView::Hedge,
        blurb: "Shares with a bought put paid for by a sold call",
        legs: &[(Underlying, 100, 0, false, None), (Put, 1, -2, false, Some(0.25)), (Call, -1, 2, false, Some(0.25))],
    },
    Preset {
        name: "Bull Call Spread",
        group: "Vertical Spreads",
        view: MarketView::Bullish,
        blurb: "Moderately bullish debit spread",
        legs: &[(Call, 1, 0, false, None), (Call, -1, 3, false, Some(0.30))],
    },
    Preset {
        name: "Bear Put Spread",
        group: "Vertical Spreads",
        view: MarketView::Bearish,
        blurb: "Moderately bearish debit spread",
        legs: &[(Put, 1, 0, false, None), (Put, -1, -3, false, Some(0.30))],
    },
    Preset {
        name: "Bull Put Spread (Credit)",
        group: "Vertical Spreads",
        view: MarketView::Bullish,
        blurb: "Bullish credit spread below the price",
        legs: &[(Put, -1, -1, false, Some(0.30)), (Put, 1, -4, false, Some(0.15))],
    },
    Preset {
        name: "Bear Call Spread (Credit)",
        group: "Vertical Spreads",
        view: MarketView::Bearish,
        blurb: "Bearish credit spread above the price",
        legs: &[(Call, -1, 1, false, Some(0.30)), (Call, 1, 4, false, Some(0.15))],
    },
    Preset {
        name: "Long Straddle",
        group: "Volatility",
        view: MarketView::BigMove,
        blurb: "A big move either way; buys both at the money",
        legs: &[(Call, 1, 0, false, None), (Put, 1, 0, false, None)],
    },
    Preset {
        name: "Long Strangle",
        group: "Volatility",
        view: MarketView::BigMove,
        blurb: "A big move either way, cheaper than a straddle",
        legs: &[(Call, 1, 2, false, Some(0.25)), (Put, 1, -2, false, Some(0.25))],
    },
    Preset {
        name: "Short Straddle",
        group: "Volatility",
        view: MarketView::Range,
        blurb: "Price stays put; collects the most premium",
        legs: &[(Call, -1, 0, false, None), (Put, -1, 0, false, None)],
    },
    Preset {
        name: "Short Strangle",
        group: "Volatility",
        view: MarketView::Range,
        blurb: "Price stays in a range; wider than a short straddle",
        legs: &[(Call, -1, 2, false, Some(0.20)), (Put, -1, -2, false, Some(0.20))],
    },
    Preset {
        name: "Strip",
        group: "Volatility",
        view: MarketView::Bearish,
        blurb: "A big move, more likely down (2 puts, 1 call)",
        legs: &[(Call, 1, 0, false, None), (Put, 2, 0, false, None)],
    },
    Preset {
        name: "Strap",
        group: "Volatility",
        view: MarketView::Bullish,
        blurb: "A big move, more likely up (2 calls, 1 put)",
        legs: &[(Call, 2, 0, false, None), (Put, 1, 0, false, None)],
    },
    Preset {
        name: "Iron Condor",
        group: "Butterflies and Condors",
        view: MarketView::Range,
        blurb: "Range-bound credit with limited risk",
        legs: &[(Put, 1, -5, false, Some(0.10)), (Put, -1, -2, false, Some(0.20)), (Call, -1, 2, false, Some(0.20)), (Call, 1, 5, false, Some(0.10))],
    },
    Preset {
        name: "Reverse Iron Condor",
        group: "Butterflies and Condors",
        view: MarketView::BigMove,
        blurb: "A move out of the range, limited risk",
        legs: &[(Put, -1, -5, false, Some(0.10)), (Put, 1, -2, false, Some(0.25)), (Call, 1, 2, false, Some(0.25)), (Call, -1, 5, false, Some(0.10))],
    },
    Preset {
        name: "Iron Butterfly",
        group: "Butterflies and Condors",
        view: MarketView::Range,
        blurb: "Pinned near the price, credit with limited risk",
        legs: &[(Put, 1, -3, false, Some(0.20)), (Put, -1, 0, false, None), (Call, -1, 0, false, None), (Call, 1, 3, false, Some(0.20))],
    },
    Preset {
        name: "Call Butterfly",
        group: "Butterflies and Condors",
        view: MarketView::Range,
        blurb: "Pinned near the middle strike, cheap debit",
        legs: &[(Call, 1, -2, false, None), (Call, -2, 0, false, None), (Call, 1, 2, false, None)],
    },
    Preset {
        name: "Put Butterfly",
        group: "Butterflies and Condors",
        view: MarketView::Range,
        blurb: "Same as a call butterfly, with puts",
        legs: &[(Put, 1, 2, false, None), (Put, -2, 0, false, None), (Put, 1, -2, false, None)],
    },
    Preset {
        name: "Broken-Wing Butterfly",
        group: "Butterflies and Condors",
        view: MarketView::Range,
        blurb: "Butterfly with a wider upper wing: little or no risk below",
        legs: &[(Call, 1, -2, false, None), (Call, -2, 0, false, None), (Call, 1, 4, false, None)],
    },
    Preset {
        name: "Call Condor",
        group: "Butterflies and Condors",
        view: MarketView::Range,
        blurb: "Range-bound debit spread with calls",
        legs: &[(Call, 1, -3, false, None), (Call, -1, -1, false, None), (Call, -1, 1, false, None), (Call, 1, 3, false, None)],
    },
    Preset {
        name: "Call Ratio Spread",
        group: "Ratios",
        view: MarketView::Range,
        blurb: "Mildly bullish; sells two calls for each one bought",
        legs: &[(Call, 1, 0, false, None), (Call, -2, 3, false, Some(0.25))],
    },
    Preset {
        name: "Put Ratio Spread",
        group: "Ratios",
        view: MarketView::Range,
        blurb: "Mildly bearish; sells two puts for each one bought",
        legs: &[(Put, 1, 0, false, None), (Put, -2, -3, false, Some(0.25))],
    },
    Preset {
        name: "Call Backspread",
        group: "Ratios",
        view: MarketView::Bullish,
        blurb: "Strongly bullish; buys two calls for each one sold",
        legs: &[(Call, -1, 0, false, None), (Call, 2, 3, false, Some(0.25))],
    },
    Preset {
        name: "Put Backspread",
        group: "Ratios",
        view: MarketView::Bearish,
        blurb: "Strongly bearish; buys two puts for each one sold",
        legs: &[(Put, -1, 0, false, None), (Put, 2, -3, false, Some(0.25))],
    },
    Preset {
        name: "Synthetic Long",
        group: "Synthetics and Combos",
        view: MarketView::Bullish,
        blurb: "Acts like owning shares",
        legs: &[(Call, 1, 0, false, None), (Put, -1, 0, false, None)],
    },
    Preset {
        name: "Synthetic Short",
        group: "Synthetics and Combos",
        view: MarketView::Bearish,
        blurb: "Acts like shorting shares",
        legs: &[(Call, -1, 0, false, None), (Put, 1, 0, false, None)],
    },
    Preset {
        name: "Risk Reversal",
        group: "Synthetics and Combos",
        view: MarketView::Bullish,
        blurb: "Bullish: sells a put to buy a call",
        legs: &[(Put, -1, -2, false, Some(0.25)), (Call, 1, 2, false, Some(0.25))],
    },
    Preset {
        name: "Jade Lizard",
        group: "Synthetics and Combos",
        view: MarketView::Bullish,
        blurb: "Short put plus a bear call spread; no risk above",
        legs: &[(Put, -1, -2, false, Some(0.30)), (Call, -1, 2, false, Some(0.30)), (Call, 1, 4, false, Some(0.15))],
    },
    Preset {
        name: "Call Calendar",
        group: "Time Spreads",
        view: MarketView::Time,
        blurb: "Price stays near the strike; sells near, buys later",
        legs: &[(Call, -1, 0, false, None), (Call, 1, 0, true, None)],
    },
    Preset {
        name: "Put Calendar",
        group: "Time Spreads",
        view: MarketView::Time,
        blurb: "Same as a call calendar, with puts",
        legs: &[(Put, -1, 0, false, None), (Put, 1, 0, true, None)],
    },
    Preset {
        name: "Call Diagonal",
        group: "Time Spreads",
        view: MarketView::Time,
        blurb: "Calendar with a higher short strike: mildly bullish",
        legs: &[(Call, -1, 2, false, Some(0.30)), (Call, 1, 0, true, None)],
    },
];

/// By name: exact ("Iron Condor", "iron_condor", "iron-condor"), then a prefix, then without "long ".
pub fn named(s: &str) -> Option<&'static Preset> {
    let k = s.to_lowercase().replace('_', " ").replace('-', " ");
    let norm = |x: &str| x.to_lowercase().replace('-', " ");
    PRESETS
        .iter()
        .find(|p| norm(p.name) == k)
        .or_else(|| PRESETS.iter().find(|p| norm(p.name).starts_with(&k)))
        .or_else(|| PRESETS.iter().find(|p| norm(p.name).replace("long ", "") == k))
}
