//! Financials (Financials.swift): parsers for each source and the merge rules, on small hand-written responses.

use chartizer_core::financials::*;
use serde_json::json;

fn d(s: &str) -> f64 {
    parse_ymd(s).unwrap()
}

#[test]
fn key_buckets_by_nearest_month_end() {
    assert_eq!(key(d("2025-09-28")), "2025-09");
    assert_eq!(key(d("2025-10-02")), "2025-09");
    assert_eq!(key(d("2025-09-30")), "2025-09");
    assert_eq!(key(d("2025-12-27")), "2025-12");
    assert_eq!(key(d("2026-01-03")), "2025-12");
    assert_eq!(key(d("2025-09-20")), "2025-08", "more than a week before the month end: the month before");
    assert_eq!(key(d("2025-06-28")), "2025-06");
}

#[test]
fn labels() {
    assert_eq!(quarter_label(d("2025-09-27")), "Q3 2025");
    assert_eq!(quarter_label(d("2026-01-02")), "Q4 2025");
    assert_eq!(quarter_label(d("2025-03-29")), "Q1 2025");
    assert_eq!(fiscal_year_label(d("2025-09-27")), "FY 2025");
    assert_eq!(fiscal_year_label(d("2026-01-10")), "FY 2025");
}

fn summary_fixture() -> serde_json::Value {
    json!({
        "price": {"longName": "Apple Inc.", "shortName": "Apple", "currency": "USD", "marketCap": {"raw": 3.9e12, "fmt": "3.9T"}},
        "summaryDetail": {"trailingPE": {"raw": 35.2}, "forwardPE": {}, "dividendYield": {"raw": 0.004},
                          "trailingAnnualDividendRate": {"raw": 1.02}, "payoutRatio": {"raw": 0.13}},
        "defaultKeyStatistics": {"forwardPE": {"raw": 31.0}, "trailingEps": {"raw": 7.46}, "forwardEps": 8.3},
        "calendarEvents": {
            "earnings": {"earningsDate": [{"raw": 1769634000, "fmt": "2026-01-28"}], "isEarningsDateEstimate": true},
            "exDividendDate": {"raw": 1762732800}, "dividendDate": {"raw": 1763078400}
        },
        "earningsHistory": {"history": [
            {"quarter": {"raw": 1743379200}, "epsActual": {"raw": 1.65}, "epsEstimate": {"raw": 1.62}},
            {"quarter": {"raw": 1751241600}, "epsActual": {"raw": 1.57}, "epsEstimate": {"raw": 1.43}},
            {"quarter": {}, "epsActual": {"raw": 9.9}}
        ]},
        "earnings": {"financialsChart": {"quarterly": [
            {"date": "1Q2025", "revenue": {"raw": 95.36e9}}, {"date": "2Q2025", "revenue": {"raw": 94.04e9}}
        ]}},
        "earningsTrend": {"trend": [
            {"period": "0q", "endDate": "2025-12-31",
             "earningsEstimate": {"avg": {"raw": 2.65}, "high": {"raw": 2.8}, "low": {"raw": 2.5}, "numberOfAnalysts": {"raw": 28}},
             "revenueEstimate": {"avg": {"raw": 1.38e11}, "numberOfAnalysts": {"raw": 25}}},
            {"period": "0y", "endDate": "2026-09-30", "earningsEstimate": {"avg": {"raw": 8.2}}, "revenueEstimate": {}},
            {"period": "+5y", "endDate": null, "earningsEstimate": {"avg": {"raw": 0.1}}}
        ]}
    })
}

