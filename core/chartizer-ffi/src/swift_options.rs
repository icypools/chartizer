//! Option chains for the Swift apps (Options.swift): loading one (chartizer_data::options: the source, the expiry, the
//! cache), pricing a chain, the venue of a chart symbol and the expiry-day helpers. Numbers go back as bit patterns.
//! The strategy builder's logic too (options_view: legs from the chain or the model, presets, strike lists): chains
//! come back as `swiftChain` arrays, legs as `strategyJSON`'s.

use crate::swift_call::{dec, hex, int, num, st, strategy_from, R};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chartizer_core::option_chain::{self as oc, OptionChain, OptionContract, OptionVenue};
use chartizer_core::options::{Greeks, LegKind, OptionLeg, OptionModel, OptionRight};
use chartizer_core::options_view::{self as ov, LegEdit};
use chartizer_core::presets;
use chartizer_core::swift_json;
use serde_json::{json, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    Some(match f {
        "optYahoo" => yahoo(v),
        "optDeribit" => deribit(v),
        "optPrice" => price(v),
        "optVenue" => venue(v),
        "optDay" => day(v),
        "optPresets" => Ok(presets_table()),
        "optNamed" => Ok(json!({ "r": presets::named(st(&v["s"])).map(|p| p.name) })),
        "optLater" => later(v),
        "optAddLeg" => add_leg(v),
        "optTheoLeg" => theo_leg(v),
        "optPresetLegs" => preset_legs(v),
        "optSetStrike" => set_strike(v),
        "optAtm" => atm(v),
        "optNum" => numbers(v),
        "optTable" => table(v),
        "optCell" => cell(v),
        "optMoney" => num(&v["v"]).map(|x| json!({ "money": ov::compact_money(x), "signed": ov::compact_signed(x) })),
        "optPayoff" => payoff(v),
        // {phone, multiplier} → the window's words; {strikes} → "±15 Strikes", {shift} → "+10%".
        "optWords" => Ok(ov::words(v["phone"].as_bool().unwrap_or(false), v["multiplier"].as_f64().unwrap_or(100.0))),
        "optText" => Ok(json!({ "r": v["strikes"].as_u64().map(|n| ov::strikes_text(n as usize)).or_else(|| v["shift"].as_f64().map(ov::iv_shift_text)) })),
        _ => return None,
    })
}

/// Bytes Swift fetched (base64) read as `JSONSerialization` reads them.
fn body(v: &Value) -> Option<Value> {
    let bytes = B64.decode(v.as_str()?).ok()?;
    swift_json::parse_serialization(std::str::from_utf8(&bytes).ok()?)
}

fn opt(x: Option<f64>) -> Value {
    x.map(hex).unwrap_or(Value::Null)
}

fn opt_num(v: &Value) -> Result<Option<f64>, String> {
    if v.is_null() { Ok(None) } else { num(v).map(Some) }
}

fn contract_json(c: &OptionContract) -> Value {
    json!({
        "id": c.id, "right": if c.right == OptionRight::Call { "C" } else { "P" }, "strike": hex(c.strike), "expiry": hex(c.expiry),
        "bid": opt(c.bid), "ask": opt(c.ask), "last": opt(c.last), "change": opt(c.change), "volume": c.volume,
        "openInterest": c.open_interest, "sourceIV": opt(c.source_iv), "iv": opt(c.iv), "theo": opt(c.theo),
        "greeks": c.greeks.as_ref().map(|g| [g.delta, g.gamma, g.theta, g.vega, g.rho].map(hex)),
    })
}

/// The chain the Options window shows for `symbol` (the expiry nearest a month out when none is asked for), or what a
/// future's strategies are priced from.
pub fn load(symbol: &str, expiry: Option<f64>) -> Value {
    if let OptionVenue::Futures(_) = chartizer_data::option_venue(symbol) {
        return match chartizer_data::futures_options_base(symbol) {
            Ok((s, spot, iv)) => json!({ "futures": { "spot": hex(spot), "iv": hex(iv), "rate": hex(s.rate), "multiplier": hex(s.multiplier) } }),
            Err(e) => json!({ "failed": e }),
        };
    }
    match chartizer_data::options(symbol, expiry) {
        Ok(c) => json!({ "chain": chain_json(&c) }),
        Err(e) => json!({ "failed": e.to_string() }),
    }
}

