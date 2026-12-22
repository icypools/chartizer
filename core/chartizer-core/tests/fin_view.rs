use chartizer_core::fin_view::{self, axis_scale, period_label};

#[test]
fn labels_and_axis() {
    // 2025-09-27 (a fiscal quarter end) → Q3 '25; a fiscal year ending then → FY 2025 / FY'25.
    let t = 1_758_931_200.0;
    assert_eq!(period_label(t, false, false), "Q3 '25");
    assert_eq!(period_label(t, true, false), "FY 2025");
    assert_eq!(period_label(t, true, true), "FY'25");
    let (lo, hi, ticks) = axis_scale(0.0, 2.36, 4);
    assert_eq!((lo, hi), (0.0, 3.0));
    assert_eq!(ticks, vec![0.0, 1.0, 2.0, 3.0]);
}

#[test]
fn metric_cards_from_demo() {
    let f = fin_view::demo(1.765e9);
    let eps = fin_view::metric(&f, "eps", false, 0, 0, 10, 700.0, false, None, false);
    let g = eps["groups"].as_array().unwrap();
    assert_eq!(g.len(), 10);
    assert_eq!(eps["bases"], serde_json::json!(["Adjusted", "GAAP"]));
    assert!(g.last().unwrap()["forecast"].as_bool().unwrap());
    assert!(g.iter().any(|x| x["surprise"].as_f64().is_some_and(|s| s < 0.0)));
    // The rows under the bars, a surprise in its color, and where the arrows go: half a window each.
    let rows = eps["rows"].as_array().unwrap();
    assert_eq!(rows.iter().map(|r| r["title"].as_str().unwrap()).collect::<Vec<_>>(), ["Reported", "Estimate", "Surprise"]);
    assert!(rows[2]["cells"].as_array().unwrap().iter().any(|c| c["tone"] == "down"));
    assert_eq!((&eps["earlier"], &eps["later"]), (&serde_json::json!(4), &serde_json::Value::Null));
    assert_eq!(g[0]["tip"][0], serde_json::json!([g[0]["label"], "title"]));
    // Scrolled back: the window ends 4 periods earlier.
    let back = fin_view::metric(&f, "eps", false, 0, 4, 10, 700.0, false, None, false);
    assert_eq!(back["shift"], 4);
    assert!(!back["groups"].as_array().unwrap().last().unwrap()["forecast"].as_bool().unwrap());
    let rev = fin_view::metric(&f, "revenue", true, 0, 0, 7, 700.0, true, Some(1), false);
    assert!(rev["groups"].as_array().unwrap()[0]["label"].as_str().unwrap().starts_with("FY "));
    assert!(!rev["ops"].as_str().unwrap().is_empty());
    let o = fin_view::overview(&f, 400.0, false, false, None);
    assert_eq!(o["stats"][0], serde_json::json!(["Market Cap", "2.41T"]));
    assert!(o["next"]["lines"][0].as_str().unwrap().starts_with("EPS consensus"));
}

#[test]
fn words_and_tabs() {
    let w = fin_view::words(true, Some("Dividends"));
    assert_eq!(w["tab"], "dividends");
    assert_eq!(w["tabs"][1], serde_json::json!(["earnings", "EPS", "source"]));
    assert_eq!(fin_view::words(false, None)["tab"], "earnings");
    assert_eq!(fin_view::tab_id(Some("nonsense")), "earnings");
    assert_eq!(fin_view::none_for("AAPL"), "No financials available for AAPL");
}

#[test]
fn a_phone_shows_fewer_periods() {
    let f = fin_view::demo(1.765e9);
    let n = |phone: bool| fin_view::page(&f, &[], &[], "DEMO", &serde_json::json!({"tab": "eps", "phone": phone}), 1.765e9)["groups"].as_array().unwrap().len();
    assert_eq!((n(false), n(true)), (10, 6));
}

#[test]
fn draw_list_json_round_trip() {
    use chartizer_core::session::{ops_from_str, ops_json};
    let f = fin_view::demo(1.765e9);
    let g = fin_view::groups(&f.quarterly, false, false, |p| {
        (p.eps_actual, p.eps_est.as_ref().and_then(|e| e.avg))
    });
    let ops = fin_view::bar_chart(
        &g,
        fin_view::Format::Eps,
        700.0,
        210.0,
        true,
        Some(2),
        false,
    );
    let back = ops_from_str(&ops_json(&ops));
    assert_eq!(back.len(), ops.len());
    // Numbers are rounded to 0.01 and colors to 4 decimals on the way out: a second trip is exact.
    assert_eq!(ops_json(&back), ops_json(&ops));
}

