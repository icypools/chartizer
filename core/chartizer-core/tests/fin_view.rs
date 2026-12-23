use chartizer_core::fin_view::{self, axis_scale, period_label, Company, Look, Pick};
use serde_json::{json, Value};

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

fn look(w: f64) -> Look {
    Look { w, ..Default::default() }
}

fn demo() -> Company {
    let (dividends, splits) = fin_view::demo_dividends(1.765e9);
    Company { fin: fin_view::demo(1.765e9), dividends, splits }
}

/// The titles of a card's rows, and how many columns they have.
fn rows(v: &Value) -> (Vec<&str>, usize) {
    let r = v["rows"].as_array().unwrap();
    (r.iter().map(|r| r["title"].as_str().unwrap()).collect(), r[0]["cells"].as_array().unwrap().len())
}

#[test]
fn metric_cards_from_demo() {
    let f = fin_view::demo(1.765e9);
    let mut pick = Pick::default();
    let eps = fin_view::metric(&f, false, &mut pick, look(700.0));
    assert_eq!(eps["choice"], json!({"names": ["Adjusted", "GAAP"], "picked": 0}));
    assert_eq!(eps["periods"], json!({"names": ["Quarterly", "Annual"], "picked": 0}));
    // The rows under the bars, a surprise in its color, and whether the arrows go anywhere.
    assert_eq!(rows(&eps), (vec!["Reported", "Estimate", "Surprise"], 10));
    assert!(eps["rows"][2]["cells"].as_array().unwrap().iter().any(|c| c["tone"] == "down"));
    assert_eq!(eps["rows"][0]["cells"][9], json!({"text": "–", "tone": "secondary"}), "a forecast");
    assert_eq!(eps["steps"], json!({"earlier": true, "later": false}));
    assert!(eps["tip"].is_null());
    // The column under the pointer.
    let on = fin_view::metric(&f, false, &mut pick, Look { x: Some(5.0), ..look(700.0) });
    assert_eq!((on["tip"][0][1].as_str(), on["tip"][1][0].as_str().unwrap().split(' ').next()), (Some("title"), Some("Reported")));
    assert_ne!(on["ops"], eps["ops"]);
    // Scrolled back: no forecast any more, and never past the first period.
    let mut far = Pick { back: 99, ..pick };
    let back = fin_view::metric(&f, false, &mut far, look(700.0));
    assert!(far.back < 99);
    assert_ne!(back["rows"][0]["cells"][9]["text"], "–");
    assert_eq!(back["steps"], json!({"earlier": false, "later": true}));
    let rev = fin_view::metric(&f, true, &mut Pick { annual: true, ..pick }, Look { x: Some(150.0), dark: true, ..look(700.0) });
    assert!(rev["tip"][0][0].as_str().unwrap().starts_with("FY "));
    assert_eq!((&rev["choice"], &rev["periods"]["picked"]), (&Value::Null, &json!(1)));
    let o = fin_view::overview_chart(&f, true, look(400.0));
    assert!(o["ops"].as_str().unwrap().starts_with('[') && o["empty"].is_null());
    assert_eq!(fin_view::overview_stats(&f)[0], json!(["Market Cap", "2.41T"]));
    assert!(fin_view::next_report(&f)["lines"][0].as_str().unwrap().starts_with("EPS consensus"));
}

#[test]
fn the_window_and_its_tabs() {
    use chartizer_core::fin_desk::{frame, none_for, show, tab_id};
    assert_eq!((tab_id("Dividends"), tab_id("nonsense"), tab_id("")), ("dividends", "earnings", "earnings"));
    assert_eq!(none_for("AAPL"), "No financials available for AAPL");
    let c = demo();
    let of = |tab: &str| {
        let mut v = frame("DEMO", tab, true);
        assert_eq!((&v["tabs"][1], v["windowTitle"].as_str()), (&json!(["earnings", "EPS"]), Some("DEMO · Financials")));
        show(&mut v, &c, "DEMO", tab);
        v
    };
    let o = of("overview");
    assert_eq!((&o["cards"], o["name"].as_str(), o["windowTitle"].as_str()), (&json!(["overview.revenue", "overview.eps"]), Some("Demo Corp"), Some("Demo Corp · Financials")));
    assert!(o["next"]["title"].is_string() && o["source"].is_string());
    assert_eq!(of("earnings")["cards"], json!(["eps", "revenue"]));
    let s = of("statements");
    assert_eq!((&s["cards"], &s["source"]), (&json!(["statements"]), &Value::Null));
    let d = of("dividends");
    assert_eq!((d["recent"]["rows"].as_array().unwrap().len(), d["stats"][0][0].as_str()), (8, Some("Dividend Yield")));
    let mut none = frame("X", "dividends", false);
    show(&mut none, &Company::default(), "X", "dividends");
    assert_eq!((none["empty"].as_str(), &none["cards"]), (Some("This company doesn't pay a dividend."), &json!([])));
}