fn chain_json(c: &OptionChain) -> Value {
    json!({
        "symbol": c.symbol, "underlying": hex(c.underlying), "expiries": c.expiries.iter().map(|t| hex(*t)).collect::<Vec<_>>(),
        "expiry": hex(c.expiry), "calls": c.calls.iter().map(contract_json).collect::<Vec<_>>(),
        "puts": c.puts.iter().map(contract_json).collect::<Vec<_>>(), "source": c.source, "asOf": hex(c.as_of),
        "rate": hex(c.rate), "yield": hex(c.yield_), "model": if c.model == OptionModel::Black76 { "black76" } else { "bsm" },
        "multiplier": hex(c.multiplier),
    })
}

fn chain_or_error(r: Result<OptionChain, String>) -> R {
    Ok(match r {
        Ok(c) => json!({ "chain": chain_json(&c) }),
        Err(e) => json!({ "failed": e }),
    })
}

/// `{"body", "symbol", "rate", "t"}` → `{"chain"}` (not priced) or `{"failed"}` (the message).
fn yahoo(v: &Value) -> R {
    let o = body(&v["body"]).unwrap_or(Value::Null);
    chain_or_error(oc::parse_yahoo(&o, v["symbol"].as_str().unwrap_or(""), num(&v["rate"])?, num(&v["t"])?))
}

/// `{"body", "symbol", "cur", "expiry"?, "t"}` → `{"chain"}` (not priced) or `{"failed"}`.
fn deribit(v: &Value) -> R {
    let o = body(&v["body"]).unwrap_or(Value::Null);
    let rows: &[Value] = o.get("result").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let cur = v["cur"].as_str().unwrap_or("");
    chain_or_error(oc::parse_deribit(rows, v["symbol"].as_str().unwrap_or(""), cur, opt_num(&v["expiry"])?, num(&v["t"])?))
}

/// `{"underlying", "rate", "carry", "t", "contracts": [[right "C"/"P", strike, expiry, bid, ask, last, sourceIV]]}` →
/// per contract `[iv, delta, gamma, theta, vega, rho, theo]` (null where there is none; the greeks and theo only when
/// the IV is above 0).
fn price(v: &Value) -> R {
    let mut cs = vec![];
    for c in v["contracts"].as_array().into_iter().flatten() {
        let f = |i: usize| opt_num(&c[i]);
        cs.push(OptionContract {
            id: String::new(),
            right: if c[0].as_str() == Some("C") { OptionRight::Call } else { OptionRight::Put },
            strike: num(&c[1])?,
            expiry: num(&c[2])?,
            bid: f(3)?,
            ask: f(4)?,
            last: f(5)?,
            change: None,
            volume: None,
            open_interest: None,
            source_iv: f(6)?,
            iv: None,
            greeks: None,
            theo: None,
        });
    }
    // The carry is the chain's (the yield, or the rate for Black-76): pricing takes it from the model.
    let mut chain = OptionChain {
        symbol: String::new(),
        underlying: num(&v["underlying"])?,
        expiries: vec![],
        expiry: 0.0,
        calls: cs,
        puts: vec![],
        source: String::new(),
        as_of: 0.0,
        rate: num(&v["rate"])?,
        yield_: num(&v["carry"])?,
        model: OptionModel::Bsm,
        multiplier: 1.0,
        currency: String::new(),
    };
    chain.price(num(&v["t"])?);
    let out: Vec<Value> = chain
        .calls
        .iter()
        .map(|c| {
            let g = c.greeks.as_ref();
            json!([opt(c.iv), opt(g.map(|g| g.delta)), opt(g.map(|g| g.gamma)), opt(g.map(|g| g.theta)), opt(g.map(|g| g.vega)), opt(g.map(|g| g.rho)), opt(c.theo)])
        })
        .collect();
    Ok(json!({ "r": out }))
}

/// `{"raw"}` → `{"kind": yahoo|deribit|futures|none, "value"}`.
fn venue(v: &Value) -> R {
    Ok(match chartizer_data::option_venue(st(&v["raw"])) {
        OptionVenue::Yahoo(s) => json!({ "kind": "yahoo", "value": s }),
        OptionVenue::Deribit(s) => json!({ "kind": "deribit", "value": s }),
        OptionVenue::Futures(s) => json!({ "kind": "futures", "value": s }),
        OptionVenue::None => json!({ "kind": "none" }),
    })
}

