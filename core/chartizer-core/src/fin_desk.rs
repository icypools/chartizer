//! The Financials window as the person has it: its tabs, which cards each one shows, and what is picked on a card (years
//! or quarters, the basis, how far back, the column under the pointer), kept while it is open on a company, whatever is
//! fetched again meanwhile.

use crate::fin_view::{self as view, Company, Look, Pick};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The tabs in order: id, name, a phone's short name (all five fit its width).
const TABS: [(&str, &str, &str); 5] = [
    ("overview", "Overview", "Overview"),
    ("earnings", "Earnings", "EPS"),
    ("estimates", "Estimates", "Estimates"),
    ("dividends", "Dividends", "Dividends"),
    ("statements", "Statements", "Income"),
];

/// A tab by its id or name in any case (an agent's `tab`, the saved "fin.tab"); the shipped one otherwise.
pub fn tab_id(s: &str) -> &'static str {
    let find = |s: &str| TABS.iter().find(|t| t.0.eq_ignore_ascii_case(s.trim()) || t.1.eq_ignore_ascii_case(s.trim())).map(|t| t.0);
    find(s).or_else(|| find(crate::prefs::defaults::FINANCIALS_TAB)).unwrap_or("earnings")
}

/// The window's title: the company's name once known, else its symbol.
pub fn title(name: Option<&str>, symbol: &str) -> String {
    format!("{} · Financials", name.map(String::from).unwrap_or_else(|| crate::symbols::display(symbol)))
}

/// The heading of the window when a symbol has no financials.
pub fn none_for(symbol: &str) -> String {
    format!("No financials available for {}", crate::symbols::display(symbol))
}

/// The window around the cards, before anything is known of the company: {"tabs": [[id, name]],"tab","windowTitle","name"}.
pub fn frame(symbol: &str, tab: &str, phone: bool) -> Value {
    json!({
        "tabs": TABS.iter().map(|t| [t.0, if phone { t.2 } else { t.1 }]).collect::<Vec<_>>(), "tab": tab,
        "windowTitle": title(None, symbol), "name": crate::symbols::display(symbol),
    })
}

/// What `tab` shows of a company, added to `frame`: "stats" ([[title, value]]), "cards" (the ids to ask `FinDesk::card`
/// for), "next" (the next report: {"title","lines"}), "recent" (the last dividends), "source" and "empty" (a line in
/// place of it all).
pub fn show(v: &mut Value, c: &Company, symbol: &str, tab: &str) {
    let f = &c.fin;
    if let Some(n) = &f.name {
        (v["windowTitle"], v["name"]) = (json!(title(Some(n), symbol)), json!(n));
    }
    v["source"] = json!(view::source_note(f));
    let cards: &[&str] = match tab {
        "overview" => {
            (v["stats"], v["next"]) = (view::overview_stats(f), view::next_report(f));
            &["overview.revenue", "overview.eps"]
        }
        "estimates" => &["estimates"],
        "dividends" => {
            if let Some(none) = view::no_dividends(c) {
                v["empty"] = json!(none);
                &[]
            } else {
                (v["stats"], v["recent"]) = (view::dividend_stats(f), view::recent_dividends(&c.dividends));
                &["dividends"]
            }
        }
        "statements" => {
            // (It names its own.)
            v["source"] = Value::Null;
            &["statements"]
        }
        _ => &["eps", "revenue"],
    };
    v["cards"] = json!(cards);
}

/// What is picked in one open window.
#[derive(Default)]
pub struct FinDesk {
    symbol: String,
    picks: BTreeMap<String, Pick>,
    /// The card with the pointer in it, and where.
    at: Option<(String, f64)>,
}

impl FinDesk {
    /// A card as it is after what `v` picks on it: "period" (0 quarterly, 1 annual), "choice" (0 or 1), "step" ("earlier" |
    /// "later"), "x" (the pointer in its chart; null: it left). `v` has "card", "w" and "phone" too. `annual`: how a card starts.
    pub fn card(&mut self, c: &Company, symbol: &str, v: &Value, dark: bool, annual: bool, now: f64) -> Value {
        if self.symbol != symbol {
            *self = FinDesk { symbol: symbol.into(), ..Default::default() };
        }
        let (id, phone) = (v["card"].as_str().unwrap_or(""), v["phone"] == true);
        let mut p = self.picks.get(id).copied().unwrap_or(Pick { annual, ..Default::default() });
        let was = p;
        // Another period or basis starts at the latest again.
        if let Some(k) = v["period"].as_u64() {
            p = Pick { annual: k == 1, back: 0, ..p };
        }
        if let Some(k) = v["choice"].as_u64() {
            p = Pick { choice: k as usize, back: 0, ..p };
        }
        match v["step"].as_str() {
            Some("earlier") => p.back += view::step(p.annual, phone),
            Some("later") => p.back = p.back.saturating_sub(view::step(p.annual, phone)),
            _ => {}
        }
        if let Some(x) = v.get("x") {
            self.at = x.as_f64().map(|x| (id.to_string(), x));
        } else if p != was && self.at.as_ref().is_some_and(|a| a.0 == id) {
            self.at = None;
        }
        let look = Look { w: v["w"].as_f64().unwrap_or(600.0), dark, x: self.at.as_ref().filter(|a| a.0 == id).map(|a| a.1), phone };
        let r = match id {
            "overview.revenue" | "overview.eps" => view::overview_chart(&c.fin, id == "overview.revenue", look),
            "eps" | "revenue" => view::metric(&c.fin, id == "revenue", &mut p, look),
            "estimates" => view::estimates(&c.fin, p, look),
            "dividends" => view::dividends(c, &mut p, look, now),
            "statements" => view::statements(&c.fin, p.annual, phone),
            _ => return json!({"error": "No such card."}),
        };
        self.picks.insert(id.into(), p);
        r
    }
}
