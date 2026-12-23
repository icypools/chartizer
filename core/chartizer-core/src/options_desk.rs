//! The Options window's state: the symbol and its chain, the strategy being built, the date and volatility it is
//! valued at, the payoff chart's zoom, and what is still to load. Every app's window sends what the person did
//! (`act`) and draws the answer (`view`); AI control's builder commands work on the same desk. Loading the chain
//! (`wants`, `took`, `failed`) is the caller's: this file never touches the network.

use crate::option_chain::{self as oc, OptionChain};
use crate::options::{LegKind, OptionLeg, OptionModel, OptionStrategy, PayoffView, StrategyAnalysis};
use crate::options_view::{self as ov, ChainOptions, DEFAULT_IV};
use crate::strategies as sf;
use crate::words::w;
use serde_json::{json, Map, Value};

pub const MIN_STRIKES: i64 = 3;
pub const MAX_STRIKES: i64 = 60;
/// A chain older than this is asked for again when the window opens.
const FRESH: f64 = 60.0;
/// The IV change's slider: ±50 %, in whole percent.
pub const IV_LIMIT: f64 = 0.5;
/// A wheel's notch, sideways, in points (as on the main chart).
const NOTCH: f64 = 40.0;
/// What the Columns picker's reset puts back.
const PREF_KEYS: [&str; 6] =
    ["options.columns", "options.columns.phone", "options.strikes", "options.allStrikes", "options.twoSided", "options.strategyWidth"];

/// How the window looks: its payoff chart's size, its theme, and the chain settings (prefs.json's options.* keys).
#[derive(Clone, Debug)]
struct Look {
    w: f64,
    h: f64,
    /// The room the chain table has.
    table: f64,
    dark: bool,
    phone: bool,
    prefs: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Zone {
    Plot,
    PriceAxis,
    PnlAxis,
}

/// Two fingers on the payoff chart: the ranges shown when they came down, where between them, and how far apart.
#[derive(Clone, Debug)]
struct Pinch {
    view: PayoffView,
    x: f64,
    spread: f64,
}

/// A drag on the payoff chart: where it began and the ranges shown then.
#[derive(Clone, Debug)]
struct Drag {
    x: f64,
    y: f64,
    zone: Zone,
    view: PayoffView,
    pnl: (f64, f64),
    moved: bool,
}

#[derive(Clone, Debug)]
pub struct OptionsDesk {
    pub strategy: OptionStrategy,
    pub chain: Option<OptionChain>,
    pub spot: f64,
    /// The date the strategy is valued at, in days from now.
    pub days_forward: f64,
    pub iv_shift: f64,
    /// The volatility a leg starts from when the chain has none for it: the chain's at the money, a future's realized
    /// volatility, else 30%.
    pub default_iv: f64,
    /// The saved strategy this one is (strategies.json's id): zooming its payoff is saved with it.
    pub saved: Option<String>,
    /// Zooms of saved strategies not written yet (id, zoom).
    zooms: Vec<(String, Option<PayoffView>)>,
    /// The expiry asked for (None: the one about a month out).
    expiry: Option<f64>,
    preset: Option<String>,
    reload: bool,
    loaded_at: Option<f64>,
    error: Option<String>,
    /// A future: no chain, the model prices the legs.
    future: bool,
    /// Counts what was asked for, so an answer to an older question is dropped.
    asked: u64,
    /// A made-up chain (demo builds and tests).
    pub demo: bool,
    greeks: bool,
    hover: Option<f64>,
    drag: Option<Drag>,
    pinch: Option<Pinch>,
    look: Look,
    menu: Value,
}

/// What to load for the desk: the chain of `symbol` for `expiry` and, when a preset waits for it, a later one's.
#[derive(Clone, Debug)]
pub struct Want {
    pub symbol: String,
    pub expiry: Option<f64>,
    pub reload: bool,
    pub preset: Option<String>,
    pub demo: bool,
    asked: u64,
}

/// What a load brought: a chain (and a later expiry's for a preset), or a future's pricing settings, last price and
/// volatility.
pub enum Loaded {
    Chain(Box<OptionChain>, Option<Box<OptionChain>>),
    Future(OptionStrategy, f64, f64),
}

impl Default for OptionsDesk {
    fn default() -> Self {
        OptionsDesk::new("")
    }
}

impl OptionsDesk {
    pub fn new(symbol: &str) -> OptionsDesk {
        OptionsDesk {
            strategy: OptionStrategy::new(symbol),
            chain: None,
            spot: 0.0,
            days_forward: 0.0,
            iv_shift: 0.0,
            default_iv: DEFAULT_IV,
            saved: None,
            zooms: vec![],
            expiry: None,
            preset: None,
            reload: false,
            loaded_at: None,
            error: None,
            future: false,
            asked: 0,
            demo: false,
            greeks: false,
            hover: None,
            drag: None,
            pinch: None,
            look: Look { w: 400.0, h: 250.0, table: 0.0, dark: false, phone: false, prefs: Map::new() },
            menu: json!([]),
        }
    }

