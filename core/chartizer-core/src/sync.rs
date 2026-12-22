//! Three-way JSON merge for synced config files (CloudSync.swift): watchlists.json, layouts.json, strategies.json,
//! portfolios.json, themes.json, settings.json, prefs.json. Each device keeps working on its local files; when a file
//! changed on both sides since the last sync (`base`), objects are merged key by key, arrays of objects with an "id"
//! item by item, arrays of strings by additions and removals; anything else takes the newer side.

use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// The synced files and the keys that stay on each device.
pub const FILES: &[(&str, &[&str])] = &[
    ("watchlists.json", &["selectedListID"]),
    ("layouts.json", &["current"]),
    ("strategies.json", &[]),
    ("portfolios.json", &[]),
    ("themes.json", &[]),
    ("settings.json", &["symbol", "interval", "watchlistWidth", "compareSymbols", "provider", "zoom"]),
    ("prefs.json", &["watchlist.colWidths", "aiControl", "sync.enabled", "sync.bookmark", "sync.folder", "options.columns", "options.columns.phone", "fin.tab"]),
];

/// Equality as Foundation's `isEqual` sees parsed JSON: numbers by value, and true / false equal to 1 / 0.
pub fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => equal(x, y),
        _ => false,
    }
}

fn as_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

pub fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| equal(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| equal(v, w))),
        _ => match (as_number(a), as_number(b)) {
            (Some(x), Some(y)) => x == y,
            _ => false,
        },
    }
}

/// Merges `local` and `remote` (JSON text) against `base`, the version both started from. `local_only` keys of a
/// top-level object keep the local value. Written as the Mac's `JSONSerialization` writes it (crate::swift_json).
pub fn merge_json(base: Option<&str>, local: &str, remote: &str, local_newer: bool, local_only: &[&str]) -> serde_json::Result<String> {
    let b: Option<Value> = base.and_then(|s| serde_json::from_str(s).ok());
    let l: Value = serde_json::from_str(local)?;
    let r: Value = serde_json::from_str(remote)?;
    let mut m = merge(b.as_ref(), &l, &r, local_newer);
    if let (Value::Object(d), Value::Object(ld)) = (&mut m, &l) {
        for k in local_only {
            match ld.get(*k) {
                Some(v) => {
                    d.insert(k.to_string(), v.clone());
                }
                None => {
                    d.remove(*k);
                }
            }
        }
    }
    Ok(crate::swift_json::serialization(&m))
}

pub fn merge(b: Option<&Value>, l: &Value, r: &Value, local_newer: bool) -> Value {
    if equal(l, r) {
        return l.clone();
    }
    if same(Some(l), b) {
        return r.clone();
    }
    if same(Some(r), b) {
        return l.clone();
    }
    // Both changed.
    if let (Value::Object(ld), Value::Object(rd)) = (l, r) {
        let empty = Map::new();
        let bd = match b {
            Some(Value::Object(m)) => m,
            _ => &empty,
        };
        let mut out = Map::new();
        let keys: HashSet<&String> = ld.keys().chain(rd.keys()).collect();
        for k in keys {
            let bk = bd.get(k);
            match (ld.get(k), rd.get(k)) {
                // Deleted on one side: kept if edited on the other.
                (None, Some(rv)) => {
                    if !same(Some(rv), bk) || bk.is_none() {
                        out.insert(k.clone(), rv.clone());
                    }
                }
                (Some(lv), None) => {
                    if !same(Some(lv), bk) || bk.is_none() {
                        out.insert(k.clone(), lv.clone());
                    }
                }
                (Some(lv), Some(rv)) => {
                    out.insert(k.clone(), merge(bk, lv, rv, local_newer));
                }
                (None, None) => {}
            }
        }
        return Value::Object(out);
    }
    if let (Value::Array(la), Value::Array(ra)) = (l, r) {
        let empty = vec![];
        let ba = match b {
            Some(Value::Array(a)) => a,
            _ => &empty,
        };
        if let Some(m) = merge_by_id(ba, la, ra, local_newer) {
            return Value::Array(m);
        }
        if let Some(m) = merge_strings(ba, la, ra, local_newer) {
            return Value::Array(m);
        }
    }
    if local_newer { l.clone() } else { r.clone() }
}

fn by_id(a: &[Value]) -> Option<Vec<(String, Value)>> {
    a.iter()
        .map(|x| match x.get("id") {
            Some(Value::String(id)) if x.is_object() => Some((id.clone(), x.clone())),
            _ => None,
        })
        .collect()
}

fn sans_id(x: &Value) -> Option<Value> {
    let mut d = x.as_object()?.clone();
    d.remove("id");
    Some(Value::Object(d))
}

