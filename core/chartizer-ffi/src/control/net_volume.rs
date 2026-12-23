//! get_net_volume's checks and answer.

use super::*;

/// get_net_volume's option checks.
pub(super) fn check_options(a: &Args) -> Result<(), String> {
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
    f.find(n).map(|p| p.symbol())
}

/// get_net_volume's answer: the bars (net, gross, each holding), the options and the venues counted.
pub(super) fn answer(sym: &str, iv: Interval, o: &chartizer_core::net_volume::NetVolumeOptions, d: &chartizer_core::net_volume::NetVolumeData, times: &[u64]) -> Value {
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