    /// A desk on a loaded chain or a future's settings.
    pub fn on(symbol: &str, l: Loaded, now: f64) -> OptionsDesk {
        let mut d = OptionsDesk::new(symbol);
        d.apply(l, now);
        d
    }

    /// Takes over from `old` what belongs to the window rather than to the strategy (an agent built another one).
    pub fn in_place_of(mut self, old: Option<OptionsDesk>) -> OptionsDesk {
        if let Some(o) = old {
            self.asked = o.asked + 1;
            (self.look, self.menu, self.zooms, self.demo, self.greeks) = (o.look, o.menu, o.zooms, o.demo, o.greeks);
        }
        self
    }

    fn pricing(&self, now: f64) -> ov::Desk<'_> {
        let mut base = self.strategy.clone();
        base.legs.clear();
        base.view = None;
        ov::Desk { chain: self.chain.as_ref(), base, spot: self.spot, default_iv: self.default_iv, now }
    }

    // MARK: - Loading

    fn ask(&mut self) {
        self.asked += 1;
        self.loaded_at = None;
        self.error = None;
    }

    fn set_symbol(&mut self, symbol: &str) {
        let d = OptionsDesk::new(symbol).in_place_of(Some(std::mem::take(self)));
        *self = d;
    }

    /// What is still to load, None when the window shows all that was asked for.
    pub fn wants(&self) -> Option<Want> {
        let need = !self.strategy.symbol.is_empty() && (self.reload || self.loaded_at.is_none() || (self.preset.is_some() && self.error.is_none()));
        need.then(|| Want { symbol: self.strategy.symbol.clone(), expiry: self.expiry, reload: self.reload, preset: self.preset.clone(), demo: self.demo, asked: self.asked })
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// A load's answer; false (and nothing changed) when something else was asked for meanwhile.
    pub fn took(&mut self, w: &Want, r: Result<Loaded, String>, now: f64) -> bool {
        if w.asked != self.asked {
            return false;
        }
        self.reload = false;
        match r {
            Ok(l) => self.apply(l, now),
            Err(e) => {
                self.chain = None;
                self.preset = None;
                self.error = Some(e);
            }
        }
        self.loaded_at = Some(now);
        true
    }

    fn apply(&mut self, l: Loaded, now: f64) {
        let (base, next) = match l {
            Loaded::Chain(c, next) => {
                self.spot = c.underlying;
                self.default_iv = c.atm_iv().unwrap_or(self.default_iv);
                self.expiry = Some(c.expiry);
                let base = ov::strategy_for(&c);
                self.chain = Some(*c);
                self.future = false;
                (base, next)
            }
            Loaded::Future(base, spot, iv) => {
                (self.spot, self.default_iv, self.chain, self.future) = (spot, iv, None, true);
                (base, None)
            }
        };
        let s = &mut self.strategy;
        (s.model, s.multiplier, s.rate, s.yield_) = (base.model, base.multiplier, base.rate, base.yield_);
        self.loaded_at = Some(now);
        self.error = None;
        if let Some(p) = self.preset.take() {
            self.build(&p, 1, next.as_deref(), now);
        }
    }

    /// The strategy becomes preset `name` around the money; false for an unknown one.
    pub fn build(&mut self, name: &str, width: i64, next: Option<&OptionChain>, now: f64) -> bool {
        let Some(p) = crate::presets::named(name) else { return false };
        let d = self.pricing(now);
        let mut s = OptionStrategy { name: p.name.to_string(), ..d.base.clone() };
        s.legs = ov::preset_legs(p, &s, d.chain, next, d.spot, d.default_iv, width.max(1), now);
        self.strategy = s;
        self.saved = None;
        true
    }

    /// The expiry of the first leg to expire.
    fn show_first_expiry(&mut self) {
        if let Some(e) = self.strategy.first_expiry() {
            self.expiry = Some(e);
        }
    }

    // MARK: - The person's steps

    /// `{"op", …}`; without an op only what the window looks like changes. Sizes and settings come along whenever they
    /// changed: `w`, `h` (the payoff chart's), `tableWidth`, `dark`, `phone`, `prefs` (prefs.json, its text or as an object),
    /// `strategies` (strategies.json's text). The answer is what the app saves or shows besides the view: `prefs` (keys to
    /// set, null to remove), `strategies` (the file's new text), `chartSymbol`, `failed` (why nothing happened).
    ///
    /// - `open` {symbol, demo?, preset?, builder?}: the window opened (`builder`: on the strategy an agent built, whatever
    ///   the chart shows). Another symbol than the desk's starts a new strategy. `close`: writes a saved strategy's zoom.
    /// - `symbol` {symbol}, `expiry` {t}, `reload`, `preset` {name}
    /// - the legs' edits (options_view.rs `edit`): quote, add, bump, strike, expiryOf, price, iv, remove, clear
    /// - `days` {v}, `ivShift` {v: percent}
    /// - `pointer`: the mouse, a trackpad or fingers on the payoff chart, in windows/pointer.rs' words: {phase: move | leave |
    ///   down | up | cancel | double | wheel {dx, dy, precise} | pinch {fingers, or magnification at x} | pinchEnd, x, y, touch?}
    /// - `strikes` {d}, `allStrikes` {on}, `twoSided` {on}, `greeks` {on}, `column` {key, on}, `resetChain`
    /// - `save` {name}, `load` {id}, `delete` {id}
    pub fn act(&mut self, v: &Value, now: f64, new_id: impl Fn() -> String) -> Map<String, Value> {
        self.set_look(v);
        let mut out = Map::new();
        let num = |k: &str| v[k].as_f64().filter(|x| x.is_finite());
        let on = v["on"].as_bool();
        let text = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
        match v["op"].as_str().unwrap_or("") {
            "open" => {
                self.demo = v["demo"] == true;
                let sym = text("symbol");
                if !(v["builder"] == true && !self.strategy.symbol.is_empty()) && !self.strategy.symbol.eq_ignore_ascii_case(&sym) {
                    self.set_symbol(&sym);
                } else if !self.strategy.symbol.eq_ignore_ascii_case(&sym) {
                    out.insert("chartSymbol".into(), json!(self.strategy.symbol));
                }
                if self.loaded_at.is_some_and(|t| now - t > FRESH) || self.error.is_some() {
                    self.ask();
                }
                (self.hover, self.drag, self.pinch) = (None, None, None);
                if let Some(p) = v["preset"].as_str() {
                    self.want_preset(p, now);
                }
            }
            "symbol" => {
                let sym = text("symbol");
                if !sym.is_empty() && !self.strategy.symbol.eq_ignore_ascii_case(&sym) {
                    self.set_symbol(&sym);
                }
            }
            "expiry" => {
                if let Some(t) = num("t").filter(|t| self.expiry != Some(*t)) {
                    self.expiry = Some(t);
                    self.ask();
                }
            }
            "reload" => {
                self.ask();
                self.reload = true;
            }
            "preset" => self.want_preset(&text("name"), now),
            "quote" | "add" | "bump" | "strike" | "expiryOf" | "price" | "iv" | "remove" | "clear" => {
                let mut e = v.clone();
                if e["op"] == "expiryOf" {
                    e["op"] = json!("expiry");
                }
                let mut s = self.strategy.clone();
                ov::edit(&mut s, &e, &self.pricing(now));
                if s.legs.is_empty() {
                    s.view = None;
                    s.name = OptionStrategy::new("").name;
                    self.saved = None;
                }
                self.strategy = s;
            }
            "days" => self.days_forward = num("v").unwrap_or(self.days_forward).round().max(0.0),
            "ivShift" => self.iv_shift = (num("v").unwrap_or(0.0).round() / 100.0).clamp(-IV_LIMIT, IV_LIMIT),
            "pointer" => self.pointer(v, now),
            "strikes" => {
                let n = (self.strikes() + num("d").unwrap_or(0.0) as i64).clamp(MIN_STRIKES, MAX_STRIKES);
                self.set_pref(&mut out, "options.strikes", json!(n));
            }
            "allStrikes" => self.set_pref(&mut out, "options.allStrikes", json!(on == Some(true))),
            "twoSided" => self.set_pref(&mut out, "options.twoSided", json!(on == Some(true))),
            "greeks" => self.greeks = on == Some(true),
            "column" => {
                let key = text("key");
                let cur = self.saved_columns();
                let next: Vec<&str> = ov::COLUMNS.iter().map(|c| c.0).filter(|k| if *k == key { on == Some(true) } else { cur.iter().any(|x| x == k) }).collect();
                // At least one stays.
                if !next.is_empty() {
                    self.set_pref(&mut out, self.columns_key(), json!(next));
                }
            }
            "resetChain" => {
                let other = if self.look.phone { "options.columns" } else { "options.columns.phone" };
                for k in PREF_KEYS.iter().filter(|k| **k != other) {
                    self.set_pref(&mut out, k, Value::Null);
                }
            }
            "save" => {
                let name = text("name");
                if name.is_empty() || self.strategy.legs.is_empty() {
                    out.insert("failed".into(), json!(if name.is_empty() { "Give the strategy a name first." } else { "No strategy: add legs first." }));
                } else {
                    let mut list = self.file(v);
                    let s = sf::save_as(&mut list, sf::from_strategy(&self.strategy, now, &new_id), &name, now as i64, &new_id());
                    (self.strategy.name, self.saved) = (s.name, Some(s.id));
                    self.put_file(&mut out, &list);
                }
            }
            "load" => {
                let list = self.file(v);
                let id = text("id");
                if let Some(s) = list.iter().find(|s| s.id.eq_ignore_ascii_case(&id)) {
                    let other = !self.strategy.symbol.eq_ignore_ascii_case(&s.symbol);
                    self.show_saved(s);
                    if other {
                        out.insert("chartSymbol".into(), json!(s.symbol));
                    }
                }
            }
            "delete" => {
                let mut list = self.file(v);
                let id = text("id");
                sf::delete(&mut list, &id);
                if self.saved.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(&id)) {
                    self.saved = None;
                }
                self.put_file(&mut out, &list);
            }
            "close" => (self.hover, self.drag, self.pinch) = (None, None, None),
            _ => {}
        }
        // Zooms of saved strategies are written when the file is at hand anyway.
        if v["strategies"].is_string() && !self.zooms.is_empty() && !out.contains_key("strategies") {
            let list = self.file(v);
            self.put_file(&mut out, &list);
        }
        out
    }

