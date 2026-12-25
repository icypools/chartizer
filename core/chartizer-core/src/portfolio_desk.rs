//! The Portfolios window's state and rules on every platform: the portfolio being edited (its numbers as typed), new
//! ones from a watchlist or a sector basket, saving, duplicating, deleting, and what charting one does. The app sends
//! what was done (`act`), saves the file the answer names, draws `view`, and runs what `work` gives in the background
//! when the answer says "load" (chartizer-ffi: `portfolioDo`, `portfolioRun`).

use crate::portfolio::CURRENCIES;
use crate::portfolio::{self, Holding, Portfolio, PortfolioResult};
use crate::portfolios::{self as pfs, PortfoliosFile, SavedHolding, SavedPortfolio};
use crate::watchlist::{self, Watchlist};
use crate::words::{named, w};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// What the data layer knows, for the desk to show and to ask for the rest.
pub trait Known {
    /// The currency a symbol's quotes say it trades in.
    fn currency(&self, symbol: &str) -> Option<String>;
    /// A portfolio's latest daily series, when it is of the portfolio as given.
    fn result(&self, p: &SavedPortfolio) -> Option<PortfolioResult>;
}

/// Something to do in the background.
pub enum Work {
    /// A sector basket's members and weights, then `took_basket`.
    Basket { id: String, demo: bool, turn: u64 },
    /// Quotes for the symbols' currencies, and the portfolios' series.
    Fetch { symbols: Vec<String>, portfolios: Vec<SavedPortfolio> },
}

#[derive(Default)]
pub struct PortfolioDesk {
    file: PortfoliosFile,
    lists: Vec<Watchlist>,
    /// The watchlist shown.
    list: String,
    demo: bool,
    draft: Option<SavedPortfolio>,
    /// The starting value and the weights as typed.
    start_text: String,
    weights: Vec<String>,
    geo: bool,
    net_volume: bool,
    error: String,
    /// Counts up when the form has to be drawn again: not for what is typed or chosen in it.
    form: u64,
    /// Which portfolio is being edited: a basket that comes after another was opened is dropped.
    turn: u64,
    basket: Option<String>,
    running: bool,
    /// The last step was typed: what it needs waits for the end of it.
    pub typing: bool,
    /// Symbols and series already asked for, so one that never comes isn't asked for again.
    asked: HashSet<String>,
}

/// A number as typed: not a number when it can't be read.
fn number(s: &str) -> f64 {
    crate::format::typed_number(s).unwrap_or(f64::NAN)
}

fn typed(v: &Value) -> Option<String> {
    v.as_str().map(String::from).or_else(|| v.as_f64().map(|n| n.to_string()))
}

/// "USD · US Dollar".
fn currency_label(code: &str) -> String {
    CURRENCIES.iter().find(|c| c.0 == code).map_or(code.into(), |c| format!("{code} · {}", c.1))
}

/// A holding's weight as its field shows it: to a hundredth of a percent.
fn weight_text(w: f64) -> String {
    crate::format::printf_g((w * 100.0).round() / 100.0, 12)
}

impl PortfolioDesk {
    fn saved(&self) -> Option<&SavedPortfolio> {
        self.draft.as_ref().and_then(|d| self.file.by_id(&d.id))
    }

    fn dirty(&self) -> bool {
        self.saved() != self.draft.as_ref()
    }

    fn problems(&self) -> Vec<String> {
        self.draft.as_ref().map(|d| self.file.problems(d)).unwrap_or_default()
    }

    /// Opens a portfolio in the editor.
    fn show(&mut self, p: SavedPortfolio) {
        self.start_text = p.start_value.to_string();
        self.weights = p.holdings.iter().map(|h| weight_text(h.holding.weight)).collect();
        self.draft = Some(p);
        (self.geo, self.net_volume) = (false, false);
        self.error.clear();
        self.form += 1;
        self.turn += 1;
        self.basket = None;
        self.running = false;
    }