/// Arrays of objects with an "id" (watchlists, layouts, strategies): merged item by item.
fn merge_by_id(b: &[Value], l: &[Value], r: &[Value], local_newer: bool) -> Option<Vec<Value>> {
    let mut lb = by_id(l)?;
    let rb = by_id(r)?;
    let mut bb: HashMap<String, Value> = HashMap::new();
    for (id, v) in by_id(b).unwrap_or_default() {
        bb.entry(id).or_insert(v);
    }
    // First sync between two devices: items with the same name but different ids (each device's starter "Watchlist")
    // are the same item and take the folder's id; items without a name (moving averages) are the same item when
    // everything but the id is equal.
    if bb.is_empty() {
        let r_ids: HashSet<&String> = rb.iter().map(|x| &x.0).collect();
        for k in 0..lb.len() {
            let (id, item) = lb[k].clone();
            if r_ids.contains(&id) {
                continue;
            }
            let name = item.get("name").and_then(|n| n.as_str());
            let found = rb.iter().find(|(_, rv)| match name {
                Some(n) => rv.get("name").and_then(|x| x.as_str()) == Some(n),
                None => match (sans_id(rv), sans_id(&item)) {
                    (Some(a), Some(c)) => equal(&a, &c),
                    _ => false,
                },
            });
            let Some((mid, _)) = found else { continue };
            if lb.iter().any(|x| &x.0 == mid) {
                continue;
            }
            let Value::Object(mut d) = item else { continue };
            d.insert("id".into(), Value::String(mid.clone()));
            lb[k] = (mid.clone(), Value::Object(d));
        }
    }
    let first = |v: &[(String, Value)]| {
        let mut m: HashMap<String, Value> = HashMap::new();
        for (id, x) in v {
            m.entry(id.clone()).or_insert(x.clone());
        }
        m
    };
    let (lm, rm) = (first(&lb), first(&rb));
    let order: Vec<&String> =
        if local_newer { lb.iter().chain(rb.iter()).map(|x| &x.0).collect() } else { rb.iter().chain(lb.iter()).map(|x| &x.0).collect() };
    let mut seen = HashSet::new();
    let mut out = vec![];
    for id in order {
        if !seen.insert(id.clone()) {
            continue;
        }
        let bv = bb.get(id);
        match (lm.get(id), rm.get(id)) {
            (Some(lv), Some(rv)) => out.push(merge(bv, lv, rv, local_newer)),
            // Removed on the other side unless edited here.
            (Some(lv), None) => {
                if bv.is_none() || !same(Some(lv), bv) {
                    out.push(lv.clone())
                }
            }
            (None, Some(rv)) => {
                if bv.is_none() || !same(Some(rv), bv) {
                    out.push(rv.clone())
                }
            }
            (None, None) => {}
        }
    }
    Some(out)
}

fn strings(a: &[Value]) -> Option<Vec<String>> {
    a.iter().map(|x| x.as_str().map(String::from)).collect()
}

/// Arrays of strings (a watchlist's symbols): additions and removals from both sides.
fn merge_strings(b: &[Value], l: &[Value], r: &[Value], local_newer: bool) -> Option<Vec<Value>> {
    let ls = strings(l)?;
    let rs = strings(r)?;
    let bs: HashSet<String> = strings(b).unwrap_or_default().into_iter().collect();
    let (first, other) = if local_newer { (&ls, &rs) } else { (&rs, &ls) };
    let other_set: HashSet<&String> = other.iter().collect();
    let first_set: HashSet<&String> = first.iter().collect();
    // Drop what the other side removed.
    let mut out: Vec<String> = first.iter().filter(|s| !(bs.contains(*s) && !other_set.contains(s))).cloned().collect();
    // Add what the other side added, after the symbol it follows there.
    for (i, s) in other.iter().enumerate() {
        if first_set.contains(s) || bs.contains(s) {
            continue;
        }
        let anchor = if i > 0 { out.iter().position(|x| *x == other[i - 1]).map(|p| p + 1) } else { Some(0) };
        let at = anchor.unwrap_or(out.len()).min(out.len());
        out.insert(at, s.clone());
    }
    Some(out.into_iter().map(Value::String).collect())
}

// MARK: - Syncing a folder (CloudSync.syncNow)
//
// The folder holds the same files as the Mac's iCloud Drive/Chartizer folder (or CHARTIZER_SYNC_DIR): FILES by name,
// each the JSON text the Mac writes, plus `<name>.bak`, the folder's previous copy, kept before it is overwritten.
// Each device keeps the version both sides had at its last sync in `<local dir>/.sync-base/<name>`. The ports keep
// settings.json's chart part locally as chart.json (`local_name`); everything else has the same name.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The local file a synced file is kept in by the Linux, Windows and Android apps.
pub fn local_name(name: &str) -> &str {
    if name == "settings.json" { "chart.json" } else { name }
}

/// The keys of `name` that stay on each device.
pub fn local_only(name: &str) -> &'static [&'static str] {
    FILES.iter().find(|f| f.0 == name).map(|f| f.1).unwrap_or(&[])
}

/// Two files hold the same JSON (key order and formatting don't count); unreadable JSON compares as text.
pub fn equal_text(a: Option<&str>, b: Option<&str>) -> bool {
    if a == b {
        return true;
    }
    let (Some(a), Some(b)) = (a, b) else { return false };
    match (serde_json::from_str::<Value>(a), serde_json::from_str::<Value>(b)) {
        (Ok(x), Ok(y)) => equal(&x, &y),
        _ => false,
    }
}