#[test]
fn parses_the_summary() {
    let f = parse_summary(&summary_fixture());
    assert_eq!(f.name.as_deref(), Some("Apple Inc."));
    assert_eq!(f.currency.as_deref(), Some("USD"));
    assert_eq!(f.market_cap, Some(3.9e12));
    assert_eq!(f.trailing_pe, Some(35.2));
    assert_eq!(f.forward_pe, Some(31.0), "summaryDetail's is empty: key statistics'");
    assert_eq!(f.trailing_eps, Some(7.46));
    assert_eq!(f.forward_eps, Some(8.3), "bare numbers too");
    assert_eq!(f.next_earnings, Some(1769634000.0));
    assert!(f.next_earnings_is_estimate);
    assert_eq!(f.ex_dividend_date, Some(1762732800.0));
    assert_eq!(f.dividend_pay_date, Some(1763078400.0));
    assert_eq!(f.dividend_yield, Some(0.004));
    assert_eq!(f.dividend_rate, Some(1.02), "trailing rate when there's no forward one");
    assert_eq!(f.payout_ratio, Some(0.13));
    assert_eq!(f.release_revenue, vec![95.36e9, 94.04e9]);
    // 2 history quarters (one without a date is skipped) and the 0q estimate; the year with no endDate is skipped.
    assert_eq!(f.quarterly.len(), 3);
    assert_eq!(f.quarterly[0].key, "2025-03");
    assert_eq!(f.quarterly[0].eps_actual, Some(1.65));
    assert_eq!(f.quarterly[0].eps_est, Some(Estimate::avg(1.62)));
    assert!(!f.quarterly[0].is_estimate);
    let q = &f.quarterly[2];
    assert!(q.is_estimate);
    assert_eq!(q.key, "2025-12");
    assert_eq!(q.eps_est, Some(Estimate { avg: Some(2.65), high: Some(2.8), low: Some(2.5), count: Some(28) }));
    assert_eq!(q.rev_est.as_ref().unwrap().count, Some(25));
    assert_eq!(f.annual.len(), 1);
    assert_eq!(f.annual[0].eps_est, Some(Estimate::avg(8.2)));
    assert_eq!(f.annual[0].rev_est, None, "an estimate without an average is none");
}

#[test]
fn parses_timeseries() {
    let o = json!({"timeseries": {"result": [
        {"meta": {"type": ["quarterlyDilutedEPS"]}, "quarterlyDilutedEPS": [
            null,
            {"asOfDate": "2025-03-31", "reportedValue": {"raw": 1.65}},
            {"asOfDate": "2025-06-30", "reportedValue": {"raw": 1.57}}
        ]},
        {"meta": {"type": ["annualTotalRevenue"]}},
        {"meta": {"type": ["annualDilutedEPS"]}, "annualDilutedEPS": [{"asOfDate": "2024-09-30", "reportedValue": {"raw": 6.08}}]}
    ]}});
    let s = parse_timeseries(&o);
    assert_eq!(s["quarterlyDilutedEPS"], vec![(d("2025-03-31"), 1.65), (d("2025-06-30"), 1.57)]);
    assert_eq!(s["annualDilutedEPS"], vec![(d("2024-09-30"), 6.08)]);
    assert!(!s.contains_key("annualTotalRevenue"));
}

#[test]
fn parses_nasdaq_forecasts() {
    let o = json!({"data": {
        "quarterlyForecast": {"rows": [
            {"fiscalEnd": "Dec 2025", "consensusEPSForecast": 2.66, "highEPSForecast": 2.9, "lowEPSForecast": 2.4, "noOfEstimates": 12},
            {"fiscalEnd": "Feb 2028", "consensusEPSForecast": "1.5"},
            {"fiscalEnd": "bad", "consensusEPSForecast": 1.0}
        ]},
        "yearlyForecast": {"rows": [{"fiscalEnd": "Sep 2026", "consensusEPSForecast": 8.25, "noOfEstimates": 30}]}
    }});
    let f = parse_nasdaq(&o);
    assert_eq!(f.len(), 3);
    assert_eq!(f[0].end, d("2025-12-31"));
    assert!(!f[0].annual);
    assert_eq!(f[0].est, Estimate { avg: Some(2.66), high: Some(2.9), low: Some(2.4), count: Some(12) });
    assert_eq!(f[1].end, d("2028-02-29"), "the last day of the month");
    assert_eq!(f[1].est.avg, Some(1.5));
    assert!(f[2].annual);
    assert_eq!(f[2].end, d("2026-09-30"));
    assert!(parse_nasdaq(&json!({"data": null})).is_empty());
    assert!(nasdaq_symbol_ok("AAPL"));
    assert!(!nasdaq_symbol_ok("BRK-B") && !nasdaq_symbol_ok("SAP.DE") && !nasdaq_symbol_ok("^GSPC"));
}

