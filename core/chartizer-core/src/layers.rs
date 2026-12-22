//! Visual order of what's drawn on the price chart, back to front (the Mac's Layers.swift, which is now a wrapper of
//! this). Keys: "volume", "price", "ma" (the moving averages), "st:<study id>" (an overlay indicator), "cmp:<symbol>"
//! (a compare), "drawings". Only keys the user has moved are stored (prefs.json "chart.layers"); anything else takes
//! its shipped place (`rank`). Indicator panes hold one indicator each, so order only matters on the price chart.

use crate::indicators::StudyKind;

/// A study on the chart, as the order sees it: its id and kind.
pub type LayerStudy<'a> = (&'a str, StudyKind);

/// The four moves.
pub const MOVES: [&str; 4] = ["front", "forward", "backward", "back"];

/// Shipped order: volume, volume profiles, price, averages, other overlays, compares, drawings.
pub fn rank(key: &str, studies: &[LayerStudy]) -> i32 {
    match key {
        "volume" => 0,
        "price" => 2,
        "ma" => 3,
        "drawings" => 6,
        k if k.starts_with("cmp:") => 5,
        k if k.starts_with("st:") => match studies.iter().find(|(id, _)| k[3..] == **id) {
            Some((_, StudyKind::VpFixed | StudyKind::VpVisible)) => 1,
            _ => 4,
        },
        _ => 4,
    }
}

/// The keys present on a chart, in shipped order (the volume only while the Volume indicator is on).
pub fn present(studies: &[LayerStudy], has_averages: bool, has_volume: bool, compares: &[String]) -> Vec<String> {
    let mut keys = if has_volume { vec!["volume".to_string()] } else { vec![] };
    keys.push("price".to_string());
    if has_averages {
        keys.push("ma".into());
    }
    keys.extend(studies.iter().filter(|(_, k)| k.overlay()).map(|(id, _)| format!("st:{id}")));
    keys.extend(compares.iter().map(|c| format!("cmp:{c}")));
    keys.push("drawings".into());
    let mut e: Vec<(usize, String)> = keys.into_iter().enumerate().collect();
    e.sort_by_key(|(i, k)| (rank(k, studies), *i));
    e.into_iter().map(|(_, k)| k).collect()
}

/// The present keys back to front: the stored order first, then each key the user hasn't moved placed after the last
/// key ranked at or below it.
pub fn resolve(order: &[String], present: &[String], studies: &[LayerStudy]) -> Vec<String> {
    let mut out: Vec<String> = order.iter().filter(|k| present.contains(k)).cloned().collect();
    for k in present {
        if out.contains(k) {
            continue;
        }
        let r = rank(k, studies);
        match out.iter().rposition(|x| rank(x, studies) <= r) {
            Some(i) => out.insert(i + 1, k.clone()),
            None => out.insert(0, k.clone()),
        }
    }
    out
}

/// The order after moving `key` (`mv`: front, forward, backward or back), or None when it can't move that way.
pub fn moved(order: &[String], key: &str, mv: &str, present: &[String], studies: &[LayerStudy]) -> Option<Vec<String>> {
    let mut cur = resolve(order, present, studies);
    let i = cur.iter().position(|x| x == key)? as i64;
    let to = match mv {
        "front" => cur.len() as i64 - 1,
        "back" => 0,
        "forward" => i + 1,
        "backward" => i - 1,
        _ => return None,
    };
    if to < 0 || to as usize >= cur.len() || to == i {
        return None;
    }
    let k = cur.remove(i as usize);
    cur.insert(to as usize, k);
    Some(cur)
}

/// What to store after a move: the order, or nothing when it is the shipped order again.
pub fn stored(order: Vec<String>, present: &[String]) -> Vec<String> {
    if order == present { vec![] } else { order }
}

/// A key's name for people and agents.
pub fn title(key: &str, studies: &[LayerStudy]) -> String {
    match key {
        "volume" => "Volume".into(),
        "price" => "Price".into(),
        "ma" => "Moving Averages".into(),
        "drawings" => "Drawings".into(),
        k if k.starts_with("cmp:") => format!("Compare {}", crate::symbols::display(&k[4..])),
        k => studies.iter().find(|(id, _)| k.strip_prefix("st:") == Some(*id)).map(|(_, s)| s.name().to_string()).unwrap_or_else(|| k.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_order_and_moves() {
        let st: Vec<LayerStudy> = vec![("b", StudyKind::Bb), ("v", StudyKind::VpVisible)];
        let p = present(&st, true, true, &["MSFT".into()]);
        assert_eq!(present(&st, false, false, &[]), ["st:v", "price", "st:b", "drawings"]);
        assert_eq!(p, ["volume", "st:v", "price", "ma", "st:b", "cmp:MSFT", "drawings"]);
        assert_eq!(moved(&[], "st:v", "front", &p, &st).unwrap().last().unwrap(), "st:v");
        assert!(moved(&[], "volume", "back", &p, &st).is_none());
        assert_eq!(moved(&[], "price", "backward", &p, &st).unwrap()[..3], ["volume", "price", "st:v"]);
        let r = resolve(&["price".into(), "volume".into(), "drawings".into()], &["volume".into(), "price".into(), "ma".into(), "drawings".into()], &st);
        assert_eq!(r, ["price", "volume", "ma", "drawings"]);
        assert_eq!(title("st:b", &st), StudyKind::Bb.name());
        assert_eq!(title("cmp:X", &st), "Compare X");
    }
}
