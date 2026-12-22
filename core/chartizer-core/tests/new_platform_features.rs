//! Timeframe stars, scale switches and the price axis stretch, futures names, volume profiles and net dollar volume, as
//! the Linux, Windows and Android shells use them through `Session::command`.

use chartizer_core::chart::Op;
use chartizer_core::futures::Now;
use chartizer_core::model::Interval;
use chartizer_core::net_volume::{self as nv, NetVolumeData, NetVolumeOptions};
use chartizer_core::prefs::Prefs;
use chartizer_core::session::{demo_bars, Extras, Session};
use chartizer_core::{names, Bar};
use serde_json::json;

fn now() -> Now {
    // 2026-06-15 12:00 UTC.
    Now::new(1_781_524_800.0, chrono_tz::America::New_York)
}

fn session(iv: Interval) -> Session {
    let mut s = Session::new(false);
    s.interval = iv;
    s.size = (1000.0, 700.0);
    s.set_bars(demo_bars(400, 7, iv));
    // With the moving-average set on (a new chart has none).
    s.reset_averages();
    s
}

#[test]
fn favorite_timeframes_are_saved_in_picker_order() {
    let mut p = Prefs::default();
    assert_eq!(p.favorite_intervals, ["5m", "15m", "1h", "4h", "D", "W", "M", "3M", "6M", "12M"]);
    assert!(p.toggle_favorite("2h"));
    assert!(p.toggle_favorite("5m"));
    // Not a timeframe; "7m" would be one of the person's own (timeframes.rs).
    assert!(!p.toggle_favorite("7x"));
    assert_eq!(p.favorite_intervals, ["15m", "1h", "2h", "4h", "D", "W", "M", "3M", "6M", "12M"]);
    let j = p.to_json();
    assert_eq!(j["tf.favorites"][2], "2h");
    // As the Mac reads it: known names, in the picker's order.
    let mut q = Prefs::default();
    q.apply(&json!({"tf.favorites": ["W", "1m", "bogus", "3D"]}));
    assert_eq!(q.favorite_intervals, ["1m", "3D", "W"]);
    assert_eq!(Interval::H6.long_name(), "6 Hours");
    assert_eq!(Interval::M1.long_name(), "1 Minute");
    assert_eq!(Interval::Mo3.long_name(), "3 Months (Quarterly)");
    assert_eq!(Interval::GROUPS.iter().map(|g| g.1.len()).sum::<usize>(), Interval::ALL.len());

    let mut s = session(Interval::D1);
    let t = s.command(&json!({"cmd": "timeframes"}));
    assert_eq!(t["groups"][0]["title"], "Minutes");
    assert_eq!(t["groups"][0]["intervals"][3]["name"], "5m");
    assert_eq!(t["groups"][0]["intervals"][3]["starred"], true);
    assert_eq!(t["current"], "D");
    let t = s.command(&json!({"cmd": "toggleFavorite", "interval": "45m"}));
    assert_eq!(t["changed"], true);
    assert!(t["favorites"].as_array().unwrap().contains(&json!("45m")));
    // Reset to defaults brings the shipped stars back.
    s.command(&json!({"cmd": "resetPrefs"}));
    assert_eq!(s.prefs.favorite_intervals.len(), 10);
}