/// `equal_text` without the keys that stay on each device. CloudSync.swift compares whole files, so two devices whose
/// own keys differ (each its selected watchlist) take turns rewriting the folder at every pass; leaving those keys
/// out stops that, and the folder's files stay the same as the Mac writes them.
pub fn same_shared(a: Option<&str>, b: Option<&str>, local_only: &[&str]) -> bool {
    if equal_text(a, b) {
        return true;
    }
    if local_only.is_empty() {
        return false;
    }
    let (Some(a), Some(b)) = (a, b) else { return false };
    match (serde_json::from_str::<Value>(a), serde_json::from_str::<Value>(b)) {
        (Ok(Value::Object(mut x)), Ok(Value::Object(mut y))) => {
            for k in local_only {
                x.remove(*k);
                y.remove(*k);
            }
            equal(&Value::Object(x), &Value::Object(y))
        }
        _ => false,
    }
}

/// One file's three versions: here, in the folder, and at the last sync.
#[derive(Clone, Debug, Default)]
pub struct Versions {
    pub local: Option<String>,
    pub remote: Option<String>,
    pub base: Option<String>,
    /// The local file was modified at the same time as the folder's copy or later.
    pub local_newer: bool,
}

/// What one file's sync writes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub local: Option<String>,
    pub remote: Option<String>,
    pub base: Option<String>,
    /// "← folder", "→ folder" or "merged".
    pub change: Option<&'static str>,
}

/// Switches a device turns on for itself only: not even a device without a prefs.json takes them from another.
const OWN_SWITCHES: [&str; 4] = ["aiControl", "sync.enabled", "sync.bookmark", "sync.folder"];

fn without_switches(text: &str) -> String {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(mut m)) if OWN_SWITCHES.iter().any(|k| m.contains_key(*k)) => {
            m.retain(|k, _| !OWN_SWITCHES.contains(&k.as_str()));
            crate::swift_json::serialization(&Value::Object(m))
        }
        _ => text.to_string(),
    }
}

/// Takes the folder's version but keeps this device's own keys.
pub(crate) fn keep_local_only(remote: &str, local: Option<&str>, keys: &[&str]) -> serde_json::Result<String> {
    let Some(local) = local else { return Ok(without_switches(remote)) };
    if keys.is_empty() {
        return Ok(remote.to_string());
    }
    let (Ok(Value::Object(mut r)), Ok(Value::Object(l))) = (serde_json::from_str::<Value>(remote), serde_json::from_str::<Value>(local)) else {
        return Ok(remote.to_string());
    };
    for k in keys {
        match l.get(*k) {
            Some(v) => {
                r.insert(k.to_string(), v.clone());
            }
            None => {
                r.remove(*k);
            }
        }
    }
    Ok(crate::swift_json::serialization(&Value::Object(r)))
}

/// `text`, made from `base`, with what a sync has changed since (`synced`) merged in; None when that changes nothing.
pub fn rebased(name: &str, base: Option<&str>, synced: &str, text: &str) -> Option<String> {
    let (base, text) = same_items(base, synced, text);
    let v = Versions { local: Some(text), remote: Some(synced.into()), base, local_newer: true };
    plan(name, &v).ok()?.local
}

/// `base` and `text` with the ids a first sync gave this device's items (`merge_by_id`: an item takes the id of the
/// folder's of the same name): an id `synced` no longer has, for an item it has by name under one `base` hasn't.
fn same_items(base: Option<&str>, synced: &str, text: &str) -> (Option<String>, String) {
    fn items(v: &Value) -> Vec<(String, &str, &str)> {
        let lists: Vec<(String, &Value)> = match v {
            Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), v)).collect(),
            v => vec![(String::new(), v)],
        };
        lists.into_iter().flat_map(|(k, l)| l.as_array().into_iter().flatten().filter_map(move |x| Some((k.clone(), x["id"].as_str()?, x["name"].as_str()?)))).collect()
    }
    let (mut b, mut t) = (base.unwrap_or("").to_string(), text.to_string());
    if let (Ok(was), Ok(now)) = (serde_json::from_str::<Value>(&b), serde_json::from_str::<Value>(synced)) {
        let (was, now) = (items(&was), items(&now));
        for (k, id, name) in was.iter().filter(|w| !now.iter().any(|n| n.1 == w.1)) {
            if let Some((_, new, _)) = now.iter().find(|n| n.0 == *k && n.2 == *name && !was.iter().any(|w| w.1 == n.1)) {
                let (from, to) = (json_text(id), json_text(new));
                (b, t) = (b.replace(&from, &to), t.replace(&from, &to));
            }
        }
    }
    (base.map(|_| b), t)
}

fn json_text(s: &str) -> String {
    Value::from(s).to_string()
}

