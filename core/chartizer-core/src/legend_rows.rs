//! The chart's legend: the symbol and OHLC line, then the moving-average set with each average's value in its color,
//! each overlay indicator with its lines' values, and the volume, all read at the bar under the crosshair (else the
//! latest); then the earnings and dividends of that bar, and the time zone's short name for the axis corner. An
//! indicator in a pane of its own has its row at the top of that pane. Every row carries the buttons it shows under the
//! pointer (hide, move, settings, remove).

use crate::chart::{measure_text, Face, Weight};
use crate::format::{compact, fmt};
use crate::session::Session;
use serde_json::{json, Value};

impl Session {
    /// The axis corner's texts, as `legend_rows` gives them.
    pub fn zone_corner(&self) -> Value {
        let now = crate::unix_now();
        let title = crate::timezones::title(&self.prefs.time_zone, &self.symbol);
        json!({
            "zone": crate::timezones::abbr(crate::timezones::zone(&self.prefs.time_zone, &self.symbol), now),
            "zone2": self.own_second_zone().map(|z| crate::timezones::abbr(z, now)),
            "zoneTip": crate::words::named("zoneTip", &title), "zoneTitle": title,
        })
    }

    fn put_zone(&self, out: &mut Value) {
        for (k, v) in self.zone_corner().as_object().into_iter().flatten() {
            out[k] = v.clone();
        }
    }

    /// "legendRows": `legend_rows` for a chart about to be drawn at `size` [w, h] (absent: as last drawn). `editable`
    /// false (a grid's other charts): no buttons that change the chart.
    pub fn legend_command(&mut self, v: &Value) -> Value {
        let two = |v: &Value| Some((v[0].as_f64()?, v[1].as_f64()?));
        if let Some(size) = two(&v["size"]) {
            self.size = size;
        }
        self.fit_visible_vwap();
        self.rows_for(v["editable"].as_bool() != Some(false))
    }

    /// The first line: `{"runs":[[text, color | null, dim]]}`. A narrow chart has the prices only (its symbol
    /// is in the header), a grid's (`cell`) the symbol and timeframe too; one too narrow for four prices has the close.
    fn legend_head(&self, i: Option<usize>, cell: bool) -> Value {
        let room = self.chart.plot_rect(self.size.0, self.size.1).w;
        let narrow = room < NARROW;
        let symbol = crate::symbols::display(&self.symbol);
        let name = crate::names::legend_label(&self.symbol, crate::names::now()).filter(|_| !narrow);
        let mut runs = vec![];
        if !narrow || cell || i.is_none() {
            let title: Vec<String> = [Some(symbol), name, Some(self.interval.name().to_string())].into_iter().flatten().collect();
            runs.push(json!([title.join(" · "), null, true]));
        }
        if self.loading && !self.chart.bars.is_empty() {
            // Bars kept from earlier: no numbers of theirs until the new ones are in.
            runs.push(json!([crate::words::w("loading"), null, true]));
        } else if let Some(b) = i.and_then(|i| self.chart.bars.get(i)) {
            let prices = [("O", b.open), ("H", b.high), ("L", b.low), ("C", b.close)].map(|(k, x)| [json!([k, null, true]), json!([fmt(x), null, false])]);
            // (12 points a letter, 6 between two texts; the apps shrink the line to 80% before they cut it.)
            let wide = |runs: &[Value]| runs.iter().map(|r| measure_text(r[0].as_str().unwrap_or(""), 12.0, Weight::Regular, Face::Digits).0 + 6.0).sum::<f64>();
            let fit = (wide(&runs) + wide(prices.as_flattened())) * 0.8 < room - 16.0;
            runs.extend(prices.into_iter().skip(if fit { 0 } else { 3 }).flatten());
            if !narrow {
                let (c, pc) = crate::legend::change(&self.chart.bars, i.unwrap_or(0));
                let (text, dir) = crate::format::move_text(c, pc, b.close);
                let color = match dir { 1 => Some(&self.chart.theme.up), -1 => Some(&self.chart.theme.down), _ => None };
                runs.push(json!([text, color, false]));
                if self.chart.close_only {
                    runs.push(json!(["Close Only", null, true]));
                }
            }
        }
        json!({"runs": runs})
    }