#[test]
fn scale_switches_axis_stretch_and_saving() {
    let mut s = session(Interval::D1);
    let r = s.command(&json!({"cmd": "scale"}));
    assert_eq!(r["autoScale"], true);
    assert_eq!(r["inverted"], false);
    let r = s.command(&json!({"cmd": "setScale", "inverted": true}));
    assert_eq!(r["inverted"], true);
    assert!(s.chart.options.inverted);
    // Auto off freezes the range shown.
    let plot = s.chart.plot_rect(1000.0, 700.0);
    let fitted = s.chart.frame(plot).map(|f| (f.lo, f.hi)).unwrap();
    s.command(&json!({"cmd": "setScale", "autoScale": false}));
    assert_eq!(s.chart.manual_range, Some(fitted));
    s.command(&json!({"cmd": "setScale", "autoScale": true}));
    assert_eq!(s.chart.manual_range, None);
    // Dragging the price axis: down squeezes (a taller range), auto goes off.
    assert_eq!(s.command(&json!({"cmd": "scaleDragBegin", "x": 100.0, "y": 200.0}))["axis"], false);
    assert_eq!(s.command(&json!({"cmd": "scaleDragBegin", "x": plot.max_x() + 10.0, "y": 200.0}))["axis"], true);
    let r = s.command(&json!({"cmd": "scaleDragTo", "dy": 150.0}));
    assert_eq!(r["autoScale"], false);
    assert_eq!(r["stretched"], true);
    let (lo, hi) = s.chart.manual_range.unwrap();
    assert!(((hi - lo) / (fitted.1 - fitted.0) - std::f64::consts::E).abs() < 1e-9);
    s.command(&json!({"cmd": "scaleDragEnd"}));
    // The same chart reloaded keeps the stretch; another symbol fits again.
    s.set_bars(demo_bars(400, 8, Interval::D1));
    assert!(s.chart.manual_range.is_some());
    s.symbol = "QQQ".into();
    s.set_bars(demo_bars(400, 9, Interval::D1));
    assert!(s.chart.manual_range.is_none());
    // A log or % switch fits again and turns auto on.
    s.command(&json!({"cmd": "setScale", "autoScale": false}));
    s.command(&json!({"cmd": "setScale", "log": true}));
    assert!(s.chart.options.auto_scale && s.chart.options.log);
    // ETH: saved in prefs, reload on intraday charts only.
    let r = s.command(&json!({"cmd": "setScale", "eth": false}));
    assert_eq!(r["prefs"], true);
    assert_eq!(r["reload"], false);
    assert!(!s.prefs.extended_hours);
    // Saved with the chart in the Mac's settings.json keys, and read back.
    let saved = s.settings_json();
    assert_eq!(saved["logScale"], true);
    assert_eq!(saved["inverted"], true);
    assert_eq!(saved["autoScale"], true);
    let mut t = Session::new(false);
    t.apply_settings(&saved);
    assert!(t.chart.options.log && t.chart.options.inverted && !t.chart.options.percent);
    // Reset to defaults: switches back.
    s.command(&json!({"cmd": "resetPrefs"}));
    assert!(!s.chart.options.inverted && !s.chart.options.log && s.chart.options.auto_scale);
}

#[test]
fn futures_names() {
    let n = now();
    assert_eq!(names::futures_label("ZCZ26", n).as_deref(), Some("Corn · Dec 2026"));
    assert_eq!(names::futures_label("ZC1!", n).as_deref(), Some("Corn"));
    assert_eq!(names::futures_label("CL2!", n).as_deref(), Some("WTI Crude Oil · 2nd month"));
    assert_eq!(names::legend_label("ZCZ26", n).as_deref(), Some("Corn Futures, Dec 2026 · CBOT"));
    assert_eq!(names::subtitle("ZCZ26", true, false, n), "Corn · Dec 2026");
    // Off: what the ticker is instead.
    assert_eq!(names::subtitle("ZCZ26", false, true, n), "Corn Futures, Dec 2026 · CBOT");
    assert_eq!(names::subtitle("NVDA/AMD", true, false, n), "Spread");
    // An alias of a continuous future: the contract's name.
    assert!(names::legend_label("USOIL", n).unwrap().starts_with("WTI Crude Oil Futures"));
    let j = names::names_json(&["ZCZ26".into(), "###SECTION".into()], true, false, n);
    assert_eq!(j["ZCZ26"]["futures"], "Corn · Dec 2026");
    assert!(j.get("###SECTION").is_none());
    // Names quotes bring show in the legend.
    names::note("ZZTEST", Some("Test Corp"), Some("NasdaqGS"));
    assert_eq!(names::legend_label("ZZTEST", n).as_deref(), Some("Test Corp · NasdaqGS"));
    let mut s = Session::new(false);
    s.symbol = "ZZTEST".into();
    s.set_bars(demo_bars(50, 1, Interval::D1));
    assert!(s.legend().starts_with("ZZTEST · Test Corp · NasdaqGS · W"));
    // Search shows a watchlist future by its contract.
    let hits = chartizer_core::search::search_local("ZCZ", &["ZCZ26".into()], n);
    assert_eq!(hits[0].name, "Corn · Dec 2026");
    // The setting is saved and reset.
    let mut p = Prefs::default();
    p.apply(&json!({"watchlist.futuresNames": false}));
    assert!(!p.show_futures_names);
    assert_eq!(p.to_json()["watchlist.futuresNames"], false);
}

