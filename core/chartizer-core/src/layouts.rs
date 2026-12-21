//! Chart grids and saved layouts (Grid.swift, Layouts.swift): grid presets and cell frames, what the charts of a
//! grid follow from each other, and layouts.json edits in the Swift app's shapes.

use serde_json::{json, Value};

/// Cells per row, top to bottom; or per column, left to right, when `columns` is on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GridPreset {
    pub groups: Vec<usize>,
    pub columns: bool,
}

pub const MAX_CELLS: usize = 32;

impl GridPreset {
    pub fn single() -> GridPreset {
        GridPreset { groups: vec![1], columns: false }
    }

    pub fn new(groups: &[usize], columns: bool) -> GridPreset {
        GridPreset { groups: groups.to_vec(), columns }
    }

    pub fn custom(rows: usize, cols: usize) -> GridPreset {
        GridPreset { groups: vec![cols.max(1); rows.max(1)], columns: false }
    }

    pub fn count(&self) -> usize {
        self.groups.iter().sum()
    }

    /// "2 × 2", "1 / 2", "1 | 3".
    pub fn name(&self) -> String {
        let mut set = self.groups.clone();
        set.dedup();
        if self.groups.len() > 1 && set.len() == 1 && !self.columns {
            return format!("{} × {}", self.groups.len(), self.groups[0]);
        }
        self.groups.iter().map(|g| g.to_string()).collect::<Vec<_>>().join(if self.columns { " | " } else { " / " })
    }

    /// The presets offered, by number of charts (GridPreset.presets).
    pub fn presets() -> Vec<(usize, Vec<GridPreset>)> {
        let p = GridPreset::new;
        vec![
            (1, vec![GridPreset::single()]),
            (2, vec![p(&[2], false), p(&[1, 1], false)]),
            (3, vec![p(&[3], false), p(&[1, 1, 1], false), p(&[1, 2], false), p(&[2, 1], false), p(&[1, 2], true), p(&[2, 1], true)]),
            (4, vec![p(&[2, 2], false), p(&[4], false), p(&[1, 1, 1, 1], false), p(&[1, 3], false), p(&[3, 1], false), p(&[1, 3], true)]),
            (6, vec![p(&[3, 3], false), p(&[2, 2, 2], false)]),
            (8, vec![p(&[4, 4], false), p(&[2, 2, 2, 2], false)]),
            (9, vec![p(&[3, 3, 3], false)]),
            (12, vec![p(&[4, 4, 4], false), p(&[3, 3, 3, 3], false)]),
            (16, vec![p(&[4, 4, 4, 4], false)]),
        ]
    }

    /// From "2x2" / "3x3" (a debug hook) or a preset's name.
    pub fn parse(s: &str) -> Option<GridPreset> {
        let t = s.trim().to_lowercase().replace(' ', "");
        if let Some((r, c)) = t.split_once(['x', '×']) {
            let (r, c) = (r.parse::<usize>().ok()?, c.parse::<usize>().ok()?);
            if r * c >= 1 && r * c <= MAX_CELLS {
                return Some(GridPreset::custom(r, c));
            }
        }
        GridPreset::presets().into_iter().flat_map(|(_, v)| v).find(|p| p.name().replace(' ', "") == t)
    }

    pub fn to_json(&self) -> Value {
        json!({"groups": self.groups, "columns": self.columns})
    }

    pub fn from_json(v: &Value) -> Option<GridPreset> {
        let groups: Vec<usize> = v["groups"].as_array()?.iter().filter_map(|g| g.as_u64().map(|g| g as usize)).filter(|g| *g > 0).collect();
        if groups.is_empty() || groups.iter().sum::<usize>() > MAX_CELLS {
            return None;
        }
        Some(GridPreset { groups, columns: v["columns"].as_bool().unwrap_or(false) })
    }

