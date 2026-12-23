//! The Financials window, for every app: its tabs and words (`words`) and each tab's content (`page`): the overview's
//! stats, metric cards (EPS, revenue, dividends) with their chart's draw list, table rows and tooltips, the estimates
//! fan, and the income statement. The apps only lay it out.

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

/// The tabs in order: id, name, a phone's short name (all five fit its width).
const TABS: [(&str, &str, &str); 5] = [
    ("overview", "Overview", "Overview"),
    ("earnings", "Earnings", "EPS"),
    ("estimates", "Estimates", "Estimates"),
    ("dividends", "Dividends", "Dividends"),
    ("statements", "Statements", "Income"),
];

/// A tab by its id or name in any case (an agent's `tab`, the saved "fin.tab"); the shipped one otherwise.
pub fn tab_id(s: Option<&str>) -> &'static str {
    let find = |s: &str| TABS.iter().find(|t| t.0.eq_ignore_ascii_case(s.trim()) || t.1.eq_ignore_ascii_case(s.trim())).map(|t| t.0);
    s.and_then(find).or_else(|| find(crate::prefs::defaults::FINANCIALS_TAB)).unwrap_or("earnings")
}

/// The window's words: its tabs ([id, name, "source" when the page's source goes under it: the statement has its own]) and the one to open on (`tab`: what was asked for or saved), and every
/// label that isn't part of a page.
pub fn words(phone: bool, tab: Option<&str>) -> Value {
    json!({
        "title": "Financials", "tabs": TABS.iter().map(|t| json!([t.0, if phone { t.2 } else { t.1 }, if t.0 == "statements" { "" } else { "source" }])).collect::<Vec<_>>(), "tab": tab_id(tab),
        "refreshing": "Refreshing…", "quarterly": "Quarterly", "annual": "Annual", "eps": "EPS", "revenue": "Revenue",
        "earlier": "Earlier Periods", "later": "Later Periods",
        "recent": "Recent Dividends", "exDate": "Ex-Date", "amount": "Amount", "special": "Special",
    })
}

/// The window's title: the company's name once known, else its symbol.
pub fn window_title(name: Option<&str>, symbol: &str) -> String {
    format!("{} · Financials", name.map(String::from).unwrap_or_else(|| crate::symbols::display(symbol)))
}

/// The heading of the window when a symbol has no financials.
pub fn none_for(symbol: &str) -> String {
    format!("No financials available for {}", crate::symbols::display(symbol))
}

/// How many periods a bar chart shows: a phone fits fewer before their labels overlap.
pub fn window(annual: bool, phone: bool) -> usize {
    match (annual, phone) {
        (true, false) => 7,
        (false, false) => 10,
        (true, true) => 5,
        (false, true) => 6,
    }
}

/// One tab's content, by the window's query `v`: "tab" (a tab's id; the earnings tab's cards are "eps" and "revenue"),
/// "annual", "basis", "shift", "metric" ("eps" | "revenue", estimates), "w", "dark", "hover", "phone". The company's
/// name and the sources come with every tab.
pub fn page(f: &Financials, divs: &[ChartEvent], splits: &[Split], symbol: &str, v: &Value, now: f64) -> Value {
    let on = |k: &str| v[k].as_bool().unwrap_or(false);
    let n = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
    let (annual, dark, phone) = (on("annual"), on("dark"), on("phone"));
    let w = v["w"].as_f64().unwrap_or(600.0);
    let hover = v["hover"].as_u64().map(|h| h as usize);
    let mut r = match v["tab"].as_str().unwrap_or("overview") {
        t @ ("eps" | "revenue") => metric(f, t, annual, n("basis"), n("shift"), window(annual, phone), w, dark, hover, phone),
        "estimates" => estimates(f, v["metric"].as_str() == Some("revenue"), annual, w, dark, hover, phone),
        "dividends" => dividends(f, divs, splits, annual, n("basis"), n("shift"), window(annual, phone), w, dark, hover, now),
        "statements" => statements(f, annual, phone),
        _ => overview(f, w, dark, phone, hover.map(|h| (n("chart"), h))),
    };
    r["name"] = json!(f.name.clone().unwrap_or_else(|| crate::symbols::display(symbol)));
    r["windowTitle"] = json!(window_title(f.name.as_deref(), symbol));
    r["source"] = json!(source_note(f));
    r
}