fn profile_fills(ops: &[Op], color: &str) -> usize {
    let c = chartizer_core::chart::Rgba::hex(color);
    ops.iter()
        .filter(|o| matches!(o, Op::Fill { color: k, .. } if (k.r - c.r).abs() < 1e-3 && (k.g - c.g).abs() < 1e-3 && (k.b - c.b).abs() < 1e-3 && k.a < 1.0))
        .count()
}

#[test]
fn volume_profiles_draw_and_report() {
    // Weekly: the visible-range profile is built from daily bars once they load.
    let mut s = session(Interval::W1);
    let up = s.chart.theme.profile_up.clone();
    assert_eq!(profile_fills(&s.render(1000.0, 700.0), &up), 0);
    let id = s.command(&json!({"cmd": "addStudy", "kind": "Volume Profile (Visible Range)"}))["id"].as_str().unwrap().to_string();
    // It wants finer bars; until they come the chart's own bars make the profile.
    let req = s.extras_request().expect("finer bars wanted");
    assert!(!req.fine.is_empty());
    let ops = s.render(1000.0, 700.0);
    assert!(profile_fills(&ops, &up) >= 10, "rows drawn");
    assert!(ops.iter().any(|o| matches!(o, Op::Text { text, .. } if text.starts_with("POC "))));
    let vp = s.command(&json!({"cmd": "volumeProfile", "id": id}));
    let p = &vp[0]["profiles"][0];
    assert_eq!(p["rows"].as_array().unwrap().len(), 24);
    assert!(p["val"].as_f64().unwrap() <= p["poc"].as_f64().unwrap() && p["poc"].as_f64().unwrap() <= p["vah"].as_f64().unwrap());
    // Finer bars arrive and are used.
    let fine = demo_bars(4000, 3, req.fine[0]);
    s.set_extras(Extras { symbol: s.symbol.clone(), interval: s.interval, fine: vec![(req.fine[0], fine)], asked: req.fine.clone(), net_volume: vec![] });
    assert!(s.extras_request().is_none());
    // Options in the Swift shape; outline only draws no filled rows.
    s.command(&json!({"cmd": "updateStudy", "id": id, "vp": {"style": "outline", "outline": true}}));
    assert_eq!(s.settings_json()["studies"][0]["vp"]["style"], "outline");
    assert_eq!(profile_fills(&s.render(1000.0, 700.0), &up), 0);
    // Fixed period: one profile per day on an hourly chart, with the period's levels.
    s.command(&json!({"cmd": "removeStudy", "id": id}));
    s.interval = Interval::H1;
    s.set_bars(demo_bars(400, 7, Interval::H1));
    let id = s.command(&json!({"cmd": "addStudy", "kind": "Volume Profile (Fixed Period)"}))["id"].as_str().unwrap().to_string();
    s.command(&json!({"cmd": "updateStudy", "id": id, "period": "D", "vp": {"priorLevels": true}}));
    let d = s.command(&json!({"cmd": "studies"}));
    assert_eq!(d[0]["period"], "D");
    assert_eq!(d[0]["vp"]["priorLevels"], true);
    assert!(d[0]["periods"].as_array().unwrap().len() >= 8);
    let ops = s.render(1000.0, 700.0);
    assert!(ops.iter().any(|o| matches!(o, Op::Text { text, .. } if text.starts_with("pDH "))));
    assert!(s.chart.profiles[0].fixed.len() > 5);
    // Hidden from the chart: nothing drawn.
    s.prefs.set_hidden(&format!("st:{id}"), true);
    s.recompute();
    assert!(s.chart.profiles.is_empty());
    // Reset clears the options.
    s.prefs.set_hidden(&format!("st:{id}"), false);
    s.command(&json!({"cmd": "updateStudy", "id": id, "reset": true}));
    assert!(s.settings_json()["studies"][0].get("period").is_none());
}