#[test]
fn merge_gaap_and_adjusted() {
    let mut f = parse_summary(&summary_fixture());
    let mut ts = Series::new();
    // Filings end on fiscal dates a few days off the month end; same periods by key.
    ts.insert("quarterlyDilutedEPS".into(), vec![(d("2024-12-28"), 2.40), (d("2025-03-29"), 1.65), (d("2025-06-28"), 1.57)]);
    ts.insert("quarterlyTotalRevenue".into(), vec![(d("2025-03-29"), 95.36e9), (d("2025-06-28"), 94.04e9)]);
    ts.insert("annualTotalRevenue".into(), vec![(d("2024-09-28"), 391.0e9)]);
    merge(&mut f, &ts);
    let keys: Vec<&str> = f.quarterly.iter().map(|p| p.key.as_str()).collect();
    assert_eq!(keys, ["2024-12", "2025-03", "2025-06", "2025-12"]);
    let q = &f.quarterly[1];
    assert_eq!((q.eps_actual, q.eps_gaap, q.revenue), (Some(1.65), Some(1.65), Some(95.36e9)));
    assert_eq!(q.end, d("2025-03-31"), "the summary's period end is kept");
    assert_eq!(q.eps(), Some(1.65));
    let first = &f.quarterly[0];
    assert_eq!((first.eps_actual, first.eps_gaap, first.eps()), (None, Some(2.40), Some(2.40)), "eps falls back to GAAP");
    assert!(f.quarterly[3].is_estimate);
    assert_eq!(f.annual.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["2024-09", "2026-09"]);
    assert!(!f.annual[0].is_estimate);
}

#[test]
fn merge_turns_an_estimate_into_a_reported_period() {
    let mut f = Financials::default();
    let end = d("2025-09-30");
    // Yahoo's history (reported) and trend (estimate, with a range) both have the quarter.
    f.quarterly.push(FinPeriod { eps_actual: Some(1.85), eps_est: Some(Estimate::avg(1.77)), ..FinPeriod::new(end) });
    f.quarterly.push(FinPeriod {
        eps_est: Some(Estimate { avg: Some(1.78), high: Some(1.9), low: Some(1.6), count: Some(30) }),
        rev_est: Some(Estimate::avg(1.02e11)),
        ..FinPeriod::estimate(end)
    });
    // An estimate only, then reported by a filing.
    let next = d("2025-12-27");
    f.quarterly.push(FinPeriod { eps_est: Some(Estimate::avg(2.6)), ..FinPeriod::estimate(next) });
    let mut ts = Series::new();
    ts.insert("quarterlyTotalRevenue".into(), vec![(next, 1.4e11)]);
    merge(&mut f, &ts);
    assert_eq!(f.quarterly.len(), 2);
    let p = &f.quarterly[0];
    assert!(!p.is_estimate, "reported and estimate: reported");
    assert_eq!(p.eps_actual, Some(1.85));
    assert_eq!(p.eps_est.as_ref().unwrap().high, Some(1.9), "the estimate with a range wins");
    assert_eq!(p.rev_est, Some(Estimate::avg(1.02e11)));
    let n = &f.quarterly[1];
    assert!(!n.is_estimate);
    assert_eq!(n.revenue, Some(1.4e11));
    assert_eq!(n.eps_est, Some(Estimate::avg(2.6)), "the estimate stays for the surprise");
}

