//! The legend's rows under the symbol and OHLC line, for the shells that build theirs from the session (Linux,
//! Windows, Android; the Mac and iPhone build the same rows in ChartView's `legend`): the moving-average set with each
//! average's value in its color, each overlay indicator with its lines' values, and the volume, all read at the bar
//! under the crosshair (else the latest); then the earnings and dividends of that bar, and the time zone's short name
//! for the axis corner. An indicator in a pane of its own has its row at the top of that pane. Every row carries the
//! buttons it shows under the pointer (hide, move, settings, remove).

use crate::format::{compact, fmt};
use crate::session::Session;
use serde_json::{json, Value};

impl Session {
    /// The axis corner's texts, as `legend_rows` gives them.
    pub fn zone_corner(&self) -> Value {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let title = crate::timezones::title(&self.prefs.time_zone, &self.symbol);
        json!({
            "zone": crate::timezones::abbr(self.chart.tz, now),
            "zone2": self.own_second_zone().map(|z| crate::timezones::abbr(z, now)),
            "zoneTip": format!("Time zone: {title}"), "zoneTitle": title,
        })
    }

    fn put_zone(&self, out: &mut Value) {
        for (k, v) in self.zone_corner().as_object().into_iter().flatten() {
            out[k] = v.clone();
        }
    }