    /// The chart for a screen reader: its symbol, timeframe, the bar under the crosshair (else the last) and the time in view.
    pub fn spoken(&self) -> String {
        let symbol = crate::symbols::display(&self.symbol);
        let name = crate::names::legend_label(&self.symbol, crate::names::now());
        let title: Vec<String> = [Some(symbol), name, Some(self.interval.long_name())].into_iter().flatten().collect();
        let bars = &self.chart.bars;
        let Some(last) = bars.len().checked_sub(1) else {
            let said = [title.join(", "), self.empty_title().to_string(), self.load_error.clone().unwrap_or_default()];
            return said.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(". ");
        };
        let i = self.chart.legend_index(self.size.0, self.size.1).unwrap_or(last);
        let (c, pc) = crate::legend::change(bars, i);
        let (mv, _) = crate::format::move_text(c, pc, bars[i].close);
        let at = if i == last { "last".into() } else { self.chart.date_label(bars[i].time) };
        let mut out = format!("{}. {at} {}, {mv}.", title.join(", "), fmt(bars[i].close));
        let times: Vec<f64> = bars.iter().map(|b| b.time).collect();
        if let Some((s, e)) = crate::viewport::view_times(&times, self.chart.visible_count, self.chart.right_offset) {
            out += &format!(" {} to {}.", self.chart.date_label(s), self.chart.date_label(e));
        }
        out
    }

    /// The first line as plain text ("SPY · W    O 1.00  H …").
    pub fn legend(&self) -> String {
        let i = self.chart.bars.len().checked_sub(1).map(|n| self.chart.legend_index(self.size.0, self.size.1).unwrap_or(n));
        let head = self.legend_head(i, true);
        let mut out = String::new();
        for (k, r) in head["runs"].as_array().into_iter().flatten().enumerate() {
            let sep = match (k, r[0].as_str().unwrap_or("").len()) { (0, _) => "", (1, _) => "    ", (k, _) if k % 2 == 0 && k < 9 => " ", _ => "  " };
            out.push_str(sep);
            out.push_str(r[0].as_str().unwrap_or(""));
        }
        out
    }

    /// "legendLines": the whole legend as lines of text, for a chart that isn't the live one (a grid's others; a click
    /// makes it live, with the rows' buttons): `tools` the floating drawing tools' box over it (or null) →
    /// {"lines":[{"x","y" (the line's middle, in the chart),"width","runs"}]}.
    pub fn legend_lines(&mut self, v: &Value) -> Value {
        let n = |v: &Value| v.as_f64().unwrap_or(0.0);
        let tools = crate::chart::Rect::from_json(&v["tools"]);
        self.fit_visible_vwap();
        let l = self.rows_for(false);
        let i = self.chart.bars.len().checked_sub(1).map(|n| self.chart.legend_index(self.size.0, self.size.1).unwrap_or(n));
        let plot = self.chart.plot_rect(self.size.0, self.size.1);
        const H: f64 = 18.0;
        let runs = |r: &Value| -> Vec<Value> {
            let hidden = r["hidden"] == true;
            let mut out = vec![];
            if let Some(c) = r["dot"].as_str() {
                out.push(json!(["●", c, hidden]));
            }
            if r["title"].is_string() {
                out.push(json!([r["title"], null, true]));
            }
            out.extend(r["values"].as_array().into_iter().flatten().map(|x| json!([x["text"], x["color"], hidden || x["dim"] == true])));
            if r["note"].is_string() {
                out.push(json!([r["note"], null, true]));
            }
            out
        };
        let mut main: Vec<Vec<Value>> = vec![self.legend_head(i, true)["runs"].as_array().cloned().unwrap_or_default()];
        let rows = l["rows"].as_array().cloned().unwrap_or_default();
        if l["fold"]["folded"] == true {
            main.push(vec![json!([l["fold"]["count"], null, true])]);
        }
        main.extend(rows.iter().chain(l["compares"].as_array().into_iter().flatten()).chain(l["events"].as_array().into_iter().flatten()).map(runs));
        let mut lines = vec![];
        let mut put = |top: f64, left: f64, runs: Vec<Value>| {
            let width = plot.max_x() - left - 4.0;
            if width > 20.0 {
                lines.push(json!({"x": left, "y": top + H / 2.0, "width": width, "runs": runs}));
            }
        };
        let left = crate::legend::inset(tools, 8.0, plot.y + 4.0, main.len() as f64 * H);
        for (k, r) in main.into_iter().enumerate() {
            put(plot.y + 4.0 + k as f64 * H, left, r);
        }
        for p in l["panes"].as_array().into_iter().flatten() {
            let top = n(&p["y"]) + 1.0;
            put(top, crate::legend::inset(tools, 8.0, top, H), runs(p));
        }
        json!({"lines": lines})
    }

