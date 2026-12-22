//! The zoom and fixed price scale a shell saves per chart of its grid (the Mac's Store.zoomBars, kept in
//! settings.json): `"<chart id>|w"` the candle width, `"*|w"` the last width used (for charts with none of their own),
//! `"<chart id>|ps"` / `"|pc"` a fixed price scale's stretch and shift, and older per-timeframe bar counts. A shell that
//! keeps them sends `state.cells` = `{zoom, ids, active}` (the map, the live window's chart ids, the active one's index);
//! the commands edit the map and hand it back as `changes.zoomBars` (with `changes.priceScale` when the shell's live
//! chart should drop a dragged price range, `changes.panLatest` when it should scroll to the latest bar). Without
//! `state.cells` the commands act on the session's own view (control.rs), but for an indicator pane's stretch (here).

use super::*;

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
fn target(ctx: &Ctx, a: &Args) -> Result<(Map<String, Value>, String), String> {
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
    Ok((c["zoom"].as_object().cloned().unwrap_or_default(), id.clone()))
}

fn width(m: &Map<String, Value>, cell: &str) -> Value {
    m.get(&format!("{cell}|w")).or_else(|| m.get("*|w")).cloned().unwrap_or(Value::Null)
}

fn scale(m: &Map<String, Value>, cell: &str) -> (Value, Value) {
    match m.get(&format!("{cell}|ps")) {
        Some(s) => (s.clone(), m.get(&format!("{cell}|pc")).cloned().unwrap_or(json!(0.0))),
        None => (Value::Null, Value::Null),
    }
}

fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    match name {
        "get_zoom" => {
            let (m, cell) = target(ctx, a)?;
            let margin = ctx.s()?.prefs.right_margin;
            Ok(json!({"candle_width": width(&m, &cell), "right_margin": margin}))
        }
        "set_zoom" => {
            let (mut m, cell) = target(ctx, a)?;
            if let Some(r) = a.f64("right_margin") {
                ctx.s()?.apply_prefs(&json!({"chart.rightMargin": r.round() as i64}));
                ctx.prefs_changed();
                ctx.changes.insert("panLatest".into(), json!(true));
                if a.f64("width").is_none() && a.bool("reset") != Some(true) {
                    let margin = ctx.s()?.prefs.right_margin;
                    return Ok(json!({"candle_width": width(&m, &cell), "right_margin": margin}));
                }
            }
            if a.bool("reset") == Some(true) {
                let mine = format!("{cell}|");
                m.retain(|k, _| k.ends_with("|ps") || k.ends_with("|pc") || (!k.starts_with(&mine) && !k.starts_with("*|")));
                ctx.changes.insert("zoomBars".into(), Value::Object(m));
                return Ok(json!({"candle_width": null}));
            }
            let w = a.f64("width").filter(|w| *w > 0.0).ok_or("width: points per bar, e.g. 6")?;
            let v = (w.clamp(0.2, 80.0) * 100.0).round() / 100.0;
            m.insert(format!("{cell}|w"), json!(v));
            m.insert("*|w".into(), json!(v));
            ctx.changes.insert("zoomBars".into(), Value::Object(m));
            Ok(json!({"candle_width": v}))
        }
        "get_price_scale" => {
            let (m, cell) = target(ctx, a)?;
            let (stretch, shift) = scale(&m, &cell);
            let s = ctx.s()?;
            let panes: Vec<Value> = s
                .studies
                .iter()
                .filter(|r| !r.study.kind.overlay())
                .map(|r| json!({"id": r.id, "name": r.title(), "stretch": r.extra.get("paneScale").and_then(Value::as_f64).unwrap_or(1.0)}))
                .collect();
            Ok(json!({"auto": s.chart.options.auto_scale, "stretch": stretch, "shift": shift, "panes": panes}))
        }
        "set_price_scale" => {
            if let Some(key) = a.str("indicator") {
                let s = ctx.s()?;
                let r = s.studies.iter_mut().find(|r| r.id.eq_ignore_ascii_case(&key) && !r.study.kind.overlay()).ok_or_else(|| format!("No indicator pane {key}"))?;
                let k = if a.bool("auto") == Some(true) { None } else { a.f64("stretch").map(|x| x.clamp(0.05, 20.0)) };
                match k.filter(|k| (k - 1.0).abs() >= 0.001) {
                    Some(k) => r.extra.insert("paneScale".into(), json!(k)),
                    None => r.extra.remove("paneScale"),
                };
                let stretch = r.extra.get("paneScale").and_then(Value::as_f64).unwrap_or(1.0);
                s.recompute();
                ctx.chart_changed();
                return Ok(json!({"id": key, "stretch": stretch}));
            }
            let (mut m, cell) = target(ctx, a)?;
            let (ps, pc) = (format!("{cell}|ps"), format!("{cell}|pc"));
            let auto = if a.bool("auto") == Some(true) {
                m.remove(&ps);
                m.remove(&pc);
                true
            } else if let Some(k) = a.f64("stretch") {
                let (s, c) = chartizer_core::ui_state::price_scale(k, a.f64("shift").unwrap_or(0.0));
                m.insert(ps, json!(s));
                if c == 0.0 {
                    m.remove(&pc);
                } else {
                    m.insert(pc, json!(c));
                }
                false
            } else {
                return Err("Give auto: true, or a stretch".into());
            };
            ctx.s()?.set_auto_scale(auto);
            let (stretch, shift) = scale(&m, &cell);
            ctx.changes.insert("zoomBars".into(), Value::Object(m));
            ctx.changes.insert("priceScale".into(), json!(true));
            ctx.chart_changed();
            Ok(json!({"auto": auto, "stretch": stretch, "shift": shift}))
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
        assert_eq!(r["changes"]["priceScale"], true);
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
}