    /// A saved strategy in the window, on its first leg's expiry, valued today at the volatility it has.
    pub fn show_saved(&mut self, s: &sf::SavedStrategy) {
        if self.strategy.symbol.eq_ignore_ascii_case(&s.symbol) {
            self.ask();
        } else {
            self.set_symbol(&s.symbol);
        }
        self.preset = None;
        self.strategy = sf::to_strategy(s);
        self.saved = Some(s.id.clone());
        (self.days_forward, self.iv_shift) = (0.0, 0.0);
        self.show_first_expiry();
    }

    fn want_preset(&mut self, name: &str, now: f64) {
        let Some(p) = crate::presets::named(name) else { return };
        self.days_forward = 0.0;
        // A calendar or diagonal needs a later expiry's chain too.
        let ready = self.loaded_at.is_some() && self.error.is_none();
        if ready && self.chain.as_ref().and_then(|c| ov::later_expiry(p, c)).is_none() {
            self.build(p.name, 1, None, now);
        } else {
            self.preset = Some(p.name.to_string());
            if self.error.is_some() { self.ask() } else { self.asked += 1 }
        }
    }

    fn set_look(&mut self, v: &Value) {
        let l = &mut self.look;
        for (k, x) in [("w", &mut l.w), ("h", &mut l.h), ("tableWidth", &mut l.table)] {
            if let Some(n) = v[k].as_f64().filter(|n| *n > 1.0) {
                *x = n;
            }
        }
        l.dark = v["dark"].as_bool().unwrap_or(l.dark);
        l.phone = v["phone"].as_bool().unwrap_or(l.phone);
        match &v["prefs"] {
            Value::Object(m) => l.prefs = m.clone(),
            Value::String(t) => l.prefs = crate::prefs::parse_file(t).unwrap_or_default(),
            _ => {}
        }
        l.prefs.retain(|k, _| k.starts_with("options."));
        if let Some(t) = v["strategies"].as_str() {
            self.menu = sf::menu_json(t);
        }
    }