    /// `{"rows":[{"key","title","hidden","values":[{"text","color","dim"}],"buttons"}], "panes":[the same with "y",
    /// "note","noteDetail"], "compares":[the same with "dot", its line's color], "events":[text], "fold":{"count","show","hide"}}`: `key` is the row's
    /// series ("ma", "st:<id>", "volume": what `prefs.hidden` and the visual order call it), `hidden` whether it is
    /// hidden from the chart (the row stays, greyed), `color` a value's "#RRGGBB" in the chart's theme (absent: the
    /// text color), `dim` an average hidden on its own. `buttons` are menus::legend_buttons' (their ids are the legend
    /// menu's, so the same code runs both), `selected` whether it is the selected
    /// line, `y` a pane's top in the chart, `fold` the folded rows' words.
    ///
    /// With them the axis corner's texts (TimeZoneCornerButton): `zone` the chart zone's short name ("ET", "UTC+9"),
    /// `zone2` your own zone's when the time axis shows it too, `zoneTitle` the setting spelled out,
    /// `zoneTip` the same as the corner's tooltip.
    pub fn legend_rows(&self) -> Value {
        let bars = &self.chart.bars;
        if bars.is_empty() {
            let mut out = json!({"rows": [], "compares": self.compare_rows(None), "panes": [], "events": [], "fold": fold_words(0)});
            self.put_zone(&mut out);
            return out;
        }
        let i = self.chart.legend_index(self.size.0, self.size.1).unwrap_or(bars.len() - 1);
        let at = |v: &[f64]| v.get(i).copied().filter(|x| x.is_finite());
        let text = |v: Option<f64>| v.map(fmt).unwrap_or_else(|| "–".into());
        let themed = |hex: &str| self.chart.theme.resolve(hex);
        let mut rows = vec![];
        if !self.averages.is_empty() {
            let values: Vec<Value> = self
                .averages
                .iter()
                .map(|m| {
                    let key = format!("ma:{}", m.id);
                    let shown = self.chart.average_keys.iter().position(|k| *k == key).and_then(|k| self.chart.averages.get(k)).map(|l| l.values.as_slice());
                    let hidden = self.ma_values.iter().find(|(id, _)| *id == m.id).map(|(_, v)| v.as_slice());
                    json!({"text": text(shown.or(hidden).and_then(at)), "color": themed(&m.color), "dim": self.prefs.is_hidden(&key), "name": m.label()})
                })
                .collect();
            let title = crate::indicators::ma_set_title(&self.averages.iter().map(|m| m.kind).collect::<Vec<_>>(), false);
            rows.push(json!({"key": "ma", "title": title, "hidden": self.prefs.is_hidden("ma"), "values": values}));
        }
        // The lines as drawn (the person's colors, hidden lines out); a VWAP's row shows the VWAP only, not each band.
        let study_values = |r: &crate::records::StudyRecord, out: Option<&crate::indicators::StudyOutput>, precision: Option<usize>| -> Vec<Value> {
            let overlay = r.study.kind.overlay();
            let say = |x: Option<f64>| match (x, precision) {
                (None, _) => "–".to_string(),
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
            rows.push(json!({"key": key, "title": r.title(), "hidden": self.prefs.is_hidden(&key), "values": study_values(r, out, precision)}));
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
            let value = if b.volume > 0.0 { compact(b.volume) } else { "—".into() };
            rows.push(json!({"key": "volume", "title": title, "hidden": self.prefs.is_hidden("volume"), "values": [{"text": value, "color": color}]}));
        }
        let events: Vec<String> = self
            .chart
            .event_index
            .iter()
            .filter(|(k, _)| *k == i)
            .map(|(_, e)| {
                let d = crate::events::day_label(e.time);
                match (e.kind, e.value) {
                    (crate::events::EventKind::Dividend, Some(v)) => format!("Dividend {d}  {}", crate::vwap::fmt_g(v)),
                    (crate::events::EventKind::Dividend, None) => format!("Dividend {d}"),
                    _ => format!("Earnings report {d}"),
                }
            })
            .collect();
        let mut compares = self.compare_rows(Some(i));
        for row in rows.iter_mut().chain(panes.iter_mut()).chain(compares.iter_mut()) {
            let key = row["key"].as_str().unwrap_or("").to_string();
            let picked = self.chart.selected_series.as_deref();
            row["selected"] = json!(picked == Some(key.as_str()) || (key == "ma" && picked.is_some_and(|p| p.starts_with("ma:"))));
            row["buttons"] = crate::menus::legend_buttons(&json!({"key": key, "hidden": row["hidden"], "pane": self.pane_moves(&key)}));
        }
        let mut out = json!({"fold": fold_words(rows.len()), "rows": rows, "compares": compares, "panes": panes, "events": events});
        self.put_zone(&mut out);
        out
    }
}

impl Session {
    /// A hidden indicator's lines: its row keeps its values, greyed (as the averages' do).
    fn hidden_output(&self, key: &str) -> Option<&crate::indicators::StudyOutput> {
        self.hidden_outputs.iter().find(|(k, _)| k == key).map(|(_, o)| o)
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
                    .map_or("–".to_string(), |b| crate::format::pct((v / b - 1.0) * 100.0)),
                Some(v) => fmt(v),
                None if self.compare_bars.contains_key(s) => "–".into(),
                None if error.is_some() => "unavailable".into(),
                None => "loading…".into(),
            };
            let color = self.chart.theme.resolve(crate::session::COMPARE_COLORS[k % crate::session::COMPARE_COLORS.len()]);
            json!({"key": key, "title": crate::symbols::display(s), "dot": color, "hidden": self.prefs.is_hidden(&key),
                   "values": [{"text": text, "color": color}], "noteDetail": error})
        }).collect()
    }
}

/// The chevron's words: the rows' count while folded, and its tooltip each way.
fn fold_words(n: usize) -> Value {
    json!({"count": if n == 1 { "1 indicator".to_string() } else { format!("{n} indicators") },
           "show": "Show the indicator rows", "hide": "Hide the indicator rows"})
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
        let r = s.command(&serde_json::json!({"cmd": "setHidden", "key": key}));
        assert_eq!(r["hidden"], true);
        assert_eq!(r["prefs"]["chart.hidden"][0], key.as_str());
        let v = s.legend_rows();
        assert_eq!(v["panes"][0]["hidden"], true);
        assert_eq!(v["panes"][0]["buttons"][0]["tip"], "Show");
        assert_eq!(v["panes"][0]["values"], rsi["values"], "greyed, not gone");
        assert_eq!(s.command(&serde_json::json!({"cmd": "setHidden", "key": key, "hidden": false}))["hidden"], false);
    }
}
