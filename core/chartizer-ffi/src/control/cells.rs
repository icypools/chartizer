//! The zoom and fixed price scale a shell saves per chart of its grid (the Mac's Store.zoomBars, kept in
//! settings.json): `"<chart id>|w"` the candle width, `"*|w"` the last width used (for charts with none of their own),
//! `"<chart id>|ps"` / `"|pc"` a fixed price scale's stretch and shift. A shell that
//! keeps them sends `state.cells` = `{zoom, ids, active}` (the map, the live window's chart ids, the active one's index);
//! the commands edit the map and hand it back as `changes.zoomBars`. Without
//! `state.cells` the commands act on the session's own view (control.rs), but for an indicator pane's stretch (here).

use super::*;
use chartizer_core::ui_state as ui;

/// The command is one of these and the shell keeps each chart's zoom.
pub(super) fn keeps(name: &str, state: &Value) -> bool {
    matches!(name, "get_zoom" | "set_zoom" | "get_price_scale" | "set_price_scale") && state["cells"].is_object()
}

pub(super) fn run(ctx: &mut Ctx, name: &str, a: &Args) -> Option<R> {
    // An indicator pane's stretch is the study's own (every shell).
    let pane = name == "set_price_scale" && a.str("indicator").is_some();
    (pane || keeps(name, ctx.state)).then(|| exec(ctx, name, a))
}

