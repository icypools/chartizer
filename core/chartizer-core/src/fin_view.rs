//! The Financials window's content, for every app: the stats, the cards (EPS, revenue, dividends, the estimates fan, the
//! income statement) with their chart's draw list, table rows and tooltips. What the window has on which tab, and what
//! the person picked on it: fin_desk.rs. The apps only lay it out.

use crate::chart::{Anchor, Face, Weight, Op, Rect, Rgba, Seg};
use crate::events::ChartEvent;
use crate::financials::{fiscal_year_label, quarter_label, FinPeriod, Financials, Split};
use crate::format::compact;
use serde_json::{json, Value};

const BLUE: &str = "#2962FF";
const GREY: &str = "#B2B5BE";
const ORANGE: &str = "#FF9800";
pub const GREEN: &str = "#089981";
pub const RED: &str = "#F23645";

const REPORTED: &str = "Reported";
const ESTIMATE: &str = "Estimate";
const SURPRISE: &str = "Surprise";

/// What the window is about: a company's figures, its dividends and its splits.
#[derive(Clone, Debug, Default)]
pub struct Company {
    pub fin: Financials,
    pub dividends: Vec<ChartEvent>,
    pub splits: Vec<Split>,
}

/// How a card is drawn: `w` points wide, on dark, with the pointer at `x` in its chart, with a phone's short labels.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    pub w: f64,
    pub dark: bool,
    pub x: Option<f64>,
    pub phone: bool,
}

/// What is picked on a card: years instead of quarters, its other choice (the basis, the estimates' metric), and how many
/// periods it is scrolled back from the latest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pick {
    pub annual: bool,
    pub choice: usize,
    pub back: usize,
}

/// How many periods a bar chart shows: a phone fits fewer before their labels overlap.
fn window(annual: bool, phone: bool) -> usize {
    match (annual, phone) {
        (true, false) => 7,
        (false, false) => 10,
        (true, true) => 5,
        (false, true) => 6,
    }
}

/// How far the arrows go: half of what is in view.
pub fn step(annual: bool, phone: bool) -> usize {
    window(annual, phone) / 2
}

/// A choice of a card's: its names and the picked one's place.
fn switch(names: &[&str], picked: usize) -> Value {
    json!({"names": names, "picked": picked})
}

fn periods(annual: bool) -> Value {
    switch(&["Quarterly", "Annual"], annual as usize)
}

/// A card with a chart in it, `h` points high: `{"title","height","axisWidth","ops","tip","tipX","empty"}`. `tips`: each
/// column's tooltip, lines of [text, tone] ("title" first); the one under the pointer is "tip", and "tipX" where a
/// bubble with it goes.
fn chart(title: &str, h: f64, tips: &[Value], empty: Option<&str>, look: Look, draw: impl Fn(Option<usize>) -> Vec<Op>) -> Value {
    let plot = (look.w - AXIS_W).max(10.0);
    let at = look.x.and_then(|x| column_at(x, plot, tips.len()));
    json!({
        "title": title, "height": h, "axisWidth": AXIS_W, "empty": empty,
        "ops": if empty.is_some() { String::new() } else { crate::session::ops_json(&draw(at)) },
        "tip": at.map(|i| &tips[i]), "tipX": at.map(|i| (plot / tips.len() as f64 * (i as f64 + 0.5) + 8.0).min(plot - 130.0).max(0.0)),
    })
}

/// A row under a chart: its title and a cell for each column, {"text","tone"}.
fn row(title: &str, cells: impl Iterator<Item = (Option<String>, &'static str)>) -> Value {
    json!({"title": title, "cells": cells.map(|(t, tone)| json!({"text": t.as_deref().unwrap_or("—"), "tone": if t.is_some() { tone } else { "secondary" }})).collect::<Vec<_>>()})
}

/// A card of bars: the groups in view, the rows under them, the legend and whether the arrows go anywhere. `back` is kept
/// within the periods there are.
fn bars(title: &str, all: &[BarGroup], f: Format, pick: &mut Pick, est: bool, surprise: bool, empty: &str, look: Look) -> Value {
    let n = window(pick.annual, look.phone);
    let last = all.len().saturating_sub(n);
    pick.back = pick.back.min(last);
    let end = all.len() - pick.back;
    let seen = &all[end.saturating_sub(n)..end];
    let tips: Vec<Value> = seen.iter().map(|g| g.tip(f)).collect();
    let mut v = chart(title, 210.0, &tips, seen.is_empty().then_some(empty), look, |at| bar_chart(seen, f, look.w, 210.0, look.dark, at, false));
    let mut rows = vec![row(REPORTED, seen.iter().map(|g| (g.reported.map(|x| f.apply(x)), "value")))];
    if est {
        rows.push(row(ESTIMATE, seen.iter().map(|g| (g.estimate.map(|x| f.apply(x)), "secondary"))));
    }
    if est && surprise {
        rows.push(row(SURPRISE, seen.iter().map(|g| (g.surprise_text(), if g.surprise().is_some_and(|s| s < 0.0) { "down" } else { "up" }))));
    }
    v["rows"] = json!(rows);
    v["legend"] = if est { json!([[REPORTED, BLUE, "square"], [ESTIMATE, GREY, "square"]]) } else { json!([]) };
    v["periods"] = periods(pick.annual);
    v["steps"] = json!({"earlier": pick.back < last, "later": pick.back > 0});
    v
}

/// "1.23", "12.3".
pub fn eps(v: f64) -> String {
    if v.abs() < 10.0 { format!("{v:.2}") } else { format!("{v:.1}") }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Eps,
    Compact,
    /// "0.96" (dividends per share).
    Money,
}

impl Format {
    pub fn apply(self, v: f64) -> String {
        match self {
            Format::Eps => eps(v),
            Format::Compact => compact(v),
            Format::Money => format!("{v:.2}"),
        }
    }
}

/// "Q3 '26", or "FY 2025" ("FY'25" on a phone).
pub fn period_label(end: f64, annual: bool, phone: bool) -> String {
    if annual {
        let l = fiscal_year_label(end);
        return if phone { format!("FY'{}", &l[l.len() - 2..]) } else { l };
    }
    quarter_label(end).replace(" 20", " '")
}

#[derive(Clone, Debug, PartialEq)]
pub struct BarGroup {
    pub label: String,
    pub reported: Option<f64>,
    pub estimate: Option<f64>,
    pub forecast: bool,
}

impl BarGroup {
    pub fn surprise(&self) -> Option<f64> {
        match (self.reported, self.estimate) {
            (Some(r), Some(e)) if e != 0.0 => Some((r - e) / e.abs() * 100.0),
            _ => None,
        }
    }

    fn surprise_text(&self) -> Option<String> {
        self.surprise().map(|s| format!("{s:+.1}%"))
    }

    /// The tooltip's lines, each with its tone: the period, then what it has.
    fn tip(&self, f: Format) -> Value {
        let mut l = vec![json!([if self.forecast { format!("{} (forecast)", self.label) } else { self.label.clone() }, "title"])];
        l.extend(self.reported.map(|v| json!([format!("{REPORTED}  {}", f.apply(v)), "value"])));
        l.extend(self.estimate.map(|v| json!([format!("{ESTIMATE}  {}", f.apply(v)), "value"])));
        l.extend(self.surprise().map(|s| json!([format!("{SURPRISE}  {s:+.1}%"), if s >= 0.0 { "up" } else { "down" }])));
        Value::Array(l)
    }
}

/// (reported, estimate) per period, oldest first; forecasts flagged.
pub fn groups(periods: &[FinPeriod], annual: bool, phone: bool, pick: impl Fn(&FinPeriod) -> (Option<f64>, Option<f64>)) -> Vec<BarGroup> {
    let mut ps: Vec<&FinPeriod> = periods.iter().collect();
    ps.sort_by(|a, b| a.end.total_cmp(&b.end));
    ps.into_iter()
        .filter_map(|p| {
            let (r, e) = pick(p);
            (r.is_some() || e.is_some()).then(|| BarGroup { label: period_label(p.end, annual, phone), reported: if p.is_estimate { None } else { r }, estimate: e, forecast: p.is_estimate })
        })
        .collect()
}

/// "Nice" axis: ticks at 1 / 2 / 2.5 / 5 × 10ⁿ covering lo…hi (AxisScale).
pub fn axis_scale(lo: f64, hi: f64, count: usize) -> (f64, f64, Vec<f64>) {
    let lo0 = if lo.is_finite() { lo } else { 0.0 };
    let mut hi0 = if hi.is_finite() { hi } else { 1.0 };
    if hi0 <= lo0 {
        hi0 = lo0 + 1.0;
    }
    let raw = (hi0 - lo0) / count.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag);
    let (a, b) = ((lo0 / step).floor() * step, (hi0 / step).ceil() * step);
    let mut t = vec![];
    let mut v = a;
    while v <= b + step * 0.5 && t.len() < 20 {
        t.push(if v.abs() < step * 1e-9 { 0.0 } else { v });
        v += step;
    }
    (a, b.max(a + step), t)
}

