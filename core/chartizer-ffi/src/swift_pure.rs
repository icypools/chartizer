//! More of the Swift bridge's JSON functions (`cz_swift_call`, `{"fn":"swift.<name>", …}`; swift_call.rs has the
//! encoding): the small pure functions the Mac and iOS apps keep no Swift copy of. Symbols and instruments, time
//! zones, futures names, option days, indicator metadata, moving averages, formulas and option strategies. The ones
//! called on every frame or bar have direct calls in swift_fast.rs instead.

use crate::swift_call::{dec, flag, hex, int, interval, num, opt_hex, opt_num, output_json, st, strategy_from, tree_from, zone, R};
use chartizer_core::futures::{self, FuturesInfo, Now};
use chartizer_core::indicators::{self as ind, LineOverride, LineStyle, MaKind, Study, StudyKind, StudyLine, StudyOutput, StudyStyle};
use chartizer_core::instrument::{self as ins, AssetClass, Instrument};
use chartizer_core::options::OptionRight;
use chartizer_core::{option_chain, portfolio, theme, timezones as tzs, volume_profile as vp, Interval};
use serde_json::{json, Map, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    Some(match f {
        // The settings sync's pass over files the app reads and writes, and what its page offers (sync_call.rs).
        "syncPass" | "syncPassDone" | "syncPlaces" | "syncFromFile" => Ok(crate::sync_call::call(v)),
        "stylePage" => Ok(chartizer_core::style_ui::page(&v["style"], &v["applied"], &v["prefs"], st(&v["tint"]))),
        "styleEdit" => Ok(chartizer_core::style_ui::edit(st(&v["row"]), &v["value"])),
        "dateParse" => Ok(json!({"r": crate::date_parse(v)})),
        "words" => Ok(chartizer_core::words::all(st(&v["platform"]))),
        "intervalBase" => interval_base(v),
        // A quote's text (format.rs `quote_text`): {q: [price, previousClose, ext?, extLabel?]}.
        "quoteText" => Ok(crate::quote_text_of(v["symbol"].as_str().unwrap_or(""), &v["q"])),
        // A watchlist row's menu (menus.rs `row`).
        "rowMenu" => Ok(json!({"items": chartizer_core::menus::row(v)})),
        "sectionMenu" => Ok(json!({"items": chartizer_core::menus::section_header(v)})),
        "watchlistsMenu" => Ok(json!({"items": chartizer_core::menus::watchlists(v)})),
        "listTabMenu" => Ok(json!({"items": chartizer_core::menus::list_tab(v)})),
        "layoutMenu" => Ok(json!({"items": chartizer_core::menus::layouts(v)})),
        "chartTypeMenu" => Ok(json!({"items": chartizer_core::menus::chart_type(v)})),
        "cryptoFeedMenu" => Ok(json!({"items": chartizer_core::menus::crypto_feed(v)})),
        "indexFeedMenu" => Ok(json!({"items": chartizer_core::menus::index_feed(v)})),
        "indicatorPicker" => Ok(json!({"items": chartizer_core::menus::indicator_picker(v), "footer": chartizer_core::menus::indicator_picker_footer(v)})),
        // The iCloud sync's status line (CloudSync.swift's state): {"state","synced","changes","error"}.
        "syncStatusText" => {
            let changes: Vec<String> = v["changes"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
            let text = chartizer_core::settings_ui::sync_status(v["state"].as_str().unwrap_or("off"), v["synced"] == true, &changes, v["error"].as_str());
            Ok(json!({"text": text}))
        }
        "watchRows" => Ok(json!({"rows": chartizer_core::watchlist::shown_rows(&crate::texts(&v["symbols"]), st(&v["list"]), &crate::texts(&v["collapsed"]))})),
        "toggleSection" => Ok(json!({"collapsed": chartizer_core::watchlist::set_collapsed(st(&v["list"]), st(&v["name"]), None, &crate::texts(&v["collapsed"]))})),
        "moveColors" => Ok(chartizer_core::format::move_colors()),
        "controlPaneIntervals" => crate::control::pane_intervals(v),
        "stepperText" => Ok(json!({"text": chartizer_core::settings_ui::stepper_label(&v["row"], v["value"].as_i64().unwrap_or(0))})),
        "settingsUi" => Ok(chartizer_core::settings_ui::all(v["platform"].as_str().unwrap_or(""), &v["prefs"])),
        "gridSyncItems" => Ok(json!({"title": chartizer_core::menus::GRID_SYNC_TITLE, "items": chartizer_core::menus::grid_sync(&v["sync"])})),
        "screenLayout" => Ok(chartizer_core::screen::layout(v["width"].as_f64().unwrap_or(0.0), v["height"].as_f64().unwrap_or(0.0))),
        "phoneChartMenu" => Ok(json!({"items": chartizer_core::menus::phone_chart(v)})),
        "chartTypeLabels" => Ok(json!(chartizer_core::theme::ChartType::ALL.iter().map(|t| (t.name(), t.label())).collect::<std::collections::BTreeMap<_, _>>())),
        // The price for the chart's newest bar between reloads (symbols.rs `live_close`):
        // {"time","barSecs","price","priceTime"?,"ext"?,"extTime"?}.
        "liveClose" => (|| {
            let r = chartizer_core::symbols::live_close(num(&v["time"])?, num(&v["barSecs"]).unwrap_or(0.0), num(&v["price"])?, opt_num(&v["priceTime"])?,
                opt_num(&v["ext"])?, opt_num(&v["extTime"])?);
            Ok(json!({ "r": hex(r) }))
        })(),
        // What a live quote does to a chart's newest bar (live.rs, with the symbol's trading periods from pace.rs):
        // {"bar": one bar, "symbol", "interval", "eth", "quote": {"price","time"?,"ext"?,"extTime"?,"session"?},
        // "volume"?, "now"?} → {"r": null} (nothing), {"move": bar} or {"add": bar}.
        "liveStep" => (|| {
            let bars = crate::swift_call::dec_bars(&v["bar"])?;
            let last = bars.last().ok_or("liveStep: no bar")?;
            let q = chartizer_core::symbols::LiveQuote::from_json(&v["quote"]).ok_or("liveStep: no price")?;
            let sym = st(&v["symbol"]);
            let now = v["now"].as_f64().unwrap_or_else(chartizer_data::net::now);
            let rules = chartizer_data::pace::live_rules(sym, q.time, flag(&v["eth"]), now);
            let tz = tzs::exchange_zone(sym);
            Ok(match chartizer_core::live::step(last, interval(&v["interval"])?, tz, &q, now, v["volume"].as_f64().unwrap_or(0.0), rules) {
                chartizer_core::live::Step::None => json!({ "r": null }),
                chartizer_core::live::Step::Move(b) => json!({ "move": crate::swift_call::enc_bars(&[b]) }),
                chartizer_core::live::Step::Add(b) => json!({ "add": crate::swift_call::enc_bars(&[b]) }),
            })
        })(),
        // The row the arrow keys were on (`moved`), found again among new results.
        "searchPick" => {
            let syms: Vec<&str> = v["symbols"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            Ok(json!({ "r": chartizer_core::search::pick_after_update(v["moved"].as_str(), &syms) }))
        }
        "tzZone" => tz_zone(v),
        "tzValid" => Ok(json!({ "r": tzs::is_valid(st(&v["setting"])) })),
        "tzOffset" => Ok(json!({ "r": tzs::offset_label(int(&v["secs"]).unwrap_or(0)) })),
        "tzAbbr" => Ok(json!({ "r": st(&v["id"]).parse::<chrono_tz::Tz>().ok().map(|z| tzs::abbr(z, num(&v["t"]).unwrap_or(0.0))) })),
        "tzSearch" => Ok(json!({ "r": tzs::search(st(&v["query"])) })),
        "datePresets" => Ok(json!({ "r": crate::call(&json!({"fn": "datePresets", "zone": v["zone"], "offset": v["offset"], "now": v["now"]})) })),
        // Each drawing tool's title and the clicks it takes, by name.
        "tools" => Ok(chartizer_core::drawings::DrawingTool::ALL.iter().map(|t| (t.name().to_string(), json!({"title": t.title(), "clicks": t.clicks()}))).collect::<serde_json::Map<_, _>>().into()),
        // A crypto market-cap series' name.
        "capName" => Ok(json!({ "r": chartizer_core::symbols::cap_name(st(&v["id"])) })),
        // {"flat": [whether each of the last bars has no range], "symbol"}.
        "closeOnly" => Ok(json!({ "r": chartizer_core::theme::mostly_flat(v["flat"].as_array().into_iter().flatten().map(|f| f == true), chartizer_core::feeds::around_the_clock(st(&v["symbol"]))) })),
        "studyValid" => {
            let r = chartizer_core::records::StudyRecord::from_json(&v["study"]).map(|mut r| {
                r.study.validate();
                r.to_json()
            });
            Ok(json!({ "r": r }))
        }
        "intervalName" => Ok(json!({ "r": chartizer_core::model::Interval::from_name(st(&v["interval"])).map(|i| i.long_name()) })),
        "tzCity" => Ok(json!({ "r": tzs::city(st(&v["id"])) })),
        "tzTitle" => Ok(json!({ "r": tzs::title_with(st(&v["setting"]), st(&v["zone"]), int(&v["secs"]).unwrap_or(0)) })),
        "tzRecent" => {
            let rec: Vec<String> = v["recents"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            Ok(json!({ "r": tzs::note_recent(&rec, st(&v["id"])) }))
        }
        "instrumentParse" => now(v).map(|n| json!({ "r": Instrument::parse(st(&v["raw"]), n).map(|i| inst_json(&i)).unwrap_or(Value::Null) })),
        "instrumentSymbol" => inst_from(&v["i"]).map(|i| json!({ "r": i.symbol() })),
        "occParse" => Ok(json!({ "r": ins::occ_parse(st(&v["s"])).map(|i| inst_json(&i)).unwrap_or(Value::Null) })),
        "occSymbol" => inst_from(&v["i"]).map(|i| json!({ "r": ins::occ_symbol(&i, flag(&v["padded"])) })),
        "translator" => translator(v),
        "futuresInfo" => now(v).map(|n| json!({ "r": FuturesInfo::of(st(&v["raw"]), n).map(|f| futures_json(&f)).unwrap_or(Value::Null) })),
        "contractChoices" => now(v).map(|n| json!({ "r": futures::contract_choices_json(st(&v["raw"]), n) })),
        "futuresRoot" => Ok(json!({ "r": futures::root(st(&v["root"])).map(|(n, e)| json!([n, e])).unwrap_or(Value::Null) })),
        "intervalTable" => Ok(interval_table()),
        "vpSource" => vp_source(v),
        "optionDays" => option_days(v),
        "currencyMajor" => {
            let (c, k) = portfolio::major_currency(st(&v["raw"]));
            Ok(json!({ "r": [c, hex(k)] }))
        }
        "normalizedHex" => Ok(json!({ "r": theme::normalized_hex(st(&v["s"])) })),
        "exprEval" => expr_eval(v),
        "strategyEval" => strategy_eval(v),
        "studyKinds" => Ok(study_kinds()),
        // One indicator's settings page (study_ui.rs) for a saved Study, and a row's edit on it (the Study again).
        "studyDefaultButtons" => Ok(chartizer_core::study_ui::default_buttons(true)),
        "studyUi" => chartizer_core::study_ui::page_for_saved(&v["study"], flag(&v["saved"]), study_at(v), v["venues"].as_str()).ok_or_else(|| "study".into()),
        "studyUiEdit" => chartizer_core::study_ui::edit_saved(&v["study"], st(&v["row"]), &v["value"], v["field"].as_str(), study_day(v))
            .map(|s| json!({"study": s})).ok_or_else(|| "study".into()),
        // The moving averages' editor over the Store's list (averages_ui.rs): its page, an edit, an added average.
        "averagesUi" | "averagesUiEdit" | "averagesUiAdd" => {
            use chartizer_core::{averages_ui as au, records::MovingAverage};
            let mut list: Vec<MovingAverage> = v["averages"].as_array().map(|a| a.iter().filter_map(MovingAverage::from_json).collect()).unwrap_or_default();
            match f {
                "averagesUi" => {
                    let hidden: Vec<&str> = v["hidden"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                    Ok(au::page(&list, |id| hidden.contains(&id), flag(&v["saved"])))
                }
                "averagesUiEdit" if !au::edit(&mut list, st(&v["id"]), st(&v["field"]), &v["value"]) => Err("average or value".into()),
                _ => {
                    if f == "averagesUiAdd" {
                        au::add(&mut list, v["newId"].as_str().unwrap_or_default().to_string());
                    }
                    Ok(json!({"averages": list.iter().map(MovingAverage::to_json).collect::<Vec<_>>()}))
                }
            }
        }
        "maTitle" => {
            let kinds: Vec<MaKind> = v["kinds"].as_array().map(|a| a.iter().filter_map(|k| k.as_str().and_then(MaKind::from_name)).collect()).unwrap_or_default();
            Ok(json!({ "r": ind::ma_set_title(&kinds, flag(&v["narrow"])) }))
        }
        "styled" => styled(v),
        "layers" => layers(v),
        _ => return None,
    })
}

/// `t` (seconds since 1970) and `tz` (the device's zone): the clock the Swift code read.
fn now(v: &Value) -> Result<Now, String> {
    Ok(Now::new(num(&v["t"])?, zone(&v["tz"])?))
}

fn interval_base(v: &Value) -> R {
    let iv = interval(&v["interval"])?;
    let sup: Vec<i64> = v["supported"].as_array().ok_or("supported")?.iter().map(int).collect::<Result<_, _>>()?;
    Ok(json!({ "r": iv.base(&sup) }))
}

// MARK: - Time zones

/// `{"setting","symbol","perp":[symbols shown from a perpetual],"t","tz"}` → the zone's id (ChartTimeZone.zone).
fn tz_zone(v: &Value) -> R {
    let n = now(v)?;
    let (setting, symbol) = (st(&v["setting"]), st(&v["symbol"]));
    let exchange = || tzs::exchange_zone_at(symbol, n).name().to_string();
    let id = match setting {
        tzs::EXCHANGE => exchange(),
        tzs::UTC => "UTC".to_string(),
        tzs::LOCAL => n.tz.name().to_string(),
        other => match other.parse::<chrono_tz::Tz>() {
            Ok(z) => z.name().to_string(),
            Err(_) => exchange(),
        },
    };
    Ok(json!({ "r": id }))
}

// MARK: - Instruments

fn opt_str(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

fn opt_int(v: &Value) -> Option<i64> {
    v.as_i64()
}

pub(crate) fn inst_json(i: &Instrument) -> Value {
    let mut m = Map::new();
    m.insert("assetClass".into(), json!(i.asset_class.name()));
    m.insert("root".into(), json!(i.root));
    let mut put = |k: &str, x: Value| {
        if !x.is_null() {
            m.insert(k.into(), x);
        }
    };
    put("venue", json!(i.venue));
    put("currency", json!(i.currency));
    put("continuous", json!(i.continuous));
    put("contractMonth", json!(i.contract_month));
    put("contractYear", json!(i.contract_year));
    put("expiry", json!(i.expiry));
    put("right", json!(i.right.map(|r| r.code())));
    put("strike", opt_hex(i.strike));
    m.insert("perp".into(), json!(i.perp));
    Value::Object(m)
}

pub(crate) fn inst_from(v: &Value) -> Result<Instrument, String> {
    let class = AssetClass::from_name(st(&v["assetClass"])).ok_or("assetClass")?;
    let mut i = Instrument::new(class, st(&v["root"]));
    i.venue = opt_str(&v["venue"]);
    i.currency = opt_str(&v["currency"]);
    i.continuous = opt_int(&v["continuous"]);
    i.contract_month = opt_int(&v["contractMonth"]);
    i.contract_year = opt_int(&v["contractYear"]);
    i.expiry = opt_str(&v["expiry"]);
    i.right = match v["right"].as_str() {
        Some("C") => Some(OptionRight::Call),
        Some("P") => Some(OptionRight::Put),
        Some(_) => return Err("right".into()),
        None => None,
    };
    i.strike = if v["strike"].is_null() { None } else { Some(num(&v["strike"])?) };
    i.perp = flag(&v["perp"]);
    // Month numbers index the month letters: out of range would panic there, so refuse them here.
    if i.contract_month.is_some_and(|m| !(1..=12).contains(&m)) {
        return Err("contractMonth".into());
    }
    Ok(i)
}

/// `{"provider","op":"symbol"|"instrument"|"needsLookup"|"searchKey","i"|"s","t","tz"}`.
fn translator(v: &Value) -> R {
    let t = ins::translator_named(st(&v["provider"])).ok_or("provider")?;
    let n = now(v)?;
    let r = match st(&v["op"]) {
        "symbol" => json!(t.symbol(&inst_from(&v["i"])?, n)),
        "instrument" => t.instrument(st(&v["s"]), n).map(|i| inst_json(&i)).unwrap_or(Value::Null),
        "needsLookup" => json!(t.needs_lookup(&inst_from(&v["i"])?)),
        "searchKey" => {
            if t.provider() != "IBKR" {
                return Err("searchKey: IBKR only".into());
            }
            json!(ins::IbkrTranslator.search_key(&inst_from(&v["i"])?))
        }
        other => return Err(format!("translator op {other}")),
    };
    Ok(json!({ "r": r }))
}

fn futures_json(f: &FuturesInfo) -> Value {
    json!({
        "root": f.root, "name": f.name, "exchange": f.exchange, "month": f.month, "nth": f.nth,
        "contract": f.contract.map(|(m, y)| json!([m, y])), "label": f.label(),
    })
}

// MARK: - Volume profiles

/// Per timeframe: the volume profile's level name, default period and span (VolumeProfile.levelName / defaultPeriod
/// / span), read once by the app.
fn interval_table() -> Value {
    let mut m = Map::new();
    for iv in Interval::ALL {
        m.insert(
            iv.name().into(),
            json!({"levelName": vp::level_name(*iv), "defaultPeriod": vp::default_period(*iv).name(), "span": hex(vp::span(*iv))}),
        );
    }
    json!({ "r": m, "periods": vp::PERIODS.iter().map(|p| p.name()).collect::<Vec<_>>() })
}

fn vp_source(v: &Value) -> R {
    let (p, c) = (interval(&v["period"])?, interval(&v["chart"])?);
    Ok(json!({ "r": vp::source(p, c).map(|i| i.name()) }))
}

// MARK: - Options

/// `{"op":"day"|"dte"|"label"|"year","t","now"?}` (OptionDays).
fn option_days(v: &Value) -> R {
    let t = num(&v["t"])?;
    let r = match st(&v["op"]) {
        "day" => json!(option_chain::day(t)),
        "dte" => json!(option_chain::dte(t, num(&v["now"])?)),
        "label" => json!(option_chain::label(t)),
        "year" => json!(option_chain::year(t)),
        other => return Err(format!("optionDays op {other}")),
    };
    Ok(json!({ "r": r }))
}

/// `{"strategy","op":"value"|"pnl"|"greeks"|"entryCost","s","date","shift"}` (OptionStrategy).
fn strategy_eval(v: &Value) -> R {
    let stg = strategy_from(&v["strategy"])?;
    let r = match st(&v["op"]) {
        "entryCost" => hex(stg.entry_cost()),
        "value" => hex(stg.value(num(&v["s"])?, num(&v["date"])?, num(&v["shift"])?)),
        "pnl" => hex(stg.pnl(num(&v["s"])?, num(&v["date"])?, num(&v["shift"])?)),
        "greeks" => {
            let g = stg.greeks(num(&v["s"])?, num(&v["date"])?, num(&v["shift"])?);
            json!([hex(g.delta), hex(g.gamma), hex(g.theta), hex(g.vega), hex(g.rho)])
        }
        other => return Err(format!("strategy op {other}")),
    };
    Ok(json!({ "r": r }))
}

// MARK: - Formulas

/// `{"tree","values":{ticker: hex | null}}` → the formula's value (null where a ticker has none, or on ÷ 0).
fn expr_eval(v: &Value) -> R {
    let e = tree_from(&v["tree"])?;
    let vals = v["values"].as_object().cloned().unwrap_or_default();
    let get = |s: &str| vals.get(s).filter(|x| !x.is_null()).and_then(|x| num(x).ok());
    Ok(json!({ "r": opt_hex(e.eval(&get)) }))
}

// MARK: - Indicators

/// Every indicator kind's metadata, read once by the app: `[{"name","short","keywords","overlay","params":[[name,hex]],
/// "color","source","ma","offset","integer":[bool]}]`, plus the price sources' and moving averages' names.
fn study_kinds() -> Value {
    let kinds: Vec<Value> = StudyKind::ALL
        .iter()
        .map(|k| {
            json!({
                "name": k.name(), "short": k.short(), "keywords": k.keywords(), "overlay": k.overlay(),
                "params": k.params().iter().map(|p| json!([p.0, hex(p.1)])).collect::<Vec<_>>(),
                "color": k.default_color(), "source": k.default_source().map(|s| s.name()), "ma": k.default_ma().map(|m| m.name()),
                "offset": k.takes_offset(), "integer": (0..=k.params().len()).map(|i| k.is_integer(i)).collect::<Vec<_>>(),
            })
        })
        .collect();
    let sources: Map<String, Value> = ind::PriceSource::ALL.iter().map(|s| (s.name().to_string(), json!(s.title()))).collect();
    let mas: Map<String, Value> = MaKind::ALL.iter().map(|m| (m.name().to_string(), json!(m.title()))).collect();
    json!({ "r": kinds, "sources": sources, "mas": mas })
}

fn line_style(s: &str) -> Result<LineStyle, String> {
    Ok(match s {
        "line" => LineStyle::Line,
        "histogram" => LineStyle::Histogram,
        "dots" => LineStyle::Dots,
        "dashed" => LineStyle::Dashed,
        "stepped" => LineStyle::Stepped,
        _ => return Err(format!("style {s}")),
    })
}

/// A study's output as the Swift side sends it (output_json's shape, with per-bar colors as a list).
fn output_from(v: &Value) -> Result<StudyOutput, String> {
    let mut o = StudyOutput::default();
    for l in v["lines"].as_array().ok_or("lines")? {
        // Per-bar colors are only ever the palette's: keep them as owned strings leaked into the static table.
        let colors = match l["colors"].as_array() {
            Some(cs) => Some(cs.iter().map(|c| static_color(st(c))).collect::<Vec<_>>()),
            None => None,
        };
        o.lines.push(StudyLine {
            name: st(&l["name"]).into(),
            values: dec(&l["values"])?,
            color: st(&l["color"]).into(),
            style: line_style(st(&l["style"]))?,
            width: num(&l["width"])?,
            colors,
            hidden: flag(&l["hidden"]),
        });
    }
    o.levels = dec(&v["levels"])?;
    o.range = match v["range"].as_array() {
        Some(r) if r.len() == 2 => Some((num(&r[0])?, num(&r[1])?)),
        _ => None,
    };
    for f in v["fills"].as_array().cloned().unwrap_or_default() {
        let a = f.as_array().ok_or("fill")?;
        if a.len() != 3 {
            return Err("fill".into());
        }
        o.fills.push((a[0].as_u64().ok_or("fill")? as usize, a[1].as_u64().ok_or("fill")? as usize, st(&a[2]).into()));
    }
    Ok(o)
}

/// StudyLine.colors holds `&'static str`: the palette's colors are interned once each (a handful in practice).
fn static_color(c: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static SET: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let set = SET.get_or_init(|| Mutex::new(HashSet::new()));
    let mut g = set.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = g.get(c) {
        return s;
    }
    if g.len() > 4096 {
        // Never expected (colors come from a fixed palette); stop interning rather than grow without end.
        return "#808080";
    }
    let s: &'static str = Box::leak(c.to_string().into_boxed_str());
    g.insert(s);
    s
}

/// `{"style":{"source"?,"maType"?,"offset"?,"precision"?,"lines"?:{name:{"color"?,"width"?,"dashed"?,"hidden"?}},
/// "levels"?,"showLevels"?,"levelFill"?},"output"}` → `{"styled":false}` when the style changes nothing (the output stays
/// as it was), else the styled output with `"precision"` and `"levelFill"` (Study.styled).
fn styled(v: &Value) -> R {
    let s = &v["style"];
    let mut style = StudyStyle {
        source: match s["source"].as_str() {
            Some(x) => Some(ind::PriceSource::from_name(x).ok_or("source")?),
            None => None,
        },
        ma_type: match s["maType"].as_str() {
            Some(x) => Some(MaKind::from_name(x).ok_or("maType")?),
            None => None,
        },
        offset: s["offset"].as_i64(),
        // Only whether one is set matters here (the value goes back as it came: Swift doesn't clamp it here).
        precision: s["precision"].as_i64().map(|_| 0),
        levels: if s["levels"].is_null() { None } else { Some(dec(&s["levels"])?) },
        show_levels: s["showLevels"].as_bool(),
        level_fill: s["levelFill"].as_bool(),
        ..Default::default()
    };
    if let Some(ls) = s["lines"].as_object() {
        for (name, l) in ls {
            style.lines.insert(
                name.clone(),
                LineOverride {
                    color: opt_str(&l["color"]),
                    width: if l["width"].is_null() { None } else { Some(num(&l["width"])?) },
                    dashed: l["dashed"].as_bool(),
                    hidden: l["hidden"].as_bool(),
                },
            );
        }
    }
    // Swift's StudyStyle counts an empty `lines` map as set (it compares to nil); Rust's map can't tell: note it.
    let lines_set = s["lines"].is_object();
    if style.is_empty() && !lines_set {
        return Ok(json!({ "styled": false }));
    }
    let mut study = Study::new(StudyKind::Bb);
    let out = output_from(&v["output"])?;
    let (o, fill) = if style.is_empty() {
        // Only an empty `lines` map: nothing to apply, but Swift still styles (resets the precision).
        (out, None)
    } else {
        study.style = Some(style);
        let (o, _, fill) = study.styled(out);
        (o, fill)
    };
    let mut r = output_json(&o);
    r["styled"] = json!(true);
    r["precision"] = json!(s["precision"].as_i64());
    r["levelFill"] = json!(fill);
    Ok(r)
}

/// The visual order (Layers.swift): `op` present / resolve / moved / title, with the chart's studies as
/// `[[id, kind], …]`.
fn layers(v: &Value) -> R {
    use chartizer_core::layers as lay;
    let strs = |x: &Value| -> Vec<String> { x.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default() };
    let raw: Vec<(String, StudyKind)> = v["studies"]
        .as_array()
        .map(|a| a.iter().map(|p| (st(&p[0]).to_string(), StudyKind::from_name(st(&p[1])).ok_or_else(|| format!("study kind {}", p[1])))).map(|(i, k)| k.map(|k| (i, k))).collect::<Result<Vec<_>, _>>())
        .transpose()?
        .unwrap_or_default();
    let studies: Vec<lay::LayerStudy> = raw.iter().map(|(i, k)| (i.as_str(), *k)).collect();
    let (order, present) = (strs(&v["order"]), strs(&v["present"]));
    Ok(match st(&v["op"]) {
        "present" => json!({ "r": lay::present(&studies, flag(&v["averages"]), v["volume"].as_bool().unwrap_or(true), &strs(&v["compares"])) }),
        "resolve" => json!({ "r": lay::resolve(&order, &present, &studies) }),
        "moved" => json!({ "r": lay::moved(&order, st(&v["key"]), st(&v["move"]), &present, &studies) }),
        "title" => json!({ "r": lay::title(st(&v["key"]), &studies) }),
        o => return Err(format!("layers op {o}")),
    })
}

/// The chart's timeframe a saved indicator's page is for ("interval").
fn study_at(v: &Value) -> chartizer_core::Interval {
    v["interval"].as_str().and_then(chartizer_core::Interval::from_name).unwrap_or(chartizer_core::Interval::D1)
}

/// The start of the latest bar's day ("last", seconds) in the device's zone ("tz"): where a VWAP "From a Date…" begins.
fn study_day(v: &Value) -> i64 {
    let tz = v["tz"].as_str().and_then(|z| z.parse().ok()).unwrap_or(chrono_tz::America::New_York);
    chartizer_core::study_ui::day_start(v["last"].as_f64().unwrap_or(0.0), tz)
}
