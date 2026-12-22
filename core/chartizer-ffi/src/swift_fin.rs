//! Financials as the Swift apps read them (Financials.swift): numbers go over as bit patterns.

use crate::swift_call::{enc, hex};
use chartizer_core::financials::{Estimate, FinPeriod, Financials, Series};
use serde_json::{json, Map, Value};

fn series_json(s: &Series) -> Value {
    let m: Map<String, Value> = s.iter().map(|(k, pts)| (k.clone(), enc(&pts.iter().flat_map(|&(d, x)| [d, x]).collect::<Vec<_>>()))).collect();
    Value::Object(m)
}

fn opt(x: Option<f64>) -> Value {
    x.map(hex).unwrap_or(Value::Null)
}

fn est_json(e: &Estimate) -> Value {
    json!({ "avg": opt(e.avg), "high": opt(e.high), "low": opt(e.low), "count": e.count })
}

fn period_json(p: &FinPeriod) -> Value {
    json!({
        "key": p.key, "end": hex(p.end), "isEstimate": p.is_estimate, "epsActual": opt(p.eps_actual), "epsGAAP": opt(p.eps_gaap),
        "epsEst": p.eps_est.as_ref().map(est_json), "revenue": opt(p.revenue), "revEst": p.rev_est.as_ref().map(est_json),
        "revenueFromRelease": p.revenue_from_release,
    })
}

pub(crate) fn fin_json(f: &Financials) -> Value {
    json!({
        "name": f.name, "currency": f.currency, "marketCap": opt(f.market_cap), "trailingPE": opt(f.trailing_pe),
        "forwardPE": opt(f.forward_pe), "trailingEPS": opt(f.trailing_eps), "forwardEPS": opt(f.forward_eps),
        "nextEarnings": opt(f.next_earnings), "nextEarningsIsEstimate": f.next_earnings_is_estimate,
        "dividendYield": opt(f.dividend_yield), "dividendRate": opt(f.dividend_rate), "exDividendDate": opt(f.ex_dividend_date),
        "dividendPayDate": opt(f.dividend_pay_date), "payoutRatio": opt(f.payout_ratio),
        "quarterly": f.quarterly.iter().map(period_json).collect::<Vec<_>>(), "annual": f.annual.iter().map(period_json).collect::<Vec<_>>(),
        "statements": series_json(&f.statements), "fromSEC": f.from_sec, "releaseRevenue": enc(&f.release_revenue),
        "estimateSources": f.estimate_sources,
    })
}

// MARK: The model from Swift (the shape `fin_json` writes)