/// `{"op": "closeOf"|"closeOfNy"|"utcDay", "t"}`.
fn day(v: &Value) -> R {
    let t = num(&v["t"])?;
    let r = match v["op"].as_str().unwrap_or("") {
        "closeOf" => oc::close_of(t),
        "closeOfNy" => oc::close_of_ny_day(t),
        "utcDay" => oc::utc_day(t),
        other => return Err(format!("optDay op {other}")),
    };
    Ok(json!({ "r": hex(r) }))
}

// MARK: - Strategy builder

/// A priced chain as Swift sends it: `{symbol, underlying, expiries, expiry, calls, puts, rate, yield, model,
/// multiplier}`, contracts as `[right, strike, expiry, bid, ask, last, sourceIV, iv, greeks (5) | null, theo]`.
fn swift_chain(v: &Value) -> Result<Option<OptionChain>, String> {
    if v.is_null() {
        return Ok(None);
    }
    let contracts = |key: &str| -> Result<Vec<OptionContract>, String> {
        v[key]
            .as_array()
            .ok_or("contracts")?
            .iter()
            .map(|c| {
                let greeks = match c[8].as_array() {
                    Some(g) if g.len() == 5 => Some(Greeks { delta: num(&g[0])?, gamma: num(&g[1])?, theta: num(&g[2])?, vega: num(&g[3])?, rho: num(&g[4])? }),
                    _ => None,
                };
                Ok(OptionContract {
                    id: String::new(),
                    right: if st(&c[0]) == "C" { OptionRight::Call } else { OptionRight::Put },
                    strike: num(&c[1])?,
                    expiry: num(&c[2])?,
                    bid: opt_num(&c[3])?,
                    ask: opt_num(&c[4])?,
                    last: opt_num(&c[5])?,
                    change: if c.get(10).is_some() { opt_num(&c[10])? } else { None },
                    volume: c.get(11).and_then(Value::as_i64),
                    open_interest: c.get(12).and_then(Value::as_i64),
                    source_iv: opt_num(&c[6])?,
                    iv: opt_num(&c[7])?,
                    greeks,
                    theo: opt_num(&c[9])?,
                })
            })
            .collect()
    };
    Ok(Some(OptionChain {
        symbol: st(&v["symbol"]).to_string(),
        underlying: num(&v["underlying"])?,
        expiries: v["expiries"].as_array().ok_or("expiries")?.iter().map(num).collect::<Result<_, _>>()?,
        expiry: num(&v["expiry"])?,
        calls: contracts("calls")?,
        puts: contracts("puts")?,
        source: String::new(),
        as_of: 0.0,
        rate: num(&v["rate"])?,
        yield_: num(&v["yield"])?,
        model: if st(&v["model"]) == "black76" { OptionModel::Black76 } else { OptionModel::Bsm },
        multiplier: num(&v["multiplier"])?,
        currency: String::new(),
    }))
}

fn leg_json(l: &OptionLeg) -> Value {
    json!({ "kind": l.kind.code(), "q": l.quantity, "k": hex(l.strike), "e": hex(l.expiry), "p": hex(l.price), "iv": hex(l.iv) })
}

fn legs_json(legs: &[OptionLeg]) -> Value {
    Value::Array(legs.iter().map(leg_json).collect())
}

fn edit_json(e: LegEdit) -> Value {
    match e {
        LegEdit::Appended => json!(["appended"]),
        LegEdit::Merged(i) => json!(["merged", i]),
        LegEdit::Removed(i) => json!(["removed", i]),
    }
}

fn kind_of(v: &Value) -> Result<LegKind, String> {
    LegKind::from_code(st(v)).ok_or_else(|| format!("leg kind {v}"))
}

fn preset_of(v: &Value) -> Result<&'static presets::Preset, String> {
    presets::PRESETS.iter().find(|p| p.name == st(v)).ok_or_else(|| format!("preset {v}"))
}

/// Every preset in Swift's order: `{name, group, view, blurb, legs: [[kind, quantity, offset, later, delta|null]]}`.
fn presets_table() -> Value {
    let list: Vec<Value> = presets::PRESETS
        .iter()
        .map(|p| {
            let legs: Vec<Value> = p.legs.iter().map(|l| json!([l.0.code(), l.1, l.2, l.3, l.4.map(hex)])).collect();
            json!({ "name": p.name, "group": p.group, "view": format!("{:?}", p.view), "blurb": p.blurb, "legs": legs })
        })
        .collect();
    json!({ "presets": list, "groups": presets::GROUPS })
}

