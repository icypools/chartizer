//! The windows a desktop app opens again: grid.json, `{"windows": [snapshot + "id", …]}` in the order they opened. A
//! snapshot is `Window::snapshot`, with "tabGroup" (the tabs of one window share it), "tabShown" (false: another tab of
//! the group is in front) and "frame" ([x, y, width, height]). An older file is one snapshot, with its other tabs under
//! "tabs".

use serde_json::{json, Value};

/// The id of the window an older file holds.
pub const MAIN: &str = "main";

/// The windows of a grid.json, none for a missing or damaged one.
pub fn parse(text: &str) -> Vec<Value> {
    let mut v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    if let Value::Array(a) = v["windows"].take() {
        // One whose charts don't fit its ids or its active chart is left out.
        let fits = |w: &Value| match (w["cells"].as_array(), w["cellIDs"].as_array()) {
            (Some(c), Some(ids)) => c.len() == ids.len() && (w["active"].as_u64().unwrap_or(0) as usize) < c.len(),
            _ => true,
        };
        let mut all: Vec<Value> = a.into_iter().filter(|w| w.is_object() && fits(w)).collect();
        // The Mac's first windows.json named the charts with a timeframe of their own by id.
        for w in &mut all {
            let ids = w["cellIDs"].clone();
            let at = |x: &Value| ids.as_array().into_iter().flatten().position(|i| i == x);
            if let Some(own) = w.get_mut("ownInterval").and_then(Value::as_array_mut).filter(|o| o.iter().any(Value::is_string)) {
                *own = own.iter().filter_map(at).map(|i| json!(i)).collect();
            }
        }
        own_ids(&mut all);
        return all;
    }
    if !v["preset"].is_object() {
        return vec![];
    }
    let tabs = v.as_object_mut().and_then(|o| o.remove("tabs"));
    let mut out = vec![v];
    out.extend(tabs.iter().flat_map(|t| t.as_array().into_iter().flatten()).cloned());
    let several = out.len() > 1;
    for (k, w) in out.iter_mut().enumerate() {
        w["id"] = json!(if k == 0 { MAIN.to_string() } else { format!("{MAIN}-{}", k + 1) });
        if several {
            w["tabGroup"] = json!(MAIN);
            w["tabShown"] = json!(k == 0);
        }
    }
    own_ids(&mut out);
    out
}

/// A chart id another window has too (each window's first chart was "0") is replaced: a zoom is saved under it.
fn own_ids(windows: &mut [Value]) {
    let mut seen = std::collections::HashSet::new();
    for id in windows.iter_mut().filter_map(|w| w.get_mut("cellIDs")).filter_map(Value::as_array_mut).flatten() {
        if !seen.insert(id.as_str().unwrap_or("").to_string()) {
            *id = json!(crate::watchlist::new_id());
        }
    }
}

pub fn text(windows: &[Value]) -> String {
    json!({"windows": windows}).to_string()
}

/// The file with `window` in the place of the one with its id, or added at the end.
pub fn put(file: &str, window: Value) -> String {
    let mut all = parse(file);
    match all.iter_mut().find(|w| w["id"] == window["id"]) {
        Some(w) => *w = window,
        None => all.push(window),
    }
    text(&all)
}

/// The file with its windows in the order of `ids`; None when they are.
pub fn order(file: &str, ids: &[String]) -> Option<String> {
    let mut all = parse(file);
    all.sort_by_key(|w| ids.iter().position(|i| w["id"] == i.as_str()).unwrap_or(ids.len()));
    let new = text(&all);
    (new != text(&parse(file))).then_some(new)
}

/// The file without the closed window `id`; None when it wasn't there.
pub fn forget(file: &str, id: &str) -> Option<String> {
    let mut all = parse(file);
    let n = all.len();
    all.retain(|w| w["id"] != id);
    (all.len() < n).then(|| text(&all))
}

/// The windows with their tabs together, in the order each window's first tab opened.
pub fn groups(windows: Vec<Value>) -> Vec<Vec<Value>> {
    let mut out: Vec<Vec<Value>> = vec![];
    for w in windows {
        match out.iter_mut().find(|g| w["tabGroup"].is_string() && g[0]["tabGroup"] == w["tabGroup"]) {
            Some(g) => g.push(w),
            None => out.push(vec![w]),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_replaced_forgotten_and_grouped() {
        let w = |id: &str, g: Value| json!({"id": id, "preset": {}, "tabGroup": g});
        let f = put(&put(&put("", w("main", json!("a"))), w("b", Value::Null)), w("c", json!("a")));
        let ids = |v: &[Value]| v.iter().map(|w| w["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(ids(&parse(&f)), ["main", "b", "c"]);
        assert_eq!(groups(parse(&f)).iter().map(|g| ids(g)).collect::<Vec<_>>(), [vec!["main", "c"], vec!["b"]]);
        let f = put(&f, json!({"id": "b", "active": 2}));
        assert_eq!(parse(&f)[1]["active"], 2);
        assert_eq!(ids(&parse(&forget(&f, "main").unwrap())), ["b", "c"]);
        assert_eq!(forget(&f, "x"), None);
        let to = |ids: &[&str]| ids.iter().map(|i| i.to_string()).collect::<Vec<_>>();
        assert_eq!(ids(&parse(&order(&f, &to(&["c", "b", "main"])).unwrap())), ["c", "b", "main"]);
        assert_eq!(order(&f, &to(&["main", "b", "c"])), None);
        let old = parse(r#"{"windows":[{"id":"A","cellIDs":["X","Y"],"ownInterval":["Y"]}]}"#);
        assert_eq!(old[0]["ownInterval"], json!([1]));
        assert!(parse(r#"{"windows":[{"id":"A","cells":[{}],"cellIDs":["X"],"active":1},{"id":"B","cells":[{}],"cellIDs":[]}]}"#).is_empty());
        assert!(parse("junk").is_empty() && parse("{}").is_empty());
    }

    #[test]
    fn an_older_file_is_one_window_with_its_tabs() {
        let v = parse(r#"{"preset":{"groups":[1]},"active":0,"tabs":[{"preset":{"groups":[2]}}]}"#);
        assert_eq!((v.len(), &v[0]["id"], &v[1]["tabGroup"], &v[1]["tabShown"], &v[0]["tabs"]), (2, &json!("main"), &json!("main"), &json!(false), &Value::Null));
        assert_eq!(parse(r#"{"preset":{"groups":[1]}}"#)[0]["tabGroup"], Value::Null);
    }

    #[test]
    fn two_windows_dont_share_a_chart_id() {
        let w = parse(r#"{"windows":[{"id":"A","cellIDs":["0"]},{"id":"B","cellIDs":["0","1"]}]}"#);
        assert_eq!((&w[0]["cellIDs"][0], &w[1]["cellIDs"][1]), (&json!("0"), &json!("1")));
        assert_ne!(w[1]["cellIDs"][0], "0");
    }
}
