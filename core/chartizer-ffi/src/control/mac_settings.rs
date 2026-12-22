//! get_settings, set_setting and set_preferences for a shell that keeps these settings in its own Store (the Mac),
//! sent as `state.macSettings`: each setting's value as the app reads it (get_settings' keys, plus
//! `favorite_timeframes`, `extended_hours_color`, `extended_hours_opacity`, `overnight_opacity`). The rules (which can be changed, how a
//! value is read and checked) are the core's (more.rs `entries`); a change comes back as `changes.macSettings`
//! (`{key: value}`) for the Store's setters. Keys, sign-ins, the FRED key and the AI-control switch are never in
//! here: the shell sends only whether they are set, and they can't be changed. Without `state.macSettings` the
//! commands use the session's settings (more.rs).

use super::*;

const NAMES: [&str; 3] = ["get_settings", "set_setting", "set_preferences"];

/// Whether a command is one of these and the shell keeps its settings itself (they need no chart then).
pub(super) fn handles(name: &str, state: &Value) -> bool {
    NAMES.contains(&name) && state["macSettings"].is_object()
}

pub(super) fn run(ctx: &mut Ctx, name: &str, a: &Args) -> Option<R> {
    handles(name, ctx.state).then(|| exec(ctx, name, a))
}

/// The settings the Settings window lists, with the custom themes in the theme summaries (ChartTheme.all).
fn entries(state: &Value) -> Vec<(&'static str, &'static str, String, bool)> {
    let ids = |dark: bool| {
        let mut v: Vec<String> = theme::builtin().iter().filter(|t| t.dark == dark).map(|t| t.id.clone()).collect();
        let k = if dark { "dark" } else { "light" };
        v.extend(state["macThemes"]["custom"].as_array().into_iter().flatten().filter_map(|t| t[k]["id"].as_str().map(String::from)));
        v.join(", ")
    };
    more::entries()
        .into_iter()
        .map(|(s, k, summary, set)| match k {
            "light_theme" => (s, k, format!("Theme used in light mode ({})", ids(false)), set),
            "dark_theme" => (s, k, format!("Theme used in dark mode ({})", ids(true)), set),
            _ => (s, k, summary, set),
        })
        .collect()
}

fn values(state: &Value, v: &Map<String, Value>, only: Option<&str>) -> Value {
    let titles = [("general", "General"), ("appearance", "Appearance"), ("chart", "Chart"), ("data", "Data Sources"), ("sync", "Sync"), ("ai", "AI Control")];
    let list = entries(state);
    let mut out = Map::new();
    for (sec, title) in titles {
        if only.is_some_and(|o| o != sec) {
            continue;
        }
        let mut d = Map::new();
        for (s, k, summary, settable) in &list {
            if *s == sec {
                d.insert(k.to_string(), json!({"value": v.get(*k).cloned().unwrap_or(Value::Null), "summary": summary, "settable": settable}));
            }
        }
        out.insert(sec.into(), json!({"title": title, "settings": d}));
    }
    Value::Object(out)
}

/// An IANA zone id in its own spelling, from any case.
fn zone_id(raw: &str) -> Option<String> {
    let l = raw.to_lowercase();
    chrono_tz::TZ_VARIANTS.iter().map(|z| z.name()).find(|n| n.to_lowercase() == l).map(String::from)
}