#[test]
fn merge_sums_annual_adjusted_eps() {
    let mut f = Financials::default();
    for (s, e) in [("2024-12-31", 2.4), ("2025-03-31", 1.65), ("2025-06-30", 1.57), ("2025-09-30", 1.85)] {
        f.quarterly.push(FinPeriod { eps_actual: Some(e), ..FinPeriod::new(d(s)) });
    }
    f.annual.push(FinPeriod::estimate(d("2025-09-27")));
    f.annual.push(FinPeriod::estimate(d("2026-09-30")));
    merge(&mut f, &Series::new());
    assert!((f.annual[0].eps_actual.unwrap() - 7.47).abs() < 1e-12);
    assert_eq!(f.annual[1].eps_actual, None, "not 4 quarters");
}

fn quarters(revs: &[Option<f64>]) -> Financials {
    let ends = ["2024-12-28", "2025-03-29", "2025-06-28", "2025-09-27", "2025-12-27"];
    let mut f = Financials::default();
    for (s, r) in ends.iter().zip(revs) {
        f.quarterly.push(FinPeriod { revenue: *r, ..FinPeriod::new(d(s)) });
    }
    f.quarterly.push(FinPeriod::estimate(d("2026-03-28")));
    f
}

#[test]
fn fills_revenue_from_releases_when_they_agree_within_1_percent() {
    let mut f = quarters(&[Some(124.3e9), Some(95.4e9), Some(94.0e9), Some(102.5e9), None]);
    f.annual.push(FinPeriod::new(d("2025-09-27")));
    f.annual.push(FinPeriod::new(d("2026-09-26")));
    f.release_revenue = vec![95.4e9 * 1.009, 94.0e9, 102.5e9, 143.8e9];
    fill_from_releases(&mut f);
    let q = &f.quarterly[4];
    assert_eq!(q.revenue, Some(143.8e9));
    assert!(q.revenue_from_release);
    assert!(!f.quarterly[1].revenue_from_release);
    assert_eq!(f.quarterly[1].revenue, Some(95.4e9), "known values are kept");
    assert!(f.quarterly[5].revenue.is_none(), "estimates aren't touched");
    // The fiscal year ending Sep 2025 has its own 4 quarters, none from a release: left alone.
    assert_eq!(f.annual[0].revenue, None);
    assert_eq!(f.annual[1].revenue, None, "only 1 of its quarters is reported");
}

#[test]
fn release_revenue_sums_a_fiscal_year_not_filed_yet() {
    let mut f = quarters(&[Some(124.3e9), Some(95.4e9), Some(94.0e9), None, None]);
    f.annual.push(FinPeriod::estimate(d("2025-09-27")));
    f.release_revenue = vec![95.4e9, 94.0e9, 102.5e9, 143.8e9];
    fill_from_releases(&mut f);
    assert_eq!(f.quarterly[3].revenue, Some(102.5e9));
    assert_eq!(f.quarterly[4].revenue, Some(143.8e9), "the releases line up with the latest reported quarters");
    assert_eq!(f.annual[0].revenue, Some(124.3e9 + 95.4e9 + 94.0e9 + 102.5e9));
    assert!(f.annual[0].revenue_from_release);
    assert!(!f.annual[0].is_estimate);
}

#[test]
fn releases_are_ignored_when_they_disagree_or_nothing_overlaps() {
    let mut f = quarters(&[Some(124.3e9), Some(95.4e9), Some(94.0e9), Some(102.5e9), None]);
    f.release_revenue = vec![95.4e9 * 1.02, 94.0e9, 102.5e9, 143.8e9];
    fill_from_releases(&mut f);
    assert_eq!(f.quarterly[4].revenue, None, "2% off: not trusted");

    let mut g = quarters(&[None, None, None, None, None]);
    g.release_revenue = vec![1.0, 2.0];
    fill_from_releases(&mut g);
    assert!(g.quarterly.iter().all(|p| p.revenue.is_none()), "no quarter to check the alignment against");

    let mut h = quarters(&[None, None, None, None, None]);
    h.quarterly.truncate(1);
    h.release_revenue = vec![1.0, 2.0];
    fill_from_releases(&mut h);
    assert!(h.quarterly[0].revenue.is_none(), "fewer reported quarters than releases");
}

