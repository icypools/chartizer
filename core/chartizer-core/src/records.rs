//! Indicators and moving averages as the apps save them, in the Swift app's Codable shapes (Study, MovingAverage), so
//! settings files and synced layouts read the same on every platform. Fields this port doesn't use yet are kept
//! as they were (`extra`), so a round trip through another platform loses nothing.

use crate::indicators::{LineOverride, MaKind, PriceSource, Study, StudyKind, StudyStyle};
use serde_json::{json, Map, Value};

/// A study with its id and the saved fields the Rust side doesn't model yet.
#[derive(Clone, Debug, PartialEq)]
pub struct StudyRecord {
    pub id: String,
    pub study: Study,
    pub pane_height: Option<f64>,
    pub extra: Map<String, Value>,
}

/// A VWAP anchor for the legend (VWAPAnchor.label): "D", "W", "M", "Q", "H", "Y", "visible", "⚓ Mar 3 '26" (in the
/// device's zone); unknown ones are the year's.
fn anchor_label(raw: &str) -> String {
    use chrono::TimeZone;
    if raw == "visible" {
        return raw.into();
    }
    if let Some(t) = raw.strip_prefix("t:").and_then(|t| t.parse::<f64>().ok()) {
        let tz = crate::timezones::local_zone();
        return tz.timestamp_opt(t as i64, 0).single().map(|d| format!("⚓ {} '{}", d.format("%b %-d"), chrono::Datelike::year(&d) % 100)).unwrap_or_default();
    }
    match crate::model::Interval::from_name(raw).map(|i| i.name()) {
        Some("D") => "D".into(),
        Some("W") => "W".into(),
        Some("M") => "M".into(),
        Some("3M") => "Q".into(),
        Some("6M") => "H".into(),
        Some("12M") | None => "Y".into(),
        Some(other) => other.into(),
    }
}

const STUDY_KEYS: [&str; 6] = ["id", "kind", "params", "colorHex", "paneHeight", "style"];

impl StudyRecord {
    /// The study's name in the legend and lists (Study.title): "RSI 14", "VPVR 24", "VWAP Q", "VP auto 24".
    pub fn title(&self) -> String {
        let s = &self.study;
        let defaults = s.kind.params();
        let p = |i: usize| s.params.get(i).copied().or_else(|| defaults.get(i).map(|d| d.1)).unwrap_or(0.0);
        let n0 = (p(0).round() as i64).max(1);
        match s.kind {
            StudyKind::VpVisible => format!("VPVR {n0}"),
            StudyKind::Vwap => s.vwap.as_ref().and_then(|v| v.anchor.as_deref()).map(|a| format!("VWAP {}", anchor_label(a))).unwrap_or_else(|| "VWAP".into()),
            StudyKind::VpFixed => format!("VP {} {n0}", self.extra.get("period").and_then(Value::as_str).unwrap_or("auto")),
            k if s.params.is_empty() => k.short().to_string(),
            k => {
                let ps: Vec<String> = s.params.iter().map(|&x| if x == x.round() { format!("{}", x as i64) } else { crate::vwap::fmt_g(x) }).collect();
                format!("{} {}", k.short(), ps.join(" "))
            }
        }
    }

    pub fn new(kind: StudyKind, id: String) -> StudyRecord {
        StudyRecord { id, study: Study::new(kind), pane_height: None, extra: Map::new() }
    }