    fn show_id(&mut self, id: &str) {
        if let Some(p) = self.file.by_id(id).cloned() {
            self.show(p);
        }
    }

    fn show_first(&mut self) {
        match self.file.portfolios.first().cloned() {
            Some(p) => self.show(p),
            None => self.show_new(w("portfolio"), None),
        }
    }

    /// A new portfolio, not saved yet: with these holdings, else the starting SPY and TLT.
    fn show_new(&mut self, name: &str, holdings: Option<Vec<(String, f64)>>) {
        let mut p = SavedPortfolio::new(watchlist::new_id(), &self.file.new_name(name), pfs::now());
        if let Some(hs) = holdings {
            p.holdings = SavedHolding::long(hs);
        }
        self.show(p);
    }

    /// Saves what is being edited; false (with the reason) when it couldn't be charted.
    fn save(&mut self) -> bool {
        if let Some(p) = self.problems().into_iter().next() {
            self.error = p;
            return false;
        }
        let Some(mut d) = self.draft.clone() else { return false };
        d.normalize();
        d.name = d.name.trim().to_string();
        match self.file.portfolios.iter_mut().find(|p| p.id == d.id) {
            Some(p) => *p = d.clone(),
            None => self.file.portfolios.push(d.clone()),
        }
        let (geo, nv) = (self.geo, self.net_volume);
        self.show(d);
        (self.geo, self.net_volume) = (geo, nv);
        true
    }

    /// One step: `op` and what it needs, with the files as they are: "file" (portfolios.json's text) and
    /// "lists" (watchlists.json's). The answer: "file" (its new text, to save), "chart" (what to chart:
    /// `Session::chart_portfolio`), "listEdit" (a watchlist edit to make), "confirm" {title, message, button, op} (the
    /// question before that step).
    ///
    /// Ops: `open` {symbol?, compares?, netVolume?, demo?, new?} (`new`: a new one, "editing" in the answer: a phone shows
    /// the editor; else the chart's portfolio, else the first, else a new one),
    /// `edit` {id}, `new`, `newFrom` {id: a watchlist's}, `newBasket` {id}, `duplicate` {id?}, `delete` {id?}, `save`,
    /// `revert`, `set` {name|start|startValue|base|rebalance|dividends|geo|netVolume}, `addHolding`, `holding` {i,
    /// symbol|weight|short| currency (null: automatic)}, `removeHolding` {i}, `addToList`, `chart` {id?} (a saved one
    /// as it is; without an id the one being edited, saved first), `menu` {item, id?} (an item of a portfolio's menu,
    /// or Delete of the open one), `close`.
    pub fn act(&mut self, v: &Value) -> Map<String, Value> {
        let mut out = Map::new();
        if let Some(t) = v["file"].as_str() {
            self.file = PortfoliosFile::parse(t);
        }
        if !v["lists"].is_null() {
            let f = crate::list_ui::lists_of(v);
            self.list = f.watchlists.get(f.current_index()).map(|l| l.id.clone()).unwrap_or_default();
            self.lists = f.watchlists;
        }
        self.typing = matches!(v["op"].as_str(), Some("set" | "holding"));
        let before = self.file.clone();
        let st = |k: &str| v[k].as_str().unwrap_or("");
        let id = v["id"].as_str().map(String::from).or(self.draft.as_ref().map(|d| d.id.clone())).unwrap_or_default();
        match st("op") {
            "open" => {
                self.demo = v["demo"] == true;
                self.asked.clear();
                match self.file.find(st("symbol")).filter(|_| Portfolio::is_portfolio(st("symbol"))).cloned() {
                    _ if v["new"] == true => {
                        self.show_new(w("portfolio"), None);
                        out.insert("editing".into(), json!(true));
                    }
                    Some(p) => {
                        let (geo, on) = (p.geo_symbol(), p.symbol() == st("symbol").to_uppercase());
                        self.show(p);
                        self.geo = on && v["compares"].as_array().is_some_and(|c| c.iter().any(|c| *c == geo));
                        self.net_volume = on && v["netVolume"] == true;
                    }
                    None => self.show_first(),
                }
            }
            "edit" => self.show_id(&id),
            "new" => self.show_new(w("portfolio"), None),
            "newFrom" => {
                if let Some((name, symbols)) = self.lists.iter().find(|l| l.id == id).map(|l| (l.name.clone(), pfs::equal_holdings(&l.symbols))) {
                    self.show_new(&name, Some(symbols));
                }
            }
            "newBasket" => {
                self.turn += 1;
                self.error.clear();
                self.basket = Some(st("id").into());
                self.running = true;
            }
            "duplicate" => {
                if let Some(c) = self.file.duplicate(&id, watchlist::new_id()) {
                    self.show_id(&c);
                }
            }
            "delete" => {
                self.file.portfolios.retain(|p| p.id != id);
                self.show_first();
            }
            "save" => {
                self.save();
            }
            "revert" => self.show_id(&id),
            "addToList" => {
                if let Some(p) = self.saved() {
                    out.insert("listEdit".into(), json!({"op": "add", "symbol": p.symbol(), "list": self.list}));
                }
            }
            "chart" => {
                if v["id"].is_string() {
                    if let Some(p) = self.file.by_id(&id) {
                        out.insert("chart".into(), json!({"symbol": p.symbol()}));
                    }
                } else if self.problems().is_empty() && (!self.dirty() || self.save()) {
                    if let Some(p) = &self.draft {
                        out.insert("chart".into(), json!({"symbol": p.symbol(), "geo": p.geo_symbol(), "compare": self.geo, "netVolume": self.net_volume}));
                    }
                }
            }
            // The question names the open one: the portfolio whose menu it is, first.
            "menu" if st("item") == "delete" => {
                if self.draft.as_ref().is_none_or(|d| d.id != id) {
                    self.show_id(&id);
                }
                let name = self.saved().map_or("", |p| &p.name);
                out.insert("confirm".into(), json!({"op": "delete", "title": named("deleteNamed", name), "message": w("deletePortfolioNote"), "button": w("delete")}));
            }
            "menu" => {
                let (op, of) = st("item").split_once(':').map_or((st("item"), v["id"].clone()), |(op, id)| (op, json!(id)));
                return self.act(&json!({"op": op, "id": of}));
            }
            "close" => {
                *self = PortfolioDesk { form: self.form, turn: self.turn + 1, ..Default::default() };
                return out;
            }
            op => self.edit(op, v),
        }
        if self.file != before {
            out.insert("file".into(), json!(self.file.to_json()));
        }
        out
    }

