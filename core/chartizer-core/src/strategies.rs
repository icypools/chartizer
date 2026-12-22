//! Saved option strategies: strategies.json (Options.swift `StrategiesFile`, Store.saveStrategy / deleteStrategy) in the
//! Swift app's shape, so the file syncs between every platform: a JSON array of strategies as Swift's `JSONEncoder`
//! writes them (`.prettyPrinted`, `.sortedKeys`, `.iso8601` dates, upper-case UUIDs):
//! `[{"created","id","legs":[{"expiry","id","iv","kind","price","quantity","strike"}],"model","multiplier","name","rate",
//! "symbol","view"?:{"hi","lo","pnlHi"?,"pnlLo"?},"yield"}]`.

use crate::options::{LegKind, OptionLeg, OptionModel, OptionStrategy, PayoffView};
use crate::swift_json;
use crate::watchlist::swift_uuid;
use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct SavedLeg {
    pub id: String,
    /// "C", "P" or "U" (the underlying).
    pub kind: String,
    pub quantity: i64,
    pub strike: f64,
    /// Unix seconds (whole: the file keeps seconds).
    pub expiry: i64,
    pub price: f64,
    pub iv: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedStrategy {
    pub id: String,
    pub view: Option<PayoffView>,
    pub name: String,
    pub symbol: String,
    pub legs: Vec<SavedLeg>,
    pub multiplier: f64,
    /// "bsm" or "black76".
    pub model: String,
    pub rate: f64,
    pub yield_: f64,
    pub created: i64,
}

/// A date as Swift's `.iso8601` strategy reads it (internet date-time, "Z" or an offset; fractional seconds are read
/// and dropped, as the file keeps whole seconds).
pub fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b.get(10) != Some(&b'T') {
        return None;
    }
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp())
}

/// Swift's `.iso8601` output: UTC, whole seconds.
pub fn iso(t: i64) -> String {
    DateTime::<Utc>::from_timestamp(t, 0).map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string()).unwrap_or_default()
}

/// A `Double` as `JSONDecoder` reads it (any JSON number).
fn dbl(o: &Map<String, Value>, k: &str) -> Option<f64> {
    o.get(k)?.as_f64()
}

/// An `Int` as `JSONDecoder` reads it (a whole number, also written with a fraction or exponent).
fn int(o: &Map<String, Value>, k: &str) -> Option<i64> {
    let v = o.get(k)?;
    v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9.2e18).map(|f| f as i64))
}

fn string(o: &Map<String, Value>, k: &str) -> Option<String> {
    o.get(k)?.as_str().map(String::from)
}

fn opt_dbl(o: &Map<String, Value>, k: &str) -> Option<Option<f64>> {
    match o.get(k) {
        None | Some(Value::Null) => Some(None),
        Some(v) => v.as_f64().map(Some),
    }
}

impl SavedLeg {
    fn from_json(v: &Value) -> Option<SavedLeg> {
        let o = v.as_object()?;
        let kind = string(o, "kind").filter(|k| matches!(k.as_str(), "C" | "P" | "U"))?;
        Some(SavedLeg {
            id: swift_uuid(o.get("id")?.as_str()?)?,
            kind,
            quantity: int(o, "quantity")?,
            strike: dbl(o, "strike")?,
            expiry: parse_iso(o.get("expiry")?.as_str()?)?,
            price: dbl(o, "price")?,
            iv: dbl(o, "iv")?,
        })
    }

    fn to_value(&self) -> Value {
        json!({"expiry": iso(self.expiry), "id": self.id, "iv": self.iv, "kind": self.kind, "price": self.price,
               "quantity": self.quantity, "strike": self.strike})
    }
}

impl SavedStrategy {
    /// One strategy as Swift's decoder reads it: every key required but `view`; None when Swift would fail.
    pub fn from_json(v: &Value) -> Option<SavedStrategy> {
        let o = v.as_object()?;
        let view = match o.get("view") {
            None | Some(Value::Null) => None,
            Some(w) => {
                let w = w.as_object()?;
                Some(PayoffView { lo: dbl(w, "lo")?, hi: dbl(w, "hi")?, pnl_lo: opt_dbl(w, "pnlLo")?, pnl_hi: opt_dbl(w, "pnlHi")? })
            }
        };
        Some(SavedStrategy {
            id: swift_uuid(o.get("id")?.as_str()?)?,
            view,
            name: string(o, "name")?,
            symbol: string(o, "symbol")?,
            legs: o.get("legs")?.as_array()?.iter().map(SavedLeg::from_json).collect::<Option<Vec<_>>>()?,
            multiplier: dbl(o, "multiplier")?,
            model: string(o, "model").filter(|m| m == "bsm" || m == "black76")?,
            rate: dbl(o, "rate")?,
            yield_: dbl(o, "yield")?,
            created: parse_iso(o.get("created")?.as_str()?)?,
        })
    }

