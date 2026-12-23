use chartizer_core::session::Session;
use serde_json::json;

#[test]
fn study_settings_and_averages_round_trip() {
    let mut s = Session::new(false);
    s.set_bars(chartizer_core::session::demo_bars(300, 7, chartizer_core::model::Interval::D1));
    let id = s.command(&json!({"cmd":"addStudy","kind":"RSI"}))["id"].as_str().unwrap().to_string();
    let d = s.command(&json!({"cmd":"studies"}));
    assert_eq!(d[0]["params"][0]["value"], 14.0);
    assert_eq!(d[0]["source"], "close");
    s.update_study(&id, &json!({"params":[7.0],"color":"#112233","source":"hl2"}));
    let d = s.command(&json!({"cmd":"studies"}));
    assert_eq!(d[0]["params"][0]["value"], 7.0);
    assert_eq!(d[0]["color"], "#112233");
    assert_eq!(d[0]["source"], "hl2");
    assert_eq!(s.chart.panes.len(), 1);
    assert_eq!(s.chart.panes[0].color, "#112233");
    // Saved shape matches the Swift app's Study Codable, and reads back.
    s.reset_averages();
    let saved = s.settings_json();
    assert_eq!(saved["studies"][0]["kind"], "RSI");
    assert_eq!(saved["studies"][0]["style"]["source"], "hl2");
    assert_eq!(saved["movingAverages"].as_array().unwrap().len(), 1);
    let mut t = Session::new(false);
    t.apply_settings(&saved);
    assert_eq!(t.settings_json(), saved);
    // Reset, MA editing, MA reset.
    s.update_study(&id, &json!({"reset":true}));
    assert_eq!(s.command(&json!({"cmd":"studies"}))[0]["params"][0]["value"], 14.0);
    s.set_averages(&json!([{"kind":"WMA","length":9,"colorHex":"#ff0000"},{"kind":"EMA","length":0,"colorHex":"#00ff00"}]));
    assert_eq!(s.averages.len(), 1, "invalid length dropped");
    assert!(!s.averages[0].id.is_empty());
    assert_eq!(s.chart.averages.len(), 1);
    assert_eq!(s.command(&json!({"cmd":"resetAverages"}))["rows"].as_array().unwrap().len(), 1);
    // Unknown fields from other platforms survive.
    let mut u = Session::new(false);
    u.apply_settings(&json!({"studies":[{"id":"X","kind":"Bollinger Bands","params":[20,2],"colorHex":"#2962FF","paneHeight":120,"abovePrice":true,"style":{"lines":{"basis":{"width":2}}}}]}));
    let back = u.settings_json();
    assert_eq!(back["studies"][0]["abovePrice"], true);
    assert_eq!(back["studies"][0]["style"]["lines"]["basis"]["width"], 2.0);
    s.command(&json!({"cmd":"removeStudy","id":id}));
    assert_eq!(s.command(&json!({"cmd":"studies"})).as_array().unwrap().len(), 0);
}