    // MARK: - The chain's settings

    fn columns_key(&self) -> &'static str {
        if self.look.phone { "options.columns.phone" } else { "options.columns" }
    }

    fn set_pref(&mut self, out: &mut Map<String, Value>, key: &str, v: Value) {
        if v.is_null() {
            self.look.prefs.remove(key);
        } else {
            self.look.prefs.insert(key.into(), v.clone());
        }
        out.entry("prefs").or_insert_with(|| json!({}))[key] = v;
    }

    /// A chain setting: the person's, else the shipped one.
    fn pref(&self, key: &str) -> Value {
        crate::prefs::read(&self.look.prefs, key)
    }

    /// The columns picked for this device, without the greeks a phone may be showing instead.
    fn saved_columns(&self) -> Vec<String> {
        let known = |v: Value| crate::texts(&v).into_iter().filter(|k| ov::COLUMNS.iter().any(|c| c.0 == *k)).collect::<Vec<_>>();
        let picked = known(self.pref(self.columns_key()));
        if picked.is_empty() { known(crate::prefs::default_of(self.columns_key())) } else { picked }
    }

    fn strikes(&self) -> i64 {
        self.pref("options.strikes").as_i64().unwrap_or(MIN_STRIKES).clamp(MIN_STRIKES, MAX_STRIKES)
    }

    fn chain_options(&self) -> ChainOptions {
        ChainOptions {
            columns: if self.look.phone && self.greeks { ov::DEFAULT_COLUMNS_PHONE_GREEKS.iter().map(|s| s.to_string()).collect() } else { self.saved_columns() },
            strikes: self.strikes() as usize,
            all_strikes: self.pref("options.allStrikes") == true,
            two_sided_only: self.pref("options.twoSided") == true,
        }
    }

    // MARK: - Saved strategies

    /// strategies.json as the app has it, with the zooms not written yet.
    fn file(&mut self, v: &Value) -> Vec<sf::SavedStrategy> {
        let mut list = sf::parse(v["strategies"].as_str().unwrap_or(""));
        for (id, view) in self.zooms.drain(..) {
            if let Some(s) = list.iter_mut().find(|s| s.id == id) {
                s.view = view;
            }
        }
        list
    }

    fn put_file(&mut self, out: &mut Map<String, Value>, list: &[sf::SavedStrategy]) {
        let t = sf::to_text(list);
        self.menu = sf::menu_json(&t);
        out.insert("strategies".into(), json!(t));
    }

    // MARK: - The payoff chart

    /// The strategy's analysis on the date and volatility chosen; None without legs or a price.
    pub fn analysis(&self, now: f64) -> Option<StrategyAnalysis> {
        if self.strategy.legs.is_empty() || self.spot <= 0.0 {
            return None;
        }
        Some(self.strategy.analyze(self.spot, now + self.days_forward * 86_400.0, self.iv_shift, self.strategy.view.map(|v| (v.lo, v.hi)), 241))
    }

    /// The payoff chart's zoom, kept with the saved strategy too.
    pub fn zoom_to(&mut self, view: Option<PayoffView>) {
        self.strategy.view = view;
        if let Some(id) = self.saved.clone() {
            self.zooms.retain(|z| z.0 != id);
            self.zooms.push((id, view));
        }
    }

    fn pointer(&mut self, v: &Value, now: f64) {
        let r = ov::payoff_rect(self.look.w, self.look.h);
        let n = |k: &str| v[k].as_f64().filter(|x| x.is_finite()).unwrap_or(0.0);
        let (x, y, spot, touch) = (n("x"), n("y"), self.spot, v["touch"] == true);
        let fraction = |x: f64| ((x - r.x) / r.w).clamp(0.0, 1.0);
        match v["phase"].as_str().unwrap_or("move") {
            "leave" if self.drag.is_none() => self.hover = None,
            "double" => self.zoom_to(None),
            "pinchEnd" => self.pinch = None,
            // Without moving it is a click: a finger's shows the line there.
            phase @ ("up" | "cancel") => {
                if let Some(d) = self.drag.take().filter(|d| !d.moved && phase == "up") {
                    self.hover = Some(d.x);
                }
            }
            "down" => self.press(x, y, now),
            "move" if self.pinch.is_some() => {}
            // (The finger that stays after two goes on from where it is.)
            "move" if self.drag.is_none() && touch => self.press(x, y, now),
            "move" => {
                // From where it began, so the curves needn't be worked out for each move.
                let Some(d) = &mut self.drag else {
                    self.hover = Some(x);
                    return;
                };
                let (dx, dy) = (x - d.x, y - d.y);
                d.moved |= dx.hypot(dy) >= crate::viewport::SLOP;
                if d.moved {
                    let to = match d.zone {
                        Zone::Plot => ov::payoff_dragged(&d.view, dx / r.w, dy / r.h, spot),
                        Zone::PriceAxis => ov::payoff_price_axis_dragged(&d.view, dx, spot),
                        Zone::PnlAxis => ov::payoff_pnl_axis_dragged(&d.view, dy, d.pnl.0, d.pnl.1, spot),
                    };
                    self.hover = None;
                    self.zoom_to(Some(to));
                }
            }
            "wheel" => {
                let Some((shown, _)) = self.shown(now) else { return };
                let precise = v["precise"] == true;
                match ov::payoff_scrolled(if precise { n("dx") } else { n("dx") * NOTCH }, n("dy"), precise, fraction(x), r.w, shown.lo, shown.hi) {
                    (Some(dp), _) => self.zoom_to(Some(ov::payoff_panned(&shown, dp, spot))),
                    (None, Some((f, px))) => self.zoom_to(Some(ov::payoff_zoomed(&shown, f, px, spot))),
                    _ => {}
                }
            }
            "pinch" => {
                self.drag = None;
                let two = crate::viewport::fingers(v);
                if self.pinch.is_none() {
                    let Some((view, _)) = self.shown(now) else { return };
                    self.pinch = Some(two.map_or(Pinch { view, x, spread: 1.0 }, |((x, _), spread)| Pinch { view, x, spread }));
                }
                let Some(p) = &self.pinch else { return };
                let m = two.map_or(v["magnification"].as_f64().unwrap_or(1.0), |t| t.1 / p.spread);
                self.zoom_to(Some(ov::payoff_pinched(&p.view, m, fraction(p.x), spot)));
            }
            _ => {}
        }
    }

    /// The ranges the payoff chart shows, and its P&L range.
    fn shown(&self, now: f64) -> Option<(PayoffView, (f64, f64))> {
        let a = self.analysis(now)?;
        let old = self.strategy.view;
        let (lo, hi) = (*a.prices.first()?, *a.prices.last()?);
        Some((PayoffView { lo, hi, pnl_lo: old.and_then(|v| v.pnl_lo), pnl_hi: old.and_then(|v| v.pnl_hi) }, ov::pnl_range(&a, old.as_ref())))
    }

    /// A press on the plot or an axis of the payoff chart.
    fn press(&mut self, x: f64, y: f64, now: f64) {
        let r = ov::payoff_rect(self.look.w, self.look.h);
        let zone = if x < r.x { Zone::PnlAxis } else if y > r.max_y() { Zone::PriceAxis } else { Zone::Plot };
        self.drag = self.shown(now).map(|(view, pnl)| Drag { x, y, zone, view, pnl, moved: false });
    }

    // MARK: - What the window shows

    /// Everything the window draws. "chain" comes along unless `have` is its key ("table"): a hover or a slider doesn't
    /// send the table again. "load": something is still to load (then ask for the loading call).
    pub fn view(&self, have: Option<&str>, now: f64) -> Value {
        let s = &self.strategy;
        let o = self.chain_options();
        let l = &self.look;
        let title = format!("{} {}", crate::symbols::display(&s.symbol), w("options"));
        let held: Vec<String> = s.legs.iter().map(|l| format!("{}{}{}", l.kind.code(), l.strike, l.expiry)).collect();
        let key = self.chain.as_ref().map(|c| {
            let day = oc::day(now);
            format!("{}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{day}|{}", c.symbol, c.as_of, c.expiry, self.expiry.unwrap_or(0.0), o.strikes, o.all_strikes, o.two_sided_only, o.columns, held, l.dark)
        });
        let mut strategy = ov::strategy_view(s, &self.pricing(now), &o);
        strategy["addLeg"] = ov::add_legs(s.multiplier);
        let payoff = (self.spot > 0.0 && !s.legs.is_empty()).then(|| {
            let last = s.first_expiry().map(|e| oc::dte(e, now).max(0) as f64).unwrap_or(0.0);
            let date = now + self.days_forward.min(last) * 86_400.0;
            let (mut stats, ops) = ov::payoff(s, self.spot, now, date, self.iv_shift, l.w, l.h, l.dark, self.hover);
            stats["ops"] = json!(crate::session::ops_json(&ops));
            stats["zoomed"] = json!(s.view.is_some().then(|| w(if l.phone { "options.zoomedHintPhone" } else { "options.zoomedHint" })));
            stats
        });
        let columns = self.saved_columns();
        let mut out = json!({
            "symbol": s.symbol, "title": title, "load": self.wants().is_some(),
            "subtitle": match &self.chain {
                Some(c) => ov::subtitle(c, l.phone),
                None if self.spot > 0.0 => crate::format::fmt(self.spot),
                None => String::new(),
            },
            // Why there is no table: the load's error, or a future's.
            "note": match (&self.chain, &self.error) {
                (Some(_), _) => Value::Null,
                (None, Some(e)) => json!(e),
                (None, None) if self.future => json!(w("options.noChain")),
                _ => Value::Null,
            },
            "table": key,
            "settings": {
                "strikesText": ov::strikes_text(o.strikes), "allStrikes": o.all_strikes, "allStrikesText": w(if l.phone { "options.allStrikesPhone" } else { "options.allStrikes" }), "twoSided": o.two_sided_only, "greeks": self.greeks,
                "canFewer": !o.all_strikes && o.strikes as i64 > MIN_STRIKES, "canMore": !o.all_strikes && (o.strikes as i64) < MAX_STRIKES,
                "columns": ov::COLUMNS.iter().map(|(k, t)| {
                    let on = columns.iter().any(|c| c == k);
                    json!({"key": k, "title": t, "on": on, "enabled": !on || columns.len() > 1})
                }).collect::<Vec<_>>(),
            },
            // How much the table's columns shrink or grow to fit the room it has.
            "fit": self.chain.as_ref().map(|c| ov::fit_scale(&ov::table_columns(c, &o.columns), l.table, l.phone)),
            // "empty": what to do while there are no legs (with legs but no price there is no payoff). The tab's label counts them.
            // "save": the name to ask for (null: nothing to save), then the step `op` with it.
            "save": (!s.legs.is_empty()).then(|| json!({"op": "save", "title": w("options.saveTitle"), "message": w("options.saveNote"), "name": s.name, "placeholder": w("name")})),
            "strategy": strategy, "payoff": payoff, "empty": s.legs.is_empty().then(|| w(if l.phone { "options.emptyPhone" } else { "options.empty" })), "saved": self.menu,
            "strategyTab": if s.legs.is_empty() { w("options.strategy").to_string() } else { format!("{} ({})", w("options.strategy"), s.legs.len()) },
        });
        if let Some(c) = self.chain.as_ref().filter(|_| have.is_none() || have != key.as_deref()) {
            out["chain"] = ov::chain(c, &o, Some(s), l.dark, l.phone, self.expiry, now);
        }
        out
    }

    // MARK: - For the undo history and AI control

    /// The desk's strategy as an undo step keeps it; null before any symbol.
    pub fn snapshot(&self) -> Value {
        if self.strategy.symbol.is_empty() {
            return Value::Null;
        }
        json!({"strategy": strategy_value(&self.strategy), "id": self.saved,
            "spot": self.spot, "daysForward": self.days_forward, "ivShift": self.iv_shift, "defaultIV": self.default_iv})
    }

    /// Whether two snapshots differ in the strategy itself: the payoff's zoom and the prices are no edits.
    pub fn edited(a: &Value, b: &Value) -> bool {
        let bare = |v: &Value| {
            let mut v = v.clone();
            v.as_object_mut().map(|o| (o.remove("spot"), o.remove("defaultIV")));
            v.get_mut("strategy").and_then(Value::as_object_mut).map(|s| s.remove("view"));
            v
        };
        a != b && bare(a) != bare(b)
    }

    /// Puts a snapshot back (its symbol's chain is loaded again if it is another). One from before any symbol leaves the
    /// one there is, without legs.
    pub fn restore(&mut self, v: &Value) {
        let mut s = strategy_from_value(&v["strategy"]);
        if s.symbol.is_empty() {
            // (Its contract terms came with the chain and stay.)
            let name = std::mem::take(&mut s.name);
            s = OptionStrategy { name, legs: vec![], view: None, ..self.strategy.clone() };
        }
        if s.symbol.is_empty() {
            return;
        }
        if !self.strategy.symbol.eq_ignore_ascii_case(&s.symbol) {
            self.set_symbol(&s.symbol);
        }
        if self.spot <= 0.0 {
            self.spot = v["spot"].as_f64().unwrap_or(0.0);
            self.default_iv = v["defaultIV"].as_f64().unwrap_or(DEFAULT_IV);
        }
        self.preset = None;
        self.strategy = s;
        self.saved = v["id"].as_str().map(String::from);
        self.days_forward = v["daysForward"].as_f64().unwrap_or(0.0);
        self.iv_shift = v["ivShift"].as_f64().unwrap_or(0.0);
        if self.chain.is_none() {
            self.show_first_expiry();
        }
    }
}