    /// Each cell's frame (x, y, width, height) in a `w` × `h` area with `gap` between cells. `outer`: each row's
    /// (or column's) share; `inner`: each cell's share within its row. Missing or mismatched shares are even.
    pub fn frames(&self, w: f64, h: f64, gap: f64, outer: &[f64], inner: &[Vec<f64>]) -> Vec<(f64, f64, f64, f64)> {
        let n = self.groups.len();
        let shares = |given: Option<&[f64]>, k: usize| -> Vec<f64> {
            match given {
                Some(g) if g.len() == k && g.iter().all(|x| *x > 0.0) => {
                    let s: f64 = g.iter().sum();
                    g.iter().map(|x| x / s).collect()
                }
                _ => vec![1.0 / k as f64; k],
            }
        };
        let o = shares(Some(outer), n);
        let (major, minor) = if self.columns { (w, h) } else { (h, w) };
        let mut out = vec![];
        let mut at = 0.0;
        for (gi, &k) in self.groups.iter().enumerate() {
            let len = (major - gap * (n as f64 - 1.0)) * o[gi];
            let ii = shares(inner.get(gi).map(|v| v.as_slice()), k);
            let mut at2 = 0.0;
            for share in ii {
                let len2 = (minor - gap * (k as f64 - 1.0)) * share;
                out.push(if self.columns { (at, at2, len, len2) } else { (at2, at, len2, len) });
                at2 += len2 + gap;
            }
            at += len + gap;
        }
        out
    }
}

/// Each row's (or column's) share of the grid and each cell's share within its row (ChartWindowState.outer /
/// inner): what dragging the dividers changes, saved with the grid as `outer` and `inner`.
#[derive(Clone, Debug, PartialEq)]
pub struct GridShares {
    pub outer: Vec<f64>,
    pub inner: Vec<Vec<f64>>,
}

/// A line between charts: `Outer(k)` before row (or column) k, `Inner(g, k)` before cell k of row g.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridDivider {
    Outer(usize),
    Inner(usize, usize),
}

/// The smallest share either side of a divider keeps (Grid.swift: 8%).
pub const MIN_SHARE: f64 = 0.08;

fn even_vec(n: usize) -> Vec<f64> {
    vec![1.0 / n.max(1) as f64; n.max(1)]
}

/// Shares that fit `n` items and sum to 1; even when missing or mismatched (ChartGridView.normalized).
pub fn normalized(v: &[f64], n: usize) -> Vec<f64> {
    if v.len() != n || n == 0 || !v.iter().all(|x| *x > 0.0 && x.is_finite()) {
        return even_vec(n);
    }
    let s: f64 = v.iter().sum();
    v.iter().map(|x| x / s).collect()
}

/// Moves the divider before item `k` by `d` (a share of the whole), keeping both sides at least 8% (ChartGridView.moved).
pub fn moved(v: &[f64], k: usize, d: f64) -> Vec<f64> {
    let mut v = v.to_vec();
    if k == 0 || k >= v.len() {
        return v;
    }
    let dd = d.max(MIN_SHARE - v[k - 1]).min(v[k] - MIN_SHARE);
    v[k - 1] += dd;
    v[k] -= dd;
    v
}

impl GridShares {
    /// Every row and cell the same size (ChartWindowState.equalShares).
    pub fn even(p: &GridPreset) -> GridShares {
        GridShares { outer: even_vec(p.groups.len()), inner: p.groups.iter().map(|k| even_vec(*k)).collect() }
    }

    /// These shares made to fit the preset (mismatched parts even), each part summing to 1.
    pub fn fit(&self, p: &GridPreset) -> GridShares {
        GridShares {
            outer: normalized(&self.outer, p.groups.len()),
            inner: p.groups.iter().enumerate().map(|(g, k)| normalized(self.inner.get(g).map(|v| v.as_slice()).unwrap_or(&[]), *k)).collect(),
        }
    }