/// The grid's saved zoom map and the chart a command is about (`chart`: 1-based, else the active one); a `timeframe`
/// is checked as the Mac does, though nothing here depends on it.
fn target(ctx: &Ctx, a: &Args) -> Result<(Value, String), String> {
    let c = &ctx.state["cells"];
    let ids: Vec<String> = c["ids"].as_array().map(|v| v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    if ids.is_empty() {
        return Err("No chart window".into());
    }
    let active = c["active"].as_i64().unwrap_or(0);
    let i = a.f64("chart").map(|x| x as i64).unwrap_or(active + 1) - 1;
    let Some(id) = usize::try_from(i).ok().and_then(|i| ids.get(i)) else {
        return Err(chartizer_core::words::counted("noChartN", i + 1, ids.len()));
    };
    if let Some(t) = a.str("timeframe") {
        Interval::typed(&t).ok_or_else(|| format!("Unknown timeframe {t}"))?;
    }
    Ok((if c["zoom"].is_object() { c["zoom"].clone() } else { json!({}) }, id.clone()))
}

fn map(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    match name {
        "get_zoom" => {
            let (zoom, cell) = target(ctx, a)?;
            let margin = ctx.s()?.prefs.right_margin;
            Ok(json!({"candle_width": ui::zoom_saved(&zoom, &cell), "right_margin": margin}))
        }
        "set_zoom" => {
            let (zoom, cell) = target(ctx, a)?;
            if let Some(r) = a.f64("right_margin") {
                let s = ctx.s()?;
                s.apply_prefs(&json!({"chart.rightMargin": r.round() as i64}));
                s.chart.right_offset = -(s.prefs.right_margin as f64);
                ctx.prefs_changed();
                if a.f64("width").is_none() && a.bool("reset") != Some(true) {
                    let margin = ctx.s()?.prefs.right_margin;
                    return Ok(json!({"candle_width": ui::zoom_saved(&zoom, &cell), "right_margin": margin}));
                }
            }
            if a.bool("reset") == Some(true) {
                let (mine, mut m) = (format!("{cell}|"), map(&zoom));
                m.retain(|k, _| k.ends_with("|ps") || k.ends_with("|pc") || (!k.starts_with(&mine) && !k.starts_with("*|")));
                ctx.changes.insert("zoomBars".into(), Value::Object(m));
                return Ok(json!({"candle_width": null}));
            }
            let w = a.f64("width").filter(|w| *w > 0.0).ok_or("width: points per bar, e.g. 6")?;
            ctx.changes.insert("zoomBars".into(), ui::zoom_noted(&zoom, &cell, w).unwrap_or(zoom));
            Ok(json!({"candle_width": ui::zoom_width(w)}))
        }
        "get_price_scale" => {
            let (zoom, cell) = target(ctx, a)?;
            let scale = ui::scale_saved(&zoom, &cell);
            let s = ctx.s()?;
            let panes: Vec<Value> = s
                .studies
                .iter()
                .filter(|r| !r.study.kind.overlay())
                .map(|r| json!({"id": r.id, "name": r.title(), "stretch": r.pane_scale()}))
                .collect();
            Ok(json!({"auto": s.chart.options.auto_scale, "stretch": scale.map(|x| x.0), "shift": scale.map(|x| x.1), "panes": panes}))
        }
        "set_price_scale" => {
            if let Some(key) = a.str("indicator") {
                let s = ctx.s()?;
                let i = s.studies.iter().position(|r| r.id.eq_ignore_ascii_case(&key) && !r.study.kind.overlay()).ok_or_else(|| format!("No indicator pane {key}"))?;
                s.set_study_scale(i, a.f64("stretch").filter(|_| a.bool("auto") != Some(true)));
                let stretch = s.studies[i].pane_scale();
                ctx.chart_changed();
                return Ok(json!({"id": key, "stretch": stretch}));
            }
            let (zoom, cell) = target(ctx, a)?;
            let auto = a.bool("auto") == Some(true);
            let scale = if auto { None } else { Some((a.f64("stretch").ok_or("Give auto: true, or a stretch")?, a.f64("shift").unwrap_or(0.0))) };
            let mut m = map(&zoom);
            ui::scale_noted(&mut m, &cell, scale);
            ctx.s()?.set_auto_scale(auto);
            let m = Value::Object(m);
            let saved = ui::scale_saved(&m, &cell);
            ctx.changes.insert("zoomBars".into(), m);
            ctx.chart_changed();
            Ok(json!({"auto": auto, "stretch": saved.map(|x| x.0), "shift": saved.map(|x| x.1)}))
        }
        _ => Err(format!("Unknown command {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::run as control;
    use chartizer_core::session::{self, Session};
    use serde_json::{json, Value};

    // `shellUndo`: the undo stack is the process's, and round_trip walks it in parallel.
    #[test]
    fn saves_zoom_and_price_scale_per_chart() {
        let _state = crate::test_state();
        let mut s = Session::new(true);
        s.set_bars(session::demo_bars(300, 7, s.interval));
        let cells = json!({"zoom": {"*|w": 5.0, "B|ps": 2.0}, "ids": ["A", "B"], "active": 0});
        let mut go = |c: &str, a: Value| control(Some(&mut s), &json!({"command": c, "args": a, "state": {"cells": cells, "shellUndo": true}}));
        let r = go("get_zoom", json!({}));
        assert_eq!(r["result"]["candle_width"], 5.0, "{r}");
        let r = go("set_zoom", json!({"width": 6.123}));
        assert_eq!(r["result"]["candle_width"], 6.12);
        assert_eq!(r["changes"]["zoomBars"], json!({"*|w": 6.12, "A|w": 6.12, "B|ps": 2.0}));
        let r = go("set_zoom", json!({"reset": true}));
        assert_eq!(r["changes"]["zoomBars"], json!({"B|ps": 2.0}));
        let r = go("get_price_scale", json!({"chart": 2}));
        assert_eq!((r["result"]["stretch"].clone(), r["result"]["shift"].clone()), (json!(2.0), json!(0.0)), "{r}");
        let r = go("set_price_scale", json!({"stretch": 1.4, "shift": 5}));
        assert_eq!(r["result"], json!({"auto": false, "stretch": 1.4, "shift": 5.0}));
        let r = go("set_price_scale", json!({"chart": 2, "auto": true}));
        assert_eq!(r["changes"]["zoomBars"], json!({"*|w": 5.0}));
        let r = go("get_zoom", json!({"chart": 3}));
        assert_eq!(r["error"], "No chart 3; the window has 2");

        // An indicator pane's stretch, with or without the grid's state.
        let id = s.add_study(chartizer_core::indicators::StudyKind::Rsi);
        let r = control(Some(&mut s), &json!({"command": "set_price_scale", "args": {"indicator": id, "stretch": 2.5}, "state": {"shellUndo": true}}));
        assert_eq!(r["result"]["stretch"], 2.5, "{r}");
        assert_eq!(s.studies[0].extra["paneScale"], 2.5);
        let r = control(Some(&mut s), &json!({"command": "set_price_scale", "args": {"indicator": id, "auto": true}, "state": {"shellUndo": true}}));
        assert_eq!(r["result"]["stretch"], 1.0);
        assert!(s.studies[0].extra.get("paneScale").is_none());
    }

    /// Without the grid's state: the chart's own axis, as a drag leaves it.
    #[test]
    fn a_chart_of_its_own_and_an_indicators_reset() {
        let mut s = Session::new(false);
        s.set_bars(session::demo_bars(300, 1, s.interval));
        let state = json!({"shellUndo": true, "prefsFile": "{}"});
        let mut go = |c: &str, a: Value| control(Some(&mut s), &json!({"command": c, "args": a, "state": state}));
        assert_eq!(go("get_price_scale", json!({}))["result"], json!({"auto": true, "stretch": null, "shift": null}));
        let r = go("set_price_scale", json!({"stretch": 50, "shift": 0.25}));
        let near = |v: &Value, x: f64| (v.as_f64().unwrap() - x).abs() < 1e-9;
        assert!(r["result"]["auto"] == false && near(&r["result"]["stretch"], 20.0) && near(&r["result"]["shift"], 0.25), "{r}");
        go("set_toggles", json!({"auto": true}));
        // Off again: the range shown stays, no old stretch comes back.
        let r = go("set_toggles", json!({"auto": false}));
        assert_eq!(r["result"]["auto"], false);
        assert!(near(&go("get_price_scale", json!({}))["result"]["stretch"], 1.0));
        // A reset keeps what belongs to this chart: the pane's stretch and side.
        let id = go("add_indicator", json!({"name": "RSI", "params": {"Length": 9}}))["result"]["id"].as_str().unwrap().to_string();
        go("set_price_scale", json!({"indicator": id, "stretch": 2.5}));
        let r = go("update_indicator", json!({"id": id, "reset": "shipped"}));
        assert!(r["error"].is_null() && r["changes"]["prefsFile"].is_null(), "{r}");
        assert_eq!(s.studies[0].extra["paneScale"], 2.5);
        assert_eq!(s.studies[0].study.params, chartizer_core::records::StudyRecord::new(chartizer_core::indicators::StudyKind::Rsi, "x".into()).study.params);
    }
}