/// What is picked on a card stays with it, whatever is asked again, until another company is shown.
#[test]
fn picks_stay_with_their_card() {
    let c = demo();
    let mut d = chartizer_core::fin_desk::FinDesk::default();
    let mut ask = |card: &str, more: Value| {
        let mut v = json!({"card": card, "w": 700});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        d.card(&c, "DEMO", &v, false, false, 1.765e9)
    };
    ask("eps", json!({"step": "earlier"}));
    ask("eps", json!({"x": 5}));
    let e = ask("eps", json!({}));
    assert_eq!((&e["steps"]["later"], e["tip"].is_array()), (&json!(true), true));
    assert_eq!(ask("revenue", json!({}))["steps"]["later"], false);
    // Another basis or period starts at the latest, with nothing under the pointer.
    let e = ask("eps", json!({"choice": 1}));
    assert_eq!((&e["choice"]["picked"], &e["steps"]["later"], e["tip"].is_null()), (&json!(1), &json!(false), true));
    let e = ask("eps", json!({"period": 1}));
    assert_eq!((&e["choice"]["picked"], &e["periods"]["picked"]), (&json!(1), &json!(1)));
    assert_eq!(ask("estimates", json!({"choice": 1}))["choice"], json!({"names": ["EPS", "Revenue"], "picked": 1}));
    ask("eps", json!({"step": "earlier"}));
    let e = ask("eps", json!({"step": "later"}));
    assert_eq!(e["steps"]["later"], false);
    // The pointer is in one chart at a time.
    ask("eps", json!({"x": 5}));
    ask("revenue", json!({"x": 5}));
    assert!(ask("eps", json!({}))["tip"].is_null());
    assert!(ask("revenue", json!({"x": null}))["tip"].is_null());
    let e = d.card(&c, "OTHER", &json!({"card": "eps", "w": 700}), false, true, 1.765e9);
    assert_eq!((&e["choice"]["picked"], &e["periods"]["picked"]), (&json!(0), &json!(1)), "another company starts anew, by year as asked");
}

#[test]
fn a_phone_shows_fewer_periods() {
    let f = fin_view::demo(1.765e9);
    let n = |phone: bool| rows(&fin_view::metric(&f, false, &mut Pick::default(), Look { phone, ..look(400.0) })).1;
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
    let e = fin_view::estimates(&f, Pick::default(), Look { x: Some(700.0), ..look(760.0) });
    assert!(e["empty"].is_null());
    // 6 actual quarters, then the 2 forecast quarters with their consensus.
    assert_eq!(rows(&e), (vec!["Actual", "Average", "High", "Low", "# Est."], 8));
    assert_eq!((&e["rows"][0]["cells"][7]["text"], &e["rows"][1]["cells"][0]["text"]), (&json!("–"), &json!("–")));
    assert_eq!(e["tip"].as_array().unwrap().last().unwrap(), &json!(["28 analysts", "secondary"]));
    assert_eq!(e["legend"][1], json!(["Average Estimate", "#FF9800", "dashed"]));
    assert!(e["note"].as_str().unwrap().contains("(2 quarters ahead)"));
    assert!(!e["ops"].as_str().unwrap().is_empty());
    let r = fin_view::estimates(&f, Pick { choice: 1, annual: true, back: 0 }, Look { x: Some(1.0), phone: true, ..look(760.0) });
    assert_eq!((&r["choice"]["picked"], &r["periods"]["picked"]), (&json!(1), &json!(1)));
    assert!(r["tip"][0][0].as_str().unwrap().starts_with("FY'"));
    // No periods at all: the empty line, no chart.
    let none = fin_view::estimates(&Default::default(), Pick::default(), look(760.0));
    assert_eq!((none["empty"].as_str(), none["ops"].as_str()), (Some("No estimates available"), Some("")));
}

#[test]
fn dividends_from_demo() {
    use chartizer_core::events::{ChartEvent, EventKind};
    let now = 1.765e9;
    let c = demo();
    let of = |choice: usize, annual: bool| fin_view::dividends(&c, &mut Pick { choice, annual, back: 0 }, Look { x: Some(1.0), ..look(760.0) }, now);
    let d = of(0, false);
    assert_eq!(d["choice"]["names"], json!(["Adjusted", "As Paid"]));
    // One row, no legend: dividends have no estimates.
    assert_eq!((rows(&d), d["legend"].as_array().unwrap().len()), ((vec!["Reported"], 10), 0));
    assert_eq!(fin_view::dividend_stats(&c.fin)[0], json!(["Dividend Yield", "0.52%"]));
    let note = d["note"].as_str().unwrap();
    assert!(note.contains("4:1 split") && note.contains("Includes special dividends"), "{note}");
    let recent = fin_view::recent_dividends(&c.dividends);
    assert_eq!(recent["rows"].as_array().unwrap().len(), 8);
    assert!(recent["rows"].as_array().unwrap().iter().all(|r| r[2].is_null()));
    // As paid: payments before the split were 4x per (then) share.
    let first = |v: &Value| v["rows"][0]["cells"][0]["text"].as_str().unwrap().parse::<f64>().unwrap();
    let ratio = first(&of(1, true)) / first(&of(0, true));
    assert!((ratio - 4.0).abs() < 0.1, "{ratio}");
    let last = fin_view::dividends(&c, &mut Pick { annual: true, ..Default::default() }, Look { x: Some(700.0), ..look(760.0) }, now);
    assert!(last["tip"][0][0].as_str().unwrap().ends_with("YTD"));
    // Grouping: a skipped quarter shows as zero; specials are more than twice the median around them.
    let ev = |t: f64, v: f64| ChartEvent { time: t, kind: EventKind::Dividend, value: Some(v), estimate: None };
    let jan25 = 1_736_000_000.0;
    let g = fin_view::dividend_groups(&[ev(jan25, 0.5), ev(jan25 + 200.0 * 86_400.0, 0.5)], false, now);
    assert_eq!(g.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(), ["Q1 '25", "Q2 '25", "Q3 '25"]);
    assert_eq!(g[1].reported, Some(0.0));
    let sp = fin_view::specials(&[ev(1.0, 1.0), ev(2.0, 1.0), ev(3.0, 5.0), ev(4.0, 1.0), ev(5.0, 1.0)]);
    assert_eq!(sp.len(), 1);
    assert_eq!(sp[0].time, 3.0);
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
