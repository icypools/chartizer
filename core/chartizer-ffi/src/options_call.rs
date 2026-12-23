//! The Options window's calls (`chartizer_core::options_desk` has the state and the rules): one desk per window
//! ("desk", an id the app picks; "" where there is only one), which AI control's builder commands work on too.
//!
//! - `optionsDo` {"desk", "op", …, "have"?}: a step of the person's (`OptionsDesk::act`) and the whole view after it.
//!   Never waits for the network: "load": true in the answer asks for `optionsLoad`.
//! - `optionsLoad` {"desk"}: loads what the desk is missing (blocks); draw `optionsDo` without an op after it. On the
//!   Apple apps the broker routing comes along as in every data call.
//! - `optionsWords` {"phone"} → {"words", "presets"}: what never changes.
//! - `optionsState` {"desk", "set"?} → the strategy as an undo step keeps it; "set" puts one back.

use chartizer_core::option_chain::{OptionChain, OptionVenue};
use chartizer_core::options_desk::{Loaded, OptionsDesk, Want};
use chartizer_core::options_view as ov;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// The desks of one kind of window, by the window's key (made empty when it is new).
pub(crate) struct Desks<T>(Mutex<BTreeMap<String, T>>);

impl<T: Default> Desks<T> {
    pub(crate) const fn new() -> Self {
        Desks(Mutex::new(BTreeMap::new()))
    }
    /// Work on a desk. Never load inside: the windows wait for this lock.
    pub(crate) fn with<R>(&self, id: &str, f: impl FnOnce(&mut T) -> R) -> R {
        f(self.0.lock().unwrap_or_else(|e| e.into_inner()).entry(id.to_string()).or_default())
    }
    fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

static DESKS: Desks<OptionsDesk> = Desks::new();

pub(crate) use chartizer_core::unix_now as now;

pub(crate) fn with_desk<T>(id: &str, f: impl FnOnce(&mut OptionsDesk) -> T) -> T {
    DESKS.with(id, f)
}

pub(crate) fn clear() {
    DESKS.clear();
}

pub(crate) fn load_chain(sym: &str, expiry: Option<f64>, demo: bool) -> Result<OptionChain, String> {
    if sym.is_empty() {
        return Err("No symbol".into());
    }
    let c = if demo { ov::demo(sym, expiry, now()) } else { chartizer_data::options(sym, expiry).map_err(|e| e.to_string())? };
    if c.underlying > 0.0 { Ok(c) } else { Err(format!("No price for {sym}")) }
}

/// A future has no free chain: its last daily close, priced with Black-76 from the volatility of its last 30 closes.
pub(crate) fn load_future(sym: &str, demo: bool) -> Option<Result<Loaded, String>> {
    (!demo && matches!(chartizer_data::option_venue(sym), OptionVenue::Futures(_)))
        .then(|| chartizer_data::futures_options_base(sym).map(|(s, spot, iv)| Loaded::Future(s, spot, iv)))
}

fn fetch(w: &Want) -> Result<Loaded, String> {
    if let Some(f) = load_future(&w.symbol, w.demo) {
        return f;
    }
    if w.reload && !w.demo {
        chartizer_data::forget_options(&w.symbol);
    }
    let c = load_chain(&w.symbol, w.expiry, w.demo)?;
    let later = w.preset.as_deref().and_then(chartizer_core::presets::named).and_then(|p| ov::later_expiry(p, &c));
    let next = later.and_then(|e| load_chain(&w.symbol, Some(e), w.demo).ok());
    Ok(Loaded::Chain(Box::new(c), next.map(Box::new)))
}

/// Loads what the desk is missing; what is asked for meanwhile too.
pub(crate) fn load_desk(id: &str) {
    for _ in 0..8 {
        let Some(w) = with_desk(id, |d| d.wants()) else { return };
        let r = fetch(&w);
        with_desk(id, |d| d.took(&w, r, now()));
    }
}

pub(crate) fn dispatch(f: &str, v: &Value) -> Option<Value> {
    let id = v["desk"].as_str().unwrap_or("");
    Some(match f {
        "optionsDo" => {
            let (was, extra, is) = with_desk(id, |d| (d.snapshot(), d.act(v, now(), chartizer_core::watchlist::new_id), d.snapshot()));
            let mut out = with_desk(id, |d| d.view(v["have"].as_str(), now()));
            // The strategy as it was, when this changed it: a step to undo.
            if !matches!(v["op"].as_str(), Some("open" | "close") | None) && OptionsDesk::edited(&was, &is) {
                out["was"] = was;
            } else {
                crate::control::builder_moved(id, &was, &is);
            }
            for (k, x) in extra {
                out[k] = x;
            }
            out
        }
        "optionsLoad" => {
            let r = crate::swift_data::route_setup(v);
            let was = with_desk(id, |d| d.snapshot());
            load_desk(id);
            crate::control::builder_moved(id, &was, &with_desk(id, |d| d.snapshot()));
            crate::swift_data::route_reply(json!({}), r)
        }
        "optionsWords" => json!({"words": ov::words(v["phone"] == true, 100.0), "presets": ov::presets_json()}),
        "optionsState" => with_desk(id, |d| {
            if let Some(set) = v.get("set") {
                d.restore(set);
            }
            d.snapshot()
        }),
        _ => return None,
    })
}