fn fc(end: &str, annual: bool, avg: f64) -> Forecast {
    Forecast { end: d(end), annual, est: Estimate { avg: Some(avg), count: Some(5), ..Default::default() } }
}

#[test]
fn adds_nasdaq_forecasts_when_they_agree_within_8_percent() {
    let mut f = Financials::default();
    f.quarterly.push(FinPeriod { eps_actual: Some(1.85), ..FinPeriod::new(d("2025-09-27")) });
    f.quarterly.push(FinPeriod { eps_est: Some(Estimate::avg(2.65)), ..FinPeriod::estimate(d("2025-12-27")) });
    f.quarterly.push(FinPeriod { rev_est: Some(Estimate::avg(1e11)), ..FinPeriod::estimate(d("2026-03-28")) });
    f.annual.push(FinPeriod { eps_est: Some(Estimate::avg(8.2)), ..FinPeriod::estimate(d("2026-09-26")) });
    let list = [
        fc("2025-09-30", false, 1.80),  // reported already: ignored
        fc("2025-12-31", false, 2.80),  // 5.4% off Yahoo's: agrees, but Yahoo's estimate stays
        fc("2026-03-31", false, 1.70),  // fills the estimate without EPS
        fc("2026-06-30", false, 1.60),  // added
        fc("2026-09-30", true, 9.0),    // 8.9% off: Nasdaq's years are not used
        fc("2027-09-30", true, 9.5),
    ];
    add_forecasts(&mut f, &list);
    assert_eq!(f.estimate_sources, ["Yahoo", "Nasdaq"]);
    assert_eq!(f.quarterly.len(), 4);
    assert_eq!(f.quarterly[1].eps_est.as_ref().unwrap().avg, Some(2.65));
    assert_eq!(f.quarterly[2].eps_est.as_ref().unwrap().avg, Some(1.70));
    assert_eq!(f.quarterly[3].key, "2026-06");
    assert!(f.quarterly[3].is_estimate);
    assert_eq!(f.quarterly[3].eps_est.as_ref().unwrap().count, Some(5));
    assert_eq!(f.annual.len(), 1, "disagreeing years left out");
    assert_eq!(f.annual[0].eps_est.as_ref().unwrap().avg, Some(8.2));
}

#[test]
fn forecasts_disagreeing_quarters_are_dropped() {
    let mut f = Financials::default();
    f.quarterly.push(FinPeriod { eps_est: Some(Estimate::avg(1.00)), ..FinPeriod::estimate(d("2025-12-31")) });
    add_forecasts(&mut f, &[fc("2025-12-31", false, 1.10), fc("2026-03-31", false, 1.2)]);
    assert_eq!(f.quarterly.len(), 1);
    assert_eq!(f.estimate_sources, ["Yahoo"]);
    // Near zero, the 8% is of at least 0.05.
    let mut g = Financials::default();
    g.quarterly.push(FinPeriod { eps_est: Some(Estimate::avg(0.01)), ..FinPeriod::estimate(d("2025-12-31")) });
    add_forecasts(&mut g, &[fc("2025-12-31", false, 0.013), fc("2026-03-31", false, 0.02)]);
    assert_eq!(g.quarterly.len(), 2);
    // No Yahoo estimates at all: Nasdaq only.
    let mut h = Financials::default();
    add_forecasts(&mut h, &[fc("2026-03-31", false, 1.2)]);
    assert_eq!(h.estimate_sources, ["Nasdaq"]);
}