    pub fn is_even(&self, p: &GridPreset) -> bool {
        let e = GridShares::even(p);
        let f = self.fit(p);
        let close = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9);
        close(&f.outer, &e.outer) && f.inner.iter().zip(&e.inner).all(|(a, b)| close(a, b))
    }

    /// `outer` and `inner` of a GridSnapshot (fitted to its preset).
    pub fn from_json(p: &GridPreset, v: &Value) -> GridShares {
        let nums = |a: &Value| -> Vec<f64> { a.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default() };
        let inner = v["inner"].as_array().map(|a| a.iter().map(nums).collect()).unwrap_or_default();
        GridShares { outer: nums(&v["outer"]), inner }.fit(p)
    }

    /// Writes `outer` and `inner` into a GridSnapshot object.
    pub fn write(&self, snapshot: &mut Value) {
        snapshot["outer"] = json!(self.outer);
        snapshot["inner"] = json!(self.inner);
    }

    /// From "0.7,0.3;0.4,0.6;1" (a debug hook): the outer shares, then each row's (or column's) cell shares. Parts
    /// left out stay even.
    pub fn parse(p: &GridPreset, s: &str) -> Option<GridShares> {
        let parts: Vec<Vec<f64>> = s.split(';').map(|g| g.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect()).collect();
        if parts.iter().all(|v| v.is_empty()) {
            return None;
        }
        let mut sh = GridShares { outer: parts[0].clone(), inner: parts[1..].to_vec() };
        sh = sh.fit(p);
        Some(sh)
    }

    /// Back to even shares for the set a divider belongs to (double-click on it).
    pub fn even_out(&mut self, p: &GridPreset, d: GridDivider) {
        *self = self.fit(p);
        match d {
            GridDivider::Outer(_) => self.outer = even_vec(p.groups.len()),
            GridDivider::Inner(g, _) => {
                if let (Some(v), Some(k)) = (self.inner.get_mut(g), p.groups.get(g)) {
                    *v = even_vec(*k);
                }
            }
        }
    }
}

impl GridPreset {
    /// True when a divider runs top to bottom (the pointer drags it sideways).
    pub fn divider_is_vertical(&self, d: GridDivider) -> bool {
        match d {
            GridDivider::Outer(_) => self.columns,
            GridDivider::Inner(..) => !self.columns,
        }
    }

    /// The divider under a point of a `w` × `h` grid, within `slop` of the line through the middle of the gap.
    pub fn divider_at(&self, w: f64, h: f64, gap: f64, s: &GridShares, x: f64, y: f64, slop: f64) -> Option<GridDivider> {
        if self.count() <= 1 {
            return None;
        }
        let s = s.fit(self);
        let frames = self.frames(w, h, gap, &s.outer, &s.inner);
        let (major, minor) = if self.columns { (x, y) } else { (y, x) };
        let pick = |f: &(f64, f64, f64, f64)| if self.columns { (f.0, f.2, f.1, f.3) } else { (f.1, f.3, f.0, f.2) };
        let mut at = 0;
        for (g, &k) in self.groups.iter().enumerate() {
            let (m0, mlen, _, _) = pick(&frames[at]);
            if g > 0 && (major - (m0 - gap / 2.0)).abs() <= slop {
                return Some(GridDivider::Outer(g));
            }
            if major >= m0 && major < m0 + mlen {
                for j in 1..k {
                    let (_, _, n0, _) = pick(&frames[at + j]);
                    if (minor - (n0 - gap / 2.0)).abs() <= slop {
                        return Some(GridDivider::Inner(g, j));
                    }
                }
            }
            at += k;
        }
        None
    }

    /// Moves a divider by `delta` points along its axis (Store.setShares with ChartGridView.moved).
    pub fn drag_divider(&self, s: &GridShares, d: GridDivider, delta: f64, w: f64, h: f64, gap: f64) -> GridShares {
        let mut s = s.fit(self);
        let (major, minor) = if self.columns { (w, h) } else { (h, w) };
        match d {
            GridDivider::Outer(k) => {
                let len = (major - gap * (self.groups.len() as f64 - 1.0)).max(1.0);
                s.outer = moved(&s.outer, k, delta / len);
            }
            GridDivider::Inner(g, k) => {
                if let Some(&n) = self.groups.get(g) {
                    let len = (minor - gap * (n as f64 - 1.0)).max(1.0);
                    s.inner[g] = moved(&s.inner[g], k, delta / len);
                }
            }
        }
        s
    }
}