    pub fn from_json(v: &Value) -> Option<StudyRecord> {
        let kind = StudyKind::from_name(v.get("kind")?.as_str()?)?;
        let mut study = Study::new(kind);
        if let Some(p) = v.get("params").and_then(Value::as_array) {
            study.params = p.iter().filter_map(Value::as_f64).collect();
        }
        if let Some(c) = v.get("colorHex").and_then(Value::as_str) {
            study.color = c.to_string();
        }
        let mut extra = Map::new();
        if let Some(st) = v.get("style").and_then(Value::as_object) {
            let style = style_from_json(st);
            if !style.is_empty() {
                study.style = Some(style);
            }
            let rest: Map<String, Value> = st.iter().filter(|(k, _)| !STYLE_KEYS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
            if !rest.is_empty() {
                extra.insert("style".into(), Value::Object(rest));
            }
        }
        for (k, val) in v.as_object()? {
            if !STUDY_KEYS.contains(&k.as_str()) {
                extra.insert(k.clone(), val.clone());
            }
        }
        if kind == StudyKind::Vwap {
            if let Some(vw) = v.get("vw") {
                if let Ok(o) = crate::vwap::VwapOptions::from_json(vw) {
                    study.vwap = Some(o);
                }
            }
        }
        Some(StudyRecord {
            id: v.get("id").and_then(Value::as_str).unwrap_or_default().to_string(),
            study,
            pane_height: v.get("paneHeight").and_then(Value::as_f64),
            extra,
        })
    }

    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("id".into(), json!(self.id));
        o.insert("kind".into(), json!(self.study.kind.name()));
        o.insert("params".into(), json!(self.study.params));
        o.insert("colorHex".into(), json!(self.study.color));
        if let Some(h) = self.pane_height {
            o.insert("paneHeight".into(), json!(h));
        }
        let mut style = self.extra.get("style").and_then(Value::as_object).cloned().unwrap_or_default();
        if let Some(st) = &self.study.style {
            style_to_json(st, &mut style);
        }
        if !style.is_empty() {
            o.insert("style".into(), Value::Object(style));
        }
        for (k, v) in &self.extra {
            if k != "style" {
                o.insert(k.clone(), v.clone());
            }
        }
        Value::Object(o)
    }

    /// What a settings sheet shows: inputs, color, and the style options this kind takes, with the output lines'
    /// names and looks (computed on `bars`) and its guide levels.
    pub fn describe(&self, bars: &[crate::Bar], intraday: bool) -> Value {
        let k = self.study.kind;
        let st = self.study.style.clone().unwrap_or_default();
        let shipped = Study { style: None, ..self.study.clone() }.compute(bars, intraday);
        let (styled, _, _) = self.study.styled(shipped.clone());
        let lines: Vec<Value> = styled
            .lines
            .iter()
            .map(|l| {
                json!({"name": l.name, "color": l.color, "width": l.width, "dashed": l.style == crate::indicators::LineStyle::Dashed,
                       "dashable": matches!(l.style, crate::indicators::LineStyle::Line | crate::indicators::LineStyle::Dashed),
                       "sized": !matches!(l.style, crate::indicators::LineStyle::Histogram | crate::indicators::LineStyle::Dots), "hidden": l.hidden})
            })
            .collect();
        json!({
            "id": self.id,
            "kind": k.name(),
            "short": k.short(),
            "overlay": k.overlay(),
            "color": self.study.color,
            "params": k.params().iter().enumerate().map(|(i, (name, def))| json!({"name": name, "value": self.study.p(i), "default": def, "integer": k.is_integer(i)})).collect::<Vec<_>>(),
            "source": k.default_source().map(|d| st.source.unwrap_or(d).name()),
            "sources": k.default_source().map(|_| PriceSource::ALL.iter().map(|s| s.name()).collect::<Vec<_>>()),
            "maType": self.study.ma_type().map(|m| m.name()),
            "maTypes": k.default_ma().map(|_| MaKind::ALL.iter().map(|m| m.name()).collect::<Vec<_>>()),
            "offset": if k.takes_offset() { json!(st.offset.unwrap_or(0)) } else { Value::Null },
            "precision": st.precision,
            "lines": lines,
            "levels": if k.overlay() { Value::Null } else { json!(st.levels.clone().unwrap_or(shipped.levels.clone())) },
            "shippedLevels": if k.overlay() { Value::Null } else { json!(shipped.levels.clone()) },
            "showLevels": st.show_levels.unwrap_or(true),
            "levelFill": st.level_fill.unwrap_or(shipped.range.is_some()),
            "period": if k == StudyKind::VpFixed { self.extra.get("period").cloned().unwrap_or(Value::Null) } else { Value::Null },
            "periods": if k == StudyKind::VpFixed { json!(crate::volume_profile::PERIODS.iter().map(|i| json!({"name": i.name(), "title": i.long_name()})).collect::<Vec<_>>()) } else { Value::Null },
            "vp": if matches!(k, StudyKind::VpFixed | StudyKind::VpVisible) { self.vp_options().to_json() } else { Value::Null },
            "nv": if k == StudyKind::NetVolume { self.net_volume_options().to_json() } else { Value::Null },
            "vwap": if k == StudyKind::Vwap {
                let o = self.study.vwap_options();
                json!({
                    "anchor": o.anchor, "bands": (0..3).map(|i| o.bands.get(i) == Some(&true)).collect::<Vec<_>>(), "fill": o.fill,
                    "multiples": (0..3).map(|i| self.study.p(i)).collect::<Vec<_>>(),
                    "date": o.anchor.as_deref().and_then(|a| a.strip_prefix("t:")).and_then(|t| t.parse::<f64>().ok()),
                    "anchors": [["", if intraday { "Auto (session)" } else { "Auto (year)" }], ["D", "Session (day)"], ["W", "Week"], ["M", "Month"],
                                ["3M", "Quarter"], ["6M", "Half Year"], ["12M", "Year"], ["visible", "Bars in View"], ["date", "From a Date…"]],
                })
            } else { Value::Null },
            "nvModes": if k == StudyKind::NetVolume { json!([["net", "Net (long − short)"], ["gross", "Gross"], ["holdings", "By Holding"]]) } else { Value::Null },
        })
    }