/// `{name, chain}` → `{r: expiry | null}`.
fn later(v: &Value) -> R {
    let c = swift_chain(&v["chain"])?.ok_or("chain")?;
    Ok(json!({ "r": ov::later_expiry(preset_of(&v["name"])?, &c).map(hex) }))
}

/// `{strategy, contract (a chain contract array), q, iv}` → `{legs, edit}`.
fn add_leg(v: &Value) -> R {
    let mut s = strategy_from(&v["strategy"])?;
    let one = json!({ "symbol": "", "underlying": hex(0.0), "expiries": [], "expiry": hex(0.0), "calls": [v["contract"].clone()], "puts": [],
                      "rate": hex(0.0), "yield": hex(0.0), "model": "bsm", "multiplier": hex(1.0) });
    let c = swift_chain(&one)?.ok_or("contract")?.calls.remove(0);
    let e = ov::add_option_leg_edit(&mut s, &c, int(&v["q"])?, num(&v["iv"])?);
    Ok(json!({ "legs": legs_json(&s.legs), "edit": edit_json(e) }))
}

/// `{strategy, chain?, kind, q, k, e, iv?, spot, div, t}` → `{legs, edit}`.
fn theo_leg(v: &Value) -> R {
    let mut s = strategy_from(&v["strategy"])?;
    let c = swift_chain(&v["chain"])?;
    let e = ov::add_theoretical_leg(
        &mut s, c.as_ref(), kind_of(&v["kind"])?, int(&v["q"])?, num(&v["k"])?, num(&v["e"])?, opt_num(&v["iv"])?, num(&v["spot"])?,
        num(&v["div"])?, num(&v["t"])?,
    );
    Ok(json!({ "legs": legs_json(&s.legs), "edit": edit_json(e) }))
}

/// `{name, strategy, chain?, next?, spot, div, width, t}` → `{legs}` (all new).
fn preset_legs(v: &Value) -> R {
    let s = strategy_from(&v["strategy"])?;
    let (c, n) = (swift_chain(&v["chain"])?, swift_chain(&v["next"])?);
    let legs = ov::preset_legs(
        preset_of(&v["name"])?, &s, c.as_ref(), n.as_ref(), num(&v["spot"])?, num(&v["div"])?, int(&v["width"])?, num(&v["t"])?,
    );
    Ok(json!({ "legs": legs_json(&legs) }))
}

/// `{strategy (with the one leg), k, chain?, spot, t}` → `{leg}`.
fn set_strike(v: &Value) -> R {
    let s = strategy_from(&v["strategy"])?;
    let l = s.legs.first().ok_or("leg")?;
    let c = swift_chain(&v["chain"])?;
    let out = ov::set_strike(l, num(&v["k"])?, &s, c.as_ref(), num(&v["spot"])?, num(&v["t"])?);
    Ok(json!({ "leg": leg_json(&out) }))
}

/// `{kind, chain?, strategy, spot, t}` → `{k, e}`.
fn atm(v: &Value) -> R {
    let s = strategy_from(&v["strategy"])?;
    let c = swift_chain(&v["chain"])?;
    let (k, e) = ov::atm_target(kind_of(&v["kind"])?, c.as_ref(), &s, num(&v["spot"])?, num(&v["t"])?);
    Ok(json!({ "k": hex(k), "e": hex(e) }))
}

/// `{op: "niceStep" (x) | "realizedVol" (closes) | "roundStrikes" (k, spot) | "bump" (q, kind, d) | "fit" (columns,
/// width)}` → `{r}`.
fn numbers(v: &Value) -> R {
    Ok(match st(&v["op"]) {
        "niceStep" => json!({ "r": hex(ov::nice_step(num(&v["x"])?)) }),
        "realizedVol" => json!({ "r": ov::realized_vol(&dec(&v["closes"])?).map(hex) }),
        "roundStrikes" => json!({ "r": crate::swift_call::enc(&ov::round_strikes(num(&v["k"])?, num(&v["spot"])?)) }),
        "bump" => json!({ "r": ov::bumped(int(&v["q"])?, kind_of(&v["kind"])?, int(&v["d"])?) }),
        "fit" => {
            let cols: Vec<String> = v["columns"].as_array().ok_or("columns")?.iter().map(|x| st(x).to_string()).collect();
            json!({ "r": hex(ov::fit_scale(&cols, num(&v["width"])?, false)) })
        }
        other => return Err(format!("optNum op {other}")),
    })
}

// MARK: - Options view

