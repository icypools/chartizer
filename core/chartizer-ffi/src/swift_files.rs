//! The Swift apps' saved files (`cz_swift_call`, `{"fn":"swift.<name>", …}`): the models of watchlists.json,
//! layouts.json, portfolios.json, themes.json and strategies.json, their edits, and the sync folder's merge. Swift reads
//! and writes the bytes (and keeps bookmarks, NSFileCoordinator and the iCloud container); the text comes from here,
//! byte for byte what the Swift app wrote before (chartizer_core::swift_json).

use crate::swift_call::{st, R};
use chartizer_core::layouts as ly;
use chartizer_core::portfolio as pf;
use chartizer_core::portfolios as pfs;
use chartizer_core::strategies as stg;
use chartizer_core::sync;
use chartizer_core::theme;
use chartizer_core::watchlist::{self as wl, Lists, Watchlist};
use serde_json::{json, Value};

pub fn dispatch(f: &str, v: &Value) -> Option<R> {
    known(f).then(|| run(f, v))
}

const FNS: &[&str] = &[
    "wlLoad", "wlSave", "wlDefaults", "wlApply", "wlSections", "syncPlan", "syncMerge", "syncExport", "syncImport", "syncImportFile", "syncFiles",
    "layoutsText", "layoutsApply", "sameSetup", "gridNormalized", "gridMoved", "gridEqual", "gridPresets", "gridName",
    "strategiesLoad", "strategiesText", "strategySave", "strategyDelete", "portfoliosLoad", "portfoliosText", "portfolioName",
    "themesText", "themeEdit", "themeUniqueName", "themeNormalize", "themeExport", "themeBuiltins", "themeApply", "themeReset", "themeUi", "themeColors",
    "pfStarted", "pfEditor", "pfNormalize", "pfLookup", "pfRows", "pfValue", "pfBook", "pfSymbolName", "pfStartDay", "pfFromSymbols",
    "flags", "flagEdit", "tfEdit", "tfView",
    "userFilesNow", "userFilesPutBack", "userFileRead", "userFileRestore", "userFileSave", "userFileNotices", "userFileWait", "userFilesAside", "userFilesAsideRemove",
];

/// The files an undo of the person's own change puts back, with the watchlists (the app hands those over itself) and
/// the chart.
const UNDO_FILES: [&str; 4] = ["layouts.json", "portfolios.json", "strategies.json", "prefs.json"];

fn known(f: &str) -> bool {
    FNS.contains(&f)
}