    fn edit(&mut self, op: &str, v: &Value) {
        let Some(d) = &mut self.draft else { return };
        let i = v["i"].as_u64().map_or(usize::MAX, |i| i as usize);
        match op {
            "set" => {
                if let Some(s) = v["name"].as_str() {
                    d.name = s.into();
                }
                if let Some(t) = v.get("start").and_then(pfs::typed_start) {
                    d.start = t;
                }
                if let Some(s) = typed(&v["startValue"]) {
                    d.start_value = number(&s);
                    self.start_text = s;
                }
                if let Some(s) = v["base"].as_str() {
                    d.base = s.into();
                }
                if let Some(r) = v["rebalance"].as_str().and_then(portfolio::Rebalance::from_name) {
                    d.rebalance = r;
                }
                d.dividends = v["dividends"].as_bool().unwrap_or(d.dividends);
                self.geo = v["geo"].as_bool().unwrap_or(self.geo);
                self.net_volume = v["netVolume"].as_bool().unwrap_or(self.net_volume);
            }
            "addHolding" => {
                let weight = d.new_holding_weight();
                d.holdings.push(SavedHolding { id: watchlist::new_id(), holding: Holding { symbol: String::new(), weight, short: false, currency: None } });
                self.weights.push(weight_text(weight));
                self.form += 1;
            }
            "removeHolding" => {
                if i < d.holdings.len() {
                    d.holdings.remove(i);
                    self.weights.remove(i);
                    self.form += 1;
                }
            }
            "holding" => {
                let Some(h) = d.holdings.get_mut(i).map(|h| &mut h.holding) else { return };
                if let Some(s) = v["symbol"].as_str() {
                    h.symbol = s.to_uppercase();
                }
                if let Some(s) = typed(&v["weight"]) {
                    h.weight = number(&s);
                    self.weights[i] = s;
                }
                h.short = v["short"].as_bool().unwrap_or(h.short);
                if let Some(c) = v.get("currency") {
                    h.currency = c.as_str().filter(|c| !c.is_empty()).map(String::from);
                }
            }
            _ => return,
        }
        self.error.clear();
    }

