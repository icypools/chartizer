//! The data commands of a shell that routes its bars through the core (the Mac's RoutedProvider over
//! routeBars / routeQuotes): `state.route` holds what RustRoute hands those calls (`brokers`, `eth`, `tz`), so get_bars, get_quotes, get_net_volume and get_portfolio_series read the same data the charts
//! show, and the broker hub's state comes back as
//! `changes.route`, as after its own calls. get_volume_profile with
//! `state.macProfile` (`{studies: [{id, kind, params, period?}], bars: enc, symbol, interval}`: the Store's studies and
//! chart bars) builds the profiles here, from the dates asked and the finer bars it fetches, in the Mac's answer.

use super::*;
use chartizer_core::volume_profile as vp;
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

pub(super) fn handles(name: &str, state: &Value) -> bool {
    name == "get_volume_profile" && state["macProfile"].is_object()
}

pub(super) fn run(ctx: &mut Ctx, name: &str, a: &Args) -> Option<R> {
    handles(name, ctx.state).then(|| volume_profile(ctx, a))
}

/// A date given as ISO 8601 (with a zone) or as yyyy-MM-dd (midnight in the shell's zone).
fn date(s: &str, tz: chrono_tz::Tz) -> Option<f64> {
    let s = s.trim();
    let plain = s.len() == 10 && s.as_bytes().get(4) == Some(&b'-');
    if !plain && !s.contains('T') {
        return None;
    }
    let t = parse_time(&json!(s))?;
    if !plain {
        return Some(t);
    }
    let off = chartizer_core::timezones::seconds_from_gmt(tz, t) as f64;
    let first = t - off;
    Some(t - chartizer_core::timezones::seconds_from_gmt(tz, first) as f64)
}

fn volume_profile(ctx: &mut Ctx, a: &Args) -> R {
    let m = &ctx.state["macProfile"];
    let key = a.need("id")?;
    let studies = m["studies"].as_array().cloned().unwrap_or_default();
    let st = studies
        .iter()
        .find(|s| s["id"].as_str().is_some_and(|i| i == key.to_uppercase()))
        .or_else(|| study_kind(&key).and_then(|k| studies.iter().find(|s| s["kind"].as_str() == Some(k.name()))))
        .ok_or_else(|| format!("No indicator {key} on the chart"))?;
    let kind = st["kind"].as_str().and_then(StudyKind::from_name);
    if !matches!(kind, Some(StudyKind::VpFixed | StudyKind::VpVisible)) {
        return Err(format!("{} is not a volume profile", st["kind"].as_str().unwrap_or("?")));
    }
    let fixed_kind = kind == Some(StudyKind::VpFixed);
    let bars = crate::swift_call::dec_bars(&m["bars"])?;
    let iv = m["interval"].as_str().and_then(Interval::typed).unwrap_or(session::defaults::INTERVAL);
    let sym = m["symbol"].as_str().unwrap_or("").to_string();
    if bars.is_empty() {
        return Err("No bars on the chart yet".into());
    }
    let param = |i: usize| st["params"][i].as_f64().or_else(|| kind.and_then(|k| k.params().get(i).map(|p| p.1))).unwrap_or(0.0);
    let (rows, va) = ((param(0).round() as i64).max(1), param(1));
    let period = st["period"].as_str().and_then(Interval::from_name).unwrap_or_else(|| vp::default_period(iv));
    let src_period = if fixed_kind { period } else { vp::PERIODS.iter().rev().find(|p| vp::span(**p) <= vp::span(iv) * 150.0).copied().unwrap_or(Interval::D1) };
    let src = vp::source(src_period, iv);
    let route = routed(ctx);
    let fine: Option<Vec<Bar>> = match (&route, src) {
        (Some(r), Some(s)) => r.bars(&sym, s).ok(),
        (None, Some(s)) if !ctx.demo => chartizer_data::bars(&sym, s, false).ok(),
        _ => None,
    };
    let tz = route.as_ref().map(|r| r.tz).unwrap_or_else(chartizer_core::timezones::local_zone);
    let utc = chartizer_core::symbols::crypto_product(&sym.trim().to_uppercase()).is_some();
    let profiles: Vec<vp::Profile> = if fixed_kind {
        let ps = vp::fixed(&bars, fine.as_deref(), iv, period, rows, va, utc);
        let n = a.f64("count").map(|c| c.max(1.0) as usize).unwrap_or(1);
        ps[ps.len().saturating_sub(n)..].to_vec()
    } else {
        let from = a.str("from").and_then(|s| date(&s, tz)).unwrap_or(bars[bars.len().saturating_sub(150)].time);
        let to = a.str("to").and_then(|s| date(&s, tz));
        let src_bars: &[Bar] = match &fine {
            Some(f) if f.first().is_some_and(|b| b.time <= from) => f,
            _ => &bars,
        };
        vp::build(src_bars, rows, va, Some(from), to).into_iter().collect()
    };
    if let Some(r) = route {
        r.finish(ctx);
    }
    let source = match src {
        Some(s) if fine.is_none() => format!("chart bars ({} not available)", s.name()),
        Some(s) => format!("{} bars", s.name()),
        None => format!("chart bars ({})", iv.name()),
    };
    let with_rows = a.bool("rows") != Some(false);
    let ps: Vec<Value> = profiles
        .iter()
        .map(|p| {
            let mut d = json!({"start": iso(p.start), "end": iso(p.end), "poc": p.poc_price(), "value_area_high": p.vah(), "value_area_low": p.val(),
                "total_volume": p.total()});
            if with_rows {
                d["rows"] = json!(p
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(k, r)| json!({"low": p.price(k as f64), "high": p.price(k as f64 + 1.0), "up": r.up, "down": r.down}))
                    .collect::<Vec<_>>());
            }
            d
        })
        .collect();
    Ok(json!({"source": source, "profiles": ps}))
}

/// get_net_volume's option checks as the Mac words them.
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

/// get_net_volume in the Mac's shape: the bars (net, gross, each holding) and the venues counted.
pub(super) fn net_volume_answer(sym: &str, iv: Interval, d: &chartizer_core::net_volume::NetVolumeData, times: &[u64]) -> Value {
    // Whole dollars, as the Mac rounds them.
    let r1 = |v: f64| if v.is_finite() { v.round() } else { 0.0 };
    json!({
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