/// Width kept for the value axis on the right.
pub const AXIS_W: f64 = 58.0;

/// Which of a chart's `n` columns is at `x`, in one with `plot` points for them (None: beside them).
pub fn column_at(x: f64, plot: f64, n: usize) -> Option<usize> {
    (n > 0 && x >= 0.0 && x < plot).then(|| ((x / plot * n as f64) as usize).min(n - 1))
}

/// The grouped bar chart (GroupedBarChart): reported blue, estimates grey, forecasts orange and dashed over a hatched
/// zone, value axis on the right, period labels under the bars (every other one, or fewer, when they would overlap), the hovered group shaded.
pub fn bar_chart(groups: &[BarGroup], f: Format, w: f64, h: f64, dark: bool, hover: Option<usize>, compact_labels: bool) -> Vec<Op> {
    let secondary = Rgba::hex(crate::format::secondary(dark));
    let (top, bottom) = (16.0, 18.0);
    let plot = Rect { x: 0.0, y: top, w: (w - AXIS_W).max(10.0), h: (h - top - bottom).max(10.0) };
    let vals: Vec<f64> = groups.iter().flat_map(|g| [g.reported, g.estimate]).flatten().collect();
    let (mn, mx) = (vals.iter().cloned().fold(f64::INFINITY, f64::min), vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
    let (lo, hi, ticks) = axis_scale((mn.min(0.0) * 1.15).min(0.0), (mx.max(0.0) * 1.18).max(0.0), 4);
    let n = groups.len().max(1);
    let slot = plot.w / n as f64;
    let y = |v: f64| plot.max_y() - (v - lo) / (hi - lo) * plot.h;
    let mut ops = vec![];
    if let Some(fi) = groups.iter().position(|g| g.forecast) {
        let r = Rect { x: plot.x + slot * fi as f64, y: 0.0, w: slot * (n - fi) as f64, h: plot.max_y() };
        ops.push(Op::Fill { path: vec![Seg::Rect(r)], color: secondary.opacity(0.05) });
        ops.push(Op::Clip(r));
        let mut hatch = vec![];
        let mut x = r.x - r.h;
        while x < r.max_x() {
            hatch.push(Seg::Move(x, r.max_y()));
            hatch.push(Seg::Line(x + r.h, r.y));
            x += 7.0;
        }
        ops.push(Op::Stroke { path: hatch, color: secondary.opacity(0.10), width: 1.0, dash: vec![] });
        ops.push(Op::Unclip);
        ops.push(Op::Text { text: "FORECAST".into(), x: r.x + r.w / 2.0, y: 7.0, anchor: Anchor::Center, size: 9.0, weight: Weight::Semibold, face: Face::Plain, color: Rgba::hex(ORANGE).opacity(0.9) });
    }
    if let Some(i) = hover.filter(|i| *i < n) {
        ops.push(Op::Fill { path: vec![Seg::Rect(Rect { x: plot.x + slot * i as f64, y: top, w: slot, h: plot.h })], color: secondary.opacity(0.08) });
    }
    for t in &ticks {
        let yy = y(*t);
        ops.push(Op::Stroke { path: vec![Seg::Move(plot.x, yy), Seg::Line(plot.max_x(), yy)], color: secondary.opacity(if *t == 0.0 { 0.45 } else { 0.12 }), width: 1.0, dash: vec![] });
        ops.push(Op::Text { text: f.apply(*t), x: plot.max_x() + 6.0, y: yy, anchor: Anchor::Leading, size: 10.0, weight: Weight::Regular, face: Face::Plain, color: secondary });
    }
    let step = label_step(groups.iter().map(|g| g.label.as_str()), slot);
    let bw = (slot * 0.32).clamp(3.0, 26.0);
    for (i, g) in groups.iter().enumerate() {
        let cx = plot.x + slot * (i as f64 + 0.5);
        let mut bar = |v: f64, x: f64, color: Rgba, dashed: bool| {
            let (y0, y1) = (y(0.0), y(v));
            let r = Rect { x, y: y0.min(y1), w: bw, h: (y1 - y0).abs().max(1.5) };
            let path = vec![Seg::RoundRect(r, 2.0f64.min(r.h / 2.0))];
            if dashed {
                ops.push(Op::Fill { path: path.clone(), color: color.opacity(0.18) });
                ops.push(Op::Stroke { path, color, width: 1.2, dash: vec![3.0, 2.0] });
            } else {
                ops.push(Op::Fill { path, color });
            }
            if !compact_labels && slot >= 58.0 {
                ops.push(Op::Text { text: f.apply(v), x: x + bw / 2.0, y: if v >= 0.0 { y1 - 7.0 } else { y1 + 7.0 }, anchor: Anchor::Center, size: 9.0, weight: Weight::Regular, face: Face::Plain, color: secondary });
            }
        };
        let both = g.reported.is_some() && g.estimate.is_some();
        if let Some(r) = g.reported {
            bar(r, if both { cx - bw - 1.0 } else { cx - bw / 2.0 }, Rgba::hex(BLUE), false);
        }
        if let Some(e) = g.estimate {
            bar(e, if both { cx + 1.0 } else { cx - bw / 2.0 }, Rgba::hex(if g.forecast { ORANGE } else { GREY }), g.forecast);
        }
        if (n - 1 - i) % step == 0 {
            ops.push(Op::Text { text: g.label.clone(), x: cx, y: plot.max_y() + 10.0, anchor: Anchor::Center, size: 10.0, weight: Weight::Regular, face: Face::Plain, color: if g.forecast { Rgba::hex(ORANGE) } else { secondary } });
        }
    }
    ops
}

/// Every how many periods (counted from the last) an axis label is drawn, so 10-point labels don't run into each other
/// in slots `slot` wide: 1 where they all fit.
pub fn label_step<'a>(labels: impl Iterator<Item = &'a str>, slot: f64) -> usize {
    let widest = labels.map(|l| l.chars().count()).max().unwrap_or(0) as f64 * 5.3 + 4.0;
    (widest / slot.max(1.0)).ceil().max(1.0) as usize
}