#[test]
fn quarter_reported_on_and_upcoming() {
    let mut f = Financials::default();
    for s in ["2025-03-29", "2025-06-28", "2025-09-27"] {
        f.quarterly.push(FinPeriod::new(d(s)));
    }
    f.quarterly.push(FinPeriod::estimate(d("2025-12-27")));
    f.quarterly.push(FinPeriod::estimate(d("2026-03-28")));
    assert_eq!(f.quarter_reported_on(d("2025-10-30")).unwrap().key, "2025-09");
    assert_eq!(f.quarter_reported_on(d("2025-07-31")).unwrap().key, "2025-06");
    assert!(f.quarter_reported_on(d("2026-02-01")).is_none(), "more than 100 days after the last reported quarter");
    assert!(f.quarter_reported_on(d("2025-03-29")).is_none(), "the period must end before the release");
    assert_eq!(f.upcoming_quarter().unwrap().key, "2025-12", "no date: the first estimate");
    f.next_earnings = Some(d("2026-04-30"));
    assert_eq!(f.upcoming_quarter().unwrap().key, "2026-03");
    f.next_earnings = Some(d("2027-01-30"));
    assert_eq!(f.upcoming_quarter().unwrap().key, "2025-12", "nothing within 100 days: the first estimate");
}

#[test]
fn sec_company_facts() {
    let fact = |start: &str, end: &str, val: f64, form: &str, filed: &str| {
        json!({"start": start, "end": end, "val": val, "form": form, "filed": filed, "fy": 2025})
    };
    let o = json!({"facts": {"us-gaap": {
        "RevenueFromContractWithCustomerExcludingAssessedTax": {"units": {"USD": [
            fact("2024-09-29", "2024-12-28", 124.0, "10-Q", "2025-01-31"),
            fact("2024-09-29", "2024-12-28", 124.3, "10-Q", "2025-05-02"),   // restated: latest filing wins
            fact("2024-12-29", "2025-03-29", 95.4, "10-Q", "2025-05-02"),
            fact("2024-09-29", "2025-03-29", 219.7, "10-Q", "2025-05-02"),   // 6 months: neither
            fact("2025-03-30", "2025-06-28", 94.0, "10-Q", "2025-08-01"),
            fact("2024-09-29", "2025-09-27", 416.2, "10-K", "2025-10-31"),
            fact("2025-06-29", "2025-09-27", 1.0, "8-K", "2025-10-30"),       // not a 10-Q/10-K
            fact("2010-01-01", "2010-12-31", 50.0, "10-K", "2011-02-01")      // older than 12 years
        ]}},
        "Revenues": {"units": {"USD": [
            fact("2024-12-29", "2025-03-29", 999.0, "10-Q", "2025-05-02"),   // a later tag loses to the first
            fact("2023-10-01", "2023-12-30", 119.6, "10-Q", "2024-02-02")    // but fills periods the first lacks
        ]}},
        "EarningsPerShareDiluted": {"units": {"USD/shares": [
            fact("2024-12-29", "2025-03-29", 1.65, "10-Q", "2025-05-02")
        ]}}
    }}});
    let s = parse_sec_facts(&o, d("2026-01-15"));
    let q = &s["quarterlyTotalRevenue"];
    let want = [
        (d("2023-12-30"), 119.6),
        (d("2024-12-28"), 124.3),
        (d("2025-03-29"), 95.4),
        (d("2025-06-28"), 94.0),
        (d("2025-09-27"), 416.2 - (124.3 + 95.4 + 94.0)),
    ];
    assert_eq!(q.len(), want.len());
    for (a, b) in q.iter().zip(want) {
        assert_eq!(a.0, b.0);
        assert!((a.1 - b.1).abs() < 1e-9, "{a:?} vs {b:?}");
    }
    assert_eq!(s["annualTotalRevenue"], vec![(d("2025-09-27"), 416.2)]);
    assert_eq!(s["quarterlyDilutedEPS"], vec![(d("2025-03-29"), 1.65)]);
    assert!(!s.contains_key("annualDilutedEPS") && !s.contains_key("quarterlyGrossProfit"));
    assert!(parse_sec_facts(&json!({}), 0.0).is_empty());
}