#[test]
fn estimates_from_demo() {
    let f = fin_view::demo(1.765e9);
    let e = fin_view::estimates(&f, false, false, 760.0, false, Some(7), false);
    assert!(e["empty"].is_null());
    let pts = e["points"].as_array().unwrap();
    // 6 actual quarters, then the 2 forecast quarters with their consensus.
    assert_eq!(pts.len(), 8);
    assert_eq!(pts.iter().filter(|p| p["forecast"].as_bool().unwrap()).count(), 2);
    assert!(pts[7]["high"].as_f64().unwrap() > pts[7]["avg"].as_f64().unwrap());
    assert_eq!(pts[7]["tip"].as_array().unwrap().last().unwrap(), &serde_json::json!(["28 analysts", "secondary"]));
    let rows = e["rows"].as_array().unwrap();
    assert_eq!(rows.iter().map(|r| r["title"].as_str().unwrap()).collect::<Vec<_>>(), ["Actual", "Average", "High", "Low", "# Est."]);
    assert!(rows[0]["cells"][7]["text"].is_null() && rows[1]["cells"][0]["text"].is_null());
    assert!(e["footnote"].as_str().unwrap().contains("(2 quarters ahead)"));
    assert!(!e["ops"].as_str().unwrap().is_empty());
    let r = fin_view::estimates(&f, true, true, 760.0, true, None, true);
    assert_eq!(r["metric"], "revenue");
    assert!(r["points"][0]["label"].as_str().unwrap().starts_with("FY'"));
    // No periods at all: the empty line, no chart.
    let none = fin_view::estimates(&Default::default(), false, false, 760.0, false, None, false);
    assert_eq!(none["empty"], "No estimates available");
    assert_eq!(none["ops"], "[]");
}

#[test]
fn dividends_from_demo() {
    use chartizer_core::events::{ChartEvent, EventKind};
    let now = 1.765e9;
    let f = fin_view::demo(now);
    let (divs, splits) = fin_view::demo_dividends(now);
    let d = fin_view::dividends(&f, &divs, &splits, false, 0, 0, 10, 760.0, false, None, now);
    assert!(d["empty"].is_null());
    assert_eq!(d["bases"], serde_json::json!(["Adjusted", "As Paid"]));
    assert_eq!(d["groups"].as_array().unwrap().len(), 10);
    // One row, no legend: dividends have no estimates.
    assert_eq!((d["rows"].as_array().unwrap().len(), d["legend"].as_array().unwrap().len()), (1, 0));
    assert_eq!(d["stats"][0], serde_json::json!(["Dividend Yield", "0.52%"]));
    let note = d["note"].as_str().unwrap();
    assert!(note.contains("4:1 split") && note.contains("Includes special dividends"), "{note}");
    assert_eq!(d["recent"].as_array().unwrap().len(), 8);
    assert!(d["recent"].as_array().unwrap().iter().all(|r| !r["special"].as_bool().unwrap()));
    // As paid: payments before the split were 4x per (then) share.
    let paid = fin_view::dividends(&f, &divs, &splits, true, 1, 0, 20, 760.0, false, None, now);
    let adj = fin_view::dividends(&f, &divs, &splits, true, 0, 0, 20, 760.0, false, None, now);
    let first = |v: &serde_json::Value| v["groups"][0]["reported"].as_f64().unwrap();
    assert!((first(&paid) / first(&adj) - 4.0).abs() < 1e-9);
    assert!(adj["groups"].as_array().unwrap().last().unwrap()["label"].as_str().unwrap().ends_with("YTD"));
    // Grouping: a skipped quarter shows as zero; specials are more than twice the median around them.
    let ev = |t: f64, v: f64| ChartEvent { time: t, kind: EventKind::Dividend, value: Some(v), estimate: None };
    let jan25 = 1_736_000_000.0;
    let g = fin_view::dividend_groups(&[ev(jan25, 0.5), ev(jan25 + 200.0 * 86_400.0, 0.5)], false, now);
    assert_eq!(g.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(), ["Q1 '25", "Q2 '25", "Q3 '25"]);
    assert_eq!(g[1].reported, Some(0.0));
    let sp = fin_view::specials(&[ev(1.0, 1.0), ev(2.0, 1.0), ev(3.0, 5.0), ev(4.0, 1.0), ev(5.0, 1.0)]);
    assert_eq!(sp.len(), 1);
    assert_eq!(sp[0].time, 3.0);
    // No dividends and no rate: the "doesn't pay" line.
    let none = fin_view::dividends(&Default::default(), &[], &[], false, 0, 0, 10, 760.0, false, None, now);
    assert_eq!(none["empty"], "This company doesn't pay a dividend.");
}