/// `{chain, columns, n, all, two, width, fill}` → the chain table (OptionChainView): `{cols, shown, atm, above, scale,
/// calls, puts}` (per shown strike, the texts of `cols` or null when that side doesn't list it).
fn table(v: &Value) -> R {
    let c = swift_chain(&v["chain"])?.ok_or("chain")?;
    let wanted: Vec<String> = v["columns"].as_array().ok_or("columns")?.iter().map(|x| st(x).to_string()).collect();
    let cols = ov::table_columns(&c, &wanted);
    let (shown, atm, above) = ov::table_strikes(&c, int(&v["n"])?, v["all"].as_bool().unwrap_or(false), v["two"].as_bool().unwrap_or(false));
    let texts = |q: Option<&OptionContract>| -> Value {
        q.map(|q| Value::Array(cols.iter().map(|k| json!(ov::cell_text(k, q))).collect())).unwrap_or(Value::Null)
    };
    let calls: Vec<Value> = shown.iter().map(|k| texts(c.call(*k))).collect();
    let puts: Vec<Value> = shown.iter().map(|k| texts(c.put(*k))).collect();
    Ok(json!({
        "cols": cols, "shown": crate::swift_call::enc(&shown), "atm": hex(atm), "above": above,
        "scale": hex(ov::fit_scale(&cols, num(&v["width"])?, v["fill"] == true)), "calls": calls, "puts": puts,
    }))
}

/// `{col, contract}` → `{r}`: one cell's text.
fn cell(v: &Value) -> R {
    let one = json!({ "symbol": "", "underlying": hex(0.0), "expiries": [], "expiry": hex(0.0), "calls": [v["contract"].clone()], "puts": [],
                      "rate": hex(0.0), "yield": hex(0.0), "model": "bsm", "multiplier": hex(1.0) });
    let c = swift_chain(&one)?.ok_or("contract")?.calls.remove(0);
    Ok(json!({ "r": ov::cell_text(st(&v["col"]), &c) }))
}

fn view_of(v: &Value) -> Result<chartizer_core::options::PayoffView, String> {
    Ok(chartizer_core::options::PayoffView { lo: num(&v["lo"])?, hi: num(&v["hi"])?, pnl_lo: opt_num(&v["pl"])?, pnl_hi: opt_num(&v["ph"])? })
}

fn view_json(v: &chartizer_core::options::PayoffView) -> Value {
    json!({ "lo": hex(v.lo), "hi": hex(v.hi), "pl": opt(v.pnl_lo), "ph": opt(v.pnl_hi) })
}

/// `{op, ...}` → `{view}` (or `{pan, zoom}` for "scroll"): the payoff chart's zoom after a gesture.
fn payoff(v: &Value) -> R {
    use chartizer_core::options::PayoffView;
    let spot = || num(&v["spot"]);
    let out = match st(&v["op"]) {
        "clamped" => PayoffView::clamped(num(&v["lo"])?, num(&v["hi"])?, spot()?, opt_num(&v["pl"])?, opt_num(&v["ph"])?),
        "zoom" => ov::payoff_zoomed(&view_of(&v["view"])?, num(&v["factor"])?, num(&v["price"])?, spot()?),
        "pan" => ov::payoff_panned(&view_of(&v["view"])?, num(&v["dp"])?, spot()?),
        "drag" => ov::payoff_dragged(&view_of(&v["view"])?, num(&v["dx"])?, num(&v["dy"])?, spot()?),
        "priceAxis" => ov::payoff_price_axis_dragged(&view_of(&v["view"])?, num(&v["dx"])?, spot()?),
        "pnlAxis" => ov::payoff_pnl_axis_dragged(&view_of(&v["view"])?, num(&v["dy"])?, num(&v["lo"])?, num(&v["hi"])?, spot()?),
        "pinch" => ov::payoff_pinched(&view_of(&v["view"])?, num(&v["m"])?, num(&v["fraction"])?, spot()?),
        "scroll" => {
            let (pan, zoom) = ov::payoff_scrolled(
                num(&v["dx"])?, num(&v["dy"])?, v["precise"].as_bool().unwrap_or(false), num(&v["fraction"])?, num(&v["width"])?, num(&v["x0"])?,
                num(&v["x1"])?,
            );
            return Ok(json!({ "pan": opt(pan), "zoom": zoom.map(|(f, p)| json!([hex(f), hex(p)])) }));
        }
        other => return Err(format!("optPayoff op {other}")),
    };
    Ok(json!({ "view": view_json(&out) }))
}