/// The three-way sync of one file, as CloudSync.syncNow: unchanged on both sides (base refreshed); changed in the
/// folder only (taken, this device's keys kept); changed here only or new to the folder (written there); changed on
/// both (merged, the newer file winning where both changed the same item).
pub fn plan(name: &str, v: &Versions) -> Result<Plan, String> {
    let keys = local_only(name);
    // A copy that doesn't read (half written, cut short) is never taken, sent or merged: nothing is written until it
    // is whole again, so neither side's good copy is replaced by it. A damaged base only loses the merge's memory.
    let json = |t: &str| serde_json::from_str::<Value>(t).is_ok();
    // (A blank file is none, as in userfile.rs `load`.)
    let local = v.local.as_deref().filter(|t| !t.trim().is_empty());
    if local.is_some_and(|t| !json(t)) {
        return Err(format!("{name}: this device's copy doesn't read, so it isn't synced"));
    }
    if v.remote.as_deref().is_some_and(|t| !json(t)) {
        return Err(format!("{name}: the sync folder's copy doesn't read, so it isn't taken"));
    }
    let (l, r) = (local, v.remote.as_deref());
    let b = v.base.as_deref().filter(|t| json(t));
    let (lr, lb, rb) = (same_shared(l, r, keys), same_shared(l, b, keys), same_shared(r, b, keys));
    let mut p = Plan::default();
    if lr {
        // The base is refreshed when it differs at all, this device's own keys included (as CloudSync.pass).
        if let Some(l) = l {
            if !equal_text(Some(l), b) {
                p.base = Some(l.to_string());
            }
        }
        return Ok(p);
    }
    if lb {
        if let Some(r) = r {
            let merged = keep_local_only(r, l, keys).map_err(|e| format!("{name}: {e}"))?;
            if !same_shared(Some(&merged), Some(r), keys) {
                p.remote = Some(merged.clone());
            }
            p.local = Some(merged.clone());
            p.base = Some(merged);
            p.change = Some("← folder");
            return Ok(p);
        }
    }
    if rb || r.is_none() {
        if let Some(l) = l {
            p.remote = Some(l.to_string());
            p.base = Some(l.to_string());
            p.change = Some("→ folder");
            return Ok(p);
        }
    }
    if let (Some(l), Some(r)) = (l, r) {
        let merged = merge_json(b, l, r, v.local_newer, keys).map_err(|e| format!("{name}: {e}"))?;
        // Written back here whenever the text differs (also only in formatting), as CloudSync.pass.
        if merged != l {
            p.local = Some(merged.clone());
        }
        if !same_shared(Some(&merged), Some(r), keys) {
            p.remote = Some(merged.clone());
        }
        p.base = Some(merged);
        p.change = Some("merged");
    }
    Ok(p)
}

/// What a pass did: lines such as "watchlists.json ← folder", the local files to read back in, and the first error.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub changes: Vec<String>,
    /// Local file names (`local_name`) that changed here.
    pub reload: Vec<String>,
    pub error: Option<String>,
}

fn modified(p: &Path) -> SystemTime {
    std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Writes through a temporary file and a rename, so a reader never sees half a file.
pub fn write_atomic(p: &Path, text: &str) -> std::io::Result<()> {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = p.with_file_name(format!(".{name}.tmp"));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, p).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Writes a file of the sync folder, keeping its previous copy as `<name>.bak`.
pub fn write_remote(p: &Path, text: &str) -> std::io::Result<()> {
    if p.exists() {
        let bak = PathBuf::from(format!("{}.bak", p.display()));
        let _ = std::fs::remove_file(&bak);
        let _ = std::fs::copy(p, &bak);
    }
    write_atomic(p, text)
}

pub fn base_dir(local_dir: &Path) -> PathBuf {
    local_dir.join(".sync-base")
}

fn read(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok()
}

/// The text of a shared file that is there but couldn't be read (a cloud app has it locked, or it isn't downloaded and
/// the computer is offline): it reads as damaged, so it is told and left alone, never taken for missing.
pub const UNREADABLE: &str = "unreadable";

fn read_shared(p: &Path) -> Option<String> {
    match std::fs::read_to_string(p) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(UNREADABLE.into()),
    }
}

/// The whole sync in one file (`export_bundle`'s document), kept in the folder next to `FILES`: on a phone most cloud
/// services let an app open a file but not a folder, so a phone can share just this one. A device that has the folder
/// keeps both in step.
pub const BUNDLE: &str = "Chartizer Sync.json";

/// The shared place's files as read: text and modification time by name (`FILES`, `BUNDLE`).
pub type Shared = HashMap<String, (Option<String>, SystemTime)>;

/// This device's side of a pass.
pub struct Device<'a> {
    pub local: &'a Path,
    pub base: PathBuf,
    /// The Mac and iPhone keep settings.json under its own name (`local_name` is for the others).
    pub own_names: bool,
}