    pub fn to_value(&self) -> Value {
        let mut m = json!({"created": iso(self.created), "id": self.id, "legs": self.legs.iter().map(SavedLeg::to_value).collect::<Vec<_>>(),
            "model": self.model, "multiplier": self.multiplier, "name": self.name, "rate": self.rate, "symbol": self.symbol, "yield": self.yield_});
        if let Some(w) = &self.view {
            let mut v = json!({"hi": w.hi, "lo": w.lo});
            if let Some(x) = w.pnl_hi {
                v["pnlHi"] = json!(x);
            }
            if let Some(x) = w.pnl_lo {
                v["pnlLo"] = json!(x);
            }
            m["view"] = v;
        }
        m
    }
}

/// strategies.json as `StrategiesFile.load` reads it: None (no strategies) when Swift's decoder would fail.
pub fn parse(text: &str) -> Option<Vec<SavedStrategy>> {
    let v: Value = serde_json::from_str(text).ok()?;
    v.as_array()?.iter().map(SavedStrategy::from_json).collect()
}

/// The Saved menu: each strategy's name and its line, "Iron Condor · SPY · Jan 16" (the first leg to expire).
pub fn menu_json(text: &str) -> Value {
    let list = parse(text).unwrap_or_default();
    Value::Array(list.iter().map(|s| {
        let first = s.legs.iter().filter(|l| l.kind != "U").map(|l| l.expiry).min();
        let day = first.map(|t| format!(" · {}", crate::option_chain::label(t as f64))).unwrap_or_default();
        serde_json::json!({"name": s.name, "id": s.id, "label": format!("{} · {}{day}", s.name, crate::symbols::display(&s.symbol))})
    }).collect())
}

/// strategies.json's text, as the Swift app wrote it.
pub fn to_text(list: &[SavedStrategy]) -> String {
    swift_json::encoder(&Value::Array(list.iter().map(SavedStrategy::to_value).collect()), true)
}

pub fn model_name(m: OptionModel) -> &'static str {
    if m == OptionModel::Black76 { "black76" } else { "bsm" }
}

/// A strategy as the file keeps it, without an id yet (`save_as` gives it one); `new_id` names its legs.
pub fn from_strategy(s: &OptionStrategy, now: f64, new_id: impl Fn() -> String) -> SavedStrategy {
    SavedStrategy {
        id: String::new(),
        view: s.view,
        name: s.name.clone(),
        symbol: s.symbol.clone(),
        legs: s.legs.iter().map(|l| SavedLeg { id: new_id().to_uppercase(), kind: l.kind.code().into(), quantity: l.quantity, strike: l.strike, expiry: l.expiry as i64, price: l.price, iv: l.iv }).collect(),
        multiplier: s.multiplier,
        model: model_name(s.model).into(),
        rate: s.rate,
        yield_: s.yield_,
        created: now as i64,
    }
}

pub fn to_strategy(s: &SavedStrategy) -> OptionStrategy {
    OptionStrategy {
        name: s.name.clone(),
        symbol: s.symbol.clone(),
        legs: s.legs.iter().filter_map(|l| Some(OptionLeg { kind: LegKind::from_code(&l.kind)?, quantity: l.quantity, strike: l.strike, expiry: l.expiry as f64, price: l.price, iv: l.iv })).collect(),
        multiplier: s.multiplier,
        model: if s.model == "black76" { OptionModel::Black76 } else { OptionModel::Bsm },
        rate: s.rate,
        yield_: s.yield_,
        view: s.view,
    }
}

/// Store.saveStrategy: saved under `name` (replacing the one with that name and symbol, keeping its id; else added
/// with `new_id`). Returns the strategy as saved.
pub fn save_as(list: &mut Vec<SavedStrategy>, mut s: SavedStrategy, name: &str, created: i64, new_id: &str) -> SavedStrategy {
    s.name = name.to_string();
    s.created = created;
    match list.iter().position(|x| x.name == name && x.symbol == s.symbol) {
        Some(i) => {
            s.id = list[i].id.clone();
            list[i] = s.clone();
        }
        None => {
            s.id = new_id.to_uppercase();
            list.push(s.clone());
        }
    }
    s
}

/// Store.deleteStrategy.
pub fn delete(list: &mut Vec<SavedStrategy>, id: &str) {
    let id = id.to_uppercase();
    list.retain(|x| x.id != id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let t = r#"[{"created":"2024-01-02T03:04:05+01:00","id":"11111111-2222-4333-8444-555555555555","legs":[{"expiry":"2024-03-15T20:00:00Z","id":"aaaaaaaa-2222-4333-8444-555555555555","iv":0.25,"kind":"C","price":4.5,"quantity":-1,"strike":450}],"model":"bsm","multiplier":100,"name":"Short Call","rate":0.045,"symbol":"SPY","yield":0,"extra":1}]"#;
        let l = parse(t).unwrap();
        assert_eq!(l[0].created, 1704161045);
        let out = to_text(&l);
        assert!(out.contains("\"created\" : \"2024-01-02T02:04:05Z\""));
        assert!(out.contains("\"strike\" : 450\n"));
        assert!(!out.contains("extra"));
        assert!(parse(r#"[{"id":"x"}]"#).is_none());
        assert_eq!(parse(&t.replace("05+01:00", "05.5Z")).unwrap()[0].created, 1704164645);
    }
}