fn has_adjusted(f: &Financials) -> bool {
    f.quarterly.iter().any(|p| p.eps_actual.is_some())
}

pub fn source_note(f: &Financials) -> &'static str {
    if f.from_sec {
        "Sources: SEC EDGAR filings (reported), Yahoo Finance (estimates, adjusted EPS, valuation)."
    } else {
        "Source: Yahoo Finance. SEC filings weren't available for this company (e.g. non-US filer)."
    }
}

fn range_text(e: Option<&crate::financials::Estimate>, f: Format) -> String {
    let Some(e) = e else { return String::new() };
    let mut parts = vec![];
    if let (Some(l), Some(h)) = (e.low, e.high) {
        parts.push(format!("{}–{}", f.apply(l), f.apply(h)));
    }
    if let Some(n) = e.count {
        parts.push(format!("{n} analysts"));
    }
    if parts.is_empty() { String::new() } else { format!("  ({})", parts.join(", ")) }
}

fn day(t: f64) -> String {
    use chrono::TimeZone;
    chrono::Utc.timestamp_opt(t as i64, 0).single().map(|d| d.format("%b %-d, %Y").to_string()).unwrap_or_default()
}

/// The overview's figures: [title, value].
pub fn overview_stats(f: &Financials) -> Value {
    let p2 = |v: f64| format!("{v:.2}");
    figures(&[
        ("Market Cap", f.market_cap.map(compact)),
        ("P/E (TTM)", f.trailing_pe.map(p2)),
        ("Forward P/E", f.forward_pe.map(p2)),
        ("EPS TTM (GAAP)", f.trailing_eps.map(eps)),
        ("Forward EPS (Adj.)", f.forward_eps.map(eps)),
        ("Next Earnings", f.next_earnings.map(|t| day(t) + if f.next_earnings_is_estimate { " (Est.)" } else { "" })),
        ("Dividend Yield", f.dividend_yield.filter(|y| *y > 0.0).map(|y| format!("{:.2}%", y * 100.0))),
    ])
}

fn figures(list: &[(&str, Option<String>)]) -> Value {
    json!(list.iter().map(|(k, v)| json!([k, v.as_deref().unwrap_or("—")])).collect::<Vec<_>>())
}

/// The next report's consensus: {"title","lines"}, or null.
pub fn next_report(f: &Financials) -> Value {
    let Some(up) = f.upcoming_quarter() else { return Value::Null };
    let mut lines = vec![];
    if let Some(e) = up.eps_est.as_ref().and_then(|e| e.avg) {
        lines.push(format!("EPS consensus {}{}", eps(e), range_text(up.eps_est.as_ref(), Format::Eps)));
    }
    if let Some(r) = up.rev_est.as_ref().and_then(|e| e.avg) {
        lines.push(format!("Revenue consensus {}{}", compact(r), range_text(up.rev_est.as_ref(), Format::Compact)));
    }
    json!({"title": format!("Next Report{}", f.next_earnings.map(|t| format!(" · {}", day(t))).unwrap_or_default()), "lines": lines})
}

/// One of the overview's compact charts: the last 8 quarters of the revenue or the adjusted EPS.
pub fn overview_chart(f: &Financials, revenue: bool, look: Look) -> Value {
    let (title, empty, fm) = if revenue { ("Revenue (Quarterly)", "No revenue data", Format::Compact) } else { ("EPS, Adjusted (Quarterly)", "No EPS data", Format::Eps) };
    let all = if revenue {
        groups(&f.quarterly, false, look.phone, |p| (p.revenue, p.rev_est.as_ref().and_then(|e| e.avg)))
    } else {
        groups(&f.quarterly, false, look.phone, |p| (p.eps_actual, p.eps_est.as_ref().and_then(|e| e.avg)))
    };
    let seen = &all[all.len().saturating_sub(8)..];
    let tips: Vec<Value> = seen.iter().map(|g| g.tip(fm)).collect();
    chart(title, 170.0, &tips, seen.is_empty().then_some(empty), look, |at| bar_chart(seen, fm, look.w, 170.0, look.dark, at, true))
}

/// A metric's card: the revenue, or the EPS (its choice Adjusted / GAAP when adjusted EPS exists).
pub fn metric(f: &Financials, revenue: bool, pick: &mut Pick, look: Look) -> Value {
    let periods = if pick.annual { &f.annual } else { &f.quarterly };
    if revenue {
        let all = groups(periods, pick.annual, look.phone, |p| (p.revenue, p.rev_est.as_ref().and_then(|e| e.avg)));
        let est = all.iter().any(|g| g.estimate.is_some());
        let mut v = bars("Revenue", &all, Format::Compact, pick, est, true, "No revenue data", look);
        v["note"] = json!(f.from_sec.then_some("Reported revenue from SEC 10-Q/10-K filings (Q4 = fiscal year minus Q1–Q3). Estimates: Yahoo consensus."));
        return v;
    }
    let adjusted = has_adjusted(f);
    let make = |adj: bool| groups(periods, pick.annual, look.phone, |p| (if adj { p.eps_actual } else { p.eps_gaap }, p.eps_est.as_ref().and_then(|e| e.avg)));
    // A basis without reported values (annual adjusted EPS isn't in the free data) gives way to the other one; the pick
    // stands for when it has them again.
    let has = |adj: bool| make(adj).iter().any(|g| g.reported.is_some());
    let wanted = adjusted && pick.choice == 0;
    let adj = if adjusted && !has(wanted) && has(!wanted) { !wanted } else { wanted };
    let all = make(adj);
    let est = all.iter().any(|g| g.estimate.is_some());
    let mut v = bars("EPS", &all, Format::Eps, pick, est, adj, "No EPS data", look);
    v["choice"] = if adjusted { switch(&["Adjusted", "GAAP"], !adj as usize) } else { Value::Null };
    v["note"] = json!(if adj {
        "Adjusted (non-GAAP) EPS as reported to analysts; Yahoo's free data has the last 4 quarters. Switch to GAAP for 10 years of filings."
    } else {
        "GAAP diluted EPS from SEC filings. Estimates are analysts' adjusted EPS, so surprises vs GAAP aren't shown."
    });
    v
}

