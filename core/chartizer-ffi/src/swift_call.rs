//! The Swift apps' bridge (`apps/apple/Sources/ChartizerCore/RustCore.swift`, on by default): the
//! platform-neutral functions the Mac and iOS apps run on the Rust core instead of their own Swift copies, one
//! `cz_swift_call` each (`{"fn":"swift.<name>", …}`; the hot paths have direct calls in swift_fast.rs).
//!
//! Numbers never go through decimal text, so nothing is lost on the way: a scalar is its bit pattern as 16 hex digits
//! (as in the golden files), an array of numbers is base64 of its little-endian bytes, and bars are base64 of six
//! numbers each (time, open, high, low, close, volume). A request that can't be read answers `{"error"}`, and a panic
//! answers `{"error":"panic"}`: the Swift side then keeps its own result.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chartizer_core::futures::{self, CurveStructure, Now};
use chartizer_core::indicators::{MaKind, PriceSource, Study, StudyKind, StudyOutput, StudyStyle};
use chartizer_core::options::{self as om, LegKind, OptionLeg, OptionModel, OptionStrategy};
use chartizer_core::portfolio::{self as pf, Dividend, Holding, Input, Portfolio, PortfolioResult, Rebalance, State};
use chartizer_core::{bars, expr, financials, symbols as sm, ta, theme, volume_profile as vp, vwap, Bar, Interval};
use chrono_tz::Tz;
use serde_json::{json, Value};
use std::collections::HashMap;

pub(crate) type R = Result<Value, String>;

pub fn call(v: &Value) -> Value {
    let f = v["fn"].as_str().unwrap_or("").trim_start_matches("swift.").to_string();
    match std::panic::catch_unwind(|| dispatch(&f, v)) {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => json!({ "error": e }),
        Err(_) => json!({ "error": "panic" }),
    }
}

fn dispatch(f: &str, v: &Value) -> R {
    match f {
        f if f.starts_with("broker") => crate::swift_broker::call(f, v),
        "fredSetKey" | "fredStatus" => Ok(crate::fred_call::call(f, v)),
        "study" => study(v),
        "ma" => {
            let k = MaKind::from_name(st(&v["kind"])).ok_or("kind")?;
            Ok(json!({ "out": enc(&k.compute(&dec(&v["x"])?, usize_of(&v["n"])?, &dec(&v["volume"])?)) }))
        }
        "ta" => ta_call(v),
        "clean" => Ok(json!({ "bars": enc_bars(&bars::clean(&dec_bars(&v["bars"])?, flag(&v["despike"]), flag(&v["snapshots"]))) })),
        "resample" => {
            let iv = interval(&v["interval"])?;
            Ok(json!({ "bars": enc_bars(&bars::resample(&dec_bars(&v["bars"])?, iv, zone(&v["tz"])?)) }))
        }
        "aggregate" => Ok(json!({ "bars": enc_bars(&bars::aggregate(&dec_bars(&v["bars"])?, usize_of(&v["size"])?)) })),
        "heikinAshi" => Ok(json!({ "bars": enc_bars(&theme::heikin_ashi(&dec_bars(&v["bars"])?)) })),
        "exprParse" => Ok(json!({ "tree": expr::Expr::parse(st(&v["text"])).map(|e| tree_json(&e)).unwrap_or(Value::Null) })),
        "exprCombine" => expr_combine(v),
        "analyze" => analyze(v),
        "portfolioBuild" => portfolio_build(v),
        // show_event_card: the bubble meant among the chart's (control::event_card, as Linux and Windows pick it).
        "eventCard" => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            Ok(crate::control::event_card(&v["spots"], &v["args"], now))
        }
        // The book "PF:" symbols chart through the router (PortfolioBook.set): `{"text"}` (portfolios.json's text).
        "portfoliosSet" => {
            let f = chartizer_core::portfolios::PortfoliosFile::parse_swift(st(&v["text"])).ok_or("text")?;
            chartizer_data::portfolio::set_portfolios(&f);
            Ok(json!({}))
        }
        // The latest daily series the router built for a portfolio (PortfolioBook.result): `{"id"}` → `{"r": result | null}`.
        "portfolioResult" => Ok(json!({ "r": chartizer_data::portfolio::result_by_id(st(&v["id"])).map(|r| json!({
            "value": r.bars.last().map(|b| b.close), "weights": r.weights.last(), "pnl": r.pnl, "fxRates": r.fx_rates,
            "startedAt": r.started_at, "rebalances": r.rebalances.len() })) })),
        "portfolioLonger" => Ok(result_json(&pf::longer(&result_from(&v["daily"])?, interval(&v["interval"])?))),
        "profile" => {
            let (from, to) = (opt_num(&v["from"])?, opt_num(&v["to"])?);
            let p = vp::build(&dec_bars(&v["bars"])?, int(&v["rows"])?, num(&v["valueArea"])?, from, to);
            Ok(json!({ "profile": p.map(|p| profile_json(&p)).unwrap_or(Value::Null) }))
        }
        "profilesFixed" => {
            let fine = if v["fine"].is_null() { None } else { Some(dec_bars(&v["fine"])?) };
            let ps = vp::fixed(
                &dec_bars(&v["chart"])?,
                fine.as_deref(),
                interval(&v["chartInterval"])?,
                interval(&v["period"])?,
                int(&v["rows"])?,
                num(&v["valueArea"])?,
                flag(&v["utc"]),
            );
            Ok(json!({ "profiles": ps.iter().map(profile_json).collect::<Vec<_>>() }))
        }
        "symbol" => symbol(v),
        "curveStructure" => {
            let c = CurveStructure::new(&dec(&v["prices"])?);
            Ok(json!({ "label": c.label, "up": c.up, "down": c.down, "flat": c.flat }))
        }
        "finKey" => Ok(json!({ "r": financials::key(num(&v["t"])?) })),
        "quarterLabel" => Ok(json!({ "r": financials::quarter_label(num(&v["t"])?) })),
        other => crate::swift_pure::dispatch(other, v).or_else(|| crate::swift_files::dispatch(other, v)).or_else(|| crate::swift_prefs::dispatch(other, v)).or_else(|| crate::swift_fin::dispatch(other, v)).or_else(|| crate::swift_data::dispatch(other, v)).or_else(|| crate::swift_feeds::dispatch(other, v)).or_else(|| crate::swift_options::dispatch(other, v)).or_else(|| crate::swift_curve::dispatch(other, v)).unwrap_or_else(|| Err(format!("unknown fn swift.{other}"))),
    }
}