    /// The symbols whose currency isn't known and the portfolios without a series, not asked for yet.
    fn missing(&self, known: &dyn Known) -> (Vec<String>, Vec<SavedPortfolio>) {
        let mut symbols: Vec<String> = vec![];
        for h in self.draft.iter().flat_map(|d| &d.holdings) {
            let s = h.holding.symbol.trim().to_uppercase();
            if !s.is_empty() && !symbols.contains(&s) && !self.asked.contains(&s) && known.currency(&s).is_none() {
                symbols.push(s);
            }
        }
        let portfolios = self.file.portfolios.iter().filter(|p| !self.asked.contains(&p.fingerprint()) && p.engine().problems().is_empty() && known.result(p).is_none()).cloned().collect();
        (symbols, portfolios)
    }

    /// Whether there is something to do in the background.
    pub fn has_work(&self, known: &dyn Known) -> bool {
        let (s, p) = self.missing(known);
        self.basket.is_some() || !s.is_empty() || !p.is_empty()
    }

    /// The next thing to do in the background, once.
    pub fn work(&mut self, known: &dyn Known) -> Option<Work> {
        if let Some(id) = self.basket.take() {
            return Some(Work::Basket { id, demo: self.demo, turn: self.turn });
        }
        let (symbols, portfolios) = self.missing(known);
        self.asked.extend(symbols.iter().cloned().chain(portfolios.iter().map(SavedPortfolio::fingerprint)));
        (!symbols.is_empty() || !portfolios.is_empty()).then_some(Work::Fetch { symbols, portfolios })
    }

    /// A basket's `{"name","holdings":[{"symbol","weight"}]}` (or `{"error"}`) as a new portfolio.
    pub fn took_basket(&mut self, turn: u64, r: &Value) {
        if turn != self.turn {
            return;
        }
        self.running = false;
        let hs: Vec<(String, f64)> = r["holdings"].as_array().into_iter().flatten().filter_map(|h| Some((h["symbol"].as_str()?.to_uppercase(), h["weight"].as_f64()?))).collect();
        if hs.is_empty() {
            self.error = r["error"].as_str().unwrap_or("That basket has no symbols to hold.").into();
        } else {
            self.show_new(r["name"].as_str().unwrap_or(w("portfolio")), Some(hs));
        }
    }

