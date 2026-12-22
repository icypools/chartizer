//! Symbol flags: a colored marker on a symbol wherever its watchlist row shows, like a bookmark. Kept in prefs.json
//! ("watchlist.flags": symbol → a built-in color's id or a "#RRGGBB" the person added; "watchlist.flagColors": the
//! colors they added), so they sync and are the same in every list.

use serde_json::{json, Map, Value};

/// The built-in colors, in the menu's order: id, name, color. They are the same in every theme: a flag's color is
/// what the person picked it by.
pub const BUILTIN: [(&str, &str, &str); 7] = [
    ("red", "Red", "#F23645"),
    ("blue", "Blue", "#2962FF"),
    ("green", "Green", "#089981"),
    ("orange", "Orange", "#FF9800"),
    ("purple", "Purple", "#9C27B0"),
    ("cyan", "Cyan", "#00BCD4"),
    ("pink", "Pink", "#E91E63"),
];

pub const FLAGS_KEY: &str = "watchlist.flags";
pub const COLORS_KEY: &str = "watchlist.flagColors";
/// How many colors a person can add.
pub const MAX_CUSTOM: usize = 12;

/// "#rgb" / "rrggbb" / "#RRGGBB" as "#RRGGBB"; None for anything else.
pub fn hex(raw: &str) -> Option<String> {
    let h = raw.trim().trim_start_matches('#');
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        6 => Some(format!("#{}", h.to_uppercase())),
        3 => Some(format!("#{}", h.chars().flat_map(|c| [c, c]).collect::<String>().to_uppercase())),
        _ => None,
    }
}