// MARK: - Encoding

pub(crate) fn hex(x: f64) -> Value {
    Value::String(format!("{:016x}", x.to_bits()))
}

pub(crate) fn opt_hex(x: Option<f64>) -> Value {
    x.map(hex).unwrap_or(Value::Null)
}

/// A scalar: 16 hex digits (the bit pattern), or a plain JSON number (exact for integers).
pub(crate) fn num(v: &Value) -> Result<f64, String> {
    match v {
        Value::String(s) if s.len() == 16 => u64::from_str_radix(s, 16).map(f64::from_bits).map_err(|e| e.to_string()),
        Value::Number(n) => n.as_f64().ok_or_else(|| "number".into()),
        _ => Err(format!("number expected, got {v}")),
    }
}

pub(crate) fn opt_num(v: &Value) -> Result<Option<f64>, String> {
    if v.is_null() { Ok(None) } else { num(v).map(Some) }
}

pub(crate) fn int(v: &Value) -> Result<i64, String> {
    v.as_i64().ok_or_else(|| format!("integer expected, got {v}"))
}

pub(crate) fn usize_of(v: &Value) -> Result<usize, String> {
    v.as_u64().map(|n| n as usize).ok_or_else(|| format!("count expected, got {v}"))
}

pub(crate) fn flag(v: &Value) -> bool {
    v.as_bool().unwrap_or(false)
}