fn run(f: &str, v: &Value) -> R {
    use chartizer_core::userfile;
    match f {
        // Every app's own files go through these (userfile.rs): a file that doesn't read is moved aside, never
        // written over, and a notice is kept for `userFileNotices`; saves are whole (temp file + rename).
        // With "shellRestore": the app reads its sync folder itself (iCloud Drive, Android's picked folder): a damaged
        // synced file answers {"restore": <the folder's file name>}, for the app to read and hand to userFileRestore.
        "userFileRead" => Ok(match userfile::load_for_shell(std::path::Path::new(st(&v["path"])), v["shellRestore"].as_bool().unwrap_or(false)) {
            (userfile::Loaded::Text(t), _) => json!({ "text": t }),
            (_, Some(name)) => json!({ "restore": name }),
            _ => json!({}),
        }),
        // The sync folder's copy (null: none, sync off or unreadable) for a file userFileRead asked about.
        "userFileRestore" => Ok(match userfile::restore(std::path::Path::new(st(&v["path"])), v["text"].as_str()) {
            userfile::Loaded::Text(t) => json!({ "text": t }),
            _ => json!({}),
        }),
        "userFileSave" => Ok(match userfile::save(std::path::Path::new(st(&v["path"])), st(&v["text"])) {
            Ok(()) => json!({}),
            Err(e) => json!({ "error": e.to_string() }),
        }),
        // What an undo puts back besides the chart ("dir": the app's folder): the files' texts by name; and the ones
        // that differ written again ("files": an earlier answer) → {"changed": names, for the app to read them again}.
        "userFilesNow" => {
            let dir = std::path::Path::new(st(&v["dir"]));
            Ok(json!({ "files": UNDO_FILES.iter().map(|n| (n.to_string(), json!(userfile::read(&dir.join(n)).unwrap_or_default()))).collect::<serde_json::Map<_, _>>() }))
        }
        "userFilesPutBack" => {
            let dir = std::path::Path::new(st(&v["dir"]));
            let mut changed = vec![];
            for n in UNDO_FILES {
                let Some(text) = v["files"][n].as_str() else { continue };
                if userfile::read(&dir.join(n)).unwrap_or_default() == text {
                    continue;
                }
                // A file that wasn't there yet: its empty form.
                let text = if text.is_empty() { "{}" } else { text };
                userfile::save(&dir.join(n), text).map_err(|e| e.to_string())?;
                changed.push(n);
            }
            Ok(json!({ "changed": changed }))
        }
        "userFileNotices" => Ok(json!({ "notices": userfile::take_notices() })),
        // Blocks (off the UI thread) until a save or a notice comes after "since" (a count an earlier answer gave) or
        // "ms" pass (at most ten minutes): {"events": the count now (unchanged: nothing happened), "notices": [...]
        // taken}; without "since" it answers at once. The apps show the notices and sync a local save with it instead
        // of checking every few seconds.
        "userFileWait" => {
            let n = match v["since"].as_u64() {
                Some(since) => userfile::wait(since, std::time::Duration::from_millis(v["ms"].as_u64().unwrap_or(60_000).min(600_000))),
                None => userfile::events(),
            };
            Ok(json!({ "events": n, "notices": userfile::take_notices() }))
        }
        // Damaged files kept aside in the app's folder ("dir"): Settings' line ("1 damaged file kept aside") and its
        // Remove (after the person confirms). Not in AI control: removing them is destructive, like clearing the cache.
        "userFilesAside" | "userFilesAsideRemove" => {
            let dir = std::path::Path::new(st(&v["dir"]));
            let removed = if f == "userFilesAsideRemove" { userfile::remove_set_asides(dir) } else { 0 };
            let files: Vec<String> = userfile::set_asides(dir).iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
            Ok(json!({ "count": files.len(), "text": userfile::set_asides_text(files.len()), "files": files, "removed": removed }))
        }
        "wlLoad" => Ok(match wl::parse_swift(st(&v["text"])) {
            Some((lists, selected)) => Lists { lists, selected }.to_json(),
            None => json!({"lists": null}),
        }),
        "wlSave" => Lists::from_json(v).ok_or_else(|| "lists".to_string()).map(|l| json!({"text": wl::file_text(&l.lists, l.selected.as_deref())})),
        "wlDefaults" => Ok(Lists { lists: wl::defaults(wl::swift_uuid(st(&v["id"])).unwrap_or_else(wl::new_id)), selected: None }.to_json()),
        "wlApply" => Lists::from_json(v).ok_or_else(|| "lists".to_string()).map(|mut l| {
            let shown = l.apply(&v["op"]);
            let mut out = l.to_json();
            out["symbol"] = json!(shown);
            out
        }),
        "wlSections" => {
            let w = Watchlist { id: String::new(), name: String::new(), symbols: strings(&v["symbols"]) };
            Ok(json!({"sections": w.sections(), "of": v["of"].as_str().map(|s| w.section_of(s))}))
        }
        "syncPlan" => {
            let o = |k: &str| v[k].as_str().map(String::from);
            let vs = sync::Versions { local: o("local"), remote: o("remote"), base: o("base"), local_newer: v["localNewer"].as_bool().unwrap_or(true) };
            sync::plan(st(&v["name"]), &vs).map(|p| json!({"local": p.local, "remote": p.remote, "base": p.base, "change": p.change}))
        }
        "syncMerge" => {
            let lo = strings(&v["localOnly"]);
            let lo: Vec<&str> = lo.iter().map(String::as_str).collect();
            sync::merge_json(v["base"].as_str(), st(&v["local"]), st(&v["remote"]), v["localNewer"].as_bool().unwrap_or(true), &lo)
                .map(|t| json!({"text": t}))
                .map_err(|e| e.to_string())
        }
        "syncExport" => {
            let files: Vec<(String, String)> = v["files"].as_array().map(|a| a.iter().filter_map(|f| Some((f[0].as_str()?.to_string(), f[1].as_str()?.to_string()))).collect()).unwrap_or_default();
            Ok(json!({"text": sync::export_bundle(&files)}))
        }
        "syncImport" => sync::import_bundle(st(&v["text"])).map(|f| json!({"files": f.iter().map(|(n, t)| json!([n, t])).collect::<Vec<_>>()})).ok_or_else(|| "Not a Chartizer settings file".to_string()),
        // One file of an export merged into this device's copy: `{"name","local"?,"remote"}` → `{"text": what to write | null
        // when nothing changes}` (sync::import_file).
        "syncImportFile" => sync::import_file(st(&v["name"]), v["local"].as_str(), st(&v["remote"])).map(|t| json!({"text": t})).map_err(|e| e.to_string()),
        "syncFiles" => Ok(json!({"files": sync::FILES.iter().map(|(n, lo)| json!([n, lo])).collect::<Vec<_>>()})),
        "layoutsText" => Ok(json!({"text": ly::swift_layouts_text(&parsed(&v["contents"])?)})),
        "layoutsApply" => {
            let mut layouts = parsed(&v["layouts"])?.as_array().cloned().unwrap_or_default();
            let mut current = st(&v["current"]).to_string();
            let mut op = v["op"].clone();
            if op["layout"].is_string() {
                op["layout"] = parsed(&op["layout"])?;
            }
            let done = ly::swift_layouts_apply(&mut layouts, &mut current, &op);
            Ok(json!({"layouts": Value::Array(layouts).to_string(), "current": current, "done": done}))
        }
        "sameSetup" => Ok(json!({"r": ly::swift_same_setup(&parsed(&v["a"])?, &parsed(&v["b"])?)})),
        "gridNormalized" => Ok(json!({"r": hexes(&ly::swift_normalized(&nums(&v["v"]), v["n"].as_u64().unwrap_or(0) as usize))})),
        "gridMoved" => Ok(json!({"r": hexes(&ly::swift_moved(&nums(&v["v"]), v["k"].as_u64().unwrap_or(0) as usize, crate::swift_call::num(&v["d"])?))})),
        "gridEqual" => {
            let g: Vec<usize> = v["groups"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|x| x as usize)).collect()).unwrap_or_default();
            let (o, i) = ly::swift_equal_shares(&g);
            Ok(json!({"outer": hexes(&o), "inner": i.iter().map(|x| hexes(x)).collect::<Vec<_>>()}))
        }
        "gridPresets" => Ok(json!({"r": ly::GridPreset::presets().iter().map(|(n, ps)| json!([n, ps.iter().map(|p| p.to_json()).collect::<Vec<_>>()])).collect::<Vec<_>>()})),
        "gridName" => Ok(json!({"r": ly::GridPreset::from_json(&v["preset"]).map(|p| p.name()).unwrap_or_default()})),
        "strategiesLoad" => Ok(json!({"text": stg::parse(st(&v["text"])).map(|l| to_list(&l))})),
        "strategiesText" => Ok(json!({"text": stg::to_text(&strategies(&v["list"])?)})),
        "strategySave" => {
            let mut l = strategies(&v["list"])?;
            let s = stg::SavedStrategy::from_json(&parsed(&v["strategy"])?).ok_or("strategy")?;
            let created = stg::parse_iso(st(&v["created"])).ok_or("created")?;
            let saved = stg::save_as(&mut l, s, st(&v["name"]), created, st(&v["id"]));
            Ok(json!({"list": to_list(&l), "strategy": saved.to_value().to_string()}))
        }
        "strategyDelete" => {
            let mut l = strategies(&v["list"])?;
            stg::delete(&mut l, st(&v["id"]));
            Ok(json!({"list": to_list(&l)}))
        }
        "portfoliosLoad" => Ok(json!({"text": pfs::PortfoliosFile::parse_swift(st(&v["text"])).map(|f| f.to_value().to_string())})),
        "portfoliosText" => {
            let f = pfs::PortfoliosFile::parse_swift(&parsed(&v["list"])?.to_string()).ok_or("portfolios")?;
            Ok(json!({"text": f.to_json()}))
        }
        "portfolioName" => {
            let f = pfs::PortfoliosFile {
                portfolios: strings(&v["names"]).into_iter().map(|n| pfs::SavedPortfolio::new(String::new(), &n, 0.0)).collect(),
            };
            Ok(json!({"r": match v["copyOf"].as_str() { Some(n) => f.copy_name(n), None => f.new_name(st(&v["base"])) }}))
        }
        "themesText" => Ok(json!({"text": chartizer_core::swift_json::encoder(&parsed(&v["list"])?, true)})),
        // One edit of themes.json's text (`file`): "create" (`name`, `from`), "duplicate" and "delete" (`id`), "import"
        // (`text`), with theme::CustomThemes' rules → {"file", "id" (the theme made)} or {"problem"}.
        "themeEdit" => {
            let mut c = theme::CustomThemes::parse(st(&v["file"]));
            let made = match st(&v["op"]) {
                "create" => Some(c.create(st(&v["name"]), v["from"].as_str().unwrap_or("paper"))),
                "duplicate" => c.duplicate(st(&v["id"])),
                "import" => match c.import(st(&v["text"])) {
                    Ok(t) => Some(t),
                    Err(e) => return Ok(json!({"problem": e})),
                },
                "delete" => {
                    c.delete(st(&v["id"]));
                    None
                }
                other => return Err(format!("themeEdit {other}")),
            };
            Ok(json!({"file": c.to_json(), "id": made.map(|t| t.id)}))
        }
        "themeUniqueName" => Ok(json!({"r": theme_unique_name(&strings(&v["names"]), st(&v["base"]))})),
        "themeNormalize" => {
            let mut t = parsed(&v["theme"])?;
            theme_normalize(&mut t);
            Ok(json!({"theme": t.to_string()}))
        }
        "themeExport" => Ok(json!({"text": theme_export(&parsed(&v["theme"])?)})),
        // Each theme with its `extended` color, which ChartTheme reads but doesn't write (BuiltInThemes.extended).
        "themeBuiltins" => Ok(json!({"text": json!({
            "themes": theme::builtin().iter().map(|t| {
                let mut o = serde_json::to_value(t).unwrap_or_default();
                o["extended"] = json!(t.extended);
                o
            }).collect::<Vec<_>>(),
            "families": theme::families().iter().map(|f| json!({"id": f.id, "name": f.name, "light": f.light, "dark": f.dark})).collect::<Vec<_>>(),
        }).to_string()})),
        "themeApply" => {
            let mut t = parsed(&v["theme"])?;
            let pairs: Vec<(String, String)> = v["colors"].as_array().into_iter().flatten()
                .filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_str()?.to_string()))).collect();
            let unknown = apply_colors(&mut t, &pairs);
            Ok(json!({"theme": t.to_string(), "unknown": unknown}))
        }
        "themeColors" => Ok(json!({"colors": theme_colors(&parsed(&v["theme"])?)})),
        // "Reset Colors…": both variants back to the family the theme was made from (Paper when unknown).
        "themeReset" => {
            let t: chartizer_core::theme::CustomTheme = serde_json::from_value(parsed(&v["theme"])?).map_err(|e| e.to_string())?;
            let id = t.id.clone();
            let mut c = chartizer_core::theme::CustomThemes { themes: vec![t] };
            let r = c.reset(&id).ok_or("theme")?;
            Ok(json!({"theme": serde_json::to_string(&r).map_err(|e| e.to_string())?}))
        }
        // The theme list's and editor's words, and the editor's color groups.
        "themeUi" => Ok(json!({"words": chartizer_core::theme::ui_words(), "groups": chartizer_core::theme::color_keys_json()})),
        "pfStarted" => Ok(json!({"text": pfs::started_note(v["t"].as_f64().unwrap_or(0.0), v["rebalances"].as_u64().unwrap_or(0) as usize)})),
        "pfEditor" => {
            let p = editor_portfolio(&v["portfolio"])?;
            let problems: Vec<String> = p.problems().into_iter().map(String::from).collect();
            let sym = p.symbol();
            let (lw, sw, cw) = (p.long_weight(), p.short_weight(), p.cash_weight());
            Ok(json!({"problems": problems, "symbol": sym, "geoSymbol": p.geo_symbol(),
                      "summary": pfs::weight_summary(lw, sw, cw), "overLong": lw > 100.0001,
                      "long": crate::swift_call::hex(lw), "short": crate::swift_call::hex(sw), "cash": crate::swift_call::hex(cw),
                      "newWeight": crate::swift_call::hex(p.new_holding_weight())}))
        }
        "pfNormalize" => {
            let mut p = editor_portfolio(&v["portfolio"])?;
            pf::normalize(&mut p);
            Ok(json!({"base": p.base, "holdings": p.holdings.iter().map(|h| json!({"symbol": h.symbol, "currency": h.currency})).collect::<Vec<_>>()}))
        }
        "pfLookup" => Ok(json!({"symbols": strings(&v["symbols"]).iter().map(|s| wl::swift_trim(s).to_uppercase()).collect::<Vec<_>>()})),
        "pfRows" => {
            let p = editor_portfolio(&v["portfolio"])?;
            let (wn, pnl) = (nums(&v["weightsNow"]), nums(&v["pnl"]));
            let rows: Vec<Value> = p.holdings.iter().enumerate().map(|(k, h)| {
                let (start, now, pl, up) = pf::editor_row(h, wn.get(k).copied(), pnl.get(k).copied());
                json!({"start": start, "now": now, "pnl": pl, "up": up})
            }).collect();
            Ok(json!({"rows": rows}))
        }
        "pfValue" => {
            let (val, start) = (crate::swift_call::num(&v["value"])?, crate::swift_call::num(&v["start"])?);
            Ok(json!({"text": pf::value_line(val, start), "gain": if start > 0.0 { crate::swift_call::hex((val / start - 1.0) * 100.0) } else { Value::Null }}))
        }
        // A portfolio's start as a calendar day: `{"start": seconds}` → `{"day": "YYYY-MM-DD"}` (portfolios::start_day,
        // in this device's zone), or `{"day"}` → `{"start"}` (that day's midnight UTC, as every editor saves it).
        "pfStartDay" => match v["day"].as_str() {
            Some(d) => Ok(json!({"start": pfs::parse_date(&json!(d)).ok_or("day as YYYY-MM-DD")?})),
            None => Ok(json!({"day": pfs::start_day(crate::swift_call::num(&v["start"])?, chartizer_core::timezones::local_zone())})),
        },
        // A watchlist's rows as equally weighted holdings (portfolios::equal_holdings).
        "pfFromSymbols" => Ok(json!({"holdings": chartizer_core::portfolios::equal_holdings(&strings(&v["symbols"])).into_iter().map(|(s, w)| json!({"symbol": s, "weight": w})).collect::<Vec<_>>()})),
        // The timeframe picker's edits (chartizer_core::timeframes) and symbol flags (chartizer_core::flags):
        // `{"prefs": text of the keys}` → the flags' view; `{"prefs", "op"}` → `{"prefs"}` (the new text), or
        // `{"refused"}` with the sentence for the person (not "error": RustCore.call drops an answer that has one).
        // The picker (timeframes.rs `view`): groups, chips, units, from prefs.json's text and the chart's timeframe.
        "tfView" => Ok(chartizer_core::timeframes::view(st(&v["prefs"]), st(&v["current"]))),
        "tfEdit" => Ok(match chartizer_core::timeframes::edit(st(&v["prefs"]), &v["op"]) {
            Ok(t) => json!({"prefs": t}),
            Err(e) => json!({"refused": e}),
        }),
        "flags" => Ok(chartizer_core::flags::view(st(&v["prefs"]))),
        "flagEdit" => Ok(match chartizer_core::flags::edit(st(&v["prefs"]), &v["op"]) {
            Ok(t) => json!({"prefs": t}),
            Err(e) => json!({"refused": e}),
        }),
        "pfBook" => Ok(json!({"name": pf::book_name(st(&v["symbol"]))})),
        "pfSymbolName" => Ok(json!({"r": pf::Portfolio::symbol_name(st(&v["name"]))})),
        other => Err(format!("unknown fn swift.{other}")),
    }
}