fn map_of(text: &str) -> Map<String, Value> {
    serde_json::from_str::<Value>(text).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// The entry in the flags that says which names they were set by: "2" since GOLD and CORN are the listed stock and
/// ETF (2026-12-20). Flags without it were set when GOLD and CORN meant the futures, and are read as GC1! and ZC1!,
/// as a version 1 watchlist file is (watchlist.rs). It sits in the map itself, so it syncs with the flags.
pub const VERSION_ENTRY: &str = "#version";

/// The flags in a prefs.json text: symbol → color (string entries only).
pub fn flags(prefs: &Map<String, Value>) -> Map<String, Value> {
    let Some(o) = prefs.get(FLAGS_KEY).and_then(Value::as_object) else { return Map::new() };
    let old = !o.contains_key(VERSION_ENTRY);
    o.iter()
        .filter(|(k, c)| c.is_string() && k.as_str() != VERSION_ENTRY)
        .map(|(k, c)| {
            // A flag set on a commodity's other name (USOIL) is the contract's (CL1!), as its row shows.
            let s = crate::symbols::contract_symbol(k);
            let s = match s.as_str() {
                "GOLD" if old => "GC1!".to_string(),
                "CORN" if old => "ZC1!".to_string(),
                _ => s,
            };
            (s, c.clone())
        })
        .collect()
}

/// The colors the person added, as "#RRGGBB".
pub fn custom(prefs: &Map<String, Value>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for c in prefs.get(COLORS_KEY).and_then(Value::as_array).into_iter().flatten().filter_map(|c| c.as_str().and_then(hex)) {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// What a person or an agent called a color, as the value kept: a built-in id (by id or name, any case) or an added
/// color's "#RRGGBB".
pub fn color(raw: &str, custom: &[String]) -> Result<String, String> {
    let l = raw.trim().to_lowercase();
    if let Some(b) = BUILTIN.iter().find(|b| b.0 == l || b.1.to_lowercase() == l) {
        return Ok(b.0.to_string());
    }
    match hex(raw) {
        Some(h) if custom.contains(&h) => Ok(h),
        Some(h) => match BUILTIN.iter().find(|b| b.2 == h) {
            Some(b) => Ok(b.0.to_string()),
            None => Err(format!("{h} isn't one of the flag colors: add it first")),
        },
        None => Err(format!("color: {} or an added color (#RRGGBB)", BUILTIN.iter().map(|b| b.0).collect::<Vec<_>>().join(", "))),
    }
}

/// The color set last, which the shortcut flags with.
static LAST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// One edit on a prefs.json text; the new text (the two keys are removed when empty).
/// `{"op":"set","symbol","color"?}` (red without a color), `{"op":"clear","symbol"}`, `{"op":"toggle","symbol","color"?}`
/// (the color set last without one),
/// `{"op":"clearAll"}`, `{"op":"addColor","color":"#RRGGBB"}`, `{"op":"removeColor","color"}` (its flags go too),
/// `{"op":"resetColors"}` (back to the built-in ones). A toggle with a color that is gone uses red.
pub fn edit(text: &str, op: &Value) -> Result<String, String> {
    let mut m = map_of(text);
    let mut f = flags(&m);
    let mut c = custom(&m);
    let st = |k: &str| op[k].as_str().map(str::trim).filter(|s| !s.is_empty());
    let sym = || st("symbol").map(|s| crate::symbols::contract_symbol(&crate::watchlist::normalize(s))).filter(|s| !s.is_empty() && !crate::watchlist::is_header(s)).ok_or("symbol: a symbol".to_string());
    match op["op"].as_str().unwrap_or("") {
        "set" => {
            let col = color(st("color").unwrap_or("red"), &c)?;
            f.insert(sym()?, json!(col));
            *LAST.lock().unwrap() = Some(col);
        }
        "toggle" => {
            let s = sym()?;
            if f.remove(&s).is_none() {
                let last = LAST.lock().unwrap().clone();
                // It may have been removed since: red then.
                f.insert(s, json!(color(st("color").or(last.as_deref()).unwrap_or("red"), &c).unwrap_or("red".into())));
            }
        }
        "clear" => {
            f.remove(&sym()?);
        }
        "clearAll" => f.clear(),
        "addColor" => {
            let h = st("color").and_then(hex).ok_or("color: #RRGGBB")?;
            if BUILTIN.iter().any(|b| b.2 == h) || c.contains(&h) {
                return Err(format!("{h} is a flag color already"));
            }
            if c.len() >= MAX_CUSTOM {
                return Err(format!("At most {MAX_CUSTOM} added colors"));
            }
            c.push(h);
        }
        "removeColor" => {
            let h = st("color").and_then(hex).ok_or("color: #RRGGBB")?;
            if !c.contains(&h) {
                return Err(format!("{h} isn't an added color"));
            }
            c.retain(|x| *x != h);
            f.retain(|_, v| v.as_str() != Some(h.as_str()));
        }
        "resetColors" => {
            f.retain(|_, v| !v.as_str().is_some_and(|v| c.iter().any(|x| x == v)));
            c.clear();
        }
        other => return Err(format!("Unknown flag edit {other}")),
    }
    if f.is_empty() {
        m.remove(FLAGS_KEY);
    } else {
        f.insert(VERSION_ENTRY.into(), json!("2"));
        m.insert(FLAGS_KEY.into(), Value::Object(f));
    }
    if c.is_empty() {
        m.remove(COLORS_KEY);
    } else {
        m.insert(COLORS_KEY.into(), json!(c));
    }
    Ok(crate::prefs::file_text(&m))
}

/// What the shells draw: `{"colors":[{"id","name","hex","custom"}], "flags":{symbol: {"color","hex","name"}}, "count",
/// "canReset": there are added colors, "newColor": what the picker for another one starts on}`.
pub fn view(text: &str) -> Value {
    let m = map_of(text);
    let c = custom(&m);
    let mut colors: Vec<Value> = BUILTIN.iter().map(|b| json!({"id": b.0, "name": b.1, "hex": b.2, "custom": false})).collect();
    colors.extend(c.iter().map(|h| json!({"id": h, "name": h, "hex": h, "custom": true})));
    let mut out = Map::new();
    for (s, v) in flags(&m) {
        let id = v.as_str().unwrap_or("");
        // A flag whose added color was removed on another device still shows, in its own color.
        let found = colors.iter().find(|x| x["id"] == id).cloned().or_else(|| hex(id).map(|h| json!({"id": h, "name": h, "hex": h})));
        if let Some(x) = found {
            out.insert(s, json!({"color": x["id"], "hex": x["hex"], "name": x["name"]}));
        }
    }
    json!({"colors": colors, "count": out.len(), "flags": out, "canReset": !c.is_empty(), "newColor": "#FFD600"})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_set_toggle_and_clear() {
        let t = edit("{\"flashTicks\":true}", &json!({"op": "set", "symbol": "aapl"})).unwrap();
        let t = edit(&t, &json!({"op": "set", "symbol": "MSFT", "color": "Blue"})).unwrap();
        let v = view(&t);
        assert_eq!(v["flags"]["AAPL"]["color"], "red");
        assert_eq!(v["flags"]["AAPL"]["hex"], "#F23645");
        assert_eq!(v["flags"]["MSFT"]["hex"], "#2962FF");
        assert_eq!(v["colors"][2]["hex"], "#089981");
        assert_eq!(v["count"], 2);
        // Other keys stay.
        assert_eq!(map_of(&t)["flashTicks"], true);
        let t = edit(&t, &json!({"op": "toggle", "symbol": "AAPL"})).unwrap();
        assert!(view(&t)["flags"].get("AAPL").is_none());
        let t = edit(&t, &json!({"op": "toggle", "symbol": "AAPL", "color": "pink"})).unwrap();
        assert_eq!(view(&t)["flags"]["AAPL"]["color"], "pink");
        let t = edit(&t, &json!({"op": "clearAll"})).unwrap();
        assert!(map_of(&t).get(FLAGS_KEY).is_none());
        assert!(edit(&t, &json!({"op": "set", "symbol": "### STOCKS"})).is_err());
        assert!(edit(&t, &json!({"op": "set", "symbol": "AAPL", "color": "teal"})).is_err());
    }

    #[test]
    fn added_colors() {
        let t = edit("{}", &json!({"op": "addColor", "color": "0af"})).unwrap();
        assert_eq!(custom(&map_of(&t)), vec!["#00AAFF"]);
        assert!(edit(&t, &json!({"op": "addColor", "color": "#00aaff"})).is_err());
        assert!(edit(&t, &json!({"op": "addColor", "color": "#F23645"})).is_err());
        assert!(edit(&t, &json!({"op": "set", "symbol": "KO", "color": "#123456"})).is_err());
        let t = edit(&t, &json!({"op": "set", "symbol": "KO", "color": "#00aaff"})).unwrap();
        let v = view(&t);
        assert_eq!(v["flags"]["KO"]["hex"], "#00AAFF");
        assert_eq!(v["colors"].as_array().unwrap().len(), 8);
        // Removing the color removes its flags.
        let t = edit(&t, &json!({"op": "removeColor", "color": "#00AAFF"})).unwrap();
        assert!(map_of(&t).is_empty());
    }
}
