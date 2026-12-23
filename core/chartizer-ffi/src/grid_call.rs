//! `cz_call` functions for the grid's draggable dividers (Grid.swift: ChartGridView, GridDivider). Shares travel as
//! a GridSnapshot's `outer` and `inner`; a divider as `{"group": g, "index": k}` (group -1: between rows or columns).
//!
//! `{"fn":"gridCustom","rows","cols"}` → `{"preset"}`: the person's own rows and columns (null: too many charts);
//! `{"fn":"gridDivider","preset","w","h","gap","outer","inner","x","y","slop"?}` → `{"divider","vertical"}` or null;
//! `{"fn":"gridDividers",…}` → every line between the charts, `[{"divider","vertical","frame": [x, y, w, h]}]`;
//! `{"fn":"gridDrag",…,"divider","delta"}` and `{"fn":"gridEven","preset","outer","inner","divider"}` → `{"outer","inner"}`.

use chartizer_core::layouts::{GridDivider, GridPreset, GridShares};
use serde_json::{json, Value};

fn shares(p: &GridPreset, v: &Value) -> GridShares {
    GridShares::from_json(p, v)
}

fn out(s: &GridShares) -> Value {
    json!({"outer": s.outer, "inner": s.inner})
}

fn divider(v: &Value) -> Option<GridDivider> {
    let g = v["group"].as_i64()?;
    let k = v["index"].as_u64()? as usize;
    Some(if g < 0 { GridDivider::Outer(k) } else { GridDivider::Inner(g as usize, k) })
}

fn divider_json(d: GridDivider) -> Value {
    match d {
        GridDivider::Outer(k) => json!({"group": -1, "index": k}),
        GridDivider::Inner(g, k) => json!({"group": g, "index": k}),
    }
}

pub fn call(v: &Value) -> Value {
    let p = GridPreset::from_json(&v["preset"]).unwrap_or_else(GridPreset::single);
    let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
    let s = shares(&p, v);
    match v["fn"].as_str().unwrap_or("") {
        "gridCustom" => json!({"preset": GridPreset::custom_fitting(f("rows") as usize, f("cols") as usize).map(|p| p.to_json())}),
        "gridDividers" => json!(p.dividers(f("w"), f("h"), f("gap"), &s).into_iter()
            .map(|(d, r)| json!({"divider": divider_json(d), "vertical": p.divider_is_vertical(d), "frame": r})).collect::<Vec<_>>()),
        "gridDivider" => {
            let slop = v["slop"].as_f64().unwrap_or(5.0);
            match p.divider_at(f("w"), f("h"), f("gap"), &s, f("x"), f("y"), slop) {
                Some(d) => json!({"divider": divider_json(d), "vertical": p.divider_is_vertical(d)}),
                None => Value::Null,
            }
        }
        "gridDrag" => match divider(&v["divider"]) {
            Some(d) => out(&p.drag_divider(&s, d, f("delta"), f("w"), f("h"), f("gap"))),
            None => out(&s),
        },
        "gridEven" => {
            let mut s = s;
            if let Some(d) = divider(&v["divider"]) {
                s.even_out(&p, d);
            }
            out(&s)
        }
        other => json!({"error": format!("unknown fn {other}")}),
    }
}