fn strategy_value(s: &OptionStrategy) -> Value {
    json!({"name": s.name, "symbol": s.symbol, "multiplier": s.multiplier, "model": sf::model_name(s.model), "rate": s.rate, "yield": s.yield_,
        "view": s.view.map(|v| json!({"lo": v.lo, "hi": v.hi, "pnlLo": v.pnl_lo, "pnlHi": v.pnl_hi})),
        "legs": s.legs.iter().map(|l| json!({"kind": l.kind.code(), "quantity": l.quantity, "strike": l.strike, "expiry": l.expiry, "price": l.price, "iv": l.iv})).collect::<Vec<_>>()})
}

fn strategy_from_value(v: &Value) -> OptionStrategy {
    let mut s = OptionStrategy::new(v["symbol"].as_str().unwrap_or(""));
    s.name = v["name"].as_str().unwrap_or("Strategy").to_string();
    s.multiplier = v["multiplier"].as_f64().unwrap_or(100.0);
    s.model = if v["model"] == "black76" { OptionModel::Black76 } else { OptionModel::Bsm };
    s.rate = v["rate"].as_f64().unwrap_or(s.rate);
    s.yield_ = v["yield"].as_f64().unwrap_or(0.0);
    s.view = v["view"]["lo"].as_f64().zip(v["view"]["hi"].as_f64()).map(|(lo, hi)| PayoffView { lo, hi, pnl_lo: v["view"]["pnlLo"].as_f64(), pnl_hi: v["view"]["pnlHi"].as_f64() });
    s.legs = v["legs"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|l| {
                    Some(OptionLeg { kind: LegKind::from_code(l["kind"].as_str()?)?, quantity: l["quantity"].as_i64()?, strike: l["strike"].as_f64()?, expiry: l["expiry"].as_f64()?, price: l["price"].as_f64()?, iv: l["iv"].as_f64()? })
                })
                .collect()
        })
        .unwrap_or_default();
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_from_before_the_symbol_keeps_its_terms() {
        let mut d = OptionsDesk::new("BTC");
        d.strategy.multiplier = 1.0;
        d.strategy.name = "Mine".into();
        d.restore(&Value::Null);
        assert_eq!((d.strategy.symbol.as_str(), d.strategy.multiplier, d.strategy.name.as_str()), ("BTC", 1.0, "Strategy"));
    }
}