    /// What the AI control says about a study (the Mac's Study.info): id, name, short, pane, params by name and color;
    /// a profile's, a VWAP's or net volume's own options; then the settings-sheet style (source, average type, offset,
    /// decimals, lines and guide levels, computed with no bars as the Mac does). `has_default`: a saved default exists
    /// for the kind (not said for profiles).
    pub fn agent_info(&self, has_default: bool) -> Value {
        let k = self.study.kind;
        let mut o = Map::new();
        o.insert("id".into(), json!(self.id));
        o.insert("name".into(), json!(k.name()));
        o.insert("short".into(), json!(k.short()));
        o.insert("pane".into(), json!(if k.overlay() { "price" } else { "below" }));
        let params: Map<String, Value> = k.params().iter().enumerate().map(|(i, (n, _))| (n.to_string(), json!(self.study.p(i)))).collect();
        o.insert("params".into(), Value::Object(params));
        o.insert("color".into(), json!(self.study.color));
        let profile = matches!(k, StudyKind::VpFixed | StudyKind::VpVisible);
        if profile {
            let v = self.vp_options();
            let mut add = |key: &str, x: Value| {
                o.insert(key.into(), x);
            };
            add("placement", json!(if v.left { "left" } else { "right" }));
            add("split_up_down", json!(v.split));
            add("poc", json!(v.poc));
            add("value_area_lines", json!(v.value_area));
            add("extend_poc", json!(v.extend_poc));
            add("outline", json!(v.outline));
            add("labels", json!(v.labels));
            add("style", json!(v.draw_style()));
            add("outline_width", json!(v.line_width()));
            if k == StudyKind::VpFixed {
                add("extend_value_area", json!(v.extend_va.unwrap_or(false)));
                add("prior_levels", json!(v.prior_levels.unwrap_or(false)));
                add("open_lines", json!(v.open_lines.unwrap_or(false)));
                add("stats", json!(v.stats.unwrap_or(false)));
                add("period", self.extra.get("period").filter(|p| p.is_string()).cloned().unwrap_or_else(|| json!("auto (next timeframe up)")));
            }
        }
        if k == StudyKind::Vwap {
            let v = self.study.vwap_options();
            let anchor = match v.anchor.as_deref() {
                None => json!("auto (session intraday, year on daily and longer)"),
                Some(a) => match a.strip_prefix("t:").and_then(|t| t.parse::<i64>().ok()).and_then(|t| chrono::DateTime::from_timestamp(t, 0)) {
                    Some(d) => json!(d.format("%Y-%m-%dT%H:%M:%SZ").to_string()),
                    None => json!(a),
                },
            };
            o.insert("anchor".into(), anchor);
            let bands: Vec<f64> = (0..3).filter(|&i| v.bands.get(i) == Some(&true)).map(|i| self.study.p(i)).collect();
            o.insert("bands".into(), json!(bands));
            o.insert("band_fill".into(), json!(v.fill));
        }
        if k == StudyKind::NetVolume {
            let v = self.net_volume_options();
            o.insert("mode".into(), json!(v.mode.name()));
            o.insert("all_venues".into(), json!(v.all_venues));
            o.insert("perps".into(), json!(v.perps));
            o.insert("filter_outliers".into(), json!(v.drop_outliers));
            o.insert("exclude_venues".into(), json!(v.excluded));
        }
        if !profile {
            let st = self.study.style.clone().unwrap_or_default();
            if let Some(s) = self.study.source() {
                o.insert("source".into(), json!(s.name()));
            }
            if let Some(m) = self.study.ma_type() {
                o.insert("ma_type".into(), json!(m.name()));
            }
            if k.takes_offset() {
                o.insert("offset".into(), json!(st.offset.unwrap_or(0)));
            }
            o.insert("precision".into(), st.precision.map(|p| json!(p)).unwrap_or_else(|| json!("auto")));
            let base = self.study.compute(&[], false);
            let (styled, _, _) = self.study.styled(base.clone());
            let lines: Vec<Value> = styled
                .lines
                .iter()
                .map(|l| json!({"name": l.name, "color": l.color, "width": l.width, "dashed": l.style == crate::indicators::LineStyle::Dashed, "visible": !l.hidden}))
                .collect();
            o.insert("lines".into(), json!(lines));
            if !base.levels.is_empty() {
                o.insert("levels".into(), json!(st.levels.clone().unwrap_or(base.levels.clone())));
                o.insert("show_levels".into(), json!(st.show_levels != Some(false)));
                o.insert("level_fill".into(), json!(st.level_fill.unwrap_or(base.range.is_some())));
            }
            o.insert("has_my_default".into(), json!(has_default));
        }
        Value::Object(o)
    }

