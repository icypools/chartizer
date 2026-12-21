//! The legend's rows under the symbol and OHLC line, for the shells that build theirs from the session (Linux,
//! Windows, Android; the Mac and iPhone build the same rows in ChartView's `legend`): the moving-average set with each
//! average's value in its color, each overlay indicator with its lines' values, and the volume, all read at the bar
//! under the crosshair (else the latest); then the earnings and dividends of that bar, and the time zone's short name
//! for the axis corner.

use crate::format::{compact, fmt};
use crate::session::Session;
use serde_json::{json, Value};

impl Session {
    fn put_zone(&self, out: &mut Value) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        out["zone"] = json!(crate::timezones::abbr(self.chart.tz, now));
        out["zone2"] = json!(self.own_second_zone().map(|z| crate::timezones::abbr(z, now)));
        out["zoneTitle"] = json!(crate::timezones::title(&self.prefs.time_zone, &self.symbol));
    }

    /// `{"rows":[{"key","title","hidden","values":[{"text","color","dim"}]}], "events":[text]}`: `key` is the row's
    /// series ("ma", "st:<id>", "volume": what `prefs.hidden` and the visual order call it), `hidden` whether it is
    /// hidden from the chart (the row stays, greyed), `color` a value's "#RRGGBB" in the chart's theme (absent: the
    /// text color), `dim` an average hidden on its own.
    ///
    /// With them the axis corner's texts (TimeZoneCornerButton): `zone` the chart zone's short name ("ET", "UTC+9"),
    /// `zone2` your own zone's when the time axis shows it too, `zoneTitle` the setting spelled out.
    pub fn legend_rows(&self) -> Value {
        let bars = &self.chart.bars;
        if bars.is_empty() {
            let mut out = json!({"rows": [], "events": []});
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
        for r in self.studies.iter().filter(|r| r.study.kind.overlay()) {
            let key = format!("st:{}", r.id);
            let values: Vec<Value> = self
                .study_outputs
                .iter()
                .find(|(id, _)| *id == r.id)
                .map(|(_, o)| o.lines.iter().filter(|l| !l.hidden).map(|l| json!({"text": text(at(&l.values)), "color": themed(&l.color), "name": l.name})).collect())
                .unwrap_or_default();
            rows.push(json!({"key": key, "title": r.title(), "hidden": self.prefs.is_hidden(&key), "values": values}));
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
        let mut out = json!({"rows": rows, "events": events});
        self.put_zone(&mut out);
        out
    }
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
}