fn exec(ctx: &mut Ctx, name: &str, a: &Args) -> R {
    let state = ctx.state;
    let mut v = state["macSettings"].as_object().cloned().unwrap_or_default();
    let mut ch = Map::new();
    let out = match name {
        "get_settings" => {
            let only = a.str("section").map(|s| more::section_of(&s)).transpose()?;
            return Ok(values(state, &v, only));
        }
        "set_preferences" => {
            if let Some(c) = a.str("extended_hours_color") {
                ch.insert("extended_hours_color".into(), json!(if c == "theme" { String::new() } else { c }));
            }
            if let Some(x) = a.f64("extended_hours_opacity") {
                ch.insert("extended_hours_opacity".into(), json!(x.clamp(0.0, 40.0)));
            }
            if let Some(x) = a.f64("overnight_opacity") {
                ch.insert("overnight_opacity".into(), json!(x.clamp(0.0, 40.0)));
            }
            for k in ["show_futures_names", "drawing_tools_folded", "legend_folded", "flash_ticks"] {
                // CommandArgs.bool: a boolean or a number.
                if let Some(b) = a.0[k].as_bool().or_else(|| a.0[k].as_f64().map(|x| x != 0.0)) {
                    ch.insert(k.into(), json!(b));
                }
            }
            if let Some(f) = a.0["favorite_timeframes"].as_array() {
                if f.iter().all(Value::is_string) {
                    let l: Vec<&str> = f.iter().filter_map(|x| x.as_str().and_then(Interval::typed)).map(|i| i.name()).collect();
                    ch.insert("favorite_timeframes".into(), json!(l));
                }
            }
            v.extend(ch.clone());
            let color = v.get("extended_hours_color").and_then(Value::as_str).unwrap_or("");
            json!({"flash_ticks": v.get("flash_ticks"), "favorite_timeframes": v.get("favorite_timeframes"),
                   "extended_hours_color": if color.is_empty() { "theme" } else { color }, "extended_hours_opacity": v.get("extended_hours_opacity"),
                   "overnight_opacity": v.get("overnight_opacity")})
        }
        _ => {
            let sec = more::section_of(&a.need("section")?)?;
            let key = a.need("key")?.to_lowercase();
            let list = entries(state);
            let Some(e) = list.iter().find(|e| e.0 == sec && e.1 == key) else {
                return Err(format!("No setting {key} in {sec}: {}", list.iter().filter(|e| e.0 == sec).map(|e| e.1).collect::<Vec<_>>().join(", ")));
            };
            if !e.3 {
                return Err(format!("{key} can only be changed by the person in Settings"));
            }
            let x = match key.as_str() {
                "flash_ticks" | "show_futures_names" | "show_local_time" | "extended_price_line" | "event_bubbles" | "icloud_sync" => json!(more::truthy(a)?),
                "mode" => {
                    let m = a.str("value").map(|m| m.to_lowercase()).filter(|m| ["system", "light", "dark"].contains(&m.as_str())).ok_or("value: system, light or dark")?;
                    json!(m)
                }
                "light_theme" | "dark_theme" => {
                    let dark = key == "dark_theme";
                    let bad = if dark { "value: a dark theme id" } else { "value: a light theme id" };
                    let (id, d) = a.str("value").and_then(|t| mac_themes::named(state, &t)).ok_or(bad)?;
                    if d != dark {
                        return Err(bad.into());
                    }
                    json!(id)
                }
                "time_zone" => {
                    let raw = a.need("value")?;
                    let l = raw.to_lowercase();
                    let z = ["exchange", "utc", "local"].iter().find(|z| **z == l).map(|z| z.to_string()).or_else(|| zone_id(&raw));
                    json!(z.ok_or("value: exchange, utc, local or an IANA id like Europe/London")?)
                }
                "right_margin" => {
                    let n = a.f64("value").map(|n| n.trunc()).filter(|n| (0.0..=50.0).contains(n)).ok_or("value: 0 to 50")?;
                    json!(n as i64)
                }
                "broker_order" | "brokers_off" => {
                    use chartizer_data::broker::BrokerId;
                    let ids = more::broker_ids(&more::value_list(a))?;
                    if key == "broker_order" {
                        if ids.is_empty() {
                            return Err("value: a list of brokers".into());
                        }
                        let mut o: Vec<&str> = ids.iter().map(|b| b.id()).collect();
                        o.extend(BrokerId::ALL.iter().filter(|b| !ids.contains(b)).map(|b| b.id()));
                        json!(o)
                    } else {
                        let mut o: Vec<&str> = ids.iter().map(|b| b.id()).collect();
                        o.sort();
                        o.dedup();
                        json!(o)
                    }
                }
                _ => return Err(format!("{key} can only be changed by the person in Settings")),
            };
            ch.insert(key.clone(), x.clone());
            v.insert(key, x);
            values(state, &v, Some(sec))
        }
    };
    if !ch.is_empty() {
        ctx.changes.insert("macSettings".into(), Value::Object(ch));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::run;
    use serde_json::{json, Value};

    fn call(name: &str, args: Value) -> Value {
        let state = json!({"shellUndo": true, "macSettings": {"fred_key_set": true, "ai_control": true,
            "right_margin": 6, "time_zone": "exchange", "light_theme": "paper"}, "macThemes": {"custom": []}});
        run(None, &json!({"command": name, "args": args, "state": state}))
    }

    #[test]
    fn secrets_stay_out_of_reach() {
        let _state = crate::test_state();
        for (sec, key) in [("data", "fred_key_set"), ("ai", "ai_control"), ("data", "broker_status")] {
            let r = call("set_setting", json!({"section": sec, "key": key, "value": "true"}));
            assert_eq!(r["error"], json!(format!("{key} can only be changed by the person in Settings")));
            assert!(r["changes"].get("macSettings").is_none());
        }
        for key in ["fred_key", "secContact", "aiControl", "password"] {
            let r = call("set_setting", json!({"section": "data", "key": key, "value": "x"}));
            assert!(r["error"].as_str().unwrap_or("").starts_with("No setting"), "{key}");
        }
        let all = call("get_settings", json!({}));
        assert_eq!(all["result"]["data"]["settings"]["fred_key_set"]["value"], json!(true));
        let text = all["result"].to_string().to_lowercase();
        for word in ["password", "api_key", "secret"] {
            assert!(!text.contains(word), "{word}");
        }
    }

    #[test]
    fn changes_go_back_to_the_shell() {
        let _state = crate::test_state();
        let r = call("set_setting", json!({"section": "chart", "key": "time_zone", "value": "europe/london"}));
        assert_eq!(r["changes"]["macSettings"], json!({"time_zone": "Europe/London"}));
        assert_eq!(r["result"]["chart"]["settings"]["time_zone"]["value"], json!("Europe/London"));
        let r = call("set_setting", json!({"section": "chart", "key": "right_margin", "value": 51}));
        assert_eq!(r["error"], json!("value: 0 to 50"));
        let r = call("set_setting", json!({"section": "appearance", "key": "light_theme", "value": "paper-dark"}));
        assert_eq!(r["error"], json!("value: a light theme id"));
        let r = call("set_preferences", json!({"extended_hours_opacity": 90, "overnight_opacity": 0, "favorite_timeframes": ["1d", "60m"]}));
        assert_eq!(r["result"]["extended_hours_opacity"], json!(40.0));
        assert_eq!(r["result"]["overnight_opacity"], json!(0.0));
        assert_eq!(r["result"]["favorite_timeframes"], json!(["D", "1h"]));
    }
}