    /// Applies a settings sheet's changes (each optional): params, color, source, maType, offset, precision
    /// (null: automatic), lines {name: {color, width, dashed, hidden}}, levels, showLevels, levelFill.
    pub fn update(&mut self, v: &Value) {
        let kind = self.study.kind;
        if let Some(p) = v.get("params").and_then(Value::as_array) {
            let vals: Vec<f64> = p.iter().filter_map(Value::as_f64).collect();
            if vals.len() == kind.params().len() {
                self.study.params = vals;
            }
        }
        if let Some(c) = v.get("color").and_then(Value::as_str) {
            if c.starts_with('#') && (c.len() == 7 || c.len() == 9) {
                self.study.color = c.to_string();
            }
        }
        let mut st = self.study.style.clone().unwrap_or_default();
        if let Some(src) = v.get("source").and_then(Value::as_str).and_then(PriceSource::from_name) {
            if kind.default_source().is_some() {
                st.source = if Some(src) == kind.default_source() { None } else { Some(src) };
            }
        }
        if let Some(m) = v.get("maType").and_then(Value::as_str).and_then(MaKind::from_name) {
            if kind.default_ma().is_some() {
                st.ma_type = if Some(m) == kind.default_ma() { None } else { Some(m) };
            }
        }
        if let Some(o) = v.get("offset").and_then(Value::as_i64) {
            if kind.takes_offset() {
                st.offset = Some(o);
            }
        }
        if let Some(p) = v.get("precision") {
            st.precision = p.as_u64().map(|p| p as usize);
        }
        // The output lines' names in order: the first line's color is the indicator's own (legend, tags).
        let first = self.study.compute(&[], false).lines.first().map(|l| l.name.clone());
        if let Some(ls) = v.get("lines").and_then(Value::as_object) {
            for (name, l) in ls {
                let e = st.lines.entry(name.clone()).or_default();
                if let Some(c) = l.get("color").and_then(Value::as_str) {
                    if first.as_deref() == Some(name.as_str()) {
                        if c.starts_with('#') && (c.len() == 7 || c.len() == 9) {
                            self.study.color = c.to_string();
                        }
                        e.color = None;
                    } else {
                        e.color = Some(c.to_string());
                    }
                }
                if let Some(w) = l.get("width").and_then(Value::as_f64) {
                    e.width = Some(w.clamp(0.5, 6.0));
                }
                if let Some(d) = l.get("dashed").and_then(Value::as_bool) {
                    e.dashed = Some(d);
                }
                if let Some(h) = l.get("hidden").and_then(Value::as_bool) {
                    e.hidden = if h { Some(true) } else { None };
                }
                if *e == Default::default() {
                    st.lines.remove(name);
                }
            }
        }
        let shipped = self.study.compute(&[], false);
        if let Some(lv) = v.get("levels").and_then(Value::as_array) {
            let mut vals: Vec<f64> = lv.iter().filter_map(Value::as_f64).filter(|x| x.is_finite()).collect();
            vals.sort_by(f64::total_cmp);
            // None, or the shipped levels again: back to following the shipped ones.
            st.levels = if vals.is_empty() || vals == shipped.levels { None } else { Some(vals) };
        }
        if let Some(b) = v.get("showLevels").and_then(Value::as_bool) {
            st.show_levels = if b { None } else { Some(false) };
        }
        if let Some(b) = v.get("levelFill").and_then(Value::as_bool) {
            st.level_fill = if b == shipped.range.is_some() { None } else { Some(b) };
        }
        self.study.style = Some(st);
        self.study.validate();
        // Volume profiles: the fixed period ("" or null: automatic) and the drawing options; net dollar volume: its
        // options. Kept in the Swift shape (Study.period, .vp, .nv); objects merge into what is saved.
        if kind == StudyKind::VpFixed {
            match v.get("period") {
                Some(Value::String(p)) if crate::volume_profile::PERIODS.iter().any(|i| i.name() == p) => {
                    self.extra.insert("period".into(), json!(p));
                }
                Some(Value::String(_)) | Some(Value::Null) => {
                    self.extra.remove("period");
                }
                _ => {}
            }
        }
        let merge = |extra: &mut Map<String, Value>, key: &str, patch: Option<&Value>| {
            if let Some(o) = patch.and_then(Value::as_object) {
                let mut cur = extra.get(key).and_then(Value::as_object).cloned().unwrap_or_default();
                for (k, x) in o {
                    cur.insert(k.clone(), x.clone());
                }
                extra.insert(key.into(), Value::Object(cur));
            }
        };
        if matches!(kind, StudyKind::VpFixed | StudyKind::VpVisible) {
            merge(&mut self.extra, "vp", v.get("vp"));
        }
        if kind == StudyKind::NetVolume {
            merge(&mut self.extra, "nv", v.get("nv"));
        }
        // VWAP (VWAPSettings): "vwap": {"anchor"?: "D" | "W" | "M" | "3M" | "6M" | "12M" | "visible" | "t:<seconds>" |
        // null (auto), "bands"?: [±1σ, ±2σ, ±3σ shown], "fill"?: the inner band shaded}, kept as the Swift Study.vw.
        if kind == StudyKind::Vwap {
            if let Some(p) = v.get("vwap").and_then(Value::as_object) {
                let mut o = self.study.vwap_options();
                if let Some(a) = p.get("anchor") {
                    o.anchor = a.as_str().filter(|r| *r == "visible" || r.strip_prefix("t:").is_some_and(|t| t.parse::<f64>().is_ok()) || ["D", "W", "M", "3M", "6M", "12M"].contains(r)).map(String::from);
                }
                if let Some(b) = p.get("bands").and_then(Value::as_array) {
                    o.bands = (0..3).map(|k| b.get(k).and_then(Value::as_bool).unwrap_or(false)).collect();
                }
                if let Some(f) = p.get("fill").and_then(Value::as_bool) {
                    o.fill = f;
                }
                self.extra.insert("vw".into(), json!({"anchor": o.anchor, "bands": o.bands, "fill": o.fill}));
                self.study.vwap = Some(o);
            }
        }
    }