/// What a bar card shows around its chart: the rows under the bars, the legend, and how far the arrows go.
fn card_extras(v: &mut Value, visible: &[BarGroup], f: Format, est: bool, surprise: bool, shift: usize, max: usize, window: usize) {
    let row = |title: &str, cell: &dyn Fn(&BarGroup) -> (Option<String>, &'static str)| {
        json!({"title": title, "cells": visible.iter().map(|g| { let (t, tone) = cell(g); json!({"text": t, "tone": if t.is_some() { tone } else { "secondary" }}) }).collect::<Vec<_>>()})
    };
    let mut rows = vec![row(REPORTED, &|g| (g.reported.map(|x| f.apply(x)), "value"))];
    if est {
        rows.push(row(ESTIMATE, &|g| (g.estimate.map(|x| f.apply(x)), "secondary")));
    }
    if surprise {
        rows.push(row(SURPRISE, &|g| (g.surprise_text(), if g.surprise().is_some_and(|s| s < 0.0) { "down" } else { "up" })));
    }
    v["rows"] = json!(rows);
    v["legend"] = if est { json!([[REPORTED, BLUE], [ESTIMATE, GREY]]) } else { json!([]) };
    let step = (window / 2).max(1);
    v["earlier"] = json!((shift < max).then(|| (shift + step).min(max)));
    v["later"] = json!((shift > 0).then(|| shift.saturating_sub(step)));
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

    fn to_json(&self, f: Format) -> Value {
        json!({
            "label": self.label, "reported": self.reported, "estimate": self.estimate, "forecast": self.forecast,
            "reportedText": self.reported.map(|v| f.apply(v)), "estimateText": self.estimate.map(|v| f.apply(v)),
            "surprise": self.surprise(), "surpriseText": self.surprise_text(), "tip": self.tip(f),
        })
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

/// Which of a chart's `n` columns is at `x`, in a chart `w` wide with its axis on the right (None: beside them).
pub fn column_at(x: f64, w: f64, axis: f64, n: usize) -> Option<usize> {
    let plot = (w - axis).max(10.0);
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

const OVERVIEW_H: f64 = 170.0;

/// One of the overview's compact charts: the last 8 quarters of a metric.
pub struct OverviewChart {
    pub title: &'static str,
    /// What it says without any data.
    pub empty: &'static str,
    pub groups: Vec<BarGroup>,
    pub format: Format,
}

impl OverviewChart {
    pub fn ops(&self, w: f64, dark: bool, hover: Option<usize>) -> Vec<Op> {
        bar_chart(&self.groups, self.format, w, OVERVIEW_H, dark, hover, true)
    }
}

pub fn overview_charts(f: &Financials, phone: bool) -> [OverviewChart; 2] {
    let last8 = |g: Vec<BarGroup>| g[g.len().saturating_sub(8)..].to_vec();
    [
        OverviewChart { title: "Revenue (Quarterly)", empty: "No revenue data", format: Format::Compact, groups: last8(groups(&f.quarterly, false, phone, |p| (p.revenue, p.rev_est.as_ref().and_then(|e| e.avg)))) },
        OverviewChart { title: "EPS, Adjusted (Quarterly)", empty: "No EPS data", format: Format::Eps, groups: last8(groups(&f.quarterly, false, phone, |p| (p.eps_actual, p.eps_est.as_ref().and_then(|e| e.avg)))) },
    ]
}

/// The overview: stats, the next report's consensus, and two compact charts (last 8 quarters of revenue and EPS).
/// `hover`: the chart and its group under the pointer.
pub fn overview(f: &Financials, w: f64, dark: bool, phone: bool, hover: Option<(usize, usize)>) -> Value {
    let p2 = |v: f64| format!("{v:.2}");
    let stats = [
        ("Market Cap", f.market_cap.map(compact)),
        ("P/E (TTM)", f.trailing_pe.map(p2)),
        ("Forward P/E", f.forward_pe.map(p2)),
        ("EPS TTM (GAAP)", f.trailing_eps.map(eps)),
        ("Forward EPS (Adj.)", f.forward_eps.map(eps)),
        ("Next Earnings", f.next_earnings.map(|t| day(t) + if f.next_earnings_is_estimate { " (Est.)" } else { "" })),
        ("Dividend Yield", f.dividend_yield.filter(|y| *y > 0.0).map(|y| format!("{:.2}%", y * 100.0))),
    ];
    let hover = |i: usize| hover.filter(|(c, _)| *c == i).map(|(_, g)| g);
    let charts: Vec<Value> = overview_charts(f, phone)
        .iter()
        .enumerate()
        .map(|(i, c)| json!({"title": c.title, "groups": c.groups.iter().map(|x| x.to_json(c.format)).collect::<Vec<_>>(), "height": OVERVIEW_H, "axisWidth": AXIS_W, "empty": c.groups.is_empty().then_some(c.empty),
            "ops": if c.groups.is_empty() { String::new() } else { crate::session::ops_json(&c.ops(w, dark, hover(i))) }}))
        .collect();
    let next = f.upcoming_quarter().map(|up| {
        let mut lines = vec![];
        if let Some(e) = up.eps_est.as_ref().and_then(|e| e.avg) {
            lines.push(format!("EPS consensus {}{}", eps(e), range_text(up.eps_est.as_ref(), Format::Eps)));
        }
        if let Some(r) = up.rev_est.as_ref().and_then(|e| e.avg) {
            lines.push(format!("Revenue consensus {}{}", compact(r), range_text(up.rev_est.as_ref(), Format::Compact)));
        }
        json!({"title": format!("Next Report{}", f.next_earnings.map(|t| format!(" · {}", day(t))).unwrap_or_default()), "lines": lines})
    });
    json!({
        "stats": stats.iter().map(|(k, v)| json!([k, v.clone().unwrap_or("—".into())])).collect::<Vec<_>>(),
        "charts": charts,
        "next": next,
        "source": source_note(f),
    })
}

/// A metric card (MetricCard): "eps" (bases Adjusted / GAAP when adjusted EPS exists) or "revenue", quarterly or annual,
/// `shift` periods back from the latest, `window` periods wide. "rows": [{title, cells: [{text|null, tone}]}] go under
/// the bars; a tone is "value", "secondary", "up" or "down". "earlier" and "later": the shift each arrow goes to, or
/// null at its end. A group's "tip": its tooltip's lines, [text, tone] ("title" first).
#[allow(clippy::too_many_arguments)]
pub fn metric(f: &Financials, which: &str, annual: bool, basis: usize, shift: usize, window: usize, w: f64, dark: bool, hover: Option<usize>, phone: bool) -> Value {
    let (mut v, ops) = metric_parts(f, which, annual, basis, shift, window, w, dark, hover, phone);
    v["ops"] = json!(crate::session::ops_json(&ops));
    v
}

/// `metric` without the draw list serialized: the card's JSON and the chart's ops.
#[allow(clippy::too_many_arguments)]
pub fn metric_parts(f: &Financials, which: &str, annual: bool, basis: usize, shift: usize, window: usize, w: f64, dark: bool, hover: Option<usize>, phone: bool) -> (Value, Vec<Op>) {
    let periods = if annual { &f.annual } else { &f.quarterly };
    let adjusted = has_adjusted(f);
    let (title, bases, fm): (&str, Vec<&str>, Format) = if which == "revenue" { ("Revenue", vec![], Format::Compact) } else { ("EPS", if adjusted { vec!["Adjusted", "GAAP"] } else { vec!["GAAP"] }, Format::Eps) };
    let make = |b: usize| {
        if which == "revenue" {
            groups(periods, annual, phone, |p| (p.revenue, p.rev_est.as_ref().and_then(|e| e.avg)))
        } else {
            let adj = adjusted && b == 0;
            groups(periods, annual, phone, |p| (if adj { p.eps_actual } else { p.eps_gaap }, p.eps_est.as_ref().and_then(|e| e.avg)))
        }
    };
    // A basis without reported values (annual adjusted EPS isn't in the free data): the first one that has them.
    let mut basis = basis.min(bases.len().saturating_sub(1));
    if !make(basis).iter().any(|g| g.reported.is_some()) {
        if let Some(b) = (0..bases.len()).find(|b| make(*b).iter().any(|g| g.reported.is_some())) {
            basis = b;
        }
    }
    let all = make(basis);
    let max_shift = all.len().saturating_sub(window);
    let s = shift.min(max_shift);
    let end = all.len() - s;
    let visible: Vec<BarGroup> = all[end.saturating_sub(window)..end].to_vec();
    let has_est = all.iter().any(|g| g.estimate.is_some());
    let surprise = which == "revenue" || (adjusted && basis == 0);
    let note = if which == "revenue" {
        f.from_sec.then_some("Reported revenue from SEC 10-Q/10-K filings (Q4 = fiscal year minus Q1–Q3). Estimates: Yahoo consensus.")
    } else if adjusted && basis == 0 {
        Some("Adjusted (non-GAAP) EPS as reported to analysts; Yahoo's free data has the last 4 quarters. Switch to GAAP for 10 years of filings.")
    } else {
        Some("GAAP diluted EPS from SEC filings. Estimates are analysts' adjusted EPS, so surprises vs GAAP aren't shown.")
    };
    let mut v = json!({
        "title": title, "bases": if bases.len() > 1 { bases } else { vec![] }, "basis": basis, "annual": annual, "shift": s, "maxShift": max_shift,
        "groups": visible.iter().map(|g| g.to_json(fm)).collect::<Vec<_>>(),
        "height": 210, "axisWidth": AXIS_W,
        "note": note, "empty": visible.is_empty().then(|| if which == "revenue" { "No revenue data" } else { "No EPS data" }),
    });
    card_extras(&mut v, &visible, fm, has_est, surprise && has_est, s, max_shift, window);
    (v, bar_chart(&visible, fm, w, 210.0, dark, hover, false))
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

/// Visible slice of `all`: `window` groups ending `shift` before the latest (shift clamped). (visible, shift, max shift)
fn window_of(all: &[BarGroup], shift: usize, window: usize) -> (Vec<BarGroup>, usize, usize) {
    let max_shift = all.len().saturating_sub(window);
    let s = shift.min(max_shift);
    let end = all.len() - s;
    (all[end.saturating_sub(window)..end].to_vec(), s, max_shift)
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

/// The estimates card: `revenue` false for EPS. JSON: {"metric","annual","points":[{label, forecast, actual, avg,
/// high, low, count, tip}], "rows":[{title, cells:[{text|null, tone}]}] (Actual, Average, High, Low, # Est., one cell per
/// point), "legend":[[title, color, dashed]], "height", "axisWidth", "footnote", "empty"} and the chart's ops.
#[allow(clippy::too_many_arguments)]
pub fn estimates_parts(f: &Financials, revenue: bool, annual: bool, w: f64, dark: bool, hover: Option<usize>, phone: bool) -> (Value, Vec<Op>) {
    let pts = fan_points(f, revenue, annual, phone);
    let fm = if revenue { Format::Compact } else { Format::Eps };
    let empty = pts.iter().all(|p| p.actual.is_none() && p.est.as_ref().and_then(|e| e.avg).is_none());
    let t = |v: Option<f64>| v.map(|v| fm.apply(v));
    let points: Vec<Value> = pts
        .iter()
        .map(|p| {
            let e = p.est.clone().unwrap_or_default();
            let mut tip = vec![json!([p.label, "title"])];
            for (k, v, tone) in [("Actual", p.actual, "value"), ("Average", e.avg, "value"), ("High", e.high, "up"), ("Low", e.low, "down")] {
                tip.extend(v.map(|v| json!([format!("{k}  {}", fm.apply(v)), tone])));
            }
            tip.extend(e.count.map(|c| json!([format!("{c} analysts"), "secondary"])));
            json!({"label": p.label, "forecast": p.actual.is_none(), "actual": p.actual, "avg": e.avg, "high": e.high, "low": e.low, "count": e.count, "tip": tip})
        })
        .collect();
    let row = |title: &str, cell: &dyn Fn(&FanPoint) -> Option<String>| json!({"title": title, "cells": pts.iter().map(|p| { let t = cell(p); json!({"text": t, "tone": if t.is_some() { "value" } else { "secondary" }}) }).collect::<Vec<_>>()});
    let rows = vec![
        row("Actual", &|p| t(p.actual)),
        row("Average", &|p| t(p.est.as_ref().and_then(|e| e.avg))),
        row("High", &|p| t(p.est.as_ref().and_then(|e| e.high))),
        row("Low", &|p| t(p.est.as_ref().and_then(|e| e.low))),
        row("# Est.", &|p| p.est.as_ref().and_then(|e| e.count).map(|c| c.to_string())),
    ];
    let note = estimates_footnote(f, revenue, annual);
    let v = json!({
        "metric": if revenue { "revenue" } else { "eps" }, "annual": annual, "points": points, "rows": rows,
        "legend": [["Actual", BLUE, false], ["Average Estimate", ORANGE, true], ["High", GREEN, false], ["Low", RED, false]],
        "height": 260, "axisWidth": AXIS_W, "footnote": note, "empty": empty.then_some("No estimates available"),
    });
    (v, if empty { vec![] } else { fan_chart(&pts, fm, w, 260.0, dark, hover) })
}

/// The estimates card's footnote: the sources and how far their consensus reaches, nothing extrapolated.
pub fn estimates_footnote(f: &Financials, revenue: bool, annual: bool) -> String {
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

/// `estimates_parts` with the draw list serialized as "ops".
pub fn estimates(f: &Financials, revenue: bool, annual: bool, w: f64, dark: bool, hover: Option<usize>, phone: bool) -> Value {
    let (mut v, ops) = estimates_parts(f, revenue, annual, w, dark, hover, phone);
    v["ops"] = json!(crate::session::ops_json(&ops));
    v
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

/// The dividends tab. JSON in the metric card's shape ("title" Dividends per share, "bases" Adjusted / As paid when a
/// split came after a payment, "basis", "annual", "shift", "maxShift", "groups", "height", "axisWidth",
/// "rows", "legend", "earlier", "later", "note") plus "stats" ([[title, value]]: yield, annual dividend, payout
/// ratio, ex-dividend and payment dates), "recent" ([{date, amount, special}], newest first, 8) and "empty" (the
/// "doesn't pay a dividend" line, or null); and the chart's ops.
#[allow(clippy::too_many_arguments)]
pub fn dividends_parts(f: &Financials, divs: &[ChartEvent], splits: &[Split], annual: bool, basis: usize, shift: usize, window: usize, w: f64, dark: bool, hover: Option<usize>, now: f64) -> (Value, Vec<Op>) {
    if divs.is_empty() && f.dividend_rate.is_none() {
        let v = json!({"empty": format!("{} doesn't pay a dividend.", f.name.clone().unwrap_or_else(|| "This company".into())), "stats": [], "recent": [], "groups": [], "bases": [], "basis": 0, "annual": annual, "shift": 0, "maxShift": 0, "title": "Dividends per Share", "height": 210, "axisWidth": AXIS_W, "rows": [], "legend": [], "earlier": null, "later": null, "note": null});
        return (v, vec![]);
    }
    let pct = |v: f64, d: usize| format!("{:.*}%", d, v * 100.0);
    let stats = [
        ("Dividend Yield", f.dividend_yield.map(|y| pct(y, 2))),
        ("Annual Dividend", f.dividend_rate.map(|r| format!("{r:.2}"))),
        ("Payout Ratio", f.payout_ratio.map(|r| pct(r, 0))),
        ("Ex-Dividend Date", f.ex_dividend_date.map(day)),
        ("Payment Date", f.dividend_pay_date.map(day)),
    ];
    let relevant: Vec<&Split> = splits.iter().filter(|s| divs.iter().any(|d| d.time < s.date)).collect();
    let bases: Vec<&str> = if relevant.is_empty() { vec![] } else { vec!["Adjusted", "As Paid"] };
    let basis = if bases.is_empty() { 0 } else { basis.min(1) };
    let paid;
    let series = if basis == 1 {
        paid = as_paid(divs, splits);
        &paid[..]
    } else {
        divs
    };
    let all = dividend_groups(series, annual, now);
    let (visible, s, max_shift) = window_of(&all, shift, window);
    let mut note = "By ex-dividend date. ".to_string();
    if relevant.is_empty() {
        note += "No splits since the first payment.";
    } else if basis == 1 {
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
    let special_times: Vec<f64> = sp.iter().map(|d| d.time).collect();
    let recent: Vec<Value> = divs.iter().rev().take(8).map(|d| json!({"date": day(d.time), "amount": format!("{:.4}", d.value.unwrap_or(0.0)), "special": special_times.contains(&d.time)})).collect();
    let fm = Format::Money;
    let mut v = json!({
        "title": "Dividends per Share", "bases": bases, "basis": basis, "annual": annual, "shift": s, "maxShift": max_shift,
        "groups": visible.iter().map(|g| g.to_json(fm)).collect::<Vec<_>>(),
        "height": 210, "axisWidth": AXIS_W, "note": note,
        "stats": stats.iter().map(|(k, v)| json!([k, v.clone().unwrap_or("—".into())])).collect::<Vec<_>>(),
        "recent": recent, "empty": null,
    });
    card_extras(&mut v, &visible, fm, false, false, s, max_shift, window);
    (v, bar_chart(&visible, fm, w, 210.0, dark, hover, false))
}

/// `dividends_parts` with the draw list serialized as "ops".
#[allow(clippy::too_many_arguments)]
pub fn dividends(f: &Financials, divs: &[ChartEvent], splits: &[Split], annual: bool, basis: usize, shift: usize, window: usize, w: f64, dark: bool, hover: Option<usize>, now: f64) -> Value {
    let (mut v, ops) = dividends_parts(f, divs, splits, annual, basis, shift, window, w, dark, hover, now);
    v["ops"] = json!(if ops.is_empty() { String::new() } else { crate::session::ops_json(&ops) });
    v
}

// MARK: Statements (StatementsTab): the income statement from SEC filings

/// The income statement, the last 10 quarters or 8 years. JSON: {"title","annual","columns":[period labels, oldest
/// first],"rows":[{title, strong (a line item; false for margins), cells:[{text|null, tone}]}],"footnote","empty"}.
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
        "title": "Income Statement", "annual": annual,
        "columns": keys.iter().map(|k| period_label(dates[*k], annual, phone)).collect::<Vec<_>>(),
        "rows": rows.iter().map(|(t, cell, strong)| json!({"title": t, "strong": strong, "cells": keys.iter().map(|k| {
            let v = cell(k);
            json!({"text": v, "tone": match v.as_deref() {
                Some(s) if s.starts_with('-') => "down",
                Some(_) if *strong => "value",
                _ => "secondary",
            }})
        }).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "footnote": "Source: SEC EDGAR 10-Q / 10-K filings (XBRL). Q4 values are the fiscal year minus Q1–Q3.",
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
        let by = if dollars { format!("{d:+.2}") } else { format!("{}{}", if d >= 0.0 { "+" } else { "−" }, compact(d.abs())) };
        Some(json!([SURPRISE, format!("{by} ({:+.1}%)", d / e.abs() * 100.0), if d >= 0.0 { GREEN } else { RED }]))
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