impl<'a> Device<'a> {
    pub fn new(local: &'a Path) -> Device<'a> {
        Device { local, base: base_dir(local), own_names: false }
    }

    fn name<'n>(&self, name: &'n str) -> &'n str {
        if self.own_names { name } else { local_name(name) }
    }

    /// Makes the folders, and forgets the last synced versions when `place` (a path, a picked folder's or file's
    /// address) isn't the one they came from: against another place's files they would make this device's items look
    /// deleted there. The first pass at a new place then merges both sides and drops nothing.
    pub fn at(&self, place: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(self.local)?;
        let mark = self.base.join("place.txt");
        let was = read(&mark);
        if was.as_deref().is_some_and(|w| w != place) {
            std::fs::remove_dir_all(&self.base)?;
        }
        std::fs::create_dir_all(&self.base)?;
        if was.as_deref() != Some(place) {
            write_atomic(&mark, place)?;
        }
        Ok(())
    }
}

/// What a pass leaves for its caller: the shared place's files to write and, once they are written, the versions both
/// sides now have (`save_bases`), so a failed write is tried again at the next pass.
#[derive(Clone, Debug, Default)]
pub struct Pass {
    pub report: Report,
    pub writes: Vec<(String, String)>,
    pub bases: Vec<(PathBuf, String)>,
}

/// Every file of `FILES` between this device and one shared copy of them. `put` writes the shared side at once (an
/// error leaves that file as it was on both); without it the writes and the bases are left to the caller.
fn pass_files(dev: &Device, base: &Path, shared: &Shared, mut put: Option<&mut dyn FnMut(&str, &str) -> std::io::Result<()>>) -> Pass {
    let mut out = Pass::default();
    for (name, _) in FILES {
        let (lp, bp) = (dev.local.join(dev.name(name)), base.join(name));
        let (rtext, rtime) = shared.get(*name).cloned().unwrap_or((None, SystemTime::UNIX_EPOCH));
        let v = Versions { local: read(&lp), remote: rtext, base: read(&bp), local_newer: modified(&lp) >= rtime };
        let p = match plan(name, &v) {
            Ok(p) => p,
            Err(e) => {
                out.report.error.get_or_insert(e);
                continue;
            }
        };
        // The shared side first: if that fails, nothing here changes and the next pass tries again.
        let done = (|| -> std::io::Result<bool> {
            if let Some(t) = &p.remote {
                match put.as_mut() {
                    Some(put) => put(name, t)?,
                    None => out.writes.push((name.to_string(), t.clone())),
                }
            }
            if let Some(t) = &p.local {
                // Saved here meanwhile: the next pass merges that too.
                if !crate::userfile::replace(&lp, v.local.as_deref(), t)? {
                    return Ok(false);
                }
            }
            if let Some(t) = &p.base {
                match put {
                    Some(_) => write_atomic(&bp, t)?,
                    None => out.bases.push((bp.clone(), t.clone())),
                }
            }
            Ok(true)
        })();
        match done {
            Ok(true) => {}
            Ok(false) => continue,
            Err(e) => {
                out.report.error.get_or_insert(format!("{name}: {e}"));
                continue;
            }
        }
        if p.local.is_some() {
            out.report.reload.push(dev.name(name).to_string());
        }
        if let Some(c) = p.change {
            out.report.changes.push(format!("{name} {c}"));
        }
    }
    out
}

/// The same between this device and the one file `BUNDLE` (`text` and its time): at most one write, the whole file.
fn pass_bundle(dev: &Device, text: Option<&str>, time: SystemTime) -> Pass {
    let text = text.filter(|t| !t.trim().is_empty());
    let files = match text.map(import_bundle) {
        Some(None) => return Pass { report: Report { error: Some(format!("{BUNDLE} doesn't read, so it isn't taken")), ..Default::default() }, ..Default::default() },
        Some(Some(f)) => f,
        None => vec![],
    };
    let mut shared: Shared = files.into_iter().map(|(n, t)| (n, (Some(t), time))).collect();
    let mut out = pass_files(dev, &dev.base.join("file"), &shared, None);
    if !out.writes.is_empty() {
        for (n, t) in out.writes.drain(..) {
            shared.insert(n, (Some(t), time));
        }
        let all: Vec<(String, String)> = shared.into_iter().filter_map(|(n, (t, _))| Some((n, t?))).collect();
        out.writes = vec![(BUNDLE.to_string(), export_bundle(&all))];
    }
    out
}

/// Adds the one-file pass to the folder's: a file both moved is told once.
fn and_bundle(mut a: Pass, b: Pass) -> Pass {
    for c in b.report.changes {
        let name = c.split(' ').next().unwrap_or("").to_string();
        if !a.report.changes.iter().any(|x| x.starts_with(&name)) {
            a.report.changes.push(c);
        }
    }
    for r in b.report.reload {
        if !a.report.reload.contains(&r) {
            a.report.reload.push(r);
        }
    }
    a.report.error = a.report.error.or(b.report.error);
    a.writes.extend(b.writes);
    a.bases.extend(b.bases);
    a
}