    pub fn reset(&mut self) {
        let kind = self.study.kind;
        self.study = Study::new(kind);
        for k in ["style", "period", "vp", "nv", "vw"] {
            self.extra.remove(k);
        }
    }

    /// Volume profile drawing options (Study.vpOptions).
    pub fn vp_options(&self) -> crate::chart::VpOptions {
        self.extra.get("vp").map(crate::chart::VpOptions::from_json).unwrap_or_default()
    }

    /// Net dollar volume options (Study.netVolumeOptions).
    pub fn net_volume_options(&self) -> crate::net_volume::NetVolumeOptions {
        self.extra.get("nv").map(crate::net_volume::NetVolumeOptions::from_json).unwrap_or_default()
    }

    /// A fixed profile's period on a chart of `chart` (Study.profilePeriod): the saved one, else the next timeframe up.
    pub fn profile_period(&self, chart: crate::Interval) -> crate::Interval {
        self.extra
            .get("period")
            .and_then(Value::as_str)
            .and_then(crate::Interval::from_name)
            .unwrap_or_else(|| crate::volume_profile::default_period(chart))
    }
}

const STYLE_KEYS: [&str; 8] = ["source", "maType", "offset", "precision", "lines", "levels", "showLevels", "levelFill"];

fn style_from_json(st: &Map<String, Value>) -> StudyStyle {
    let lines = st
        .get("lines")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, l)| {
                    (
                        k.clone(),
                        LineOverride {
                            color: l.get("color").and_then(Value::as_str).map(String::from),
                            width: l.get("width").and_then(Value::as_f64),
                            dashed: l.get("dashed").and_then(Value::as_bool),
                            hidden: l.get("hidden").and_then(Value::as_bool),
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    StudyStyle {
        source: st.get("source").and_then(Value::as_str).and_then(PriceSource::from_name),
        ma_type: st.get("maType").and_then(Value::as_str).and_then(MaKind::from_name),
        offset: st.get("offset").and_then(Value::as_i64),
        precision: st.get("precision").and_then(Value::as_u64).map(|p| p as usize),
        lines,
        levels: st.get("levels").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()),
        show_levels: st.get("showLevels").and_then(Value::as_bool),
        level_fill: st.get("levelFill").and_then(Value::as_bool),
    }
}

fn style_to_json(st: &StudyStyle, o: &mut Map<String, Value>) {
    for k in STYLE_KEYS {
        o.remove(k);
    }
    if let Some(s) = st.source {
        o.insert("source".into(), json!(s.name()));
    }
    if let Some(m) = st.ma_type {
        o.insert("maType".into(), json!(m.name()));
    }
    if let Some(x) = st.offset {
        o.insert("offset".into(), json!(x));
    }
    if let Some(x) = st.precision {
        o.insert("precision".into(), json!(x));
    }
    let lines: Map<String, Value> = st
        .lines
        .iter()
        .filter(|(_, l)| **l != LineOverride::default())
        .map(|(k, l)| {
            let mut m = Map::new();
            if let Some(c) = &l.color {
                m.insert("color".into(), json!(c));
            }
            if let Some(w) = l.width {
                m.insert("width".into(), json!(w));
            }
            if let Some(d) = l.dashed {
                m.insert("dashed".into(), json!(d));
            }
            if let Some(h) = l.hidden {
                m.insert("hidden".into(), json!(h));
            }
            (k.clone(), Value::Object(m))
        })
        .collect();
    if !lines.is_empty() {
        o.insert("lines".into(), Value::Object(lines));
    }
    if let Some(x) = &st.levels {
        o.insert("levels".into(), json!(x));
    }
    if let Some(x) = st.show_levels {
        o.insert("showLevels".into(), json!(x));
    }
    if let Some(x) = st.level_fill {
        o.insert("levelFill".into(), json!(x));
    }
}

/// A moving average on the price chart (Models.swift `MovingAverage`).
#[derive(Clone, Debug, PartialEq)]
pub struct MovingAverage {
    pub id: String,
    pub kind: MaKind,
    pub length: usize,
    pub color: String,
    pub source: Option<PriceSource>,
    pub offset: Option<i64>,
    pub width: Option<f64>,
    pub dashed: Option<bool>,
}

impl MovingAverage {
    pub fn from_json(v: &Value) -> Option<MovingAverage> {
        Some(MovingAverage {
            id: v.get("id").and_then(Value::as_str).unwrap_or_default().to_string(),
            kind: MaKind::from_name(v.get("kind")?.as_str()?)?,
            length: v.get("length")?.as_u64()? as usize,
            color: v.get("colorHex")?.as_str()?.to_string(),
            source: v.get("source").and_then(Value::as_str).and_then(PriceSource::from_name),
            offset: v.get("offset").and_then(Value::as_i64),
            width: v.get("width").and_then(Value::as_f64),
            dashed: v.get("dashed").and_then(Value::as_bool),
        })
    }

    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("id".into(), json!(self.id));
        o.insert("kind".into(), json!(self.kind.name()));
        o.insert("length".into(), json!(self.length));
        o.insert("colorHex".into(), json!(self.color));
        if let Some(s) = self.source {
            o.insert("source".into(), json!(s.name()));
        }
        if let Some(x) = self.offset {
            o.insert("offset".into(), json!(x));
        }
        if let Some(x) = self.width {
            o.insert("width".into(), json!(x));
        }
        if let Some(x) = self.dashed {
            o.insert("dashed".into(), json!(x));
        }
        Value::Object(o)
    }

    /// The shipped set (Defaults.swift), with ids made by `id(i)`.
    pub fn defaults(id: impl Fn(usize) -> String) -> Vec<MovingAverage> {
        crate::session::defaults::MOVING_AVERAGES
            .iter()
            .enumerate()
            .map(|(i, (k, n, c))| MovingAverage { id: id(i), kind: *k, length: *n, color: c.to_string(), source: None, offset: None, width: None, dashed: None })
            .collect()
    }

    pub fn label(&self) -> String {
        format!("{} {}", self.kind.name(), self.length)
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;

    fn rec(v: Value) -> StudyRecord {
        StudyRecord::from_json(&v).unwrap()
    }

    #[test]
    fn titles_as_the_legend() {
        assert_eq!(rec(json!({"id": "a", "kind": "RSI", "params": [10.0]})).title(), "RSI 10");
        assert_eq!(rec(json!({"id": "a", "kind": "Bollinger Bands", "params": [20.0, 2.5]})).title(), "BB 20 2.5");
        assert_eq!(rec(json!({"id": "a", "kind": "Volume Profile (Visible Range)", "params": [24.0]})).title(), "VPVR 24");
        assert_eq!(rec(json!({"id": "a", "kind": "VWAP", "params": []})).title(), "VWAP");
        let mut v = rec(json!({"id": "a", "kind": "VWAP", "params": []}));
        v.study.vwap = Some(crate::vwap::VwapOptions { anchor: Some("3M".into()), bands: vec![], fill: true });
        assert_eq!(v.title(), "VWAP Q");
        v.study.vwap = Some(crate::vwap::VwapOptions { anchor: Some("nope".into()), bands: vec![], fill: true });
        assert_eq!(v.title(), "VWAP Y");
    }
}