    /// `{"head": `legend_head`, "rows":[{"key","title","hidden","values":[{"text","color","dim"}],"buttons"}],
    /// "panes":[the same with "y", "note","noteDetail"], "compares":[the same with "dot", its line's color],
    /// "events":[a row of "values" alone], "fold":{"folded","count" (the text shown while they are),"tip"} | null}`:
    /// `key` is the row's series ("ma", "st:<id>", "volume": what `prefs.hidden` and the visual order call it),
    /// `hidden` whether it is hidden from the chart (the row stays, greyed), `color` a value's "#RRGGBB" in the chart's
    /// theme (absent: the text color), `dim` an average hidden on its own. `buttons` are menus::legend_buttons' (their
    /// ids are the legend menu's, so the same code runs both), `tip` what its numbers are and why there are none (null:
    /// nothing to say), `selected` whether it is the selected line, `y` a pane's top in the chart, `tap` the button a
    /// finger's tap runs (null: it opens the row's menu), `eye` the button that shows a hidden row again, `fold` the
    /// line that folds the rows away ("foldLegend"; none: no rows).
    ///
    /// With them the axis corner's texts (TimeZoneCornerButton): `zone` the chart zone's short name ("ET", "UTC+9"),
    /// `zone2` your own zone's when the time axis shows it too, `zoneTitle` the setting spelled out,
    /// `zoneTip` the same as the corner's tooltip.
    pub fn legend_rows(&self) -> Value {
        self.rows_for(true)
    }