#[test]
fn study_style_applies_and_round_trips() {
    let mut s = Session::new(false);
    s.set_bars(chartizer_core::session::demo_bars(300, 7, chartizer_core::model::Interval::D1));
    let bb = s.command(&json!({"cmd":"addStudy","kind":"BB"}))["id"].as_str().unwrap().to_string();
    let rsi = s.command(&json!({"cmd":"addStudy","kind":"RSI"}))["id"].as_str().unwrap().to_string();
    let d = s.command(&json!({"cmd":"studies"}));
    assert_eq!(d[0]["maType"], "SMA");
    assert_eq!(d[0]["offset"], 0);
    let names: Vec<&str> = d[0]["lines"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
    assert!(names.len() >= 3, "{names:?}");
    assert_eq!(d[1]["levels"], json!([30.0, 50.0, 70.0]));
    assert_eq!(d[1]["offset"], serde_json::Value::Null);
    s.update_study(&bb, &json!({"maType":"EMA","offset":3,"lines":{names[0]:{"color":"#00FF00","width":2.5,"dashed":true,"hidden":true}}}));
    s.update_study(&rsi, &json!({"levels":[20,80],"levelFill":false,"precision":1}));
    let d = s.command(&json!({"cmd":"studies"}));
    assert_eq!(d[0]["maType"], "EMA");
    assert_eq!(d[0]["offset"], 3);
    assert_eq!(d[0]["lines"][0]["hidden"], true);
    assert_eq!(d[0]["lines"][0]["dashed"], true);
    assert_eq!(d[1]["levels"], json!([20.0, 80.0]));
    assert_eq!(s.chart.panes[0].precision, Some(1));
    assert_eq!(s.chart.panes[0].level_fill, Some(false));
    assert!(s.chart.overlays[0].lines[0].hidden);
    // Swift's StudyStyle shape, and back.
    let saved = s.settings_json();
    assert_eq!(saved["studies"][0]["style"]["maType"], "EMA");
    assert_eq!(saved["studies"][0]["style"]["lines"][names[0]]["width"], 2.5);
    assert_eq!(saved["studies"][1]["style"]["levels"], json!([20.0, 80.0]));
    let mut t = Session::new(false);
    t.apply_settings(&saved);
    assert_eq!(t.settings_json(), saved);
    // Back to the default MA type clears it; showLevels false hides guides.
    s.update_study(&bb, &json!({"maType":"SMA","offset":0}));
    assert!(s.settings_json()["studies"][0]["style"].get("maType").is_none());
    s.update_study(&rsi, &json!({"showLevels":false}));
    assert!(s.chart.panes[0].out.levels.is_empty());
}

#[test]
fn chart_style_commands_and_saved_with_settings() {
    let mut s = Session::new(false);
    let r = s.command(&json!({"cmd":"setChartStyle","style":{"thickness":0.4,"areaOpacity":0.3,"type":"Area"}}));
    assert_eq!(r["style"]["thickness"], 0.4);
    assert_eq!(r["style"]["type"], "Area");
    assert_eq!(r["defaults"]["baselineLevel"], 0.5);
    let saved = s.settings_json();
    assert_eq!(saved["chartStyle"]["areaOpacity"], 0.3);
    let mut t = Session::new(false);
    t.apply_settings(&saved);
    assert_eq!(t.chart_style_json()["style"], r["style"]);
    let b = s.command(&json!({"cmd":"chartType"}));
    assert_eq!((b["type"].as_str(), b["tip"].as_str()), (Some("Area"), Some("Chart Type: Area")));
    // A row of the style page: the style's own, or a preference to save.
    let r = s.command(&json!({"cmd":"styleEdit","row":"thickness","value":55.0}));
    assert_eq!((&r["text"], &r["prefs"], s.chart.style.thickness), (&json!("55%"), &json!(null), 0.55));
    let r = s.command(&json!({"cmd":"styleEdit","row":"chart.extHoursOpacity","value":12.4}));
    assert_eq!((&r["prefs"], s.prefs.ext_hours_opacity), (&json!({"chart.extHoursOpacity": 12.0}), 12.0));
    let back = s.command(&json!({"cmd":"setChartStyle","reset":true}));
    assert_eq!(back["style"]["thickness"], 0.7);
    assert_eq!(back["style"]["type"], "Candles");
}

#[test]
fn candle_width_holds_across_timeframes() {
    use chartizer_core::model::Interval;
    use chartizer_core::session::demo_bars;
    let mut s = Session::new(false);
    s.set_bars(demo_bars(500, 1, Interval::D1));
    s.render(800.0, 500.0);
    let w0 = s.command(&json!({"cmd":"candleWidth"}))["width"].as_f64().unwrap();
    assert!(w0 > 0.0);
    // Zoomed to 12-point bars at the next render, on new bars of another timeframe too.
    assert_eq!(s.command(&json!({"cmd":"setCandleWidth","width":12.0}))["ok"], true);
    s.interval = Interval::H1;
    s.set_bars(demo_bars(500, 2, Interval::H1));
    s.render(800.0, 500.0);
    let w = s.command(&json!({"cmd":"candleWidth"}))["width"].as_f64().unwrap();
    assert!((w - 12.0).abs() < 0.5, "{w}");
    // Applied once: a later zoom gesture isn't undone by the next render.
    s.chart.zoom(2.0, 700.0);
    s.render(800.0, 500.0);
    assert!(s.command(&json!({"cmd":"candleWidth"}))["width"].as_f64().unwrap() < 8.0);
}

#[test]
fn indicator_pane_axis_stretch_is_saved_with_the_indicator() {
    use chartizer_core::model::Interval;
    use chartizer_core::session::demo_bars;
    let mut s = Session::new(false);
    s.set_bars(demo_bars(300, 3, Interval::D1));
    let id = s.command(&json!({"cmd":"addStudy","kind":"RSI"}))["id"].as_str().unwrap().to_string();
    s.render(800.0, 600.0);
    let plot = s.chart.plot_rect(800.0, 600.0);
    // Beside the RSI pane (below the price chart), on the axis.
    let (x, y) = (plot.max_x() + 10.0, plot.max_y() + 30.0);
    assert_eq!(s.command(&json!({"cmd":"pointerDown","x":x,"y":y}))["on"], "paneAxis");
    s.command(&json!({"cmd":"pointerMove","x":x,"y":y + 60.0}));
    let v = s.command(&json!({"cmd":"pointerUp"}))["pane"]["scale"].as_f64().unwrap();
    assert!(v > 1.3, "down squeezes: {v}");
    let saved = s.settings_json();
    let rec = saved["studies"].as_array().unwrap().iter().find(|r| r["id"] == id.as_str()).unwrap().clone();
    assert!((rec["paneScale"].as_f64().unwrap() - v).abs() < 1e-12);
    assert!((s.chart.panes[0].scale - v).abs() < 1e-12);
    // Over the price chart's axis it is no pane; a double tap on the pane's axis fits it again.
    assert_eq!(s.command(&json!({"cmd":"pointerDown","x":x,"y":plot.y + 20.0}))["on"], "scale");
    assert_eq!(s.command(&json!({"cmd":"doubleClick","x":x,"y":y}))["on"], "paneAxis");
    assert_eq!(s.chart.panes[0].scale, 1.0);
}

#[test]
fn vwap_anchor_bands_and_fill_from_the_settings_sheet() {
    use chartizer_core::model::Interval;
    use chartizer_core::session::demo_bars;
    let mut s = Session::new(false);
    s.interval = Interval::D1;
    s.set_bars(demo_bars(300, 5, Interval::D1));
    let id = s.command(&json!({"cmd":"addStudy","kind":"VWAP"}))["id"].as_str().unwrap().to_string();
    let d = &s.command(&json!({"cmd":"studies"}))[0]["vwap"];
    assert_eq!(d["anchor"], json!(null));
    let anchors = &s.command(&json!({"cmd":"studyPage","id":id}))["sections"][1]["rows"][0]["options"];
    assert_eq!(anchors[0]["title"], "Auto (Year)");
    let lines0 = s.chart.overlays[0].lines.len();
    s.update_study(&id, &json!({"vwap":{"anchor":"M","bands":[true,false,true],"fill":false}}));
    let d = &s.command(&json!({"cmd":"studies"}))[0]["vwap"];
    assert_eq!(d["anchor"], "M");
    assert_eq!(d["bands"], json!([true, false, true]));
    assert_eq!(d["fill"], false);
    assert_eq!(s.chart.overlays[0].lines.len(), 5, "VWAP and ±1σ, ±3σ (was {lines0})");
    let saved = s.settings_json();
    assert_eq!(saved["studies"][0]["vw"]["anchor"], "M");
    // "From a Date…": the latest bar's day; a bad anchor is auto.
    s.update_study(&id, &json!({"vwap":{"anchor":"date"}}));
    let a = s.command(&json!({"cmd":"studies"}))[0]["vwap"]["anchor"].as_str().unwrap().to_string();
    assert!(a.starts_with("t:"), "{a}");
    s.update_study(&id, &json!({"vwap":{"anchor":"nope"}}));
    assert_eq!(s.command(&json!({"cmd":"studies"}))[0]["vwap"]["anchor"], json!(null));
    // Reset: back to the defaults.
    s.update_study(&id, &json!({"reset":true}));
    assert!(s.settings_json()["studies"][0].get("vw").is_none());
}