/// Generated financials for offline screenshots: 12 reported quarters (beats and a miss), 2 forecast quarters, and
/// their fiscal years.
pub fn demo(now: f64) -> Financials {
    use crate::financials::{Estimate, FinPeriod};
    let q = 91.31 * 86_400.0;
    let last = now - 40.0 * 86_400.0;
    let mut f = Financials {
        name: Some("Demo Corp".into()),
        currency: Some("USD".into()),
        market_cap: Some(2.41e12),
        trailing_pe: Some(31.4),
        forward_pe: Some(27.9),
        trailing_eps: Some(6.42),
        forward_eps: Some(7.31),
        next_earnings: Some(now + 50.0 * 86_400.0),
        next_earnings_is_estimate: true,
        dividend_yield: Some(0.0052),
        dividend_rate: Some(0.96),
        ex_dividend_date: Some(((now + 20.0 * 86_400.0) / 86_400.0).floor() * 86_400.0),
        dividend_pay_date: Some(((now + 34.0 * 86_400.0) / 86_400.0).floor() * 86_400.0),
        payout_ratio: Some(0.148),
        from_sec: true,
        estimate_sources: vec!["Yahoo".into()],
        ..Default::default()
    };
    for i in 0..14 {
        let end = last - (11 - i) as f64 * q;
        let base = 1.2 + i as f64 * 0.07;
        let mut p = if i < 12 { FinPeriod::new(end) } else { FinPeriod::estimate(end) };
        let est = base * if i % 4 == 2 { 1.06 } else { 0.96 };
        p.eps_est = Some(Estimate { avg: Some(est), high: Some(est * 1.08), low: Some(est * 0.93), count: Some(28) });
        p.rev_est = Some(Estimate { avg: Some(est * 4.1e10), high: Some(est * 4.3e10), low: Some(est * 3.95e10), count: Some(24) });
        if i < 12 {
            p.eps_actual = Some(base);
            p.eps_gaap = Some(base * 0.91);
            p.revenue = Some(base * 4.15e10);
        }
        f.quarterly.push(p);
    }
    for y in 0..4 {
        let end = last - (8 - y * 4) as f64 * q;
        let qs: Vec<&FinPeriod> = f.quarterly.iter().filter(|p| p.end <= end + 5.0 * 86_400.0 && p.end > end - 360.0 * 86_400.0).collect();
        let mut p = if qs.iter().all(|p| !p.is_estimate) && qs.len() == 4 { FinPeriod::new(end) } else { FinPeriod::estimate(end) };
        let sum = |g: &dyn Fn(&FinPeriod) -> Option<f64>| qs.iter().map(|p| g(p).unwrap_or(0.0)).sum::<f64>();
        if !p.is_estimate {
            p.eps_actual = Some(sum(&|p| p.eps_actual));
            p.eps_gaap = Some(sum(&|p| p.eps_gaap));
            p.revenue = Some(sum(&|p| p.revenue));
        }
        p.eps_est = Some(Estimate::avg(sum(&|p| p.eps_est.as_ref().and_then(|e| e.avg)) * 4.0 / qs.len().max(1) as f64));
        p.rev_est = Some(Estimate::avg(sum(&|p| p.rev_est.as_ref().and_then(|e| e.avg)) * 4.0 / qs.len().max(1) as f64));
        f.annual.push(p);
    }
    // Income statement lines (as the SEC series give them) for the reported periods.
    for (prefix, periods) in [("quarterly", f.quarterly.clone()), ("annual", f.annual.clone())] {
        for p in periods.iter().filter(|p| !p.is_estimate) {
            let (Some(rev), Some(e)) = (p.revenue, p.eps_gaap) else { continue };
            let wobble = 1.0 + ((p.end / 86_400.0) as i64 % 7) as f64 * 0.006;
            for (k, v) in [("TotalRevenue", rev), ("GrossProfit", rev * 0.452 * wobble), ("OperatingIncome", rev * 0.305 * wobble), ("NetIncome", rev * 0.248 * wobble), ("DilutedEPS", e)] {
                f.statements.entry(format!("{prefix}{k}")).or_default().push((p.end, v));
            }
        }
    }
    f
}

fn secondary(dark: bool) -> Rgba {
    Rgba::hex(crate::format::secondary(dark))
}

// MARK: Estimates (EstimatesTab): actuals, then the consensus fan

/// A point of the estimates chart: an actual value or a forecast period's consensus.
#[derive(Clone, Debug, PartialEq)]
pub struct FanPoint {
    pub label: String,
    pub actual: Option<f64>,
    pub est: Option<crate::financials::Estimate>,
}

/// The last reported values (6 quarters or 4 years), then every forecast period with a consensus. Actual EPS is
/// adjusted by quarter, GAAP by year.
pub fn fan_points(f: &Financials, revenue: bool, annual: bool, phone: bool) -> Vec<FanPoint> {
    let mut ps: Vec<&FinPeriod> = (if annual { &f.annual } else { &f.quarterly }).iter().collect();
    ps.sort_by(|a, b| a.end.total_cmp(&b.end));
    let actuals: Vec<FanPoint> = ps
        .iter()
        .filter(|p| !p.is_estimate)
        .filter_map(|p| {
            let v = if revenue { p.revenue } else if annual { p.eps_gaap } else { p.eps_actual };
            v.map(|v| FanPoint { label: period_label(p.end, annual, phone), actual: Some(v), est: None })
        })
        .collect();
    let keep = if annual { 4 } else { 6 };
    let mut out: Vec<FanPoint> = actuals[actuals.len().saturating_sub(keep)..].to_vec();
    out.extend(ps.iter().filter(|p| p.is_estimate).filter_map(|p| {
        let e = if revenue { p.rev_est.clone() } else { p.eps_est.clone() };
        e.filter(|e| e.avg.is_some()).map(|e| FanPoint { label: period_label(p.end, annual, phone), actual: None, est: Some(e) })
    }));
    out
}