    fn rows_for(&self, editable: bool) -> Value {
        let bars = &self.chart.bars;
        if bars.is_empty() {
            let mut out = json!({"head": self.legend_head(None, false), "rows": [], "compares": self.compare_rows(None), "panes": [], "events": [], "fold": null});
            self.put_zone(&mut out);
            return out;
        }
        let i = self.chart.legend_index(self.size.0, self.size.1).unwrap_or(bars.len() - 1);
        let at = |v: &[f64]| v.get(i).copied().filter(|x| x.is_finite());
        let text = |v: Option<f64>| v.map(|v| fmt(v)).unwrap_or_else(|| crate::format::NONE.into());
        let themed = |hex: &str| self.chart.theme.resolve(hex);
        let mut rows = vec![];
        let plot_w = self.chart.plot_rect(self.size.0, self.size.1).w;
        let narrow = plot_w < NARROW;
        if !self.averages.is_empty() {
            let values: Vec<Value> = self
                .averages
                .iter()
                // A narrow chart: as many values as fit (about 55 points each).
                .take(if narrow { ((plot_w - 110.0) / 55.0).max(0.0) as usize } else { usize::MAX })
                .map(|m| {
                    let key = format!("ma:{}", m.id);
                    let shown = self.chart.average_keys.iter().position(|k| *k == key).and_then(|k| self.chart.averages.get(k)).map(|l| l.values.as_slice());
                    let hidden = self.ma_values.iter().find(|(id, _)| *id == m.id).map(|(_, v)| v.as_slice());
                    json!({"text": text(shown.or(hidden).and_then(at)), "color": themed(&m.color), "dim": self.prefs.is_hidden(&key), "name": m.label()})
                })
                .collect();
            let title = crate::indicators::ma_set_title(&self.averages.iter().map(|m| m.kind).collect::<Vec<_>>(), narrow);
            rows.push(json!({"key": "ma", "title": title, "hidden": self.prefs.is_hidden("ma"), "values": values}));
        }
        // The lines as drawn (the person's colors, hidden lines out); a VWAP's row shows the VWAP only, not each band.
        let study_values = |r: &crate::records::StudyRecord, out: Option<&crate::indicators::StudyOutput>, precision: Option<usize>| -> Vec<Value> {
            let overlay = r.study.kind.overlay();
            let say = |x: Option<f64>| match (x, precision) {
                (None, _) => crate::format::NONE.to_string(),
                (Some(x), Some(p)) => crate::format::pane_label(x, Some(p)),
                (Some(x), None) if overlay => fmt(x),
                (Some(x), None) => crate::format::pane_label(x, None),
            };
            let take = if r.study.kind == crate::indicators::StudyKind::Vwap { 1 } else { usize::MAX };
            out.into_iter().flat_map(|o| &o.lines).filter(|l| !l.hidden).take(take)
                .map(|l| json!({"text": say(at(&l.values)), "color": themed(&l.color), "name": l.name})).collect()
        };
        for r in self.studies.iter().filter(|r| r.study.kind.overlay()) {
            let key = format!("st:{}", r.id);
            let out = self.chart.overlay_keys.iter().position(|k| *k == key).and_then(|k| self.chart.overlays.get(k)).or_else(|| self.hidden_output(&key));
            let precision = r.study.style.as_ref().and_then(|s| s.precision);
            let values = match self.chart.profiles.iter().find(|l| l.key == key && !l.visible) {
                Some(l) => self.period_levels(l, bars[i].time),
                None => study_values(r, out, precision),
            };
            rows.push(json!({"key": key, "title": r.title(), "hidden": self.prefs.is_hidden(&key), "values": values}));
        }
        let mut panes = vec![];
        for (k, (key, top)) in self.pane_tops().into_iter().enumerate() {
            let Some(r) = self.studies.iter().find(|r| key.strip_prefix("st:") == Some(r.id.as_str())) else { continue };
            let pane = self.chart.panes.get(k);
            let note = (r.study.kind == crate::indicators::StudyKind::NetVolume)
                .then(|| self.net_volume.get(&r.net_volume_options().data_key(&self.symbol, self.interval)).and_then(|d| d.note())).flatten();
            panes.push(json!({"key": key, "title": r.title(), "hidden": self.prefs.is_hidden(&key),
                "values": study_values(r, self.hidden_output(&key).or(pane.map(|p| &p.out)), r.study.style.as_ref().and_then(|s| s.precision)),
                "y": top,
                "note": note.as_ref().map(|n| &n.0), "noteDetail": note.as_ref().map(|n| &n.1)}));
        }
        if self.volume && bars.iter().any(|b| b.volume > 0.0) {
            let b = bars[i];
            let color = if b.close >= b.open { &self.chart.theme.up } else { &self.chart.theme.down };
            let title = if crate::symbols::yahoo(&self.symbol, crate::names::now()).ends_with("=F") { "Vol (front-month futures)" } else { "Vol" };
            let value = if b.volume > 0.0 { compact(b.volume) } else { crate::format::NONE.into() };
            rows.push(json!({"key": "volume", "title": title, "hidden": self.prefs.is_hidden("volume"), "values": [{"text": value, "color": color}]}));
        }
        let events: Vec<Value> = self
            .chart
            .event_index
            .iter()
            .filter(|(k, _)| *k == i)
            .map(|(_, e)| {
                let d = crate::events::day_label(e.time);
                let text = match (e.kind, e.value) {
                    (crate::events::EventKind::Dividend, Some(v)) => format!("Dividend {d}  {}", crate::format::printf_g(v, 6)),
                    (crate::events::EventKind::Dividend, None) => format!("Dividend {d}"),
                    _ => format!("Earnings report {d}"),
                };
                json!({"values": [{"text": text}]})
            })
            .collect();
        let mut compares = self.compare_rows(Some(i));
        for row in rows.iter_mut().chain(panes.iter_mut()).chain(compares.iter_mut()) {
            let key = row["key"].as_str().unwrap_or("").to_string();
            let picked = self.chart.selected_series.as_deref();
            row["selected"] = json!(picked == Some(key.as_str()) || (key == "ma" && picked.is_some_and(|p| p.starts_with("ma:"))));
            row["tip"] = json!(row_tip(row));
            row["buttons"] = crate::menus::legend_buttons(&json!({"key": key, "hidden": row["hidden"], "editable": editable, "pane": self.pane_moves(&key)}));
            let button = |id: &str| row["buttons"].as_array().into_iter().flatten().find(|b| b["id"] == id).cloned();
            let (tap, eye) = (button("settings").map(|b| b["id"].clone()), button("toggleHidden").filter(|_| row["hidden"] == true));
            (row["tap"], row["eye"]) = (json!(tap), json!(eye));
        }
        let fold = fold(rows.len());
        if fold["folded"] == true {
            rows.clear();
        }
        let mut out = json!({"head": self.legend_head(Some(i), false), "fold": fold, "rows": rows, "compares": compares, "panes": panes, "events": events});
        self.put_zone(&mut out);
        out
    }
}