#[test]
fn net_dollar_volume_from_venue_sums() {
    let bars: Vec<Bar> = demo_bars(60, 5, Interval::D1);
    let tz = chrono_tz::America::New_York;
    let o = NetVolumeOptions::default();
    // Before the venues are in: the chart's own dollar volume.
    let own = nv::output(&o, "#2962FF", None, &bars, Interval::D1, tz, "BTCUSD");
    assert_eq!(own.lines[0].name, "Net $");
    assert!((own.lines[0].values[3] - nv::dollars(&bars[3])).abs() < 1e-9);
    assert_eq!(own.levels, vec![0.0]);
    // Venue sums, one negative bar (a short portfolio): red there.
    let mut d = NetVolumeData::default();
    for (i, b) in bars.iter().enumerate() {
        let t = chartizer_core::expr::bucket(b.time, Interval::D1, tz).to_bits();
        d.net.insert(t, if i == 10 { -5.0 } else { 7.0 });
        d.gross.insert(t, 9.0);
    }
    d.holdings = vec![("A".into(), d.gross.clone()), ("B".into(), d.net.clone())];
    d.venues = vec![nv::VenueReport { coin: "BTC".into(), counted: vec!["Coinbase".into(), "Kraken".into()], left_out: vec![], filtered: [("Kraken".to_string(), 2)].into_iter().collect() }];
    let out = nv::output(&o, "#2962FF", Some(&d), &bars, Interval::D1, tz, "BTCUSD");
    assert_eq!(out.lines[0].values[0], 7.0);
    assert_eq!(out.lines[0].colors.as_ref().unwrap()[10], chartizer_core::theme::palette::DOWN);
    assert_eq!(d.note().unwrap().0, "2 venues · 2 filtered");
    let g = nv::output(&NetVolumeOptions { mode: nv::Mode::Gross, ..o.clone() }, "#2962FF", Some(&d), &bars, Interval::D1, tz, "X");
    assert_eq!(g.lines[0].name, "Gross $");
    let h = nv::output(&NetVolumeOptions { mode: nv::Mode::Holdings, ..o.clone() }, "#2962FF", Some(&d), &bars, Interval::D1, tz, "X");
    assert_eq!(h.lines.len(), 2);
    // Options in the Swift shape.
    let parsed = NetVolumeOptions::from_json(&json!({"mode": "gross", "perps": true, "excluded": ["OKX"]}));
    assert_eq!(parsed.mode, nv::Mode::Gross);
    assert!(parsed.perps && parsed.all_venues && parsed.drop_outliers);
    assert_eq!(NetVolumeOptions::from_json(&parsed.to_json()), parsed);

    // On a chart: the study asks for the venue sums and draws them once set.
    let mut s = Session::new(false);
    s.symbol = "COINBASE:BTCUSD".into();
    s.interval = Interval::D1;
    s.set_bars(bars.clone());
    let id = s.command(&json!({"cmd": "addStudy", "kind": "Net Dollar Volume"}))["id"].as_str().unwrap().to_string();
    let req = s.extras_request().expect("venue sums wanted");
    assert_eq!(req.net_volume.len(), 1);
    let key = req.net_volume[0].data_key(&s.symbol, s.interval);
    s.set_extras(Extras { symbol: s.symbol.clone(), interval: s.interval, fine: vec![], asked: vec![], net_volume: vec![(key, d.clone())] });
    assert_eq!(s.chart.panes[0].out.lines[0].values[0], 7.0);
    let j = s.command(&json!({"cmd": "netVolume", "id": id}));
    assert_eq!(j["loaded"], true);
    assert_eq!(j["note"], "2 venues · 2 filtered");
    // Another mode is drawn from the same sums (no new fetch).
    s.command(&json!({"cmd": "updateStudy", "id": id, "nv": {"mode": "gross"}}));
    assert!(s.extras_request().is_none());
    assert_eq!(s.chart.panes[0].out.lines[0].values[0], 9.0);
    assert_eq!(s.settings_json()["studies"][0]["nv"]["mode"], "gross");
}