/// The estimates chart (FanChart): the actual line in blue, then from the last actual a fan to each forecast period's
/// high (green) and low (red) around the dashed orange average, over a shaded forecast zone; axis on the right.
pub fn fan_chart(points: &[FanPoint], f: Format, w: f64, h: f64, dark: bool, hover: Option<usize>) -> Vec<Op> {
    let sec = secondary(dark);
    let (top, bottom) = (12.0, 18.0);
    let plot = Rect { x: 0.0, y: top, w: (w - AXIS_W).max(10.0), h: (h - top - bottom).max(10.0) };
    let vals: Vec<f64> = points
        .iter()
        .flat_map(|p| [p.actual, p.est.as_ref().and_then(|e| e.avg), p.est.as_ref().and_then(|e| e.high), p.est.as_ref().and_then(|e| e.low)])
        .flatten()
        .collect();
    let mn = vals.iter().cloned().fold(f64::INFINITY, f64::min);
    let mx = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let (mn, mx) = if vals.is_empty() { (0.0, 1.0) } else { (mn, mx) };
    let pad = (mx - mn) * 0.1;
    let (lo, hi, ticks) = axis_scale(mn - pad, mx + pad, 4);
    let n = points.len().max(1);
    let slot = plot.w / n as f64;
    let step = label_step(points.iter().map(|p| p.label.as_str()), slot);
    let y = |v: f64| plot.max_y() - (v - lo) / (hi - lo) * plot.h;
    let x = |i: usize| plot.x + slot * (i as f64 + 0.5);
    let dot = |cx: f64, cy: f64| Seg::Ellipse(Rect { x: cx - 3.5, y: cy - 3.5, w: 7.0, h: 7.0 });
    let mut ops = vec![];
    for t in &ticks {
        let yy = y(*t);
        ops.push(Op::Stroke { path: vec![Seg::Move(plot.x, yy), Seg::Line(plot.max_x(), yy)], color: sec.opacity(0.12), width: 1.0, dash: vec![] });
        ops.push(Op::Text { text: f.apply(*t), x: plot.max_x() + 6.0, y: yy, anchor: Anchor::Leading, size: 10.0, weight: Weight::Regular, face: Face::Plain, color: sec });
    }
    let last_actual = points.iter().rposition(|p| p.actual.is_some());
    if let Some(fi) = points.iter().position(|p| p.actual.is_none()) {
        ops.push(Op::Fill { path: vec![Seg::Rect(Rect { x: plot.x + slot * fi as f64, y: top, w: slot * (n - fi) as f64, h: plot.h })], color: sec.opacity(0.05) });
    }
    let fc: Vec<usize> = (0..points.len()).filter(|i| points[*i].actual.is_none() && points[*i].est.as_ref().and_then(|e| e.avg).is_some()).collect();
    if !fc.is_empty() {
        let (mut hp, mut lp, mut ap) = (vec![], vec![], vec![]);
        if let Some(a) = last_actual {
            let p = (x(a), y(points[a].actual.unwrap_or(0.0)));
            hp.push(p);
            lp.push(p);
            ap.push(p);
        }
        for &i in &fc {
            let e = points[i].est.as_ref().unwrap();
            let avg = e.avg.unwrap_or(0.0);
            hp.push((x(i), y(e.high.unwrap_or(avg))));
            lp.push((x(i), y(e.low.unwrap_or(avg))));
            ap.push((x(i), y(avg)));
        }
        let line = |pts: &[(f64, f64)]| pts.iter().enumerate().map(|(k, p)| if k == 0 { Seg::Move(p.0, p.1) } else { Seg::Line(p.0, p.1) }).collect::<Vec<_>>();
        let mut band = line(&hp);
        band.extend(lp.iter().rev().map(|p| Seg::Line(p.0, p.1)));
        band.push(Seg::Close);
        ops.push(Op::Fill { path: band, color: Rgba::hex(ORANGE).opacity(0.10) });
        ops.push(Op::Stroke { path: line(&hp), color: Rgba::hex(GREEN).opacity(0.8), width: 1.2, dash: vec![2.0, 2.0] });
        ops.push(Op::Stroke { path: line(&lp), color: Rgba::hex(RED).opacity(0.8), width: 1.2, dash: vec![2.0, 2.0] });
        ops.push(Op::Stroke { path: line(&ap), color: Rgba::hex(ORANGE), width: 2.0, dash: vec![5.0, 3.0] });
        let skip = usize::from(last_actual.is_some());
        ops.push(Op::Fill { path: ap[skip..].iter().map(|p| dot(p.0, p.1)).collect(), color: Rgba::hex(ORANGE) });
    }
    let act: Vec<(f64, f64)> = points.iter().enumerate().filter_map(|(i, p)| p.actual.map(|v| (x(i), y(v)))).collect();
    if !act.is_empty() {
        let path = act.iter().enumerate().map(|(k, p)| if k == 0 { Seg::Move(p.0, p.1) } else { Seg::Line(p.0, p.1) }).collect();
        ops.push(Op::Stroke { path, color: Rgba::hex(BLUE), width: 2.0, dash: vec![] });
        ops.push(Op::Fill { path: act.iter().map(|p| dot(p.0, p.1)).collect(), color: Rgba::hex(BLUE) });
    }
    if let Some(hv) = hover.filter(|i| *i < points.len()) {
        ops.push(Op::Stroke { path: vec![Seg::Move(x(hv), top), Seg::Line(x(hv), plot.max_y())], color: sec.opacity(0.4), width: 1.0, dash: vec![3.0, 3.0] });
    }
    for (i, p) in points.iter().enumerate() {
        if (n - 1 - i) % step == 0 {
            ops.push(Op::Text { text: p.label.clone(), x: x(i), y: plot.max_y() + 10.0, anchor: Anchor::Center, size: 10.0, weight: Weight::Regular, face: Face::Plain, color: if p.actual.is_none() { Rgba::hex(ORANGE) } else { sec } });
        }
    }
    ops
}