#[test]
fn assembles_and_exports_json() {
    let summary = parse_summary(&summary_fixture());
    let mut ts = Series::new();
    ts.insert("quarterlyTotalRevenue".into(), vec![(d("2025-03-29"), 95.36e9)]);
    let mut sec = Series::new();
    sec.insert("quarterlyTotalRevenue".into(), vec![(d("2025-03-29"), 95.36e9), (d("2025-06-28"), 94.04e9)]);
    sec.insert("quarterlyNetIncome".into(), vec![(d("2025-06-28"), 23.4e9)]);
    let f = assemble(Some(summary), ts, sec, &[fc("2026-03-31", false, 1.7)]).unwrap();
    assert!(f.from_sec);
    assert_eq!(f.statements["quarterlyTotalRevenue"].len(), 2, "SEC replaces Yahoo's series");
    let j = f.to_json();
    assert_eq!(j["name"], "Apple Inc.");
    assert_eq!(j["marketCap"], 3.9e12);
    assert_eq!(j["nextEarnings"], 1769634000);
    assert_eq!(j["fromSEC"], true);
    assert_eq!(j["estimateSources"], json!(["Yahoo", "Nasdaq"]));
    assert_eq!(j["statements"]["quarterlyNetIncome"], json!([{"date": d("2025-06-28") as i64, "value": 23.4e9}]));
    let q = &j["quarterly"][1];
    assert_eq!(q["key"], "2025-06");
    assert_eq!(q["label"], "Q2 2025");
    assert_eq!(q["isEstimate"], false);
    assert_eq!(q["epsActual"], 1.57);
    assert_eq!(q["eps"], 1.57);
    assert_eq!(q["epsGAAP"], serde_json::Value::Null);
    assert_eq!(q["epsEst"]["avg"], 1.43);
    assert_eq!(q["revenue"], 94.04e9);
    assert_eq!(j["annual"][0]["label"], "FY 2026");
    assert_eq!(j["upcomingQuarter"], "2025-12");
    assert!(assemble(None, Series::new(), Series::new(), &[]).is_none(), "nothing at all");
}

mod common;

/// Against the reference answers (core/golden/financials.json).
#[test]
fn golden_keys_labels_and_quarters() {
    let g = common::golden("financials.json");
    for l in g["labels"].as_array().unwrap() {
        let t = common::num(&l["t"]);
        assert_eq!(key(t), l["key"].as_str().unwrap(), "key at {t}");
        assert_eq!(quarter_label(t), l["quarter"].as_str().unwrap(), "quarter at {t}");
        assert_eq!(fiscal_year_label(t), l["fy"].as_str().unwrap(), "fy at {t}");
    }
    let mut f = Financials::default();
    for (i, e) in g["ends"].as_array().unwrap().iter().enumerate() {
        let end = d(e.as_str().unwrap());
        f.quarterly.push(if i >= 3 { FinPeriod::estimate(end) } else { FinPeriod::new(end) });
    }
    let probes = common::nums(&g["probes"]);
    for (i, &t) in probes.iter().enumerate() {
        assert_eq!(f.quarter_reported_on(t).map(|p| p.key.as_str()), g["reported"][i].as_str(), "reported on {t}");
        let up = Financials { next_earnings: Some(t), ..f.clone() };
        assert_eq!(up.upcoming_quarter().map(|p| p.key.as_str()), g["upcoming"][i].as_str(), "upcoming at {t}");
    }
}