#[test]
fn hidden_series() {
    let mut s = session(Interval::D1);
    s.add_compare("QQQ");
    s.set_compare_bars("QQQ", demo_bars(400, 11, Interval::D1));
    assert_eq!(s.chart.compares.len(), 1);
    s.prefs.set_hidden("volume", true);
    s.prefs.set_hidden("ma", true);
    s.prefs.set_hidden("cmp:QQQ", true);
    s.recompute();
    assert!(!s.chart.show_volume);
    assert!(s.chart.averages.is_empty());
    assert!(s.chart.compares.is_empty());
    assert_eq!(s.prefs.to_json()["chart.hidden"].as_array().unwrap().len(), 3);
    s.prefs.set_hidden("ma", false);
    s.recompute();
    assert_eq!(s.chart.averages.len(), 1);
}

/// A click on a moving average, an overlay or the volume finds it (front to back); remove and the visual order.
#[test]
fn series_hits_removal_and_visual_order() {
    let mut s = session(Interval::D1);
    s.set_bars(demo_bars(300, 7, Interval::D1));
    s.command(&json!({"cmd":"addStudy","kind":"BB"}));
    let (w, h) = (900.0, 600.0);
    s.render(w, h);
    let plot = s.chart.plot_rect(w, h);
    let f = s.chart.frame(plot).unwrap();
    let i = f.end - 20;
    let x = f.x(i as f64);
    // The first average's line at that bar.
    let ma = s.chart.averages.iter().position(|a| a.values.len() == s.chart.bars.len() && !a.values[i].is_nan()).unwrap();
    let y = f.y(s.chart.averages[ma].values[i], None);
    let key = s.command(&json!({"cmd":"seriesAt","x":x,"y":y}))["key"].as_str().map(String::from).unwrap();
    assert!(key.starts_with("ma:") || key.starts_with("st:"), "{key}");
    // The volume: the bottom of the plot under a bar.
    let vol = s.command(&json!({"cmd":"seriesAt","x":x,"y":plot.max_y() - 1.0}));
    assert_eq!(vol["key"], "volume", "{vol}");
    // Off the plot: nothing.
    assert!(s.command(&json!({"cmd":"seriesAt","x":plot.max_x() + 5.0,"y":y}))["key"].is_null());
    // Visual order: front to back with the moves each item can make.
    let l = s.command(&json!({"cmd":"layers"}));
    let items = l["items"].as_array().unwrap();
    assert_eq!(items[0]["key"], "drawings");
    assert_eq!(items.last().unwrap()["key"], "volume");
    assert_eq!(items[0]["moves"]["front"], false);
    assert_eq!(l["custom"], false);
    let r = s.command(&json!({"cmd":"moveLayer","key":"volume","move":"front"}));
    assert_eq!(r["ok"], true);
    assert_eq!(s.command(&json!({"cmd":"layers"}))["items"][0]["key"], "volume");
    assert_eq!(s.command(&json!({"cmd":"seriesAt","x":x,"y":plot.max_y() - 1.0}))["key"], "volume");
    assert_eq!(s.command(&json!({"cmd":"moveLayer","key":"volume","move":"front"}))["ok"], false);
    s.command(&json!({"cmd":"moveLayer","reset":true}));
    assert_eq!(s.command(&json!({"cmd":"layers"}))["custom"], false);
    // Remove: the volume indicator comes off the chart (not a pref), an average removed.
    let r = s.command(&json!({"cmd":"removeSeries","key":"volume"}));
    assert_eq!((r["removed"].as_bool(), r["prefs"].as_bool()), (Some(true), Some(false)));
    assert!(!s.volume && !s.prefs.is_hidden("volume"));
    assert_eq!(s.command(&json!({"cmd":"removeSeries","key":"volume"}))["removed"], false);
    let n = s.averages.len();
    s.command(&json!({"cmd":"selectSeries","key":key}));
    assert_eq!(s.chart.selected_series.as_deref(), Some(key.as_str()));
    assert_eq!(s.command(&json!({"cmd":"removeSeries","key":key}))["removed"], true);
    assert!(s.chart.selected_series.is_none());
    assert!(s.averages.len() < n || s.studies.is_empty());
}