/// The estimates card, its choice EPS or revenue: actuals and the consensus fan, with Actual, Average, High, Low and
/// # Est. under each point.
pub fn estimates(f: &Financials, pick: Pick, look: Look) -> Value {
    let (revenue, annual) = (pick.choice == 1, pick.annual);
    let pts = fan_points(f, revenue, annual, look.phone);
    let fm = if revenue { Format::Compact } else { Format::Eps };
    let empty = pts.iter().all(|p| p.actual.is_none() && p.est.as_ref().and_then(|e| e.avg).is_none());
    let tips: Vec<Value> = pts
        .iter()
        .map(|p| {
            let e = p.est.clone().unwrap_or_default();
            let mut tip = vec![json!([p.label, "title"])];
            for (k, v, tone) in [("Actual", p.actual, "value"), ("Average", e.avg, "value"), ("High", e.high, "up"), ("Low", e.low, "down")] {
                tip.extend(v.map(|v| json!([format!("{k}  {}", fm.apply(v)), tone])));
            }
            tip.extend(e.count.map(|c| json!([format!("{c} analysts"), "secondary"])));
            json!(tip)
        })
        .collect();
    let mut v = chart("", 260.0, &tips, empty.then_some("No estimates available"), look, |at| fan_chart(&pts, fm, look.w, 260.0, look.dark, at));
    let line = |title: &str, cell: &dyn Fn(&FanPoint) -> Option<f64>| row(title, pts.iter().map(|p| (cell(p).map(|v| fm.apply(v)), "value")));
    v["rows"] = json!([
        line("Actual", &|p| p.actual),
        line("Average", &|p| p.est.as_ref()?.avg),
        line("High", &|p| p.est.as_ref()?.high),
        line("Low", &|p| p.est.as_ref()?.low),
        row("# Est.", pts.iter().map(|p| (p.est.as_ref().and_then(|e| e.count).map(|c| c.to_string()), "value"))),
    ]);
    v["legend"] = json!([["Actual", BLUE, "line"], ["Average Estimate", ORANGE, "dashed"], ["High", GREEN, "line"], ["Low", RED, "line"]]);
    (v["choice"], v["periods"]) = (switch(&["EPS", "Revenue"], revenue as usize), periods(annual));
    v["note"] = json!(estimates_footnote(f, revenue, annual));
    v
}

/// The estimates card's footnote: the sources and how far their consensus reaches, nothing extrapolated.
fn estimates_footnote(f: &Financials, revenue: bool, annual: bool) -> String {
    // Every period with a published consensus, nothing extrapolated: the sources and the horizon they reach.
    let periods = if annual { &f.annual } else { &f.quarterly };
    let n = periods.iter().filter(|p| p.is_estimate && (if revenue { p.rev_est.as_ref() } else { p.eps_est.as_ref() }).and_then(|e| e.avg).is_some()).count();
    let src = if f.estimate_sources.is_empty() { "Yahoo Finance".to_string() } else { f.estimate_sources.iter().map(|s| if s == "Yahoo" { "Yahoo Finance" } else { s.as_str() }).collect::<Vec<_>>().join(" and ") };
    let unit = match (annual, n == 1) {
        (true, true) => "fiscal year",
        (true, false) => "fiscal years",
        (false, true) => "quarter",
        (false, false) => "quarters",
    };
    let mut note = if n == 0 {
        "No consensus published for this company.".to_string()
    } else {
        format!("Consensus from {src}: every {} analysts have published ({n} {unit} ahead). Nothing is extrapolated.", if annual { "year" } else { "quarter" })
    };
    if revenue && n > 0 {
        note += " Free revenue consensus stops sooner than EPS.";
    }
    if !revenue {
        note += if annual { " Actual annual EPS is GAAP from SEC filings; estimates are adjusted." } else { " Actual quarterly EPS is adjusted (as reported to analysts)." };
    }
    note
}

// MARK: Dividends

/// Dividends summed by calendar quarter or year of the ex-date (UTC), the current year labelled YTD; quarters with no
/// payment between the first and the last show as zero (a skipped or cut dividend shows).
pub fn dividend_groups(divs: &[ChartEvent], annual: bool, now: f64) -> Vec<BarGroup> {
    use chrono::{Datelike, TimeZone};
    let ym = |t: f64| chrono::Utc.timestamp_opt(t.floor() as i64, 0).single().map(|d| (d.year(), d.month())).unwrap_or((1970, 1));
    let key = |t: f64| {
        let (y, m) = ym(t);
        (y, if annual { 0 } else { (m as i32 - 1) / 3 + 1 })
    };
    let mut sums: std::collections::BTreeMap<(i32, i32), f64> = Default::default();
    for d in divs {
        *sums.entry(key(d.time)).or_default() += d.value.unwrap_or(0.0);
    }
    let mut keys: Vec<(i32, i32)> = sums.keys().cloned().collect();
    if !annual {
        if let (Some(&f), Some(&l)) = (keys.first(), keys.last()) {
            keys.clear();
            let (mut y, mut q) = f;
            while (y, q) <= l {
                keys.push((y, q));
                q += 1;
                if q > 4 {
                    q = 1;
                    y += 1;
                }
            }
        }
    }
    let this_year = ym(now).0;
    keys.iter()
        .map(|k| {
            let label = if annual {
                if k.0 == this_year { format!("{} YTD", k.0) } else { k.0.to_string() }
            } else {
                format!("Q{} '{:02}", k.1, k.0.rem_euclid(100))
            };
            BarGroup { label, reported: Some(sums.get(k).cloned().unwrap_or(0.0)), estimate: None, forecast: false }
        })
        .collect()
}

/// Undoes the split adjustment: each payment times the factors of the splits after it.
pub fn as_paid(divs: &[ChartEvent], splits: &[Split]) -> Vec<ChartEvent> {
    divs.iter().map(|d| ChartEvent { value: Some(d.value.unwrap_or(0.0) * splits.iter().filter(|s| s.date > d.time).map(|s| s.factor).product::<f64>()), ..d.clone() }).collect()
}

/// Payments more than twice the median of the eight around them: special dividends.
pub fn specials(divs: &[ChartEvent]) -> Vec<ChartEvent> {
    special_indices(divs).into_iter().map(|i| divs[i].clone()).collect()
}

/// The indices of `specials`.
pub fn special_indices(divs: &[ChartEvent]) -> Vec<usize> {
    let v: Vec<f64> = divs.iter().map(|d| d.value.unwrap_or(0.0)).collect();
    (0..v.len())
        .filter(|&i| {
            let lo = i.saturating_sub(4);
            let mut w: Vec<f64> = v[lo..(i + 5).min(v.len())].iter().enumerate().filter(|(k, _)| *k != i.min(4)).map(|(_, x)| *x).collect();
            if w.len() < 3 {
                return false;
            }
            w.sort_by(f64::total_cmp);
            let med = w[w.len() / 2];
            med > 0.0 && v[i] > med * 2.0
        })
        .collect()
}

fn month_year(t: f64) -> String {
    use chrono::TimeZone;
    chrono::Utc.timestamp_opt(t as i64, 0).single().map(|d| d.format("%b %Y").to_string()).unwrap_or_default()
}

