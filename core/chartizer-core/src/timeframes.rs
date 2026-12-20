//! The timeframe picker as prefs.json holds it: the timeframes the person added (`tf.custom`), the starred ones
//! (`tf.favorites`) and the groups folded shut (`tf.collapsed`). Every shell's picker and AI control's timeframe
//! tools read `view` and change the file through `edit`, so they agree on what a timeframe is, where it sorts and
//! what is refused.

use crate::prefs::{self, Prefs};
use serde_json::{json, Value};

fn read(text: &str) -> (serde_json::Map<String, Value>, Prefs) {
    let map = prefs::parse_file(text).unwrap_or_default();
    let mut p = Prefs::default();
    p.apply(&Value::Object(map.clone()));
    (map, p)
}

/// The picker (`Prefs::timeframes_json`) from prefs.json's text, `current` the chart's timeframe.
pub fn view(text: &str, current: &str) -> Value {
    read(text).1.timeframes_json(current)
}

/// prefs.json's text after `op`:
/// - `{"op":"add","interval":"90m"}`: a timeframe of the person's own;
/// - `{"op":"remove","interval":"90m"}`: takes one of those out (and its star);
/// - `{"op":"star","interval":"4h"}`: stars or unstars; with `"starred": bool`, sets it;
/// - `{"op":"fold","group":"Minutes"}`: folds or unfolds a group; with `"folded": bool`, sets it;
/// - `{"op":"reset"}`: no added timeframes, nothing folded, the shipped stars.
/// Err: a sentence for the person.
pub fn edit(text: &str, op: &Value) -> Result<String, String> {
    let (mut map, mut p) = read(text);
    let interval = op["interval"].as_str().unwrap_or("");
    match op["op"].as_str().unwrap_or("") {
        "add" => {
            p.add_custom_interval(interval)?;
        }
        "remove" => {
            if !p.remove_custom_interval(interval) {
                return Err(match crate::Interval::from_name(interval.trim()) {
                    Some(i) if !i.is_custom() => format!("{} is built in: only timeframes you added can be removed.", i.long_name()),
                    _ => format!("\"{}\" isn't one of your added timeframes.", interval.trim()),
                });
            }
        }
        "star" => {
            let iv = crate::Interval::from_name(interval.trim()).ok_or_else(|| format!("Unknown timeframe {}", interval.trim()))?;
            let on = p.favorite_intervals.iter().any(|f| f == iv.name());
            if op["starred"].as_bool().map_or(true, |want| want != on) {
                p.toggle_favorite(iv.name());
            }
        }
        "fold" => {
            let g = op["group"].as_str().unwrap_or("");
            let title = crate::Interval::GROUPS.iter().map(|x| x.0).find(|t| t.eq_ignore_ascii_case(g.trim()));
            let Some(title) = title else {
                return Err(format!("No group {}: {}", g.trim(), crate::Interval::GROUPS.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")));
            };
            let on = p.collapsed_tf_groups.iter().any(|t| t == title);
            if op["folded"].as_bool().map_or(true, |want| want != on) {
                p.toggle_tf_group(title);
            }
        }
        "reset" => {
            let d = Prefs::default();
            p.custom_intervals = d.custom_intervals;
            p.collapsed_tf_groups = d.collapsed_tf_groups;
            p.favorite_intervals = d.favorite_intervals;
        }
        other => return Err(format!("unknown timeframe op {other}")),
    }
    map.insert("tf.custom".into(), json!(p.custom_intervals));
    map.insert("tf.collapsed".into(), json!(p.collapsed_tf_groups));
    map.insert("tf.favorites".into(), json!(p.favorite_intervals));
    Ok(prefs::file_text(&map))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Interval, Unit};

    fn names(v: &Value, group: &str) -> Vec<String> {
        let g = v["groups"].as_array().unwrap().iter().find(|g| g["title"] == group).unwrap();
        g["intervals"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn custom_names_parse_and_normalize() {
        assert_eq!(Interval::from_name("7m"), Some(Interval::Custom(Unit::Minute, 7)));
        assert_eq!(Interval::from_name("90m"), Some(Interval::Custom(Unit::Minute, 90)));
        assert_eq!(Interval::from_name("60m"), Some(Interval::H1), "a built-in span is the built-in");
        assert_eq!(Interval::from_name("300m"), Some(Interval::Custom(Unit::Hour, 5)), "whole hours are named in hours");
        assert_eq!(Interval::from_name("5h").map(|i| i.name()), Some("5h"));
        assert_eq!(Interval::from_name("1D"), Some(Interval::D1));
        assert_eq!(Interval::from_name("4D").and_then(|i| i.days()), Some(4));
        assert_eq!(Interval::from_name("3W").and_then(|i| i.weeks()), Some(3));
        assert_eq!(Interval::from_name("2M").and_then(|i| i.months()), Some(2));
        for bad in ["0m", "1440m", "24h", "366D", "53W", "13M", "5x", "m", "", "5", "-3m", "1.5h", "30s"] {
            assert_eq!(Interval::from_name(bad), None, "{bad}");
        }
        assert_eq!(Interval::from_name("90m").map(|i| i.long_name()), Some("90 minutes".into()));
        assert_eq!(Interval::from_name("5h").map(|i| i.long_name()), Some("5 hours".into()));
        assert_eq!(Interval::from_name("90m").map(|i| i.group()), Some("Minutes"));
        assert_eq!(Interval::from_name("5h").map(|i| i.group()), Some("Hours"));
        // Every built-in keeps its name through a round trip.
        for i in Interval::ALL {
            assert_eq!(Interval::from_name(i.name()), Some(*i));
            assert!(!i.is_custom());
        }
    }

    #[test]
    fn add_remove_star_and_fold() {
        let t = edit("{}", &json!({"op": "add", "interval": "90m"})).unwrap();
        let t = edit(&t, &json!({"op": "add", "interval": "7m"})).unwrap();
        let t = edit(&t, &json!({"op": "add", "interval": "4D"})).unwrap();
        let v = view(&t, "90m");
        assert_eq!(v["custom"], json!(["7m", "90m", "4D"]), "in the picker's order");
        assert_eq!(names(&v, "Minutes"), ["1m", "2m", "3m", "5m", "7m", "10m", "15m", "30m", "45m", "90m"]);
        assert_eq!(names(&v, "Days"), ["D", "2D", "3D", "4D"]);
        assert_eq!(v["current"], "90m");
        // Refused: a built-in, a repeat (under any spelling), nonsense.
        assert!(edit(&t, &json!({"op": "add", "interval": "15m"})).unwrap_err().contains("already in the list"));
        assert!(edit(&t, &json!({"op": "add", "interval": "90m"})).unwrap_err().contains("already in the list"));
        assert!(edit(&t, &json!({"op": "add", "interval": "30s"})).unwrap_err().contains("isn't a timeframe"));
        // A star on an added timeframe sorts among the others; removing the timeframe takes its star.
        let t = edit(&t, &json!({"op": "star", "interval": "90m"})).unwrap();
        assert_eq!(view(&t, "D")["favorites"], json!(["5m", "15m", "1h", "90m", "4h", "D", "W", "M", "3M", "6M", "12M"]));
        let t = edit(&t, &json!({"op": "remove", "interval": "90m"})).unwrap();
        assert_eq!(view(&t, "D")["favorites"], json!(["5m", "15m", "1h", "4h", "D", "W", "M", "3M", "6M", "12M"]));
        assert!(edit(&t, &json!({"op": "remove", "interval": "15m"})).unwrap_err().contains("built in"));
        assert!(edit(&t, &json!({"op": "remove", "interval": "90m"})).unwrap_err().contains("isn't one of your added"));
        // Folding.
        let t = edit(&t, &json!({"op": "fold", "group": "minutes"})).unwrap();
        let v = view(&t, "D");
        assert_eq!(v["collapsed"], json!(["Minutes"]));
        assert_eq!(v["groups"][0]["collapsed"], true);
        let same = edit(&t, &json!({"op": "fold", "group": "Minutes", "folded": true})).unwrap();
        assert_eq!(same, t);
        assert!(edit(&t, &json!({"op": "fold", "group": "Years"})).is_err());
        // Reset; keys this app doesn't know stay.
        let t = edit(r#"{"other": 1, "tf.custom": ["7m"]}"#, &json!({"op": "reset"})).unwrap();
        let v = view(&t, "D");
        assert_eq!(v["custom"], json!([]));
        assert!(t.contains("\"other\""));
    }

    #[test]
    fn custom_bars_come_from_the_base_bars() {
        // 7-minute bars from 1-minute ones: seven to a bar, clock-aligned.
        let iv = Interval::from_name("7m").unwrap();
        assert_eq!(iv.base(&[1, 5, 15, 30]), 1);
        assert_eq!(Interval::from_name("90m").unwrap().base(&[1, 5, 15, 30]), 30);
        let bars: Vec<crate::Bar> =
            (0..70).map(|k| crate::Bar { time: 1_700_000_040.0 + 60.0 * k as f64, open: 1.0, high: 2.0, low: 0.5, close: 1.5, volume: 1.0 }).collect();
        let out = crate::bars::resample(&bars, iv, chrono_tz::UTC);
        assert!(out.len() == 10 || out.len() == 11, "{}", out.len());
        assert!(out.windows(2).all(|w| w[1].time - w[0].time == 420.0));
        assert_eq!(out.iter().map(|b| b.volume).sum::<f64>(), 70.0);
        // Four-day bars from daily ones.
        let days: Vec<crate::Bar> =
            (0..8).map(|k| crate::Bar { time: 1_700_000_000.0 + 86_400.0 * k as f64, open: 1.0, high: 2.0, low: 0.5, close: 1.5, volume: 1.0 }).collect();
        assert_eq!(crate::bars::resample(&days, Interval::from_name("4D").unwrap(), chrono_tz::UTC).len(), 2);
    }
}