/// What the charts of one grid follow from each other (Defaults.gridSync).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSync {
    pub symbol: bool,
    pub interval: bool,
    pub crosshair: bool,
    pub time: bool,
}

impl Default for GridSync {
    fn default() -> Self {
        GridSync { symbol: false, interval: false, crosshair: true, time: false }
    }
}

impl GridSync {
    pub fn to_json(&self) -> Value {
        json!({"symbol": self.symbol, "interval": self.interval, "crosshair": self.crosshair, "time": self.time})
    }

    pub fn from_json(v: &Value) -> GridSync {
        let d = GridSync::default();
        let b = |k: &str, d: bool| v[k].as_bool().unwrap_or(d);
        GridSync { symbol: b("symbol", d.symbol), interval: b("interval", d.interval), crosshair: b("crosshair", d.crosshair), time: b("time", d.time) }
    }
}

/// The built-in "Default" layout's id (ChartLayout.defaultID).
pub const DEFAULT_LAYOUT_ID: &str = "00000000-0000-0000-0000-000000000001";

/// layouts.json: `{"layouts": […], "current": id, "includeSymbol": bool}` (LayoutFile.Contents).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutFile {
    pub layouts: Vec<Value>,
    pub current: Option<String>,
    pub include_symbol: bool,
}