/// Why a company has no dividends to show (None: it has).
pub fn no_dividends(c: &Company) -> Option<String> {
    (c.dividends.is_empty() && c.fin.dividend_rate.is_none()).then(|| format!("{} doesn't pay a dividend.", c.fin.name.as_deref().unwrap_or("This company")))
}

/// The dividends' figures: [title, value].
pub fn dividend_stats(f: &Financials) -> Value {
    let pct = |v: f64, d: usize| format!("{:.*}%", d, v * 100.0);
    figures(&[
        ("Dividend Yield", f.dividend_yield.map(|y| pct(y, 2))),
        ("Annual Dividend", f.dividend_rate.map(|r| format!("{r:.2}"))),
        ("Payout Ratio", f.payout_ratio.map(|r| pct(r, 0))),
        ("Ex-Dividend Date", f.ex_dividend_date.map(day)),
        ("Payment Date", f.dividend_pay_date.map(day)),
    ])
}

/// The last 8 payments, newest first: {"title","columns","rows": [[date, amount, "Special" | null]]}.
pub fn recent_dividends(divs: &[ChartEvent]) -> Value {
    let special: Vec<f64> = specials(divs).iter().map(|d| d.time).collect();
    let rows: Vec<Value> = divs.iter().rev().take(8).map(|d| json!([day(d.time), format!("{:.4}", d.value.unwrap_or(0.0)), special.contains(&d.time).then(|| "Special")])).collect();
    json!({"title": "Recent Dividends", "columns": ["Ex-Date", "Amount"], "rows": rows})
}

/// The dividends per share, by quarter or year; its choice Adjusted / As Paid when a split came after a payment.
pub fn dividends(c: &Company, pick: &mut Pick, look: Look, now: f64) -> Value {
    let (divs, splits) = (&c.dividends, &c.splits);
    let relevant: Vec<&Split> = splits.iter().filter(|s| divs.iter().any(|d| d.time < s.date)).collect();
    let paid = pick.choice == 1 && !relevant.is_empty();
    let all = if paid { dividend_groups(&as_paid(divs, splits), pick.annual, now) } else { dividend_groups(divs, pick.annual, now) };
    let mut note = "By ex-dividend date. ".to_string();
    if relevant.is_empty() {
        note += "No splits since the first payment.";
    } else if paid {
        note += "As paid: the amount per share at the time, before later splits.";
    } else {
        let older = relevant.len() as i64 - 4;
        let kinds: Vec<String> = relevant[relevant.len().saturating_sub(4)..]
            .iter()
            .map(|s| {
                let kind = if s.factor < 1.0 {
                    "reverse split"
                } else if s.factor.round() == s.factor || (1.0 / s.factor).round() == 1.0 / s.factor {
                    "split"
                } else {
                    "spinoff or distribution booked as a split"
                };
                format!("{} {kind} ({})", s.ratio, month_year(s.date))
            })
            .collect();
        note += &format!("Adjusted to today's shares for {}", kinds.join(", "));
        note += &if older > 0 { format!(", and {older} earlier split{}.", if older == 1 { "" } else { "s" }) } else { ".".into() };
    }
    let sp = specials(divs);
    if !sp.is_empty() {
        let list: Vec<String> = sp[sp.len().saturating_sub(3)..].iter().map(|d| format!("{} {:.2}", day(d.time), d.value.unwrap_or(0.0))).collect();
        note += &format!(" Includes special dividends: {}.", list.join(", "));
    }
    let mut v = bars("Dividends per Share", &all, Format::Money, pick, false, false, "No payments in this period", look);
    v["choice"] = if relevant.is_empty() { Value::Null } else { switch(&["Adjusted", "As Paid"], paid as usize) };
    v["note"] = json!(note);
    v
}

// MARK: Statements (StatementsTab): the income statement from SEC filings

/// The income statement, the last 10 quarters or 8 years: {"title","periods","columns":[period labels, oldest first],
/// "rows":[{title, strong (a line item; false for margins), cells}],"note","empty"}.
pub fn statements(f: &Financials, annual: bool, phone: bool) -> Value {
    use crate::financials::key;
    use std::collections::BTreeMap;
    let prefix = if annual { "annual" } else { "quarterly" };
    let series = |k: &str| -> BTreeMap<String, f64> {
        let mut m = BTreeMap::new();
        for (d, v) in f.statements.get(&format!("{prefix}{k}")).into_iter().flatten() {
            m.entry(key(*d)).or_insert(*v);
        }
        m
    };
    let (rev, gp, op, ni, ep) = (series("TotalRevenue"), series("GrossProfit"), series("OperatingIncome"), series("NetIncome"), series("DilutedEPS"));
    let mut dates: BTreeMap<String, f64> = BTreeMap::new();
    let base = f.statements.get(&format!("{prefix}TotalRevenue")).or_else(|| f.statements.get(&format!("{prefix}NetIncome")));
    for (d, _) in base.into_iter().flatten() {
        dates.entry(key(*d)).or_insert(*d);
    }
    let all: Vec<&String> = dates.keys().collect();
    let keys: Vec<&String> = all[all.len().saturating_sub(if annual { 8 } else { 10 })..].to_vec();
    let margin = |m: &BTreeMap<String, f64>, k: &str| -> Option<String> {
        let (a, r) = (m.get(k)?, rev.get(k)?);
        (*r != 0.0).then(|| format!("{:.1}%", a / r * 100.0))
    };
    let money = |m: &BTreeMap<String, f64>, k: &str| m.get(k).map(|v| compact(*v));
    type Cell<'a> = Box<dyn Fn(&str) -> Option<String> + 'a>;
    let rows: Vec<(&str, Cell, bool)> = vec![
        ("Revenue", Box::new(|k| money(&rev, k)), true),
        ("Gross Profit", Box::new(|k| money(&gp, k)), true),
        ("Gross Margin", Box::new(|k| margin(&gp, k)), false),
        ("Operating Income", Box::new(|k| money(&op, k)), true),
        ("Operating Margin", Box::new(|k| margin(&op, k)), false),
        ("Net Income", Box::new(|k| money(&ni, k)), true),
        ("Net Margin", Box::new(|k| margin(&ni, k)), false),
        ("EPS Diluted (GAAP)", Box::new(|k| ep.get(k).map(|v| eps(*v))), true),
    ];
    json!({
        "title": "Income Statement", "periods": periods(annual),
        "columns": keys.iter().map(|k| period_label(dates[*k], annual, phone)).collect::<Vec<_>>(),
        "rows": rows.iter().map(|(t, cell, strong)| {
            let mut r = row(t, keys.iter().map(|k| {
                let v = cell(k);
                let tone = if v.as_ref().is_some_and(|s| s.starts_with('-')) { "down" } else if *strong { "value" } else { "secondary" };
                (v, tone)
            }));
            r["strong"] = json!(strong);
            r
        }).collect::<Vec<_>>(),
        "note": "Source: SEC EDGAR 10-Q / 10-K filings (XBRL). Q4 values are the fiscal year minus Q1–Q3.",
        "empty": keys.is_empty().then_some("No statement data (SEC filings are only available for US-listed filers)."),
    })
}