    /// The window: `{"title","badge","saved","actions" (menu items for the open one: menus.rs `open_item`),
    /// "canChart","problem","running","note","draftName"(a new one, not in the list yet)|null,"from": menu
    /// items,"portfolios":[{"id","name","symbol","summary","gainText"|null,"up","selected","chartHelp",
    /// "editHelp"}],"form","editor":{…}}`; the editor is `portfolios::view`'s holdings, "now", problems and rules with
    /// the texts as typed.
    pub fn view(&self, known: &dyn Known) -> Value {
        let Some(d) = &self.draft else { return json!({"form": self.form, "portfolios": [], "running": self.running}) };
        let (saved, dirty) = (self.saved().is_some(), self.dirty());
        let gain = |id: &str| {
            let q = self.file.by_id(id)?;
            let v = known.result(q)?.bars.last()?.close;
            (q.start_value > 0.0).then(|| (v / q.start_value - 1.0) * 100.0)
        };
        let result = if saved && !dirty { known.result(d) } else { None };
        let mut e = pfs::view(&self.file, d, result.as_ref(), &|s| known.currency(s), &gain);
        let mut list = e["portfolios"].take();
        for p in list.as_array_mut().into_iter().flatten() {
            let name = p["name"].as_str().unwrap_or("").to_string();
            p["selected"] = json!(p["id"] == d.id.as_str());
            p["up"] = json!(p["gain"].as_f64().unwrap_or(0.0) >= 0.0);
            p["menu"] = crate::menus::saved_item(("chart", w("chart")), true, true);
            p["chartHelp"] = json!(named("chartNamed", &name));
            p["editHelp"] = json!(named("editNamed", &name));
        }
        let codes: Vec<String> = e["currencies"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        let of = |id: &str, label: Value, on: bool| json!({"id": id, "label": label, "choice": true, "checked": on});
        for (i, h) in e["holdings"].as_array_mut().into_iter().flatten().enumerate() {
            let detected = h["detected"].as_str().map(String::from);
            h["weightText"] = json!(self.weights[i]);
            h["automatic"] = json!(detected.as_ref().map(|c| format!("{} ({c})", w("automatic"))).unwrap_or(w("automatic").into()));
            // (Not known yet: its quote is on the way.)
            if h["shown"].is_null() {
                h["shown"] = json!("…");
            }
            // What it is priced in: from its quotes, or as set here.
            let set = h["currency"].as_str().unwrap_or("").to_string();
            h["currencies"] = json!([of("", h["automatic"].take(), set.is_empty()), {"separator": true}]);
            h["currencies"].as_array_mut().into_iter().for_each(|l| l.extend(codes.iter().map(|c| of(c, json!(currency_label(c)), *c == set))));
            h["currencyHelp"] = json!(if h["pinned"] == true { w("currencySet").to_string() } else { named("currencyFrom", detected.as_deref().unwrap_or("…")) });
        }
        e["currencies"] = json!(codes.iter().map(|c| of(c, json!(currency_label(c)), e["base"] == **c)).collect::<Vec<_>>());
        e["startText"] = json!(self.start_text);
        e["title"] = json!(if saved { named("editingNamed", &d.name) } else { w("newPortfolio").into() });
        e["chartsAs"] = json!(format!("{}  ·  {}", named("chartsAs", &d.symbol()), named("geoIndex", &d.geo_symbol())));
        (e["geo"], e["netVolume"]) = (json!(self.geo), json!(self.net_volume));
        let list_name = self.lists.iter().find(|l| l.id.eq_ignore_ascii_case(&self.list) && saved && !dirty && !l.is_portfolios() && !l.symbols.contains(&d.symbol())).map(|l| &l.name);
        e["addToList"] = json!(list_name.map(|n| w("addSymbolTo").replace("{symbol}", &d.symbol()).replace("{name}", n)));
        let chartable = e["chartable"] == true;
        // New from a watchlist (its symbols, equally weighted) or a sector basket (weighted by market cap).
        let lists = self.lists.iter().filter(|l| !l.is_portfolios() && !pfs::equal_holdings(&l.symbols).is_empty());
        let mut from: Vec<Value> = lists.map(|l| json!({"id": format!("newFrom:{}", l.id), "label": l.name})).collect();
        let baskets: Vec<Value> = crate::baskets::BASKETS.iter().filter(|b| b.2).map(|b| json!({"id": format!("newBasket:{}", b.0), "label": b.1})).collect();
        from.push(json!({"section": w("sectorBaskets"), "items": baskets}));
        // What a step was refused for, above what is wrong with the numbers.
        if let Some(l) = e["problems"].as_array_mut().filter(|l| !self.error.is_empty() && !l.iter().any(|p| *p == json!(self.error))) {
            l.insert(0, json!(self.error));
        }
        json!({
            "title": if d.name.trim().is_empty() { w("portfolio") } else { &d.name },
            "badge": if !dirty { "" } else if saved { w("edited") } else { w("newDraft") },
            "saved": saved,
            "actions": crate::menus::open_item((if saved { "saveChanges" } else { "save" }, dirty && chartable), saved && dirty, saved, false, false),
            "canChart": chartable,
            // Why the last step did nothing (a basket that has no symbols, a name that is taken).
            "problem": self.error,
            "running": self.running,
            "note": w("portfoliosNote"),
            "draftName": (!saved).then(|| named("newNamed", &d.name)),
            "from": from,
            "portfolios": list,
            "form": self.form,
            "editor": e,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "A1B2C3D4-0000-4000-8000-00000000000A";

    struct Nothing;
    impl Known for Nothing {
        fn currency(&self, s: &str) -> Option<String> {
            (s == "SPY").then(|| "USD".into())
        }
        fn result(&self, _: &SavedPortfolio) -> Option<PortfolioResult> {
            None
        }
    }

    fn open() -> PortfolioDesk {
        let mut d = PortfolioDesk::default();
        let lists = json!({"version": 2, "selectedListID": LIST, "watchlists": [{"id": LIST, "name": "Tech", "symbols": ["###Chips", "NVDA", "AMD", "NVDA"]}, {"id": "A1B2C3D4-0000-4000-8000-00000000000B", "name": "Empty", "symbols": []}]}).to_string();
        d.act(&json!({"op": "open", "file": "", "lists": lists}));
        d
    }

    #[test]
    fn a_holding_is_priced_in_what_its_quotes_say_or_what_is_picked() {
        let mut d = open();
        let on = |l: &Value| l.as_array().unwrap().iter().filter(|c| c["checked"] == true).map(|c| c["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let e = d.view(&Nothing)["editor"].take();
        assert_eq!((&e["holdings"][0]["shown"], &e["holdings"][0]["currencies"][0]["label"]), (&json!("USD"), &json!("Automatic (USD)")));
        assert_eq!((&e["holdings"][1]["shown"], &e["holdings"][1]["currencies"][0]["label"]), (&json!("…"), &json!("Automatic")), "no quote yet");
        assert_eq!((on(&e["holdings"][0]["currencies"]), on(&e["currencies"])), (vec!["".into()], vec!["USD".into()]));
        d.act(&json!({"op": "holding", "i": 0, "currency": "EUR"}));
        d.act(&json!({"op": "set", "base": "GBP"}));
        let e = d.view(&Nothing)["editor"].take();
        assert_eq!((on(&e["holdings"][0]["currencies"]), on(&e["currencies"])), (vec!["EUR".into()], vec!["GBP".into()]));
        d.act(&json!({"op": "holding", "i": 0, "currency": ""}));
        assert_eq!(on(&d.view(&Nothing)["editor"]["holdings"][0]["currencies"]), [""]);
    }

    #[test]
    fn a_new_one_is_edited_saved_and_charted() {
        let mut d = open();
        let v = d.view(&Nothing);
        assert_eq!((&v["badge"], &v["saved"], &v["actions"][0]["enabled"], &v["draftName"]), (&json!("New"), &json!(false), &json!(true), &json!("New: Portfolio")));
        assert_eq!((&v["from"][0], &v["from"][1]["section"]), (&json!({"id": format!("newFrom:{LIST}"), "label": "Tech"}), &json!("Sector Baskets")));
        assert_eq!((&v["editor"]["startText"], &v["editor"]["holdings"][0]["weightText"]), (&json!("10000"), &json!("60")));
        // Typing keeps the text and doesn't draw the form again; a bad number says so and can't be saved.
        let form = v["form"].clone();
        assert!(d.act(&json!({"op": "holding", "i": 1, "weight": "x"})).is_empty());
        let v = d.view(&Nothing);
        assert_eq!((&v["form"], &v["actions"][0]["enabled"], &v["editor"]["holdings"][1]["weightText"]), (&form, &json!(false), &json!("x")));
        assert_eq!(v["editor"]["problems"], json!(["Every weight must be above 0 %."]));
        assert!(!d.act(&json!({"op": "chart"})).contains_key("chart"));
        d.act(&json!({"op": "holding", "i": 1, "weight": "39,5"}));
        d.act(&json!({"op": "set", "name": "Mix", "geo": true}));
        let out = d.act(&json!({"op": "chart"}));
        assert_eq!(out["chart"], json!({"symbol": "PF:MIX", "geo": "PFGEO:MIX", "compare": true, "netVolume": false}));
        let f = PortfoliosFile::parse(out["file"].as_str().unwrap());
        assert_eq!((f.portfolios.len(), f.portfolios[0].holdings[1].holding.weight), (1, 39.5));
        let v = d.view(&Nothing);
        assert_eq!((&v["badge"], &v["editor"]["addToList"]), (&json!(""), &json!("Add PF:MIX to Tech")));
        assert_eq!(d.act(&json!({"op": "addToList"}))["listEdit"], json!({"op": "add", "symbol": "PF:MIX", "list": LIST}));
        // A menu's Delete asks first; what needs no question is done.
        let mine = f.portfolios[0].id.clone();
        let ask = d.act(&json!({"op": "menu", "item": "delete", "id": mine}));
        assert_eq!((ask["confirm"]["op"].as_str(), ask["confirm"]["title"].as_str(), ask.contains_key("file")), (Some("delete"), Some("Delete “Mix”?"), false));
        assert_eq!(d.act(&json!({"op": "menu", "item": "chart", "id": mine}))["chart"]["symbol"], "PF:MIX");
        // An edit can be taken back; the last one deleted leaves a new one.
        d.act(&json!({"op": "removeHolding", "i": 0}));
        assert_eq!(d.view(&Nothing)["badge"], "Edited");
        d.act(&json!({"op": "revert"}));
        assert_eq!(d.view(&Nothing)["badge"], "");
        assert!(!d.view(&Nothing)["actions"].to_string().contains("revert"));
        assert_eq!(d.act(&json!({"op": "delete"}))["file"].as_str().map(|t| PortfoliosFile::parse(t).portfolios.len()), Some(0));
        assert_eq!(d.view(&Nothing)["saved"], false);
    }

    #[test]
    fn new_from_a_list_or_a_basket() {
        let mut d = open();
        d.act(&json!({"op": "menu", "item": format!("newFrom:{LIST}")}));
        let v = d.view(&Nothing);
        assert_eq!((&v["title"], &v["editor"]["holdings"][1]["symbol"], &v["editor"]["holdings"][1]["weightText"]), (&json!("Tech"), &json!("AMD"), &json!("50")));
        d.act(&json!({"op": "newBasket", "id": "xlk"}));
        let Some(Work::Basket { turn, .. }) = d.work(&Nothing) else { panic!() };
        // Another was opened meanwhile: the basket is dropped.
        d.act(&json!({"op": "new"}));
        d.took_basket(turn, &json!({"name": "XLK", "holdings": [{"symbol": "nvda", "weight": 9.5}]}));
        assert_eq!(d.view(&Nothing)["title"], "Portfolio");
        d.act(&json!({"op": "newBasket", "id": "xlk"}));
        let Some(Work::Basket { turn, .. }) = d.work(&Nothing) else { panic!() };
        d.took_basket(turn, &json!({"name": "XLK", "holdings": [{"symbol": "nvda", "weight": 9.5}]}));
        assert_eq!(d.view(&Nothing)["editor"]["holdings"][0]["symbol"], "NVDA");
        // Each unknown currency is asked for once.
        d.act(&json!({"op": "new"}));
        assert!(matches!(d.work(&Nothing), Some(Work::Fetch { symbols, .. }) if symbols == ["TLT"]));
        assert!(!d.has_work(&Nothing));
    }

    #[test]
    fn numbers_as_typed() {
        assert_eq!((number("10,000"), number("12,5"), number(" $1,234.5 "), number("5 %")), (10_000.0, 12.5, 1234.5, 5.0));
        assert!(number("").is_nan() && number("x").is_nan());
    }
}