#[test]
fn statements_from_demo() {
    let f = fin_view::demo(1.765e9);
    let s = fin_view::statements(&f, false, false);
    assert!(s["empty"].is_null());
    assert_eq!(s["columns"].as_array().unwrap().len(), 10);
    let rows = s["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[0]["title"], "Revenue");
    assert_eq!(rows[2]["strong"], false);
    assert!(rows[2]["cells"][0]["text"].as_str().unwrap().ends_with('%'));
    let a = fin_view::statements(&f, true, true);
    assert!(a["columns"][0].as_str().unwrap().starts_with("FY'"));
    let none = fin_view::statements(&Default::default(), false, false);
    assert!(none["empty"].as_str().unwrap().starts_with("No statement data"));
}

#[test]
fn parse_dividends_and_splits() {
    let r = serde_json::json!({"events": {
        "dividends": {"2": {"date": 200, "amount": 0.25}, "1": {"date": 100, "amount": 0.24}, "3": {"date": 300, "amount": 0}},
        "splits": {"9": {"date": 150, "numerator": 4, "denominator": 1, "splitRatio": "4:1"}, "8": {"date": 50, "numerator": 1, "denominator": 10}}
    }});
    let (d, s) = chartizer_core::financials::parse_dividends_splits(&r);
    assert_eq!(d.iter().map(|e| e.time).collect::<Vec<_>>(), [100.0, 200.0]);
    assert_eq!(s.len(), 2);
    assert_eq!((s[0].ratio.as_str(), s[0].factor), ("1:10", 0.1));
    assert_eq!(s[1].ratio, "4:1");
}

/// The compact copy the apps keep on disk reads back as the same financials (dates are whole seconds already).
#[test]
fn financials_json_round_trips() {
    let f = chartizer_core::fin_view::demo(1_765_000_000.0);
    let back = chartizer_core::financials::Financials::from_json(&f.to_json()).expect("reads");
    assert_eq!(back.to_json(), f.to_json());
    assert_eq!(back, f);
}

#[test]
fn axis_labels_never_run_into_each_other() {
    let labels = ["Q3 '25", "Q4 '25", "Q1 '26"];
    assert_eq!(chartizer_core::fin_view::label_step(labels.into_iter(), 60.0), 1);
    assert_eq!(chartizer_core::fin_view::label_step(labels.into_iter(), 31.0), 2);
    assert_eq!(chartizer_core::fin_view::label_step(labels.into_iter(), 12.0), 3);
}

/// The D / E cards: what the bubble knows while the financials load, then the quarter's numbers.
#[test]
fn event_cards() {
    use chartizer_core::fin_view::{demo, event_card};
    let f = demo(1.797e9);
    let q = f.quarterly.iter().rev().find(|p| !p.is_estimate).unwrap();
    let spot = serde_json::json!({"kind": "earnings", "time": q.end + 30.0 * 86_400.0, "value": 1.2, "estimate": 1.0, "color": "#089981"});
    let c = event_card(&spot, None, true);
    assert_eq!((c["title"].as_str(), c["loading"].as_bool()), (Some("Earnings"), Some(true)));
    assert_eq!(c["sections"][0]["rows"][2], serde_json::json!(["Surprise", "+0.20 (+20.0%)", "#089981"]));
    let c = event_card(&spot, Some(&f), false);
    assert_eq!(c["sections"][1]["heading"], "Revenue");
    assert!(c["side"].as_str().unwrap().starts_with('Q'));
    let c = event_card(&serde_json::json!({"kind": "upcoming", "time": 1.8e9}), Some(&f), false);
    assert_eq!((c["title"].as_str(), c["sections"][0]["heading"].as_str()), (Some("Next Earnings"), Some("EPS Estimate")));
    let c = event_card(&serde_json::json!({"kind": "dividend", "time": 1.79e9, "value": 0.25}), None, false);
    assert_eq!(c["sections"][0]["rows"][1][1], "0.25");
    let c = event_card(&serde_json::json!({"kind": "earnings", "time": 1.0}), None, false);
    assert_eq!(c["notes"].as_array().unwrap().len(), 1);
}
