//! The data commands of a shell that routes its bars through the core (the Mac's RustRoute over routeBars /
//! routeQuotes): `state.route` holds what those calls take (`brokers`, `eth`, `tz`), so get_bars, get_quotes,
//! get_net_volume and get_portfolio_series read the same data the charts show, and the broker hub's state comes back
//! as `changes.route`, as after its own calls. And get_net_volume's checks and answer.

use super::*;
use chartizer_core::Bar;
use chartizer_data::router::{self, Route};

/// The shell's routing for one command.
pub(super) struct Routed {
    pub(super) r: Route,
    pub(super) tz: chrono_tz::Tz,
}

/// `state.route` set up for the router (feed picks, broker transport, known currencies).
pub(super) fn routed(ctx: &Ctx) -> Option<Routed> {
    let v = &ctx.state["route"];
    if !v.is_object() {
        return None;
    }
    let r = crate::swift_data::route_setup(v);
    Some(Routed { r, tz: crate::swift_data::route_tz(v) })
}

impl Routed {
    /// A symbol's bars as the shell's charts get them (portfolios, formulas and plain symbols).
    pub(super) fn bars(&self, symbol: &str, iv: Interval) -> Result<Vec<Bar>, chartizer_data::DataError> {
        router::bars(symbol, iv, self.r, self.tz)
    }

    pub(super) fn quotes(&self, symbols: &[String]) -> std::collections::HashMap<String, chartizer_data::Quote> {
        router::quotes(symbols, self.r, self.tz)
    }

    /// Hands the broker hub's state back to the shell.
    pub(super) fn finish(self, ctx: &mut Ctx) {
        ctx.changes.insert("route".into(), crate::swift_data::route_reply(json!({}), self.r));
    }
}

/// get_net_volume's option checks.
pub(super) fn check_nv_options(a: &Args) -> Result<(), String> {
    if let Some(m) = a.str("mode") {
        if !["net", "gross", "holdings"].contains(&m.as_str()) {
            return Err("mode: net, gross or holdings".into());
        }
    }
    use chartizer_core::crypto::Venue;
    for v in a.0["exclude_venues"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !Venue::ALL.iter().any(|x| x.code().eq_ignore_ascii_case(v) || x.title().eq_ignore_ascii_case(v)) {
            let all: Vec<&str> = Venue::ALL.iter().map(|x| x.title()).collect();
            return Err(format!("Unknown venue {v}: {}", all.join(", ")));
        }
    }
    Ok(())
}

/// The "PF:" symbol of a portfolio named by its name or symbol (Store.portfolio), from `state.portfolios`.
pub(super) fn portfolio_symbol(ctx: &Ctx, n: &str) -> Option<String> {
    let f = chartizer_core::portfolios::PortfoliosFile::parse(&ctx.portfolios_text());
    let n = n.trim();
    f.portfolios.iter().find(|p| p.name.eq_ignore_ascii_case(n) || p.symbol().eq_ignore_ascii_case(n)).map(|p| p.symbol())
}

/// get_net_volume's answer: the bars (net, gross, each holding), the options and the venues counted.
pub(super) fn net_volume_answer(sym: &str, iv: Interval, o: &chartizer_core::net_volume::NetVolumeOptions, d: &chartizer_core::net_volume::NetVolumeData, times: &[u64]) -> Value {
    // Whole dollars.
    let r1 = |v: f64| if v.is_finite() { v.round() } else { 0.0 };
    let note = d.note();
    json!({
        "options": o.to_json(),
        "note": note.as_ref().map(|x| x.0.clone()),
        "detail": note.map(|x| x.1),
        "symbol": sym,
        "timeframe": iv.name(),
        "bars": times.iter().map(|t| json!({
            "time": iso(f64::from_bits(*t)),
            "net": r1(d.net.get(t).copied().unwrap_or(0.0)),
            "gross": r1(d.gross.get(t).copied().unwrap_or(0.0)),
            "by_holding": d.holdings.iter().map(|(n, s)| (n.clone(), json!(r1(s.get(t).copied().unwrap_or(0.0))))).collect::<Map<_, _>>(),
        })).collect::<Vec<_>>(),
        "venues": d.venues.iter().map(|r| json!({"coin": r.coin, "counted": r.counted, "left_out": r.left_out, "filtered_bars": r.filtered})).collect::<Vec<_>>(),
    })
}