/// One pass with a shared place the app reads and writes itself (iCloud Drive's coordinated files, Android's picked
/// folder or file). `shared` holds what is there; `file_only` when the person shares only `BUNDLE`.
pub fn sync_shared(dev: &Device, place: &str, shared: &Shared, file_only: bool) -> Pass {
    if let Err(e) = dev.at(place) {
        return Pass { report: Report { error: Some(e.to_string()), ..Default::default() }, ..Default::default() };
    }
    let first = if file_only { Pass::default() } else { pass_files(dev, &dev.base, shared, None) };
    let (text, time) = shared.get(BUNDLE).cloned().unwrap_or((None, SystemTime::UNIX_EPOCH));
    let second = pass_bundle(dev, text.as_deref(), time);
    // What came from the one file goes on to the others in the same pass (a later write or base replaces an earlier).
    let more = if file_only || second.report.reload.is_empty() {
        Pass::default()
    } else {
        let mut now = shared.clone();
        for (n, t) in &first.writes {
            now.insert(n.clone(), (Some(t.clone()), SystemTime::now()));
        }
        Pass { report: Report::default(), ..pass_files(dev, &dev.base, &now, None) }
    };
    let mut out = and_bundle(first, second);
    for (n, t) in more.writes {
        out.writes.retain(|w| w.0 != n);
        out.writes.push((n, t));
    }
    out.bases.extend(more.bases);
    if file_only {
        for c in &mut out.report.changes {
            *c = c.replace("folder", "file");
        }
    }
    out
}

/// One pass between `dev` and `folder`, read and written here.
pub fn sync_folder(dev: &Device, folder: &Path) -> Report {
    let setup = (|| -> std::io::Result<()> {
        // Made if missing, but not where its parent is gone too (a drive that isn't mounted).
        if !folder.is_dir() && folder.parent().is_some_and(|p| !p.as_os_str().is_empty() && !p.is_dir()) {
            return Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("{} isn't reachable", folder.display())));
        }
        std::fs::create_dir_all(folder)?;
        clean_folder_once(folder);
        dev.at(&folder.display().to_string())
    })();
    if let Err(e) = setup {
        return Report { error: Some(e.to_string()), ..Default::default() };
    }
    let at = |n: &str| (read_shared(&folder.join(n)), modified(&folder.join(n)));
    let shared: Shared = FILES.iter().map(|(n, _)| (n.to_string(), at(n))).collect();
    let mut write = |n: &str, t: &str| write_remote(&folder.join(n), t);
    let first = pass_files(dev, &dev.base, &shared, Some(&mut write));
    let (text, time) = at(BUNDLE);
    let second = pass_bundle(dev, text.as_deref(), time);
    let saved = second.writes.iter().try_for_each(|(n, t)| write_remote(&folder.join(n), t)).and_then(|_| save_bases(&second.bases));
    // What came from the one file goes on to the others at once, not at the next pass.
    if !second.report.reload.is_empty() {
        let shared: Shared = FILES.iter().map(|(n, _)| (n.to_string(), at(n))).collect();
        pass_files(dev, &dev.base, &shared, Some(&mut write));
    }
    let mut rep = and_bundle(first, second).report;
    if let Err(e) = saved {
        rep.error.get_or_insert(format!("{BUNDLE}: {e}"));
    }
    rep
}

/// `name`'s copy in the text of a `BUNDLE` (a damaged local file is restored from it).
pub fn from_bundle(text: &str, name: &str) -> Option<String> {
    import_bundle(text)?.into_iter().find(|f| f.0 == name).map(|f| f.1)
}

/// The sync folder's temporary files a crash left (`.<name>.tmp`), once per folder per run: only `FILES` and their
/// `.bak` are ever written there, and nothing else in it is read.
fn clean_folder_once(f: &Path) {
    static DONE: std::sync::Mutex<Option<std::collections::HashSet<PathBuf>>> = std::sync::Mutex::new(None);
    if DONE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).insert(f.to_path_buf()) {
        crate::userfile::clean_temp(f);
    }
}

/// Saves the versions both sides have after a pass (`Pass::bases`).
pub fn save_bases(bases: &[(PathBuf, String)]) -> std::io::Result<()> {
    for (path, text) in bases {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        write_atomic(path, text)?;
    }
    Ok(())
}

// MARK: - The cloud folders this computer has

/// A cloud service's folder on this computer, offered under "Choose": its name, the Chartizer folder in it, and
/// whether the person still has to say where in it (Google Drive's top folder has a name in the account's language).
#[derive(Clone, Debug, PartialEq)]
pub struct CloudPlace {
    pub title: String,
    pub path: PathBuf,
    pub pick: bool,
}