/// A tap in an indicator pane finds its indicator; on the price chart, none.
#[test]
fn pane_under_a_tap() {
    let mut s = session(Interval::D1);
    s.set_bars(demo_bars(300, 7, Interval::D1));
    let id = s.command(&json!({"cmd":"addStudy","kind":"RSI"}))["id"].as_str().unwrap().to_string();
    let (w, h) = (900.0, 600.0);
    s.render(w, h);
    let plot = s.chart.plot_rect(w, h);
    let hs = s.chart.pane_heights(h - s.chart.time_axis_height());
    let r = chartizer_core::panes::rect(plot, &hs, s.chart.panes_above, 0);
    let k = s.command(&json!({"cmd":"paneAt","x": r.x + r.w / 2.0, "y": r.y + r.h / 2.0}));
    assert_eq!(k["key"], format!("st:{id}"), "{k}");
    assert!(s.command(&json!({"cmd":"paneAt","x": plot.x + 10.0, "y": plot.y + 10.0}))["key"].is_null());
}

/// One venue rule on every platform: a venue is left out when an excluded entry matches its code or its title in any
/// case, and two markets of one venue (USD and USDT) add up under its name.
#[test]
fn net_volume_venue_rule() {
    let pair = |venue: &'static str, title: &'static str, quote: &'static str, symbol: &'static str| nv::PairRef { venue, title, base: "BTC", quote, perp: false, symbol };
    let pairs = [
        pair("COINBASE", "Coinbase", "USD", "COINBASE:BTCUSD"),
        pair("KRAKEN", "Kraken", "USD", "KRAKEN:BTCUSD"),
        pair("KRAKEN", "Kraken", "USDT", "KRAKEN:BTCUSDT"),
        pair("OKX", "OKX", "USDT", "OKX:BTCUSDT"),
        pair("BINANCE", "Binance", "USDT", "BINANCE:BTCUSDT"),
    ];
    let with = |x: &[&str]| NetVolumeOptions { excluded: x.iter().map(|s| s.to_string()).collect(), ..Default::default() };
    for ex in [&["okx", "coinbase"][..], &["Okx", "COINBASE"], &["OKX", "Coinbase"]] {
        let (fetch, left) = nv::venue_plan(&pairs, "BTC", &with(ex));
        assert_eq!(left, vec!["Coinbase", "OKX"], "{ex:?}");
        assert_eq!(fetch.iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), vec!["KRAKEN:BTCUSD", "KRAKEN:BTCUSDT", "BINANCE:BTCUSDT"]);
    }
    assert!(nv::is_excluded(&["kraken".into()], "KRAKEN", "Kraken"));
    assert!(nv::is_excluded(&["KRAKEN".into()], "kraken", "Kraken"));
    assert!(!nv::is_excluded(&["Krak".into()], "KRAKEN", "Kraken"));

    // Kraken's USD and USDT markets add up; a failed or empty fetch counts nothing.
    let tz = chrono_tz::UTC;
    let bar = |t: f64, v: f64| Bar { time: t, open: 100.0, high: 101.0, low: 99.0, close: 100.0, volume: v };
    let day = 1_797_120_000.0;
    let fetched = vec![
        ("Kraken".to_string(), Some(vec![bar(day, 2.0), bar(day + 86400.0, 3.0)])),
        ("Kraken".to_string(), Some(vec![bar(day, 5.0)])),
        ("Binance".to_string(), Some(vec![bar(day, 7.0)])),
        ("Bitstamp".to_string(), None),
        ("Gemini".to_string(), Some(vec![])),
    ];
    let (sum, counted, dropped) = nv::venue_sum(&fetched, Interval::D1, tz, false);
    assert_eq!(counted, vec!["Binance", "Kraken"]);
    assert!(dropped.is_empty());
    let at = |t: f64| sum[&chartizer_core::expr::bucket(t, Interval::D1, tz).to_bits()];
    assert!((at(day) - (2.0 + 5.0 + 7.0) * 100.0).abs() < 1e-9, "{}", at(day));
    assert!((at(day + 86400.0) - 300.0).abs() < 1e-9);
}
