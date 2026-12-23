//! The portfolio commands: `state.portfolios` is portfolios.json's text, the edited one comes back as
//! `changes.portfolios` (the shell saves it, and its watchlists and charts follow: portfolios.rs `follow`), a portfolio to
//! chart goes on the chart, or without one as `changes.selectSymbol`.

use super::*;
use chartizer_core::portfolio::{Holding, Rebalance};
use chartizer_core::portfolios::{a_year_before, PortfoliosFile, SavedHolding, SavedPortfolio};

const NAMES: [&str; 4] = ["list_portfolios", "create_portfolio", "update_portfolio", "delete_portfolio"];

/// Whether a command is one of these (they need no chart).
pub(super) fn handles(name: &str) -> bool {
    NAMES.contains(&name)
}

pub(super) fn run(ctx: &mut Ctx, name: &str, a: &Args) -> Option<R> {
    handles(name).then(|| exec(ctx, name, a))
}

/// A portfolio as the commands answer it: the currencies its quotes gave, its last FX rates to the base.
fn info(p: &SavedPortfolio) -> Value {
    let e = p.engine();
    let fx = chartizer_data::portfolio::result(p).map(|r| r.fx_rates).unwrap_or_default();
    let holdings: Vec<Value> = p
        .holdings
        .iter()
        .enumerate()
        .map(|(k, h)| {
            let h = &h.holding;
            let known = chartizer_data::currency(&h.symbol.to_uppercase());
            let mut d = json!({"symbol": h.symbol, "weight": h.weight, "side": if h.short { "short" } else { "long" },
                               "currency": h.currency.clone().or(known).unwrap_or_else(|| "unknown until quoted".into()),
                               "currency_source": if h.currency.is_none() { "quotes" } else { "set" }});
            if let Some(r) = fx.get(k) {
                d["fx_rate_to_base"] = json!(r);
            }
            d
        })
        .collect();
    let mut d = json!({"id": p.id, "name": p.name, "symbol": p.symbol(), "geometric_symbol": p.geo_symbol(), "start": chartizer_core::portfolios::start_day(p.start, chartizer_core::timezones::local_zone()),
                       "start_value": p.start_value, "base_currency": p.base, "rebalance": p.rebalance.name(), "dividends": p.dividends,
                       "holdings": holdings, "long_percent": e.long_weight(), "short_percent": e.short_weight(), "cash_percent": e.cash_weight()});
    let problems = e.problems();
    if !problems.is_empty() {
        d["problems"] = json!(problems);
    }
    d
}

/// The arguments' edits, refused when the portfolio couldn't be charted.
fn apply(a: &Args, p: &mut SavedPortfolio) -> Result<(), String> {
    if let Some(n) = a.str("new_name").or_else(|| if p.name.is_empty() { a.str("name") } else { None }) {
        p.name = n;
    }
    if let Some(hs) = a.0["holdings"].as_array() {
        const BAD: &str = "Each holding needs symbol and weight (percent of the starting value)";
        let mut out = vec![];
        for h in hs {
            let (Some(s), Some(w)) = (h["symbol"].as_str(), h["weight"].as_f64().or_else(|| h["weight"].as_str().and_then(chartizer_core::format::typed_number))) else {
                return Err(BAD.into());
            };
            let short = h["side"].as_str().map(str::to_lowercase).as_deref() == Some("short") || w < 0.0;
            out.push(SavedHolding {
                id: watchlist::new_id(),
                holding: Holding { symbol: s.to_uppercase(), weight: w.abs(), short, currency: h["currency"].as_str().map(str::to_uppercase) },
            });
        }
        p.holdings = out;
    }
    if let Some(s) = a.str("start") {
        p.start = chartizer_core::portfolios::parse_date(&json!(s)).ok_or("start as YYYY-MM-DD")?;
    }
    if let Some(v) = a.f64("start_value") {
        p.start_value = v;
    }
    if let Some(b) = a.str("base_currency") {
        p.base = b.to_uppercase();
    }
    if let Some(r) = a.str("rebalance") {
        p.rebalance = Rebalance::from_name(&r.to_lowercase()).ok_or("rebalance: never, monthly, quarterly or yearly")?;
    }
    if let Some(d) = a.bool("dividends") {
        p.dividends = d;
    }
    match p.engine().problems().first() {
        Some(why) => Err(why.to_string()),
        None => Ok(()),
    }
}

fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let mut f = PortfoliosFile::parse(&ctx.portfolios_text());
    let out = match name {
        "list_portfolios" => return Ok(Value::Array(f.portfolios.iter().map(|p| info(p)).collect())),
        "create_portfolio" => {
            let n = a.need("name")?;
            if f.find(&n).is_some() {
                return Err(format!("There's already a portfolio {n}: use update_portfolio"));
            }
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            let mut p = SavedPortfolio::new(watchlist::new_id(), &n, now);
            p.holdings.clear();
            p.start = a_year_before(now);
            // from_watchlist: the list's symbols, equally weighted (holdings, when given too, replace them).
            if let Some(want) = a.str("from_watchlist") {
                let lists = ctx.lists();
                let l = lists.watchlists.iter().find(|l| l.name.eq_ignore_ascii_case(want.trim()) || l.id.eq_ignore_ascii_case(want.trim())).ok_or_else(|| format!("No watchlist {want}"))?;
                p.holdings = SavedHolding::long(chartizer_core::portfolios::equal_holdings(&l.symbols));
            }
            apply(a, &mut p)?;
            let out = info(&p);
            if a.bool("chart") == Some(true) {
                // The Mac's Store takes the file before the symbol.
                match ctx.s.as_deref_mut() {
                    Some(s) if ctx.state["shellUndo"] != true => {
                        s.symbol = p.symbol();
                        ctx.chart_changed();
                        ctx.reload();
                    }
                    _ => {
                        ctx.changes.insert("selectSymbol".into(), json!(p.symbol()));
                    }
                }
            }
            f.portfolios.push(p);
            out
        }
        _ => {
            let n = a.need("name")?;
            let i = f.position(&n).ok_or_else(|| f.none_called(&n))?;
            if name == "delete_portfolio" {
                let p = f.portfolios.remove(i);
                json!({"deleted": p.name})
            } else {
                let mut p = f.portfolios[i].clone();
                apply(a, &mut p)?;
                let out = info(&p);
                f.portfolios[i] = p;
                out
            }
        }
    };
    ctx.changes.insert("portfolios".into(), json!(f.to_json()));
    Ok(out)
}