/// The services' folders that exist here. Only folder names are looked at, never what is in them. `env` reads an
/// environment variable (Windows' OneDrive and APPDATA).
pub fn cloud_places(platform: &str, home: &Path, env: &dyn Fn(&str) -> Option<String>) -> Vec<CloudPlace> {
    let mut out: Vec<CloudPlace> = vec![];
    let mut add = |title: &str, dir: PathBuf, pick: bool| {
        let path = if pick { dir.clone() } else { dir.join("Chartizer") };
        // One entry a service: ~/Dropbox is often a link to the folder already listed.
        if dir.is_dir() && !out.iter().any(|p| p.title == title || p.path == path) {
            out.push(CloudPlace { title: title.to_string(), path, pick });
        }
    };
    // Dropbox writes where its folder is (help.dropbox.com, "How to find the Dropbox folder").
    let info = if platform == "windows" {
        env("APPDATA").map(|d| PathBuf::from(d).join("Dropbox/info.json")).into_iter().chain(env("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Dropbox/info.json"))).collect()
    } else {
        vec![home.join(".dropbox/info.json")]
    };
    for v in info.iter().filter_map(|p| read(p)).filter_map(|t| serde_json::from_str::<Value>(&t).ok()) {
        for (kind, title) in [("personal", "Dropbox"), ("business", "Dropbox (work)")] {
            if let Some(d) = v[kind]["path"].as_str() {
                add(title, PathBuf::from(d), false);
            }
        }
    }
    if platform == "mac" {
        add("iCloud Drive", home.join("Library/Mobile Documents/com~apple~CloudDocs"), false);
        let mut names: Vec<String> = std::fs::read_dir(home.join("Library/CloudStorage"))
            .map(|d| d.flatten().filter_map(|e| e.file_name().into_string().ok()).collect())
            .unwrap_or_default();
        names.sort();
        for n in names {
            let dir = home.join("Library/CloudStorage").join(&n);
            let (service, account) = n.split_once('-').unwrap_or((&n, ""));
            match service {
                "Dropbox" => add("Dropbox", dir, false),
                "OneDrive" => add(&if account.is_empty() || account == "Personal" { "OneDrive".to_string() } else { format!("OneDrive ({account})") }, dir, false),
                "GoogleDrive" => add(&if account.is_empty() { "Google Drive".to_string() } else { format!("Google Drive ({account})") }, dir, true),
                _ => {}
            }
        }
    }
    if platform == "windows" {
        add("iCloud Drive", home.join("iCloudDrive"), false);
        for (key, title) in [("OneDriveConsumer", "OneDrive"), ("OneDrive", "OneDrive"), ("OneDriveCommercial", "OneDrive (work or school)")] {
            if let Some(d) = env(key).filter(|d| !d.is_empty()) {
                add(title, PathBuf::from(d), false);
            }
        }
    }
    for (dir, title, pick) in [("Dropbox", "Dropbox", false), ("OneDrive", "OneDrive", false), ("Google Drive", "Google Drive", true), ("GoogleDrive", "Google Drive", true)] {
        add(title, home.join(dir), pick);
    }
    out.sort_by(|a, b| (a.title != "iCloud Drive", &a.title).cmp(&(b.title != "iCloud Drive", &b.title)));
    out
}

/// chart.json (the Mac's settings.json, synced under that name): `new`'s keys written over the JSON object in `file`,
/// keeping keys this app doesn't know (another device's), with the keys the Mac needs and in the Mac's encoding
/// (ui_state.rs `overlay_settings`).
pub fn overlay(file: &str, new: &Value) -> String {
    crate::ui_state::overlay_settings(file, new)
}

// MARK: - The sync switch and status (device only: `<local dir>/sync.json`, never synced)

/// Sync is off until the person turns it on (Defaults.iCloudSync).
pub const DEFAULT_ENABLED: bool = false;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncState {
    pub enabled: bool,
    /// The folder picked (a path; on Android the picked tree's URI).
    pub folder: Option<String>,
    /// Seconds since 1970 of the last pass without an error.
    pub last_sync: Option<f64>,
    pub last_changes: Vec<String>,
    pub error: Option<String>,
}

impl SyncState {
    pub fn path(local_dir: &Path) -> PathBuf {
        local_dir.join("sync.json")
    }

    pub fn load(local_dir: &Path) -> SyncState {
        let v: Value = read(&Self::path(local_dir)).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        SyncState {
            enabled: v["enabled"].as_bool().unwrap_or(DEFAULT_ENABLED),
            folder: v["folder"].as_str().filter(|s| !s.is_empty()).map(String::from),
            last_sync: v["lastSync"].as_f64(),
            last_changes: v["lastChanges"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            error: v["error"].as_str().map(String::from),
        }
    }

    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "enabled": self.enabled, "folder": self.folder, "lastSync": self.last_sync,
            "lastChanges": self.last_changes, "error": self.error,
        })
    }

    pub fn save(&self, local_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(local_dir)?;
        write_atomic(&Self::path(local_dir), &serde_json::to_string_pretty(&self.to_json()).unwrap_or_default())
    }

    /// The folder to use: `env` (CHARTIZER_SYNC_DIR) first, then the picked one.
    pub fn folder_with(&self, env: Option<&str>) -> Option<String> {
        env.filter(|s| !s.is_empty()).map(String::from).or_else(|| self.folder.clone())
    }

    /// "off", "needsFolder", "error" or "idle", as CloudSync.State.
    pub fn state(&self, folder: Option<&str>) -> &'static str {
        if !self.enabled {
            "off"
        } else if folder.is_none() {
            "needsFolder"
        } else if self.error.is_some() {
            "error"
        } else {
            "idle"
        }
    }

    /// Records a finished pass.
    pub fn finish(&mut self, rep: &Report, now: f64) {
        if !rep.changes.is_empty() {
            self.last_changes = rep.changes.clone();
        }
        self.error = rep.error.clone();
        if rep.error.is_none() {
            self.last_sync = Some(now);
        }
    }
}

