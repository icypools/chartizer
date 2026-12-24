use chartizer_core::chart::Op;
use chartizer_core::futures::Now;
use chartizer_core::option_chain::{self as oc, OptionVenue};
use chartizer_core::options::{LegKind, OptionLeg, OptionModel, OptionRight, OptionStrategy};
use chartizer_core::options_view::{self as ov, ChainOptions};
use chartizer_core::presets;
use serde_json::json;

// 2026-12-13 15:00 UTC, a Sunday.
const NOW: f64 = 1_797_174_000.0;

fn texts(ops: &[Op]) -> Vec<String> {
    ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

#[test]
fn demo_chain_is_realistic() {
    let c = ov::demo("SPY", None, NOW);
    assert!(c.expiries.len() >= 10, "{} expiries", c.expiries.len());
    assert!(c.expiries.windows(2).all(|w| w[0] < w[1]));
    assert!(c.expiries.iter().all(|e| oc::time_label(*e) == "16:00"));
    // Opens on the expiry nearest a month out.
    let d = (c.expiry - NOW) / 86400.0;
    assert!((20.0..45.0).contains(&d), "{d} days");
    assert!(c.calls.len() > 40 && c.calls.len() == c.puts.len());
    // IV recovered from the mids is close to the smile the quotes were built from, and greeks are there.
    let k = c.atm_strike().unwrap();
    let call = c.call(k).unwrap();
    assert!((call.iv.unwrap() - call.source_iv.unwrap()).abs() < 0.01, "{:?} vs {:?}", call.iv, call.source_iv);
    let g = call.greeks.unwrap();
    assert!((0.4..0.65).contains(&g.delta) && g.gamma > 0.0 && g.theta < 0.0 && g.vega > 0.0);
    assert!(c.put(k).unwrap().greeks.unwrap().delta < 0.0);
    // Skew: OTM puts richer than OTM calls.
    let lo = c.puts.iter().find(|p| p.strike <= c.underlying * 0.9).unwrap().iv.unwrap();
    let hi = c.calls.iter().rev().find(|p| p.strike >= c.underlying * 1.1).unwrap().iv.unwrap();
    assert!(lo > hi, "{lo} {hi}");
    let atm_iv = c.atm_iv().unwrap();
    assert!((0.1..0.25).contains(&atm_iv), "{atm_iv}");
    // A chosen expiry picks the nearest listed one.
    let far = ov::demo("SPY", Some(c.expiries[c.expiries.len() - 1] + 3.0 * 86400.0), NOW);
    assert_eq!(far.expiry, *c.expiries.last().unwrap());
}

#[test]
fn chain_json_rows() {
    let c = ov::demo("SPY", None, NOW);
    let v = ov::chain(&c, &ChainOptions::default(), None, false, false, None, NOW);
    let rows = v["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 31, "±15 strikes");
    let atm = v["atmIndex"].as_u64().unwrap() as usize;
    assert_eq!(atm, 15);
    assert_eq!(rows[atm]["atm"], true);
    assert_eq!(rows[atm]["strike"].as_f64(), c.atm_strike());
    // The spot line sits between the last strike below and the first above.
    let spot = v["spotIndex"].as_u64().unwrap() as usize;
    assert!(rows[spot - 1]["strike"].as_f64().unwrap() < c.underlying && rows[spot]["strike"].as_f64().unwrap() >= c.underlying);
    assert_eq!(rows[0]["call"]["itm"], true);
    assert_eq!(rows[0]["put"]["itm"], false);
    assert_eq!(rows[30]["put"]["itm"], true);
    let q = c.call(c.atm_strike().unwrap()).unwrap();
    let cell = &rows[atm]["call"];
    let titles: Vec<&str> = v["columns"].as_array().unwrap().iter().map(|c| c["title"].as_str().unwrap()).collect();
    let at = |t: &str| titles.iter().position(|x| *x == t).unwrap();
    assert_eq!(titles.len(), chartizer_core::prefs::defaults::OPTION_COLUMNS.len());
    assert!(cell["text"][at("IV")].as_str().unwrap().ends_with('%'));
    let (bid, ask) = (at("Bid"), at("Ask"));
    assert_eq!(cell["text"][bid], format!("{:.2}", q.bid.unwrap()));
    assert_eq!((v["columns"][bid]["tap"].as_i64(), v["columns"][ask]["tap"].as_i64()), (Some(-1), Some(1)));
    assert_eq!(cell["hint"][ask], format!("Buy 1 call at {:.2}", q.ask.unwrap()));
    // Overnight, without a bid or an ask: no zeros, and a click takes the last trade's price.
    let mut night = q.clone();
    (night.bid, night.ask, night.last) = (Some(0.0), Some(0.0), Some(4.2));
    assert_eq!((ov::cell_text("bid", &night), ov::cell_text("ask", &night)), ("–".into(), "–".into()));
    let mut c1 = c.clone();
    c1.calls.iter_mut().filter(|x| x.strike == night.strike).for_each(|x| *x = night.clone());
    let v1 = ov::chain(&c1, &ChainOptions::default(), None, false, false, None, NOW);
    assert_eq!((&v1["rows"][atm]["call"]["hint"][ask], &v1["rows"][atm]["call"]["text"][ask]), (&"Buy 1 call at 4.20".into(), &"–".into()));
    assert_eq!(v["expiries"].as_array().unwrap().iter().filter(|e| e["selected"] == true).count(), 1);
    assert!(v["expiryLabel"].as_str().unwrap().contains(" '2"));
    // The year is marked once, where it turns.
    assert_eq!(v["expiries"].as_array().unwrap().iter().filter(|e| e["newYear"] == "2027").count(), 1);
    // All strikes, and columns without data dropped.
    let mut c2 = c.clone();
    c2.calls.iter_mut().chain(c2.puts.iter_mut()).for_each(|q| q.volume = None);
    let v2 = ov::chain(&c2, &ChainOptions { all_strikes: true, ..Default::default() }, None, false, false, None, NOW);
    assert_eq!(v2["rows"].as_array().unwrap().len(), c.strikes().len());
    assert!(!v2["columns"].as_array().unwrap().iter().any(|c| c["title"] == "Volume"));
}

#[test]
fn chain_two_sided_and_strategy_marks() {
    let mut c = ov::demo("SPY", None, NOW);
    // A strike listed with a call only is hidden while enough two-sided strikes remain.
    let k = c.calls.last().unwrap().strike;
    c.puts.retain(|p| p.strike != k);
    let all = ov::chain(&c, &ChainOptions { all_strikes: true, ..Default::default() }, None, false, false, None, NOW);
    assert!(!all["rows"].as_array().unwrap().iter().any(|r| r["strike"].as_f64() == Some(k)));
    let one = ov::chain(&c, &ChainOptions { all_strikes: true, two_sided_only: false, ..Default::default() }, None, false, false, None, NOW);
    let last = one["rows"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["strike"].as_f64(), Some(k));
    assert!(last["put"].is_null());
    let s = ov::build_preset(presets::named("Long Straddle").unwrap(), &c, None, 1, NOW);
    let v = ov::chain(&c, &ChainOptions::default(), Some(&s), false, false, None, NOW);
    let row = &v["rows"][v["atmIndex"].as_u64().unwrap() as usize];
    assert_eq!(row["call"]["held"], true);
    assert_eq!(row["put"]["held"], true);
}

#[test]
fn every_preset_builds() {
    let c = ov::demo("SPY", None, NOW);
    for p in presets::PRESETS {
        let next = ov::later_expiry(p, &c).map(|e| ov::demo("SPY", Some(e), NOW));
        let s = ov::build_preset(p, &c, next.as_ref(), 1, NOW);
        assert_eq!(s.legs.len(), p.legs.len(), "{}", p.name);
        assert!(s.legs.iter().all(|l| l.price > 0.0), "{}", p.name);
        let a = s.analyze(c.underlying, NOW, 0.0, None, 241);
        assert_eq!(a.prices.len(), 241);
        if p.legs.iter().any(|l| l.3) {
            assert!(s.legs.iter().any(|l| l.expiry > c.expiry), "{} uses a later expiry", p.name);
        }
    }
}

#[test]
fn preset_shapes() {
    let c = ov::demo("SPY", None, NOW);
    let build = |n: &str| ov::build_preset(presets::named(n).unwrap(), &c, None, 1, NOW);
    let atm = c.atm_strike().unwrap();

    let lc = build("Long Call");
    assert_eq!(lc.legs[0].strike, atm);
    assert_eq!(lc.legs[0].price, c.call(atm).unwrap().ask.unwrap(), "bought at the ask");
    let a = lc.analyze(c.underlying, NOW, 0.0, None, 241);
    assert!(a.max_profit.is_none(), "unlimited");
    assert!((a.max_loss.unwrap() + a.cost).abs() < 1e-6);
    assert_eq!(a.breakevens.len(), 1);

    let ic = build("Iron Condor");
    let ks: Vec<f64> = ic.legs.iter().map(|l| l.strike).collect();
    assert!(ks.windows(2).all(|w| w[0] < w[1]), "{ks:?}");
    // The short strikes are near the 20 delta.
    let short_call = ic.legs.iter().find(|l| l.kind == LegKind::Call && l.quantity < 0).unwrap();
    let d = c.call(short_call.strike).unwrap().greeks.unwrap().delta;
    assert!((d - 0.20).abs() < 0.03, "{d}");
    let a = ic.analyze(c.underlying, NOW, 0.0, None, 241);
    assert!(a.cost < 0.0, "credit");
    assert!(a.max_profit.is_some() && a.max_loss.is_some());
    assert_eq!(a.breakevens.len(), 2);

    // Exact whatever the strikes: a butterfly narrower than a hundredth of the price.
    let mut fly = OptionStrategy::new("AAPL");
    let leg = |quantity, strike, price| OptionLeg { kind: LegKind::Call, quantity, strike, expiry: NOW + 30.0 * 86400.0, price, iv: 0.2 };
    fly.legs = vec![leg(1, 341.0, 9.0), leg(-2, 342.0, 8.4), leg(1, 343.0, 8.0)];
    let a = fly.analyze(342.43, NOW, 0.0, None, 241);
    assert!((a.max_profit.unwrap() - 80.0).abs() < 1e-6 && (a.max_loss.unwrap() + 20.0).abs() < 1e-6, "{:?} {:?}", a.max_profit, a.max_loss);
    assert!(a.breakevens.len() == 2 && (a.breakevens[0] - 341.2).abs() < 1e-9 && (a.breakevens[1] - 342.8).abs() < 1e-9, "{:?}", a.breakevens);

    let cc = build("Covered Call");
    assert_eq!(cc.legs[0].kind, LegKind::Underlying);
    assert_eq!(cc.legs[0].quantity, 100);
    assert_eq!(cc.legs[0].strike, c.underlying);

    let st = build("Long Straddle");
    let v = ov::strategy_view(&st, &ov::Desk::of(&c, NOW), &ChainOptions::default());
    assert_eq!(v["legs"][0]["kindName"], "Call");
    assert_eq!(v["legs"][1]["kindName"], "Put");
    assert_eq!(v["legs"][0]["quantityText"], "+1");
    // Without the later chain, a calendar's back leg is priced by the model 28 days out.
    let cal = build("Call Calendar");
    assert_eq!(cal.legs[1].expiry, c.expiry + 28.0 * 86400.0);
}

#[test]
fn payoff_stats_and_draw_list() {
    let c = ov::demo("SPY", None, NOW);
    let s = ov::build_preset(presets::named("Long Straddle").unwrap(), &c, None, 1, NOW);
    let (v, ops) = ov::payoff(&s, c.underlying, NOW, NOW, 0.0, 420.0, 250.0, false, Some(200.0));
    let row = |v: &serde_json::Value, t: &str| v["groups"].as_array().unwrap().iter().flat_map(|g| g.as_array().unwrap()).find(|r| r[0] == t).map(|r| r[1].as_str().unwrap().to_string());
    assert!(row(&v, "Net Debit").unwrap().starts_with('$'), "{v}");
    assert_eq!(row(&v, "Max Profit").unwrap(), "Unlimited");
    assert!(row(&v, "Max Loss").unwrap().starts_with("−$"));
    assert_eq!(v["dateLabel"], "Today");
    assert!(v["maxDays"].as_i64().unwrap() > 20);
    assert!(v["note"].as_str().unwrap().contains("Black-Scholes at 4.00%"));
    assert_eq!(v["groups"].as_array().unwrap().iter().map(|g| g.as_array().unwrap().len()).collect::<Vec<_>>(), [4, 1, 5]);
    let t = texts(&ops);
    assert!(t.iter().any(|x| x == "At Expiry") && t.iter().any(|x| x == "On Date"));
    assert!(t.iter().any(|x| x.starts_with("Price $") && x.contains(" · At Expiry ") && x.contains(" · On Date ")), "hover readout");
    assert!(t.iter().any(|x| x.starts_with('−')), "negative P&L labels");
    let strokes = ops.iter().filter(|o| matches!(o, Op::Stroke { .. })).count();
    assert!(strokes > 6);
    let dots = ops.iter().filter(|o| matches!(o, Op::Fill { path, .. } if matches!(path.first(), Some(chartizer_core::chart::Seg::Ellipse(_))))).count();
    assert_eq!(dots, 2, "breakeven dots");
    // Clip balanced.
    assert_eq!(ops.iter().filter(|o| matches!(o, Op::Clip(_))).count(), ops.iter().filter(|o| matches!(o, Op::Unclip)).count());

    // Later date and IV shift move the "on date" curve; the credit spread reports a credit.
    let (v2, _) = ov::payoff(&s, c.underlying, NOW, NOW + 10.0 * 86400.0, 0.2, 420.0, 250.0, true, None);
    assert_eq!(v2["days"], 10.0);
    assert_eq!(v2["ivShiftText"], "+20%");
    assert_ne!(v2["dateLabel"], "Today");
    let bp = ov::build_preset(presets::named("Bull Put Spread (Credit)").unwrap(), &c, None, 1, NOW);
    let (v3, _) = ov::payoff(&bp, c.underlying, NOW, NOW, 0.0, 420.0, 250.0, false, None);
    assert!(row(&v3, "Net Credit").is_some());
}

#[test]
fn presets_menu() {
    let v = ov::presets_json();
    let groups = v.as_array().unwrap();
    assert_eq!(groups.len(), presets::GROUPS.len());
    let n: usize = groups.iter().map(|g| g["presets"].as_array().unwrap().len()).sum();
    assert_eq!(n, presets::PRESETS.len());
    assert_eq!(groups[0]["presets"][0]["name"], "Long Call");
}

#[test]
fn formatting() {
    assert_eq!(ov::money(Some(-1234.6)), "−$1235");
    assert_eq!(ov::money(Some(12.345)), "$12.35");
    assert_eq!(ov::money(Some(250_000.0)), "$250.0K");
    assert_eq!(ov::money(None), "Unlimited");
    assert_eq!(chartizer_core::format::step_over(23.0), 25.0);
    assert_eq!(chartizer_core::format::step_over(0.3), 0.5);
    assert_eq!(chartizer_core::events::day_label(oc::parse_day("2027-01-08").unwrap()), "Jan 8 '27");
    assert_eq!(oc::dte(oc::parse_day("2027-01-08").unwrap(), oc::parse_day("2026-12-12").unwrap() - 3600.0 * 10.0), 27);
}

#[test]
fn venues() {
    let now = Now::new(NOW, chrono_tz::America::New_York);
    assert_eq!(OptionVenue::of("SPY", now), OptionVenue::Yahoo("SPY".into()));
    assert_eq!(OptionVenue::of("SPX", now), OptionVenue::Yahoo("^SPX".into()));
    assert_eq!(OptionVenue::of("^GSPC", now), OptionVenue::Yahoo("^SPX".into()));
    assert_eq!(OptionVenue::of("BTC-USD", now), OptionVenue::Deribit("BTC".into()));
    assert_eq!(OptionVenue::of("COINBASE:ETHUSD", now), OptionVenue::Deribit("ETH".into()));
    assert_eq!(OptionVenue::of("BINANCE:BTCUSDT", now), OptionVenue::Deribit("BTC".into()));
    assert_eq!(OptionVenue::of("SOL-USD", now), OptionVenue::None);
    assert_eq!(OptionVenue::of("ES1!", now), OptionVenue::Futures("ES1!".into()));
    assert_eq!(OptionVenue::of("AAPL/MSFT", now), OptionVenue::None);
}

#[test]
fn parses_yahoo_options() {
    // Trimmed from a v7 answer: two expiries (00:00 UTC), one with quotes; one strike as {"raw": …}.
    let v = json!({"optionChain": {"result": [{
        "underlyingSymbol": "AAPL",
        "expirationDates": [1766016000, 1768435200],
        "strikes": [190.0, 200.0, 210.0],
        "quote": {"regularMarketPrice": 201.5, "regularMarketTime": 1765569600, "dividendYield": 0.5, "currency": "USD"},
        "options": [{
            "expirationDate": 1766016000,
            "calls": [
                {"contractSymbol": "AAPL251218C00210000", "strike": 210.0, "bid": 0.9, "ask": 1.0, "lastPrice": 0.95, "change": -0.1, "volume": 1200, "openInterest": 5400, "impliedVolatility": 0.24},
                {"contractSymbol": "AAPL251218C00200000", "strike": {"raw": 200.0, "fmt": "200.00"}, "bid": 3.9, "ask": 4.1, "lastPrice": 4.0, "volume": 3100, "openInterest": 9000, "impliedVolatility": 0.25}
            ],
            "puts": [
                {"contractSymbol": "AAPL251218P00200000", "strike": 200.0, "bid": 2.3, "ask": 2.5, "lastPrice": 2.4, "impliedVolatility": 0.26},
                {"contractSymbol": "AAPL251218P00190000", "strike": 190.0, "bid": 0.0, "ask": 0.4, "lastPrice": 0.3}
            ]
        }]
    }], "error": null}});
    let mut c = oc::parse_yahoo(&v, "AAPL", 0.04, 0.0).unwrap();
    assert_eq!(c.expiries.len(), 2);
    assert_eq!(oc::day(c.expiry), "2025-12-18");
    assert_eq!(oc::time_label(c.expiry), "16:00");
    assert_eq!(c.underlying, 201.5);
    assert!((c.yield_ - 0.005).abs() < 1e-12);
    assert_eq!(c.model, OptionModel::Bsm);
    assert_eq!(c.multiplier, 100.0);
    assert_eq!(c.calls.iter().map(|q| q.strike).collect::<Vec<_>>(), vec![210.0, 200.0], "in Yahoo's order, as the Swift app keeps them");
    assert_eq!(c.strikes(), vec![190.0, 200.0, 210.0]);
    assert_eq!(c.put(190.0).unwrap().mid(), Some(0.3), "one-sided: the last trade under the ask");
    assert_eq!(c.call(200.0).unwrap().volume, Some(3100));
    c.price(1_765_569_600.0);
    let call = c.call(200.0).unwrap();
    assert!(call.iv.unwrap() > 0.05 && call.iv.unwrap() < 1.0);
    assert!(call.greeks.is_some() && call.theo.is_some());
    assert_eq!(c.atm_strike(), Some(200.0));
    assert!(oc::parse_yahoo(&json!({"optionChain": {"result": []}}), "XYZ", 0.04, 0.0).is_err());
}

#[test]
fn parses_deribit_book_summary() {
    assert_eq!(oc::parse_deribit_name("BTC-26DEC26-100000-C").map(|x| (oc::day(x.0), x.1, x.2)), Some(("2026-12-26".into(), 100000.0, OptionRight::Call)));
    assert!(oc::parse_deribit_name("BTC-PERPETUAL").is_none());
    let row = |n: &str, bid: f64, ask: f64, fwd: f64| json!({
        "instrument_name": n, "bid_price": bid, "ask_price": ask, "mark_price": (bid + ask) / 2.0, "last": null,
        "mark_iv": 52.5, "volume": 12.4, "open_interest": 340.6, "underlying_price": fwd, "estimated_delivery_price": 100000.0,
    });
    let rows = vec![
        row("BTC-1JAN27-100000-C", 0.03, 0.032, 100500.0),
        row("BTC-1JAN27-100000-P", 0.025, 0.027, 100500.0),
        row("BTC-1JAN27-110000-C", 0.008, 0.0095, 100500.0),
        row("BTC-26MAR27-100000-C", 0.08, 0.083, 102000.0),
        row("BTC-12DEC26-100000-C", 0.0, 0.0001, 100000.0), // expired
        json!({"instrument_name": "BTC-PERPETUAL"}),
    ];
    let c = oc::parse_deribit(&rows, "BTC-USD", "BTC", None, NOW).unwrap();
    assert_eq!(c.expiries.len(), 2);
    assert_eq!(oc::day(c.expiry), "2027-01-01");
    assert_eq!(c.underlying, 100500.0, "the expiry's forward");
    assert_eq!(c.model, OptionModel::Black76);
    assert_eq!(c.multiplier, 1.0);
    assert_eq!(c.calls.len(), 2);
    let q = c.call(100000.0).unwrap();
    assert!((q.bid.unwrap() - 3000.0).abs() < 1e-6, "coins to dollars");
    assert_eq!((q.volume, q.open_interest), (Some(12), Some(341)));
    assert_eq!(q.source_iv, Some(0.525));
    assert!((q.last.unwrap() - 3100.0).abs() < 1e-6, "mark when no last trade");
    // The expiry nearest a requested time.
    let later = oc::parse_deribit(&rows, "BTC-USD", "BTC", Some(oc::parse_day("2027-03-20").unwrap()), NOW).unwrap();
    assert_eq!(oc::day(later.expiry), "2027-03-26");
    assert_eq!(later.underlying, 102000.0);
    assert!(oc::parse_deribit(&rows[4..], "BTC-USD", "BTC", None, NOW).is_err());
}

/// "Same expiry" is the New York day on every platform, whatever the device's zone: a chain expiring at 23:30 New York
/// on Jan 7 (13:30 Jan 8 in Tokyo) is matched by a leg at 09:00 New York Jan 7 (23:00 Jan 7 in Tokyo), not by one at
/// 00:30 New York Jan 8 (14:30 Jan 8 in Tokyo).
#[test]
fn same_expiry_is_the_new_york_day() {
    use chrono::TimeZone;
    let (chain_e, same_ny, same_tokyo) = (1_799_382_600.0, 1_799_330_400.0, 1_799_386_200.0);
    let day = |t: f64, z: chrono_tz::Tz| z.timestamp_opt(t as i64, 0).unwrap().date_naive().to_string();
    let (ny, tokyo) = (chrono_tz::America::New_York, chrono_tz::Asia::Tokyo);
    assert_eq!((day(chain_e, ny), day(chain_e, tokyo)), ("2027-01-07".into(), "2027-01-08".into()));
    assert_eq!((day(same_ny, ny), day(same_ny, tokyo)), ("2027-01-07".into(), "2027-01-07".into()));
    assert_eq!((day(same_tokyo, ny), day(same_tokyo, tokyo)), ("2027-01-08".into(), "2027-01-08".into()));
    assert!(oc::same_day(chain_e, same_ny));
    assert!(!oc::same_day(chain_e, same_tokyo));

    let mut c = ov::demo("SPY", None, NOW);
    c.expiry = chain_e;
    for k in c.calls.iter_mut().chain(c.puts.iter_mut()) {
        k.expiry = chain_e;
    }
    let k = c.atm_strike().unwrap();
    let listed = c.call(k).unwrap().clone();
    // Adding a leg: the New York day takes the chain's contract (its expiry and fill), the Tokyo day doesn't.
    let mut s = ov::strategy_for(&c);
    ov::add_theoretical_leg(&mut s, Some(&c), LegKind::Call, 1, k, same_ny, None, c.underlying, 0.2, NOW);
    assert_eq!(s.legs[0].expiry, chain_e);
    assert_eq!(s.legs[0].price, listed.fill_price(1));
    ov::add_theoretical_leg(&mut s, Some(&c), LegKind::Call, 1, k, same_tokyo, None, c.underlying, 0.2, NOW);
    assert_eq!(s.legs.len(), 2);
    assert_eq!(s.legs[1].expiry, same_tokyo);
    assert_eq!(s.legs[1].iv, 0.2, "priced by the model");
    // Moving a strike: filled from the chain on the New York day only.
    let k2 = c.strikes()[c.strikes().iter().position(|x| *x == k).unwrap() + 1];
    let mut leg = s.legs[1].clone();
    leg.expiry = same_ny;
    let moved = ov::set_strike(&leg, k2, &s, Some(&c), c.underlying, NOW);
    assert_eq!(moved.price, c.call(k2).unwrap().fill_price(1));
    leg.expiry = same_tokyo;
    let moved = ov::set_strike(&leg, k2, &s, Some(&c), c.underlying, NOW);
    assert_ne!(moved.price, c.call(k2).unwrap().fill_price(1));
    assert_eq!(moved.iv, 0.2);
}

/// AAPL's Yahoo chain fetched overnight (tests/fixtures/options/aapl-overnight.json, 2026-12-15 05:35 UTC, the
/// expiry nearest a month out): every bid and ask is 0, a few far-out puts have a stale quote. Before, the delta pick
/// only looked at two-sided quotes, so both iron-condor puts landed on the one quoted 20 strike and cancelled out: a
/// two-leg "iron condor". Every preset now gets all its legs, on strikes in the order of its offsets.
#[test]
fn every_preset_builds_from_an_overnight_chain() {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/options/aapl-overnight.json")).unwrap()).unwrap();
    let now = 1_797_316_545.0;
    let mut c = oc::parse_yahoo(&v, "AAPL", 0.04, now).unwrap();
    c.price(now);
    assert!(c.calls.iter().chain(&c.puts).filter(|x| (x.strike - c.underlying).abs() < 40.0).all(|x| x.bid.unwrap_or(0.0) + x.ask.unwrap_or(0.0) == 0.0), "no quotes near the money overnight");
    for p in presets::PRESETS {
        let s = ov::build_preset(p, &c, None, 1, now);
        assert_eq!(s.legs.len(), p.legs.len(), "{}: {:?}", p.name, s.legs.iter().map(|l| (l.kind, l.quantity, l.strike)).collect::<Vec<_>>());
        for (i, a) in p.legs.iter().enumerate() {
            for (j, b) in p.legs.iter().enumerate() {
                if a.0 == b.0 && a.0 != LegKind::Underlying && a.2 < b.2 && !a.3 && !b.3 {
                    assert!(s.legs[i].strike < s.legs[j].strike, "{}: offset {} below offset {}", p.name, a.2, b.2);
                }
            }
        }
    }
    let ic = ov::build_preset(presets::named("iron condor").unwrap(), &c, None, 1, now);
    let k: Vec<f64> = ic.legs.iter().map(|l| l.strike).collect();
    assert!(k[0] < k[1] && k[1] < c.underlying && c.underlying < k[2] && k[2] < k[3], "long put < short put < spot < short call < long call: {k:?}");
    assert_eq!(ic.legs.iter().map(|l| (l.kind, l.quantity)).collect::<Vec<_>>(), vec![(LegKind::Put, 1), (LegKind::Put, -1), (LegKind::Call, -1), (LegKind::Call, 1)]);
}

#[test]
fn readout_and_axis_labels_read_alike() {
    use chartizer_core::options_view::{pnl_labels, readout_text, signed_money};
    assert_eq!(readout_text(3487.71, 97451.2, 135000.0), "Price $3,487.71 · At Expiry +$97,451 · On Date +$135,000");
    assert_eq!(signed_money(-12.5), "−$12.50");
    assert_eq!(signed_money(-0.0), "$0");
    assert_eq!(pnl_labels(&[-50.0, 0.0, 50.0, 100.0, 1500.0], 50.0), ["−50", "0", "50", "100", "1,500"]);
    assert_eq!(pnl_labels(&[-0.5, 0.0, 0.5], 0.5), ["−0.5", "0", "0.5"]);
    assert_eq!(pnl_labels(&[-250000.0, 0.0, 250000.0, 500000.0], 250000.0), ["−250K", "0", "250K", "500K"]);
    assert_eq!(pnl_labels(&[0.0, 50000.0, 100000.0], 50000.0), ["0", "50K", "100K"]);
}

#[test]
fn edits_from_the_window() {
    let c = ov::demo("SPY", None, NOW);
    let d = ov::Desk::of(&c, NOW);
    let atm = c.atm_strike().unwrap();
    let mut s = d.base.clone();
    let go = |s: &mut chartizer_core::options::OptionStrategy, e: serde_json::Value| ov::edit(s, &e, &d);
    go(&mut s, json!({"op": "quote", "kind": "C", "strike": atm, "quantity": 1}));
    assert_eq!((s.legs[0].quantity, s.legs[0].price), (1, c.call(atm).unwrap().ask.unwrap()));
    // The bid of the same contract takes it away again.
    go(&mut s, json!({"op": "quote", "kind": "C", "strike": atm, "quantity": -1}));
    assert!(s.legs.is_empty());
    for id in ["sellPut", "shares"] {
        go(&mut s, json!({"op": "add", "id": id}));
    }
    assert_eq!((s.legs[0].quantity, s.legs[1].quantity, s.legs[1].strike), (-1, 100, c.underlying));
    // − / + skip 0; shares go by 100.
    go(&mut s, json!({"op": "bump", "i": 0, "d": 1}));
    go(&mut s, json!({"op": "bump", "i": 1, "d": 1}));
    assert_eq!((s.legs[0].quantity, s.legs[1].quantity), (1, 200));
    go(&mut s, json!({"op": "strike", "i": 0, "v": atm + 5.0}));
    assert_eq!((s.legs[0].strike, s.legs[0].price), (atm + 5.0, c.put(atm + 5.0).unwrap().ask.unwrap()));
    let later = *c.expiries.last().unwrap();
    let before = s.legs[0].price;
    go(&mut s, json!({"op": "expiry", "i": 0, "v": later}));
    assert!(s.legs[0].expiry == later && s.legs[0].price > before);
    go(&mut s, json!({"op": "price", "i": 0, "v": 2.5}));
    go(&mut s, json!({"op": "iv", "i": 0, "v": 40.0}));
    assert_eq!((s.legs[0].price, s.legs[0].iv), (2.5, 0.4));
    // The leg's menus point at its strike and expiry.
    let v = ov::strategy_view(&s, &d, &ov::ChainOptions::default());
    let l = &v["legs"][0];
    let (strike, expiry) = (&l["picks"][0], &l["picks"][1]);
    assert_eq!(strike["items"][strike["picked"].as_u64().unwrap() as usize][0], atm + 5.0);
    assert_eq!((strike["op"].as_str(), &expiry["picked"]), (Some("strike"), &json!(c.expiries.len() - 1)));
    assert_eq!((&l["fields"][0]["text"], &l["fields"][1]["text"]), (&json!("2.50"), &json!("40.0")));
    // A leg that isn't there and an unknown edit change nothing.
    go(&mut s, json!({"op": "remove", "i": 9}));
    go(&mut s, json!({"op": "nonsense", "i": 0}));
    assert_eq!(s.legs.len(), 2);
    go(&mut s, json!({"op": "remove", "i": 0}));
    assert_eq!(s.legs.len(), 1);
    go(&mut s, json!({"op": "clear"}));
    assert!(s.legs.is_empty());
}

#[test]
fn a_future_is_priced_without_a_chain() {
    let mut base = chartizer_core::options::OptionStrategy::new("CL1!");
    base.model = chartizer_core::options::OptionModel::Black76;
    base.multiplier = 1000.0;
    let d = ov::Desk { chain: None, base, spot: 64.0, default_iv: 0.35, now: NOW };
    let mut s = d.base.clone();
    ov::edit(&mut s, &json!({"op": "add", "id": "buyCall"}), &d);
    assert!(s.legs[0].price > 0.0 && s.legs[0].iv == 0.35);
    let v = ov::strategy_view(&s, &d, &ov::ChainOptions::default());
    let items = |k: usize| v["legs"][0]["picks"][k]["items"].as_array().unwrap().len();
    assert!(items(0) > 20 && items(1) == 0);
    assert_eq!(ov::add_legs(1000.0)[4]["label"], "Buy 1000 Shares");
}

/// A phone's short column set fills an open foldable; the others keep their natural width there.
#[test]
fn phone_columns_spread_over_a_wide_screen() {
    let cols: Vec<String> = ["delta", "bid", "ask"].map(String::from).to_vec();
    let fit = |w, fill| chartizer_core::options_view::fit_scale(&cols, w, fill);
    assert_eq!((fit(669.0, false), fit(200.0, true), fit(0.0, true)), (1.0, 0.7, 1.0));
    assert!(fit(669.0, true) > 1.5 && fit(402.0, true) == fit(402.0, false));
}

/// The window's state: opening, loading, stale answers, legs, settings, the payoff's zoom and saved strategies.
#[test]
fn the_options_desk() {
    use chartizer_core::options_desk::{Loaded, OptionsDesk};
    let mut d = OptionsDesk::default();
    let id = || "0F8FAD5B-D9CB-469F-A165-70867728950E".to_string();
    let load = |d: &mut OptionsDesk| {
        while let Some(w) = d.wants() {
            let c = ov::demo(&w.symbol, w.expiry, NOW);
            let next = w.preset.as_deref().and_then(presets::named).and_then(|p| ov::later_expiry(p, &c)).map(|e| Box::new(ov::demo(&w.symbol, Some(e), NOW)));
            assert!(d.took(&w, Ok(Loaded::Chain(Box::new(c), next)), NOW));
        }
    };
    let go = |d: &mut OptionsDesk, v: serde_json::Value| d.act(&v, NOW, id);
    go(&mut d, json!({"op": "open", "symbol": "SPY", "w": 420, "h": 250, "prefs": "{\"options.strikes\": 4}", "strategies": ""}));
    let v = d.view(None, NOW);
    assert_eq!((v["load"].as_bool(), v["title"].as_str(), v["chain"].is_null()), (Some(true), Some("SPY Options"), true));
    // An answer to an older question is dropped.
    let old = d.wants().unwrap();
    go(&mut d, json!({"op": "reload"}));
    assert!(!d.took(&old, Err("late".into()), NOW));
    load(&mut d);
    let v = d.view(None, NOW);
    assert_eq!((v["load"].as_bool(), v["chain"]["rows"].as_array().unwrap().len()), (Some(false), 9));
    // The table comes along only when it changed.
    let key = v["table"].as_str().unwrap().to_string();
    assert!(d.view(Some(&key), NOW)["chain"].is_null());
    // Settings answer what to save; the strikes stop at their limits.
    for _ in 0..3 {
        go(&mut d, json!({"op": "strikes", "d": -1}));
    }
    let v = d.view(Some(&key), NOW);
    assert_eq!((v["settings"]["canFewer"].as_bool(), v["settings"]["strikesText"].as_str(), v["chain"]["rows"].as_array().unwrap().len()), (Some(false), Some("±3 Strikes"), 7));
    assert_eq!(go(&mut d, json!({"op": "column", "key": "delta", "on": false}))["prefs"]["options.columns"].as_array().unwrap().iter().filter(|k| *k == "delta").count(), 0);
    assert!(go(&mut d, json!({"op": "resetChain"}))["prefs"]["options.strikes"].is_null());
    // A calendar waits for the later expiry's chain.
    go(&mut d, json!({"op": "preset", "name": "Call Calendar"}));
    assert!(d.strategy.legs.is_empty() && d.wants().is_some());
    load(&mut d);
    assert!(d.strategy.legs[1].expiry > d.strategy.legs[0].expiry);
    go(&mut d, json!({"op": "preset", "name": "Iron Condor"}));
    assert_eq!((d.strategy.legs.len(), d.wants().is_none()), (4, true));
    // Another expiry is marked at once, while its chain loads.
    let later = d.chain.as_ref().unwrap().expiries.last().copied().unwrap();
    go(&mut d, json!({"op": "expiry", "t": later}));
    let v = d.view(None, NOW);
    assert_eq!((v["load"].as_bool(), v["chain"]["expiries"].as_array().unwrap().last().unwrap()["selected"].as_bool()), (Some(true), Some(true)));
    load(&mut d);
    // A price typed with a comma.
    go(&mut d, json!({"op": "price", "i": 0, "v": "1,25"}));
    assert_eq!(d.strategy.legs[0].price, 1.25);
    go(&mut d, json!({"op": "price", "i": 0, "v": "abc"}));
    assert_eq!(d.strategy.legs[0].price, 1.25);
    // Saved, zoomed (in the plot, then along the P&L axis), closed: the zoom is saved with it.
    let t = go(&mut d, json!({"op": "save", "name": "Mine", "strategies": ""}))["strategies"].as_str().unwrap().to_string();
    assert_eq!(d.view(None, NOW)["saved"].as_array().unwrap().len(), 1);
    go(&mut d, json!({"op": "pointer", "phase": "down", "x": 200, "y": 100}));
    go(&mut d, json!({"op": "pointer", "phase": "move", "x": 201, "y": 100}));
    assert!(d.strategy.view.is_none(), "a click isn't a drag");
    go(&mut d, json!({"op": "pointer", "phase": "move", "x": 150, "y": 100}));
    go(&mut d, json!({"op": "pointer", "phase": "up"}));
    let lo = d.strategy.view.unwrap().lo;
    go(&mut d, json!({"op": "pointer", "phase": "down", "x": 10, "y": 100}));
    go(&mut d, json!({"op": "pointer", "phase": "move", "x": 10, "y": 60}));
    let z = d.strategy.view.unwrap();
    assert!(z.pnl_lo.is_some() && (z.lo - lo).abs() < 1e-9);
    go(&mut d, json!({"op": "pointer", "phase": "up"}));
    // Two fingers, then the one that stays: it goes on from there (Android's chart stayed stuck).
    let two = |a: f64, b: f64| json!({"op": "pointer", "phase": "pinch", "touch": true, "fingers": [[a, 100.0], [b, 100.0]]});
    let one = |phase: &str, x: f64| json!({"op": "pointer", "phase": phase, "touch": true, "x": x, "y": 100.0});
    let width = |d: &OptionsDesk| d.strategy.view.map(|v| v.hi - v.lo).unwrap();
    let was = width(&d);
    go(&mut d, one("down", 150.0));
    go(&mut d, two(150.0, 250.0));
    go(&mut d, two(100.0, 300.0));
    assert!((width(&d) - was / 2.0).abs() < was * 0.01);
    go(&mut d, one("move", 100.0));
    let held = d.strategy.view;
    go(&mut d, json!({"op": "pointer", "phase": "pinchEnd"}));
    go(&mut d, one("move", 100.0));
    assert_eq!(d.strategy.view, held);
    go(&mut d, one("move", 60.0));
    assert!(d.strategy.view.unwrap().lo > held.unwrap().lo);
    go(&mut d, one("up", 60.0));
    // A finger's tap shows the line there; a wheel zooms; a double click fits it again.
    go(&mut d, one("down", 200.0));
    go(&mut d, one("up", 200.0));
    go(&mut d, json!({"op": "pointer", "phase": "wheel", "x": 200, "y": 100, "dx": 0, "dy": 1, "precise": false}));
    assert_ne!(d.strategy.view, held);
    go(&mut d, json!({"op": "pointer", "phase": "double"}));
    assert!(d.strategy.view.is_none());
    d.zoom_to(Some(z));
    assert_eq!(d.view(None, NOW)["save"]["name"], "Mine");
    let t = go(&mut d, json!({"op": "close", "strategies": t}))["strategies"].as_str().unwrap().to_string();
    let saved = chartizer_core::strategies::parse(&t);
    assert_eq!(saved[0].view, Some(z));
    // An undo step puts it all back; a saved strategy of another symbol moves the chart there.
    let step = d.snapshot();
    go(&mut d, json!({"op": "open", "symbol": "QQQ"}));
    assert!(d.strategy.legs.is_empty());
    let out = go(&mut d, json!({"op": "load", "id": saved[0].id, "strategies": t}));
    assert_eq!((out["chartSymbol"].as_str(), d.strategy.legs.len()), (Some("SPY"), 4));
    d.restore(&step);
    assert_eq!(d.snapshot(), step);
    // Without a strategy nothing is saved.
    go(&mut d, json!({"op": "clear"}));
    assert!(go(&mut d, json!({"op": "save", "name": "Empty", "strategies": t}))["failed"].is_string());
}