/// Numbers that crossed as 16 hex digits (their bits) or plain JSON numbers.
fn nums(v: &Value) -> Vec<f64> {
    v.as_array().map(|a| a.iter().filter_map(|x| crate::swift_call::num(x).ok()).collect()).unwrap_or_default()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn hexes(x: &[f64]) -> Vec<Value> {
    x.iter().map(|f| crate::swift_call::hex(*f)).collect()
}

/// A value Swift's encoder wrote, sent as its JSON text (so numbers aren't read by Foundation on the way).
fn parsed(v: &Value) -> Result<Value, String> {
    match v.as_str() {
        Some(t) => serde_json::from_str(t).map_err(|e| e.to_string()),
        None => Ok(v.clone()),
    }
}

fn strategies(v: &Value) -> Result<Vec<stg::SavedStrategy>, String> {
    let a = parsed(v)?;
    a.as_array().ok_or("strategies")?.iter().map(|x| stg::SavedStrategy::from_json(x).ok_or_else(|| "strategy".to_string())).collect()
}

fn to_list(l: &[stg::SavedStrategy]) -> String {
    Value::Array(l.iter().map(stg::SavedStrategy::to_value).collect()).to_string()
}

/// Swift's `Int(_:)` on text: an optional sign, then ASCII digits.
fn swift_int(s: &str) -> Option<i64> {
    let d = s.strip_prefix('+').or_else(|| s.strip_prefix('-')).unwrap_or(s);
    if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// CustomTheme.apply(_:to:) on a ChartTheme as Swift encodes it, in the order Swift's dictionary gave the colors:
/// sets colors by key ("background", "ma1"…"ma8", "series1"…"series15"); returns the keys it didn't take.
/// CustomThemes.uniqueName: "My Theme", "My Theme 2"… among the custom themes' names and the built-in families'.
pub(crate) fn theme_unique_name(names: &[String], base: &str) -> String {
    let taken: Vec<String> = names.iter().chain(theme::families().iter().map(|f| &f.name)).map(|n| n.to_lowercase()).collect();
    let (mut n, mut k) = (base.to_string(), 2);
    while taken.contains(&n.to_lowercase()) {
        n = format!("{base} {k}");
        k += 1;
    }
    n
}

/// CustomTheme.normalize: the variants' ids, kinds and names follow the theme's (a Swift CustomTheme as JSON).
pub(crate) fn theme_normalize(t: &mut Value) {
    let (id, name) = (t["id"].as_str().unwrap_or("").to_string(), t["name"].as_str().unwrap_or("").to_string());
    for (k, dark) in [("light", false), ("dark", true)] {
        t[k]["id"] = json!(format!("{id}-{k}"));
        t[k]["dark"] = json!(dark);
        t[k]["name"] = json!(format!("{name} {}", if dark { "Dark" } else { "Light" }));
    }
}

/// CustomTheme.colors(of:): a variant's editable colors by key (ma1…, series1… too).
pub(crate) fn theme_colors(c: &Value) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    for (k, _, _) in theme::COLOR_KEYS {
        m.insert(k.to_string(), c[k].clone());
    }
    for (key, p) in [("movingAverages", "ma"), ("series", "series")] {
        for (i, x) in c[key].as_array().into_iter().flatten().enumerate() {
            m.insert(format!("{p}{}", i + 1), x.clone());
        }
    }
    m
}

/// CustomThemes.export: one theme as the exported file's text.
pub(crate) fn theme_export(t: &Value) -> String {
    let o = json!({"chartizerTheme": 1, "name": t["name"], "light": theme_colors(&t["light"]), "dark": theme_colors(&t["dark"]),
                   "monospaced": t["light"]["monospaced"]});
    chartizer_core::swift_json::serialization(&o)
}

pub(crate) fn apply_colors(t: &mut Value, colors: &[(String, String)]) -> Vec<String> {
    let mut unknown = vec![];
    for (k, v) in colors {
        let Some(hex) = theme::normalized_hex(v) else {
            unknown.push(k.clone());
            continue;
        };
        let lk = k.to_lowercase();
        let after = |n: usize| chartizer_core::swift_json::characters(k).into_iter().skip(n).collect::<String>();
        let index = |p: &str, n: usize| if lk.starts_with(p) { swift_int(&after(p.len())).filter(|i| (1..=n as i64).contains(i)) } else { None };
        if let Some((key, _, _)) = theme::COLOR_KEYS.iter().find(|(key, _, _)| key.to_lowercase() == lk) {
            t[*key] = json!(hex);
        } else if let Some(i) = index("ma", 8) {
            let mut l = strings(&t["movingAverages"]);
            while l.len() < 8 {
                l.push("#888888".into());
            }
            l[i as usize - 1] = hex;
            t["movingAverages"] = json!(l);
        } else if let Some(i) = index("series", 15) {
            let mut l = strings(&t["series"]);
            while l.len() < 15 {
                l.push(theme::palette::SERIES[l.len()].into());
            }
            l[i as usize - 1] = hex;
            t["series"] = json!(l);
        } else {
            unknown.push(k.clone());
        }
    }
    unknown
}

/// A portfolio as the editor sends it: `{"name","startValue","base","holdings":[{"symbol","weight","short","currency"}]}`
/// (numbers as their bits, so NaN and infinities cross too).
fn editor_portfolio(v: &Value) -> Result<pf::Portfolio, String> {
    let holdings = v["holdings"].as_array().ok_or("holdings")?.iter().map(|h| {
        Ok(pf::Holding { symbol: st(&h["symbol"]).into(), weight: crate::swift_call::num(&h["weight"])?, short: h["short"].as_bool().unwrap_or(false),
                         currency: h["currency"].as_str().map(String::from) })
    }).collect::<Result<Vec<_>, String>>()?;
    Ok(pf::Portfolio { name: st(&v["name"]).into(), holdings, start: 0.0, start_value: crate::swift_call::num(&v["startValue"])?,
                       rebalance: pf::Rebalance::Never, dividends: false, base: st(&v["base"]).into() })
}