pub fn now_secs() -> f64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

// MARK: - The export file

/// Every synced file that reads as JSON, in one document: `{"chartizer": 1, "files": {name: contents}}`.
pub fn export_bundle(files: &[(String, String)]) -> String {
    let mut m = Map::new();
    for (name, text) in files {
        if let Ok(v) = serde_json::from_str::<Value>(text) {
            m.insert(name.clone(), v);
        }
    }
    crate::swift_json::serialization(&serde_json::json!({"chartizer": 1, "files": Value::Object(m)}))
}

/// The files of an exported document, each as the text a merge reads; None when it isn't one.
pub fn import_bundle(text: &str) -> Option<Vec<(String, String)>> {
    let v: Value = serde_json::from_str(text).ok()?;
    let files = v.as_object()?.get("files")?.as_object()?;
    Some(FILES.iter().filter_map(|(name, _)| files.get(*name).map(|x| (name.to_string(), crate::swift_json::serialization(x)))).collect())
}

/// One file of an exported document merged into this device's copy (`local`; None or blank when there is none here):
/// the text to write, or None when the import changes nothing. "Nothing" is the same JSON however each side wrote it
/// (key order, spacing, a number's digits: 0.15 and 0.14999999999999999 are one double), so re-importing a fresh export
/// changes no file. Every import goes through here; the file's
/// values win where both sides set one, and each file's device-only keys stay this device's.
pub fn import_file(name: &str, local: Option<&str>, remote: &str) -> serde_json::Result<Option<String>> {
    match local.filter(|l| !l.trim().is_empty()) {
        None => Ok(Some(without_switches(remote))),
        Some(l) => {
            let merged = merge_json(None, l, remote, false, local_only(name))?;
            Ok((!equal_text(Some(&merged), Some(l))).then_some(merged))
        }
    }
}

/// "Export settings…": the synced files in `dir` as one document. `own_names`: the Mac and iPhone keep every file under
/// its synced name, the others under `local_name`s.
pub fn export_dir(dir: &Path, own_names: bool) -> String {
    let files: Vec<(String, String)> =
        FILES.iter().filter_map(|(name, _)| std::fs::read_to_string(dir.join(if own_names { name } else { local_name(name) })).ok().map(|t| (name.to_string(), t))).collect();
    export_bundle(&files)
}

/// An export with the theme picks still in its settings.json (the Mac's and iPhone's before they were in prefs.json).
fn with_theme_picks(mut files: Vec<(String, String)>) -> Vec<(String, String)> {
    let get = |files: &[(String, String)], n: &str| files.iter().find(|f| f.0 == n).and_then(|f| serde_json::from_str::<Value>(&f.1).ok()).unwrap_or(Value::Object(Default::default()));
    let (old, mut prefs) = (get(&files, "settings.json"), get(&files, "prefs.json"));
    let picks: Vec<&str> = ["appearance", "lightTheme", "darkTheme"].into_iter().filter(|k| old[*k].is_string()).collect();
    if picks.is_empty() || ["appearance", "lightTheme", "darkTheme"].iter().any(|k| !prefs[*k].is_null()) {
        return files;
    }
    for k in picks {
        prefs[k] = old[k].clone();
    }
    files.retain(|f| f.0 != "prefs.json");
    files.push(("prefs.json".into(), prefs.to_string()));
    files
}

/// "Import…" into `dir`: each file of the document merged into this device's copy
/// (nothing here is dropped; each file's device-only keys stay this device's), a file not here yet taken as is.
/// Returns the synced names of the files that changed (re-read them), or an error when `text` isn't an export.
pub fn import_dir(dir: &Path, text: &str, own_names: bool) -> Result<Vec<String>, String> {
    let files = import_bundle(text).ok_or_else(|| "Not a Chartizer settings file".to_string())?;
    let files = with_theme_picks(files);
    let mut changed = vec![];
    for (name, remote) in files {
        let p = dir.join(if own_names { &name } else { local_name(&name) });
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        // Written as a sync's (the app reads it back in), again when something was saved here meanwhile.
        let mut tries = 0;
        loop {
            let local = crate::userfile::read(&p);
            let Some(merged) = import_file(&name, local.as_deref(), &remote).map_err(|e| e.to_string())? else { break };
            if crate::userfile::replace(&p, local.as_deref(), &merged).map_err(|e| e.to_string())? {
                changed.push(name);
                break;
            }
            tries += 1;
            if tries == 5 {
                return Err(format!("{name}: this device's copy doesn't read, so it is left as it is"));
            }
        }
    }
    if !changed.is_empty() {
        crate::userfile::bump();
    }
    Ok(changed)
}