/// What each of a row's numbers is, in their order (a period's high and low), and why there are none.
fn row_tip(row: &Value) -> Option<String> {
    let names: Vec<&str> = row["values"].as_array().into_iter().flatten().filter_map(|x| x["name"].as_str()).filter(|n| !n.is_empty()).collect();
    let lines: Vec<String> = [Some(names.join(" · ")), row["noteDetail"].as_str().map(String::from)].into_iter().flatten().filter(|t| !t.is_empty()).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

impl Session {
    /// A hidden indicator's lines: its row keeps its values, greyed (as the averages' do).
    fn hidden_output(&self, key: &str) -> Option<&crate::indicators::StudyOutput> {
        self.hidden_outputs.iter().find(|(k, _)| k == key).map(|(_, o)| o)
    }

    /// A fixed-period volume profile's point of control and value area for the period of the bar at `t`.
    fn period_levels(&self, l: &crate::chart::ProfileLayer, t: f64) -> Vec<Value> {
        let p = l.fixed.iter().find(|p| p.start <= t && t < p.end);
        let theme = &self.chart.theme;
        [("POC", p.map(|p| p.poc_price()), &theme.poc), ("VAH", p.map(|p| p.vah()), &theme.value_area), ("VAL", p.map(|p| p.val()), &theme.value_area)]
            .into_iter()
            .map(|(name, x, c)| json!({"text": x.map(|v| fmt(v)).unwrap_or_else(|| crate::format::NONE.into()), "color": theme.resolve(c), "name": name}))
            .collect()
    }

    /// A row for each compared symbol: its value at bar `i` (its change since the first bar in view on a % scale), or
    /// that it is loading or couldn't be read (the reason as `noteDetail`).
    fn compare_rows(&self, i: Option<usize>) -> Vec<Value> {
        let view = self.frame().map(|f| (f.start, f.end)).unwrap_or((0, self.chart.bars.len()));
        self.compare_symbols.iter().enumerate().map(|(k, s)| {
            let key = format!("cmp:{s}");
            let line = self.chart.compares.iter().find(|c| &c.name == s).map(|c| &c.values)
                .or_else(|| self.compare_values.iter().find(|(n, _)| n == s).map(|(_, v)| v));
            let value = i.and_then(|i| line.and_then(|l| l.get(i).copied())).filter(|x| x.is_finite());
            let error = if self.compare_bars.contains_key(s) { None } else { self.compare_errors.get(s) };
            let text = match value {
                Some(v) if self.chart.options.percent => line.and_then(|l| crate::chart::compare_base(l, view.0, view.1)).filter(|b| *b != 0.0)
                    .map_or(crate::format::NONE.to_string(), |b| crate::format::pct((v / b - 1.0) * 100.0)),
                Some(v) => fmt(v),
                None if self.compare_bars.contains_key(s) => crate::format::NONE.into(),
                None if error.is_some() => "unavailable".into(),
                None => crate::words::w("loading").into(),
            };
            let color = self.chart.theme.resolve(crate::session::COMPARE_COLORS[k % crate::session::COMPARE_COLORS.len()]);
            json!({"key": key, "title": crate::symbols::display(s), "dot": color, "hidden": self.prefs.is_hidden(&key),
                   "values": [{"text": text, "color": color}], "noteDetail": error})
        }).collect()
    }
}

/// A plot narrower than this has the short legend.
const NARROW: f64 = 520.0;

/// The chevron: whether the rows are folded (one setting for every chart), their count while they are, and its tooltip.
fn fold(n: usize) -> Value {
    if n == 0 {
        return Value::Null;
    }
    let folded = crate::docs::pref("chart.legendFolded") == true;
    let count = if n == 1 { "1 indicator".to_string() } else { format!("{n} indicators") };
    json!({"folded": folded, "count": folded.then_some(count), "tip": if folded { "Show the indicator rows" } else { "Hide the indicator rows" }})
}

#[cfg(test)]
mod tests {
    use crate::session::{demo_bars, Session};
    use crate::Interval;

    #[test]
    fn rows_follow_the_chart() {
        let mut s = Session::new(false);
        s.set_bars(demo_bars(300, 7, Interval::D1));
        // The shipped chart: the volume only.
        let keys = |s: &Session| -> Vec<String> { s.legend_rows()["rows"].as_array().unwrap().iter().map(|r| r["key"].as_str().unwrap().to_string()).collect() };
        assert_eq!(keys(&s), vec!["volume".to_string()]);
        // With the moving-average set added: its row first, the volume last.
        s.reset_averages();
        let v = s.legend_rows();
        let rows = v["rows"].as_array().unwrap();
        let keys: Vec<&str> = rows.iter().map(|r| r["key"].as_str().unwrap()).collect();
        assert_eq!(keys.first(), Some(&"ma"));
        assert_eq!(keys.last(), Some(&"volume"));
        let ma = &rows[0];
        assert_eq!(ma["values"].as_array().unwrap().len(), s.averages.len());
        assert!(ma["values"].as_array().unwrap().iter().all(|x| x["color"].as_str().is_some_and(|c| c.starts_with('#'))));
        // A hidden set keeps its row, with its values.
        s.prefs.set_hidden("ma", true);
        s.recompute();
        let v = s.legend_rows();
        assert_eq!(v["rows"][0]["hidden"], true);
        assert_ne!(v["rows"][0]["values"][0]["text"], "–");
        // Without the averages and the volume there are no rows.
        s.averages.clear();
        s.volume = false;
        s.recompute();
        assert!(s.legend_rows()["rows"].as_array().unwrap().is_empty());
    }

    #[test]
    fn the_first_line_and_the_other_charts_lines() {
        let mut s = Session::new(false);
        s.set_bars(demo_bars(300, 7, Interval::D1));
        s.render(900.0, 600.0);
        let texts = |v: &serde_json::Value| -> Vec<String> { v["runs"].as_array().unwrap().iter().map(|r| r[0].as_str().unwrap().to_string()).collect() };
        let head = &s.legend_rows()["head"];
        assert_eq!(texts(head).len(), 10, "title, four prices with their letters, the change");
        let up = s.chart.bars[299].close >= s.chart.bars[298].close;
        assert_eq!(head["runs"][9][1].as_str().unwrap(), if up { &s.chart.theme.up } else { &s.chart.theme.down });
        // The size comes with the command; a narrow chart has the prices only. The crosshair stays where it is.
        s.chart.hover = Some((100.0, 50.0));
        let v = s.command(&serde_json::json!({"cmd": "legendRows", "size": [400, 600]}));
        assert_eq!(s.chart.hover, Some((100.0, 50.0)));
        assert_eq!(texts(&v["head"])[0], "O");
        assert_eq!(texts(&v["head"]).len(), 8);
        // A phone's grid: the close alone, whole.
        let v = s.command(&serde_json::json!({"cmd": "legendRows", "size": [200, 260]}));
        assert_eq!((texts(&v["head"]).len(), texts(&v["head"])[0].as_str()), (2, "C"));
        // Another chart of a grid: its symbol too, the rows without buttons, clear of the drawing tools.
        s.add_study(crate::indicators::StudyKind::from_name("RSI").unwrap());
        s.render(400.0, 600.0);
        let v = s.command(&serde_json::json!({"cmd": "legendLines", "tools": {"x": 6, "y": 0, "w": 40, "h": 80}}));
        let l = v["lines"].as_array().unwrap();
        assert_eq!(l.len(), 3, "the prices, the volume and the pane");
        assert_eq!(texts(&l[0])[1], "O");
        assert_eq!((l[0]["x"].as_f64(), l[2]["x"].as_f64()), (Some(52.0), Some(8.0)));
    }

    #[test]
    fn a_visible_vwap_starts_at_the_first_bar_in_view() {
        let mut s = Session::new(false);
        s.set_bars(demo_bars(300, 7, Interval::D1));
        s.add_study(crate::indicators::StudyKind::Vwap);
        s.studies[0].extra.insert("vwap".into(), serde_json::json!({"anchor": "visible"}));
        s.studies[0].study.vwap = Some(crate::vwap::VwapOptions { anchor: Some("visible".into()), ..Default::default() });
        s.recompute();
        s.render(900.0, 600.0);
        let start = s.frame().unwrap().start;
        assert!(start > 0);
        let v = &s.chart.overlays[0].lines[0].values;
        assert!(v[start - 1].is_nan() && !v[start].is_nan());
        s.view_set(50.0, 0.0);
        s.render(900.0, 600.0);
        let start = s.frame().unwrap().start;
        assert!(s.chart.overlays[0].lines[0].values[start - 1].is_nan());
    }

    #[test]
    fn panes_have_rows_with_buttons() {
        let mut s = Session::new(false);
        s.set_bars(demo_bars(300, 7, Interval::D1));
        s.render(900.0, 600.0);
        let ids = |r: &serde_json::Value| -> Vec<String> { r["buttons"].as_array().unwrap().iter().map(|b| b["id"].as_str().unwrap().to_string()).collect() };
        assert_eq!(ids(&s.legend_rows()["rows"][0]), ["toggleHidden", "remove:volume"]);
        s.add_study(crate::indicators::StudyKind::from_name("RSI").unwrap());
        s.render(900.0, 600.0);
        let v = s.legend_rows();
        let rsi = &v["panes"][0];
        let key = rsi["key"].as_str().unwrap().to_string();
        assert!(rsi["title"].as_str().unwrap().starts_with("RSI"));
        assert!(rsi["y"].as_f64().unwrap() > 200.0);
        assert_ne!(rsi["values"][0]["text"], "–");
        // Below the price chart, alone: it can go up only.
        assert_eq!(ids(rsi), ["toggleHidden".to_string(), "paneUp".into(), "settings".into(), format!("remove:{key}")]);
        // Hidden, it keeps its row and the first button shows it again.
        s.run_menu("toggleHidden", &key);
        assert!(s.prefs.is_hidden(&key));
        let v = s.legend_rows();
        assert_eq!(v["panes"][0]["hidden"], true);
        assert_eq!(v["panes"][0]["buttons"][0]["tip"], "Show");
        assert_eq!(v["panes"][0]["values"], rsi["values"], "greyed, not gone");
        s.run_menu("toggleHidden", &key);
        assert!(!s.prefs.is_hidden(&key));
    }
}