/// Generated dividends for offline screenshots: 12 years of quarterly payments growing each year, a 4:1 split three
/// years ago (payments before it in today's shares, as Yahoo gives them) and one special dividend.
pub fn demo_dividends(now: f64) -> (Vec<ChartEvent>, Vec<Split>) {
    use crate::events::EventKind;
    let q = 91.31 * 86_400.0;
    let last = now - 30.0 * 86_400.0;
    let mut divs = vec![];
    for i in 0..48 {
        let t = last - (47 - i) as f64 * q;
        let year = i / 4;
        let amount = 0.12 * 1.08f64.powi(year) * if i == 30 { 4.0 } else { 1.0 };
        divs.push(ChartEvent { time: t, kind: EventKind::Dividend, value: Some((amount * 10_000.0).round() / 10_000.0), estimate: None });
    }
    let splits = vec![Split { date: last - 12.5 * q, factor: 4.0, ratio: "4:1".into() }];
    (divs, splits)
}
/// The card of a D / E bubble (`spot`: Spot::to_json): `{"title","color","side","subtitle","loading","sections":
/// [{"heading","rows":[[name, value, color | null]]}],"notes":[text]}`. `fin`: the company's financials once in; until
/// then (`loading`) the card has what the bubble itself knows.
pub fn event_card(spot: &Value, fin: Option<&Financials>, loading: bool) -> Value {
    use crate::events::day_label;
    let n = |k: &str| spot[k].as_f64();
    let (t, value, estimate) = (n("time").unwrap_or(0.0), n("value"), n("estimate"));
    let money = |v: Option<f64>| v.map(|x| format!("{x:.2}")).unwrap_or_else(|| "n/a".into());
    let big = |v: Option<f64>| v.map(compact).unwrap_or_else(|| "n/a".into());
    let row = |name: &str, v: String| json!([name, v, null]);
    let surprise = |a: Option<f64>, e: Option<f64>, dollars: bool| -> Option<Value> {
        let (a, e) = (a?, e.filter(|e| *e != 0.0)?);
        let d = a - e;
        let by = if dollars { format!("{}{:.2}", if d >= 0.0 { "+" } else { "−" }, d.abs()) } else { format!("{}{}", if d >= 0.0 { "+" } else { "−" }, compact(d.abs())) };
        Some(json!([SURPRISE, format!("{by} ({}{:.1}%)", if d >= 0.0 { "+" } else { "−" }, (d / e * 100.0).abs()), if d >= 0.0 { GREEN } else { RED }]))
    };
    let section = |heading: Option<&str>, rows: Vec<Value>| json!({"heading": heading, "rows": rows});
    let (mut sections, mut notes, mut side) = (vec![], vec![], None);
    let (title, subtitle) = match spot["kind"].as_str().unwrap_or("") {
        "dividend" => {
            let mut rows = vec![
                row("Ex-Dividend Date", day_label(t)),
                row("Amount per Share", value.map(|v| crate::format::printf_g(v, 6)).unwrap_or_else(|| "n/a".into())),
            ];
            if let Some(f) = fin {
                if let (Some(ex), Some(pay)) = (f.ex_dividend_date, f.dividend_pay_date) {
                    if (ex - t).abs() < 4.0 * 86_400.0 {
                        rows.push(row("Payment Date", day_label(pay + 43_200.0)));
                    }
                }
                rows.extend(f.dividend_yield.map(|y| row("Current Yield", format!("{:.2}%", y * 100.0))));
                rows.extend(f.dividend_rate.map(|r| row("Annual Rate", format!("{r:.2}"))));
            }
            sections.push(section(None, rows));
            (if spot["ahead"] == true { "Upcoming Dividend" } else { "Dividend" }, None)
        }
        "upcoming" => {
            let when = day_label(fin.and_then(|f| f.next_earnings).unwrap_or(t));
            if let Some(p) = fin.and_then(|f| f.upcoming_quarter()) {
                side = Some(quarter_label(p.end));
                for (heading, e, dollars) in [("EPS Estimate", &p.eps_est, true), ("Revenue Estimate", &p.rev_est, false)] {
                    let say = |v: Option<f64>| if dollars { money(v) } else { big(v) };
                    let (lo, hi) = (e.as_ref().and_then(|e| e.low), e.as_ref().and_then(|e| e.high));
                    sections.push(section(Some(heading), vec![
                        row("Average", say(e.as_ref().and_then(|e| e.avg))),
                        row("Low – High", if lo.is_some() || hi.is_some() { format!("{} – {}", say(lo), say(hi)) } else { "n/a".into() }),
                        row("Analysts", e.as_ref().and_then(|e| e.count).map(|c| c.to_string()).unwrap_or_else(|| "n/a".into())),
                    ]));
                }
            }
            let guess = if fin.is_some_and(|f| f.next_earnings_is_estimate) { " (estimated date)" } else { "" };
            ("Next Earnings", Some(format!("Expected {when}{guess}")))
        }
        _ => {
            let p = fin.and_then(|f| f.quarter_reported_on(t));
            let (eps, est) = (p.and_then(|p| p.eps()).or(value), p.and_then(|p| p.eps_est.as_ref()?.avg).or(estimate));
            if eps.is_some() || est.is_some() {
                let mut rows = vec![row(REPORTED, money(eps)), row(ESTIMATE, money(est))];
                rows.extend(surprise(eps, est, true));
                sections.push(section(Some("EPS"), rows));
            }
            if let Some(p) = p {
                side = Some(quarter_label(p.end));
                let rev = p.rev_est.as_ref().and_then(|e| e.avg);
                let mut rows = vec![row(REPORTED, big(p.revenue)), row(ESTIMATE, big(rev))];
                rows.extend(surprise(p.revenue, rev, false));
                sections.push(section(Some("Revenue"), rows));
                if p.revenue_from_release {
                    notes.push("Revenue from the earnings release; the quarterly filing isn't out yet.");
                }
                if est.is_none() || rev.is_none() {
                    notes.push("Free sources only keep estimates for recent quarters.");
                }
            } else if !loading && sections.is_empty() {
                notes.push("No reported figures for this quarter in Yahoo's free data.");
            }
            let ending = p.map(|p| format!(" · period ending {}", day_label(p.end + 43_200.0))).unwrap_or_default();
            ("Earnings", Some(format!("Reported {}{ending}", day_label(t))))
        }
    };
    json!({"title": title, "color": spot["color"], "side": side, "subtitle": subtitle, "loading": loading, "sections": sections, "notes": notes})
}