impl LayoutFile {
    pub fn parse(text: &str) -> LayoutFile {
        let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        LayoutFile {
            layouts: v["layouts"].as_array().cloned().unwrap_or_default().into_iter().filter(|l| l["id"].is_string() && l["name"].is_string()).collect(),
            current: v["current"].as_str().map(str::to_string),
            include_symbol: v["includeSymbol"].as_bool().unwrap_or(false),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut o = json!({"layouts": self.layouts, "includeSymbol": self.include_symbol});
        if let Some(c) = &self.current {
            o["current"] = json!(c);
        }
        o
    }

    pub fn current_id(&self) -> String {
        self.current.clone().filter(|c| c == DEFAULT_LAYOUT_ID || self.layouts.iter().any(|l| l["id"] == c.as_str())).unwrap_or(DEFAULT_LAYOUT_ID.into())
    }

    /// The names for the menu: Default first, then the saved ones, each with its id.
    pub fn menu(&self) -> Value {
        let mut v = vec![json!({"id": DEFAULT_LAYOUT_ID, "name": "Default", "builtIn": true})];
        v.extend(self.layouts.iter().map(|l| json!({"id": l["id"], "name": l["name"], "charts": l["grid"]["cells"].as_array().map(|c| c.len()).unwrap_or(1)})));
        let cur = v.iter().find(|l| l["id"] == self.current_id()).and_then(|l| l["name"].as_str()).unwrap_or("");
        json!({"copyName": copy_name(&self.current_id(), cur), "current": self.current_id(), "includeSymbol": self.include_symbol, "layouts": v})
    }

    pub fn get(&self, id: &str) -> Option<&Value> {
        self.layouts.iter().find(|l| l["id"] == id)
    }

    /// One edit: `{"op":"saveAs","layout":{…}}` (with its id and name), `{"op":"save","id","layout"}` (keeps id and
    /// name), `{"op":"rename","id","name"}`, `{"op":"delete","id"}`, `{"op":"select","id"}`, `{"op":"includeSymbol","on"}`.
    /// False when nothing changed.
    pub fn apply(&mut self, op: &Value) -> bool {
        let id = op["id"].as_str().unwrap_or("");
        match op["op"].as_str().unwrap_or("") {
            "saveAs" => {
                let l = op["layout"].clone();
                let Some(lid) = l["id"].as_str().map(str::to_string) else { return false };
                if l["name"].as_str().map(str::trim).unwrap_or("").is_empty() {
                    return false;
                }
                self.layouts.push(l);
                self.current = Some(lid);
                true
            }
            "save" => {
                let Some(i) = self.layouts.iter().position(|l| l["id"] == id) else { return false };
                let mut l = op["layout"].clone();
                l["id"] = self.layouts[i]["id"].clone();
                l["name"] = self.layouts[i]["name"].clone();
                let changed = self.layouts[i] != l;
                self.layouts[i] = l;
                changed
            }
            "rename" => {
                let name = op["name"].as_str().unwrap_or("").trim().to_string();
                match self.layouts.iter_mut().find(|l| l["id"] == id) {
                    Some(l) if !name.is_empty() && l["name"] != name.as_str() => {
                        l["name"] = json!(name);
                        true
                    }
                    _ => false,
                }
            }
            "delete" => {
                let n = self.layouts.len();
                self.layouts.retain(|l| l["id"] != id);
                if self.current.as_deref() == Some(id) {
                    self.current = Some(DEFAULT_LAYOUT_ID.into());
                }
                self.layouts.len() != n
            }
            "select" => {
                if id != DEFAULT_LAYOUT_ID && self.get(id).is_none() || self.current.as_deref() == Some(id) {
                    return false;
                }
                self.current = Some(id.to_string());
                true
            }
            "includeSymbol" => {
                let on = op["on"].as_bool().unwrap_or(false);
                let changed = on != self.include_symbol;
                self.include_symbol = on;
                changed
            }
            _ => false,
        }
    }
}

/// The same chart setup, ignoring id and name and the ids inside (ChartLayout.sameSetup), for the "modified" dot.
pub fn same_setup(a: &Value, b: &Value) -> bool {
    fn strip(v: &Value) -> Value {
        let mut v = v.clone();
        if let Some(o) = v.as_object_mut() {
            o.remove("id");
            o.remove("name");
            o.remove("grid");
            for k in ["studies", "movingAverages"] {
                if let Some(a) = o.get_mut(k).and_then(Value::as_array_mut) {
                    for x in a {
                        if let Some(x) = x.as_object_mut() {
                            x.remove("id");
                        }
                    }
                }
            }
            if o.get("layers").map(|l| l.as_array().map(|a| a.is_empty()).unwrap_or(true)).unwrap_or(false) {
                o.remove("layers");
            }
            // The volume on: as saved without the key.
            if o.get("volume").is_some_and(|v| v.as_bool() != Some(false)) {
                o.remove("volume");
            }
        }
        v
    }
    let (mut x, y) = (strip(a), strip(b));
    // A layout without a symbol matches any symbol.
    for k in ["symbol", "compares"] {
        if y.get(k).is_none() {
            if let Some(o) = x.as_object_mut() {
                o.remove(k);
            }
        }
    }
    let mut y2 = y;
    for k in ["symbol", "compares"] {
        if x.get(k).is_none() {
            if let Some(o) = y2.as_object_mut() {
                o.remove(k);
            }
        }
    }
    x == y2
}

// MARK: - The Swift app's grid math and layouts.json, exactly (Grid.swift ChartGridView / ChartWindowState, Layouts.swift)

/// ChartGridView.normalized: `v` scaled to sum to 1 when it has `n` shares all above 0, else even shares.
pub fn swift_normalized(v: &[f64], n: usize) -> Vec<f64> {
    if v.len() != n || !v.iter().all(|x| *x > 0.0) {
        return vec![1.0 / n as f64; n];
    }
    let s = v.iter().fold(0.0, |a, x| a + x);
    v.iter().map(|x| x / s).collect()
}

/// ChartGridView.moved: the divider before item `k` moved by `d`, both sides kept at 8% or more. Unchanged for a `k`
/// that has no divider.
pub fn swift_moved(v: &[f64], k: usize, d: f64) -> Vec<f64> {
    let mut v = v.to_vec();
    if k == 0 || k >= v.len() {
        return v;
    }
    let dd = crate::ta::min2(crate::ta::max2(d, MIN_SHARE - v[k - 1]), v[k] - MIN_SHARE);
    v[k - 1] += dd;
    v[k] -= dd;
    v
}

/// ChartWindowState.equalShares.
pub fn swift_equal_shares(groups: &[usize]) -> (Vec<f64>, Vec<Vec<f64>>) {
    (vec![1.0 / groups.len() as f64; groups.len()], groups.iter().map(|k| vec![1.0 / *k as f64; *k]).collect())
}

/// The name Save As starts with: the current layout's copy, nothing for the built-in Default.
pub fn copy_name(id: &str, name: &str) -> String {
    if id == DEFAULT_LAYOUT_ID || name.is_empty() { String::new() } else { format!("{name} Copy") }
}

/// layouts.json's text (LayoutFile.save: `{"current", "includeSymbol", "layouts"}`, Swift's encoder, sorted keys).
pub fn swift_layouts_text(contents: &Value) -> String {
    crate::swift_json::encoder(contents, true)
}

/// Store's layout edits on `layouts` (saved layouts, Swift's shape) and the current id, as Layouts.swift does them:
/// `saveAs` (`layout`, with its new id and name: appended and made current), `save` (`layout`: replaces the current
/// saved layout, keeping its id and name), `rename` (`id`, `name`), `delete` (`id`: the current one falls back to
/// Default), `select` (`id`). Returns whether anything was done.
pub fn swift_layouts_apply(layouts: &mut Vec<Value>, current: &mut String, op: &Value) -> bool {
    let id = op["id"].as_str().unwrap_or("").to_ascii_uppercase();
    match op["op"].as_str().unwrap_or("") {
        "saveAs" => {
            let l = op["layout"].clone();
            let Some(lid) = l["id"].as_str().map(str::to_string) else { return false };
            layouts.push(l);
            *current = lid;
            true
        }
        "save" => {
            let Some(i) = layouts.iter().position(|l| l["id"].as_str() == Some(current.as_str())) else { return false };
            let mut l = op["layout"].clone();
            l["id"] = layouts[i]["id"].clone();
            l["name"] = layouts[i]["name"].clone();
            layouts[i] = l;
            true
        }
        "rename" => match layouts.iter_mut().find(|l| l["id"].as_str() == Some(id.as_str())) {
            Some(l) => {
                l["name"] = op["name"].clone();
                true
            }
            None => false,
        },
        "delete" => {
            layouts.retain(|l| l["id"].as_str() != Some(id.as_str()));
            if *current == id {
                *current = DEFAULT_LAYOUT_ID.to_string();
            }
            true
        }
        "select" => {
            *current = id;
            true
        }
        _ => false,
    }
}

/// ChartLayout.sameSetup (`a` against `b`, both in Swift's shape): the same chart setup, ignoring ids, names and the
/// grid; hidden series as a set; no layers equal to none; `a` without a symbol (or compares) matches any.
pub fn swift_same_setup(a: &Value, b: &Value) -> bool {
    let sans_ids = |v: &Value| -> Value {
        Value::Array(
            v.as_array()
                .map(|x| {
                    x.iter()
                        .map(|e| {
                            let mut e = e.clone();
                            if let Some(o) = e.as_object_mut() {
                                o.remove("id");
                            }
                            e
                        })
                        .collect()
                })
                .unwrap_or_default(),
        )
    };
    let set = |v: &Value| -> std::collections::BTreeSet<String> {
        v.as_array().map(|x| x.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default()
    };
    let layers = |v: &Value| if v.is_null() { json!([]) } else { v.clone() };
    let opt = |k: &str| a.get(k).is_none_or(Value::is_null) || a[k] == b[k];
    // The volume is on unless saved as off (layouts from before it could be removed have no key).
    let volume = |v: &Value| v["volume"].as_bool().unwrap_or(true);
    a["interval"] == b["interval"]
        && a["chartStyle"] == b["chartStyle"]
        && sans_ids(&a["studies"]) == sans_ids(&b["studies"])
        && sans_ids(&a["movingAverages"]) == sans_ids(&b["movingAverages"])
        && set(&a["hidden"]) == set(&b["hidden"])
        && volume(a) == volume(b)
        && ["logScale", "percentScale", "inverted", "autoScale", "extendedHours"].iter().all(|k| a[*k] == b[*k])
        && layers(&a["layers"]) == layers(&b["layers"])
        && opt("symbol")
        && opt("compares")
}