pub(crate) fn st(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

pub(crate) fn interval(v: &Value) -> Result<Interval, String> {
    Interval::from_name(st(v)).ok_or_else(|| format!("interval {v}"))
}

/// An IANA zone the Swift side named (its TimeZone's identifier); unknown ones fail, and Swift keeps its own path.
pub(crate) fn zone(v: &Value) -> Result<Tz, String> {
    st(v).parse::<Tz>().map_err(|_| format!("time zone {v}"))
}

pub(crate) fn enc(x: &[f64]) -> Value {
    let mut b = Vec::with_capacity(x.len() * 8);
    for v in x {
        b.extend_from_slice(&v.to_le_bytes());
    }
    Value::String(B64.encode(b))
}

pub(crate) fn dec(v: &Value) -> Result<Vec<f64>, String> {
    let b = B64.decode(st(v)).map_err(|e| e.to_string())?;
    if b.len() % 8 != 0 {
        return Err("numbers: length".into());
    }
    Ok(b.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect())
}

pub(crate) fn enc_bars(b: &[Bar]) -> Value {
    let mut x = Vec::with_capacity(b.len() * 6);
    for bar in b {
        x.extend_from_slice(&[bar.time, bar.open, bar.high, bar.low, bar.close, bar.volume]);
    }
    enc(&x)
}

pub(crate) fn dec_bars(v: &Value) -> Result<Vec<Bar>, String> {
    let x = dec(v)?;
    if x.len() % 6 != 0 {
        return Err("bars: length".into());
    }
    Ok(x.chunks_exact(6).map(|c| Bar { time: c[0], open: c[1], high: c[2], low: c[3], close: c[4], volume: c[5] }).collect())
}

// MARK: - Indicators

/// `{"study":{"kind","params","color","source"?,"maType"?,"vw"?:{"anchor"?,"bands","fill"}},"bars","intraday","utc"}`.
fn study(v: &Value) -> R {
    let study = study_from(&v["study"])?;
    let out = study.compute_sessions(&dec_bars(&v["bars"])?, flag(&v["intraday"]), flag(&v["utc"]));
    Ok(output_json(&out))
}

/// A study as the Swift side describes it: `{"kind","params","color","source"?,"maType"?,"vw"?}` (also the batch
/// call's entries, swift_fast.rs).
pub(crate) fn study_from(s: &Value) -> Result<Study, String> {
    let kind = StudyKind::from_name(st(&s["kind"])).ok_or_else(|| format!("kind {}", s["kind"]))?;
    let mut study = Study::new(kind);
    study.params = dec(&s["params"])?;
    study.color = st(&s["color"]).to_string();
    let source = match s["source"].as_str() {
        Some(x) => Some(PriceSource::from_name(x).ok_or("source")?),
        None => None,
    };
    let ma_type = match s["maType"].as_str() {
        Some(x) => Some(MaKind::from_name(x).ok_or("maType")?),
        None => None,
    };
    study.style = (source.is_some() || ma_type.is_some()).then(|| StudyStyle { source, ma_type, ..Default::default() });
    study.vwap = if s["vw"].is_null() { None } else { Some(vwap::VwapOptions::from_json(&s["vw"]).map_err(|_| "vw")?) };
    Ok(study)
}

pub(crate) fn output_json(o: &StudyOutput) -> Value {
    json!({
        "lines": o.lines.iter().map(|l| {
            let mut m = json!({"name": l.name, "values": enc(&l.values), "color": l.color, "style": l.style.name(),
                               "width": hex(l.width), "hidden": l.hidden});
            if let Some(c) = &l.colors {
                m["colors"] = json!(c);
            }
            m
        }).collect::<Vec<_>>(),
        "levels": enc(&o.levels),
        "range": o.range.map(|r| json!([hex(r.0), hex(r.1)])).unwrap_or(Value::Null),
        "fills": o.fills.iter().map(|f| json!([f.0, f.1, f.2])).collect::<Vec<_>>(),
    })
}

/// The building blocks, for the Swift-against-Rust checks: `{"f","x","n"}` or `{"f":"atr"|"trueRange","bars","n"}`.
fn ta_call(v: &Value) -> R {
    let n = v["n"].as_u64().unwrap_or(1) as usize;
    let f = st(&v["f"]);
    let out = match f {
        "trueRange" => ta::true_range(&dec_bars(&v["bars"])?),
        "atr" => ta::atr(&dec_bars(&v["bars"])?, n),
        _ => {
            let x = dec(&v["x"])?;
            match f {
                "sma" => ta::sma(&x, n),
                "ema" => ta::ema(&x, n),
                "rma" => ta::rma(&x, n),
                "wma" => ta::wma(&x, n),
                "stdev" => ta::stdev(&x, n),
                "highest" => ta::highest(&x, n),
                "lowest" => ta::lowest(&x, n),
                "rsi" => ta::rsi(&x, n),
                "change" => ta::change(&x, n),
                other => return Err(format!("ta {other}")),
            }
        }
    };
    Ok(json!({ "out": enc(&out) }))
}

// MARK: - Formulas

/// `{"n":hex}`, `{"s":ticker}`, `{"u":"-","e":…}`, `{"b":op,"l":…,"r":…}`.
fn tree_json(e: &expr::Expr) -> Value {
    match e {
        expr::Expr::Num(n) => json!({ "n": hex(*n) }),
        expr::Expr::Sym(s) => json!({ "s": s }),
        expr::Expr::Neg(x) => json!({ "u": "-", "e": tree_json(x) }),
        expr::Expr::Bin(c, a, b) => json!({ "b": c.to_string(), "l": tree_json(a), "r": tree_json(b) }),
    }
}

pub(crate) fn tree_from(v: &Value) -> Result<expr::Expr, String> {
    if let Some(s) = v.get("s").and_then(|s| s.as_str()) {
        return Ok(expr::Expr::Sym(s.into()));
    }
    if !v["n"].is_null() {
        return Ok(expr::Expr::Num(num(&v["n"])?));
    }
    if !v["u"].is_null() {
        return Ok(expr::Expr::Neg(Box::new(tree_from(&v["e"])?)));
    }
    let op = st(&v["b"]).chars().next().ok_or("formula node")?;
    Ok(expr::Expr::Bin(op, Box::new(tree_from(&v["l"])?), Box::new(tree_from(&v["r"])?)))
}

/// `{"tree","series":{ticker:{"keys","bars"}},"times"}`: each leaf's bars by bucketed time.
fn expr_combine(v: &Value) -> R {
    let e = tree_from(&v["tree"])?;
    let mut series: HashMap<String, HashMap<u64, Bar>> = HashMap::new();
    for (sym, s) in v["series"].as_object().ok_or("series")? {
        let (keys, b) = (dec(&s["keys"])?, dec_bars(&s["bars"])?);
        if keys.len() != b.len() {
            return Err("series: lengths".into());
        }
        series.insert(sym.clone(), keys.iter().map(|k| k.to_bits()).zip(b).collect());
    }
    Ok(json!({ "bars": enc_bars(&expr::combine(&e, &series, &dec(&v["times"])?)) }))
}

// MARK: - Options

/// `{"strategy":{"legs":[{"kind","q","k","e","p","iv"}],"multiplier","model","rate","yield"},"spot","date","shift",
/// "range"?:[lo,hi],"points"}` → OptionStrategy::analyze.
fn analyze(v: &Value) -> R {
    let stg = strategy_from(&v["strategy"])?;
    let range = match v["range"].as_array() {
        Some(r) if r.len() == 2 => Some((num(&r[0])?, num(&r[1])?)),
        _ => None,
    };
    let a = stg.analyze(num(&v["spot"])?, num(&v["date"])?, num(&v["shift"])?, range, usize_of(&v["points"])?);
    let g = a.greeks;
    Ok(json!({
        "cost": hex(a.cost), "maxProfit": opt_hex(a.max_profit), "maxLoss": opt_hex(a.max_loss),
        "breakevens": enc(&a.breakevens), "pop": opt_hex(a.prob_profit),
        "greeks": [hex(g.delta), hex(g.gamma), hex(g.theta), hex(g.vega), hex(g.rho)], "expiry": opt_hex(a.expiry),
        "prices": enc(&a.prices), "atExpiry": enc(&a.at_expiry), "atDate": enc(&a.at_date),
        "rows": chartizer_core::options_view::stat_rows(&a), "note": chartizer_core::options_view::stats_note(&stg),
    }))
}

/// `{"legs":[{"kind","q","k","e","p","iv"}],"multiplier","model","rate","yield"}`.
pub(crate) fn strategy_from(s: &Value) -> Result<OptionStrategy, String> {
    let mut stg = OptionStrategy::new("");
    stg.multiplier = num(&s["multiplier"])?;
    stg.model = if st(&s["model"]) == "black76" { OptionModel::Black76 } else { OptionModel::Bsm };
    stg.rate = num(&s["rate"])?;
    stg.yield_ = num(&s["yield"])?;
    stg.legs = s["legs"]
        .as_array()
        .ok_or("legs")?
        .iter()
        .map(|l| {
            Ok(OptionLeg {
                kind: LegKind::from_code(st(&l["kind"])).ok_or("leg kind")?,
                quantity: int(&l["q"])?,
                strike: num(&l["k"])?,
                expiry: num(&l["e"])?,
                price: num(&l["p"])?,
                iv: num(&l["iv"])?,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(stg)
}

/// OptionMath's scalar functions, for `cz_option_math`.
pub fn option_math(op: i32, call: bool, a: [f64; 7], out: &mut [f64; 5]) -> i32 {
    let right = if call { om::OptionRight::Call } else { om::OptionRight::Put };
    let [s, k, t, r, q, x, _] = a;
    match op {
        0 => out[0] = om::price(right, s, k, t, r, q, x),
        1 => {
            let g = om::greeks(right, s, k, t, r, q, x);
            *out = [g.delta, g.gamma, g.theta, g.vega, g.rho];
        }
        2 => match om::implied_vol(right, x, s, k, t, r, q) {
            Some(v) => out[0] = v,
            None => return 0,
        },
        3 => out[0] = om::ncdf(s),
        4 => out[0] = om::npdf(s),
        5 => out[0] = om::years(s, k),
        6 => out[0] = om::intrinsic(right, s, k),
        _ => return -1,
    }
    1
}

// MARK: - Portfolios

fn portfolio_from(v: &Value) -> Result<Portfolio, String> {
    Ok(Portfolio {
        name: st(&v["name"]).into(),
        holdings: v["holdings"]
            .as_array()
            .ok_or("holdings")?
            .iter()
            .map(|h| {
                Ok(Holding {
                    symbol: st(&h["symbol"]).into(),
                    weight: num(&h["weight"])?,
                    short: flag(&h["short"]),
                    currency: h["currency"].as_str().map(String::from),
                })
            })
            .collect::<Result<_, String>>()?,
        start: num(&v["start"])?,
        start_value: num(&v["startValue"])?,
        rebalance: Rebalance::from_name(st(&v["rebalance"])).ok_or("rebalance")?,
        dividends: flag(&v["dividends"]),
        base: st(&v["base"]).into(),
    })
}

fn state_json(s: &State) -> Value {
    json!({"shares": enc(&s.shares), "cash": hex(s.cash), "paid": enc(&s.paid), "geoBase": enc(&s.geo_base), "period": s.period})
}

fn state_from(v: &Value) -> Result<State, String> {
    Ok(State { shares: dec(&v["shares"])?, cash: num(&v["cash"])?, paid: dec(&v["paid"])?, geo_base: dec(&v["geoBase"])?, period: int(&v["period"])? })
}

fn result_json(r: &PortfolioResult) -> Value {
    json!({
        "bars": enc_bars(&r.bars), "geometric": enc_bars(&r.geometric), "weights": r.weights.iter().map(|w| enc(w)).collect::<Vec<_>>(),
        "pnl": enc(&r.pnl), "cash": hex(r.cash), "startedAt": opt_hex(r.started_at), "rebalances": enc(&r.rebalances),
        "interval": r.interval.name(), "shares": enc(&r.shares), "fxRates": enc(&r.fx_rates),
        "states": r.states.iter().map(state_json).collect::<Vec<_>>(),
    })
}

fn result_from(v: &Value) -> Result<PortfolioResult, String> {
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    Ok(PortfolioResult {
        bars: dec_bars(&v["bars"])?,
        geometric: dec_bars(&v["geometric"])?,
        weights: list("weights").iter().map(dec).collect::<Result<_, _>>()?,
        pnl: dec(&v["pnl"])?,
        cash: num(&v["cash"])?,
        started_at: opt_num(&v["startedAt"])?,
        rebalances: dec(&v["rebalances"])?,
        interval: interval(&v["interval"])?,
        shares: dec(&v["shares"])?,
        fx_rates: dec(&v["fxRates"])?,
        states: list("states").iter().map(state_from).collect::<Result<_, _>>()?,
    })
}

/// `{"portfolio","bars":[…],"fx":[…|null],"dividends":[{"t","v"}…],"interval","tz","daily"?}`; with `daily`, an
/// intraday series starts where the daily one stood the day before (PortfolioEngine.resumeState).
fn portfolio_build(v: &Value) -> R {
    let p = portfolio_from(&v["portfolio"])?;
    let tz = zone(&v["tz"])?;
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let input = Input {
        bars: list("bars").iter().map(dec_bars).collect::<Result<_, _>>()?,
        fx: list("fx").iter().map(|f| if f.is_null() { Ok(None) } else { dec_bars(f).map(Some) }).collect::<Result<_, _>>()?,
        dividends: list("dividends")
            .iter()
            .map(|d| {
                d.as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|e| Ok(Dividend { time: num(&e["t"])?, value: opt_num(&e["v"])? }))
                    .collect::<Result<Vec<_>, String>>()
            })
            .collect::<Result<_, _>>()?,
    };
    let iv = interval(&v["interval"])?;
    let r = if v["daily"].is_null() {
        pf::build(&p, &input, iv, tz, None)
    } else {
        let daily = result_from(&v["daily"])?;
        let resume = |t: f64| pf::intraday_resume(&daily, t, tz);
        pf::build(&p, &input, iv, tz, Some(&resume))
    };
    Ok(result_json(&r))
}

// MARK: - Volume profiles

fn profile_json(p: &vp::Profile) -> Value {
    json!({
        "start": hex(p.start), "end": hex(p.end), "lo": hex(p.lo), "step": hex(p.step),
        "up": enc(&p.rows.iter().map(|r| r.up).collect::<Vec<_>>()), "down": enc(&p.rows.iter().map(|r| r.down).collect::<Vec<_>>()),
        "poc": p.poc, "vaLow": p.va_low, "vaHigh": p.va_high,
    })
}

// MARK: - Symbols

/// `{"op","raw","t","tz"}`: SymbolMap's translations (`t`, `tz`: the clock and the device's zone, for futures years).
fn symbol(v: &Value) -> R {
    let raw = st(&v["raw"]);
    let now = || -> Result<Now, String> { Ok(Now::new(num(&v["t"])?, zone(&v["tz"])?)) };
    let opt = |s: Option<String>| s.map(Value::String).unwrap_or(Value::Null);
    let r = match st(&v["op"]) {
        "yahoo" => json!(sm::yahoo(raw, now()?)),
        "display" => json!(sm::display(raw)),
        "fred" => opt(sm::fred_series(raw)),
        "cnbc" => opt(sm::cnbc_symbol(raw)),
        "dvol" => opt(sm::dvol_currency(raw).map(String::from)),
        "cryptoProduct" => opt(sm::crypto_product(raw)),
        "isPerp" => json!(sm::is_perp(raw)),
        "unsupported" => json!(sm::unsupported(raw)),
        "hasFinancials" => json!(sm::has_financials(raw, now()?)),
        "hasExtended" => json!(sm::has_extended_session(raw, now()?)),
        "multiplier" => hex(futures::multiplier(raw, now()?)),
        "cap" => opt(sm::cap_series(raw).map(String::from)),
        "yahooContract" => opt(futures::yahoo_contract(raw, now()?)),
        other => return Err(format!("symbol op {other}")),
    };
    Ok(json!({ "r": r }))
}

// MARK: - Data

pub(crate) fn data_num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_round_trip() {
        let x = [0.1, f64::NAN, -0.0, f64::INFINITY, 1e-310, 123.456];
        let back = dec(&enc(&x)).unwrap();
        assert!(x.iter().zip(&back).all(|(a, b)| a.to_bits() == b.to_bits()));
        assert_eq!(num(&hex(0.1)).unwrap(), 0.1);
    }

    #[test]
    fn studies_and_errors() {
        let b: Vec<Bar> = (0..50)
            .map(|i| Bar { time: 1.7e9 + i as f64 * 86400.0, open: 10.0 + i as f64, high: 11.0 + i as f64, low: 9.0 + i as f64, close: 10.5 + i as f64, volume: 100.0 })
            .collect();
        let r = call(&json!({"fn": "swift.study", "study": {"kind": "RSI", "params": enc(&[14.0]), "color": "#fff"}, "bars": enc_bars(&b), "intraday": false}));
        assert_eq!(r["lines"][0]["name"], "RSI", "{r}");
        assert!(call(&json!({"fn": "swift.study", "study": {"kind": "nope"}}))["error"].is_string());
        assert!(call(&json!({"fn": "swift.resample", "bars": enc_bars(&b), "interval": "W", "tz": "Not/AZone"}))["error"].is_string());
        let e = call(&json!({"fn": "swift.exprParse", "text": "(NVDA+AMD)/2"}));
        assert_eq!(tree_from(&e["tree"]).unwrap(), expr::Expr::parse("(NVDA+AMD)/2").unwrap());
    }
}