/// A listing Yahoo has no statements or statistics for (005930.KS): the last four reported quarters give the trailing
/// EPS and P/E, next fiscal year's consensus the forward EPS, the trailing year's dividends the yield when the forward
/// rate annualizes a one-off payment, and the release's revenue fills the reported quarters.
#[test]
fn fills_what_a_non_us_listing_lacks() {
    let q = |date: &str, eps: f64| json!({"quarter": {"raw": d(date)}, "epsActual": {"raw": eps}, "epsEstimate": {"raw": eps}});
    let r = json!({
        "price": {"regularMarketPrice": {"raw": 178100.0}, "currency": "KRW"},
        "summaryDetail": {"forwardPE": {"raw": 2.3675}, "dividendRate": {"raw": 18404.0}, "dividendYield": {"raw": 0.1058},
                          "trailingAnnualDividendRate": {"raw": 5913.0}, "trailingAnnualDividendYield": {"raw": 0.0332}},
        "defaultKeyStatistics": {},
        "earningsHistory": {"history": [q("2025-12-31", 2909.0), q("2026-03-31", 7123.0), q("2026-06-30", 10849.0), q("2026-09-30", 11462.0)]},
        "earnings": {"financialsChart": {"quarterly": [{"revenue": {"raw": 93.8e12}}, {"revenue": {"raw": 133.0e12}}, {"revenue": {"raw": 171.5e12}}, {"revenue": {"raw": 195.3e12}}]}},
        "earningsTrend": {"trend": [{"period": "+1y", "endDate": "2027-12-31", "earningsEstimate": {"avg": {"raw": 75226.19}}}]},
    });
    let mut f = parse_summary(&r);
    assert_eq!(f.trailing_eps, Some(32343.0));
    assert!((f.trailing_pe.unwrap() - 178100.0 / 32343.0).abs() < 1e-9);
    assert_eq!(f.forward_eps, Some(75226.19));
    assert_eq!((f.dividend_rate, f.dividend_yield), (Some(5913.0), Some(0.0332)));
    fill_from_releases(&mut f);
    let revs: Vec<Option<f64>> = f.quarterly.iter().filter(|p| !p.is_estimate).map(|p| p.revenue).collect();
    assert_eq!(revs, vec![Some(93.8e12), Some(133.0e12), Some(171.5e12), Some(195.3e12)]);
}

#[test]
fn a_one_off_dividend_is_not_annualized() {
    use chartizer_core::events::{ChartEvent, EventKind};
    let now = d("2026-12-19");
    let div = |day: &str, v: f64| ChartEvent { time: d(day), kind: EventKind::Dividend, value: Some(v), estimate: None };
    let hist = vec![div("2025-09-29", 370.0), div("2025-12-29", 566.0), div("2026-03-30", 372.0), div("2026-06-29", 374.0), div("2026-09-29", 4601.0)];
    let mut f = Financials { dividend_rate: Some(18404.0), dividend_yield: Some(0.1058), ..Default::default() };
    settle_dividend_rate(&mut f, &hist, now);
    assert_eq!(f.dividend_rate, Some(5913.0));
    assert!((f.dividend_yield.unwrap() - 0.1058 * 5913.0 / 18404.0).abs() < 1e-12);
    // A regular payer's rate (four equal payments, one raised) stays.
    let mut g = Financials { dividend_rate: Some(3.92), dividend_yield: Some(0.0089), ..Default::default() };
    settle_dividend_rate(&mut g, &[div("2026-02-19", 0.91), div("2026-05-21", 0.91), div("2026-08-20", 0.91), div("2026-11-19", 0.98)], now);
    assert_eq!((g.dividend_rate, g.dividend_yield), (Some(3.92), Some(0.0089)));
    // The declared dividend still ahead.
    assert_eq!(chartizer_core::events::upcoming_dividend(Some(now + 86_400.0), Some(3.92), 4, now), Some((now + 86_400.0, Some(0.98))));
    assert_eq!(chartizer_core::events::upcoming_dividend(Some(now - 86_400.0), Some(3.92), 4, now), None);
}
