//! Watchlists (Watchlists.swift, Models.swift `Watchlist`): watchlists.json in the same format on every platform, so
//! files can be synced or imported between devices. "###NAME" rows are section headers.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Watchlist {
    /// An upper-case UUID, as Swift writes them.
    pub id: String,
    pub name: String,
    pub symbols: Vec<String>,
}

/// The "Portfolios" list's fixed id (kept up to date by the app; read-only in the watchlist).
pub const PORTFOLIOS_ID: &str = "0F0F0F0F-0000-4000-8000-00000000F0F0";

/// The rows of a list that show (the tickers outside collapsed sections; headers left out): only these are quoted
/// and streamed (the owner's rule: a collapsed section fetches when it is expanded). `collapsed`: section names.
pub fn open_symbols(symbols: &[String], collapsed: &[String]) -> Vec<String> {
    let mut hidden = false;
    let mut out = vec![];
    for s in symbols {
        match section(s) {
            Some(name) => hidden = collapsed.iter().any(|c| c.eq_ignore_ascii_case(&name)),
            None if !hidden => out.push(s.clone()),
            None => {}
        }
    }
    out
}

/// A section header row ("###STOCKS").
pub fn section(s: &str) -> Option<&str> {
    s.strip_prefix("###")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchlistFile {
    #[serde(default = "one")]
    pub version: i64,
    pub watchlists: Vec<Watchlist>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "selectedListID")]
    pub selected_list_id: Option<String>,
}

fn one() -> i64 {
    1
}

/// The first-run watchlist. `id` is the new list's id (the caller makes a UUID).
pub fn defaults(id: String) -> Vec<Watchlist> {
    let s = [
        "###INDICES", "SPY", "QQQ", "DIA", "IWM", "###STOCKS", "AAPL", "MSFT", "NVDA", "AMZN", "GOOGL", "META", "TSLA", "COST", "WMT",
        "###CRYPTO", "COINBASE:BTCUSD", "COINBASE:ETHUSD", "###MACRO", "US10Y", "GC1!", "CL1!", "DXY",
    ];
    vec![Watchlist { id, name: "Watchlist".into(), symbols: s.iter().map(|x| x.to_string()).collect() }]
}

/// A fresh random id (upper-case UUID) for lists, indicators and moving averages.
pub fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let mut b = [0u8; 16];
    for (k, chunk) in b.chunks_mut(8).enumerate() {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(N.fetch_add(1, Ordering::Relaxed) ^ (k as u64) << 32);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    uuid_from(b)
}

/// A random (version 4) UUID in Swift's upper-case form, from `bytes` of randomness.
pub fn uuid_from(bytes: [u8; 16]) -> String {
    let mut b = bytes;
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// The file's version: 2 since GOLD and CORN mean the stock and the ETF (2026-12-20); in a version 1 file they meant
/// the futures, and are read as GC1! and ZC1!.
pub const FILE_VERSION: i64 = 2;

fn from_version_1(symbols: Vec<String>) -> Vec<String> {
    symbols
        .into_iter()
        .map(|s| match s.as_str() {
            "GOLD" => "GC1!".to_string(),
            "CORN" => "ZC1!".to_string(),
            _ => s,
        })
        .collect()
}

impl WatchlistFile {
    pub fn parse(json: &str) -> Option<WatchlistFile> {
        let mut f: WatchlistFile = serde_json::from_str(json).ok()?;
        for w in &mut f.watchlists {
            let rows = std::mem::take(&mut w.symbols);
            w.symbols = one_row_each(if f.version < FILE_VERSION { from_version_1(rows) } else { rows });
        }
        f.version = FILE_VERSION;
        if f.watchlists.is_empty() { None } else { Some(f) }
    }
    /// As the Mac app writes it (Swift's `JSONEncoder`, `.prettyPrinted`, properties in declaration order).
    pub fn to_json(&self) -> String {
        file_text(&self.watchlists, self.selected_list_id.as_deref())
    }
}

// MARK: - Editing (WatchlistEdit.swift and Store's list editing). Sections are "###NAME" rows; a section holds every
// ticker below its header until the next header.

/// The continuous future two names of one instrument share (USOIL and CL1! are both "CL=F"; GOLD and GC1!), or the
/// stock index (SPX, SPX500 and US500 are all the S&P 500), or None for a symbol that isn't a name of one. Such names read the same contract from the same sources, so a list shows
/// the instrument once.
pub fn instrument_key(symbol: &str) -> Option<String> {
    if let Some(n) = crate::symbols::index_row_name(symbol) {
        return Some(format!("index:{n}"));
    }
    // A Yahoo spelling (^VIX, DX-Y.NYB, EURUSD=X) and the app's name for it: one row.
    let plain = crate::symbols::plain_name(symbol).unwrap_or_else(|| symbol.trim().to_uppercase());
    if plain != symbol.trim().to_uppercase() || crate::symbols::plain_name(&crate::symbols::yahoo(&plain, crate::names::now())).as_deref() == Some(plain.as_str()) {
        if !plain.ends_with("1!") {
            return Some(format!("yahoo:{plain}"));
        }
    }
    let u = symbol.to_uppercase();
    let u = u.rsplit(':').next().unwrap_or("");
    if let Some(y) = crate::symbols::yahoo_alias(u).filter(|y| y.ends_with("=F")) {
        return Some(y.to_string());
    }
    u.strip_suffix("1!").filter(|r| !r.is_empty()).map(|r| format!("{r}=F"))
}

/// A list's rows with one row per instrument, each future under its contract symbol (USOIL shows as CL1!), each stock
/// index under its one name (SPX and US500 show as SPX500): a later
/// name of a future already in the list is dropped (the first stays where it is).
pub fn one_row_each(symbols: Vec<String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    symbols
        .into_iter()
        .map(|s| if is_header(&s) { s } else { crate::symbols::contract_symbol(&s) })
        .filter(|s| match instrument_key(s) {
            Some(k) if seen.contains(&k) => false,
            Some(k) => {
                seen.push(k);
                true
            }
            None => true,
        })
        .collect()
}

pub fn is_header(s: &str) -> bool {
    s.starts_with("###")
}

pub fn header(name: &str) -> String {
    format!("###{}", name.trim().to_uppercase())
}

impl Watchlist {
    pub fn is_portfolios(&self) -> bool {
        self.id == PORTFOLIOS_ID
    }

    pub fn sections(&self) -> Vec<String> {
        self.symbols.iter().filter_map(|s| section(s).map(String::from)).collect()
    }

    pub fn section_of(&self, symbol: &str) -> Option<String> {
        let i = self.symbols.iter().position(|s| s == symbol)?;
        self.symbols[..i].iter().rev().find(|s| is_header(s)).map(|s| s[3..].to_string())
    }

    fn end_of_section(&self, name: &str) -> Option<usize> {
        let h = self.symbols.iter().position(|s| *s == format!("###{name}"))?;
        Some(self.symbols[h + 1..].iter().position(|s| is_header(s)).map(|k| h + 1 + k).unwrap_or(self.symbols.len()))
    }

    /// Adds a ticker at the end of a section, or at the very end when `section` is None. No duplicates.
    pub fn add(&mut self, symbol: &str, section: Option<&str>) {
        let symbol = &crate::symbols::contract_symbol(symbol);
        let key = instrument_key(symbol);
        if symbol.is_empty() || self.symbols.iter().any(|s| s == symbol || (key.is_some() && instrument_key(s) == key)) {
            return;
        }
        match section.and_then(|n| self.end_of_section(n)) {
            Some(at) => self.symbols.insert(at, symbol.to_string()),
            None => self.symbols.push(symbol.to_string()),
        }
    }

    pub fn remove(&mut self, symbol: &str) {
        self.symbols.retain(|s| s != symbol);
    }

    /// Puts `new` in `old`'s row (a future switched to another contract). When `new` already has a row, `old`'s is
    /// dropped: a list keeps one row per symbol. Returns whether anything changed.
    pub fn replace(&mut self, old: &str, new: &str) -> bool {
        let new = crate::symbols::contract_symbol(new);
        let Some(i) = self.symbols.iter().position(|s| s.eq_ignore_ascii_case(old)) else { return false };
        if new.is_empty() || is_header(&new) || is_header(&self.symbols[i]) || self.symbols[i] == new {
            return false;
        }
        if self.symbols.contains(&new) {
            self.symbols.remove(i);
        } else {
            self.symbols[i] = new;
        }
        true
    }

    pub fn move_to_section(&mut self, symbol: &str, section: Option<&str>) {
        if !self.symbols.iter().any(|s| s == symbol) {
            return;
        }
        self.remove(symbol);
        self.add(symbol, section);
    }

    /// Moves the row at `from` so it lands at `to` (an index in the list after removal, as SwiftUI's move does
    /// with `to` counted before removal: `to` may be `len`).
    pub fn move_row(&mut self, from: usize, to: usize) {
        if from >= self.symbols.len() || to > self.symbols.len() {
            return;
        }
        let s = self.symbols.remove(from);
        let at = if to > from { to - 1 } else { to };
        self.symbols.insert(at.min(self.symbols.len()), s);
    }

    /// A new section at the end, or right above the row `before`.
    pub fn add_section(&mut self, name: &str, before: Option<&str>) {
        let h = header(name);
        if h.len() <= 3 || self.symbols.contains(&h) {
            return;
        }
        match before.and_then(|b| self.symbols.iter().position(|s| s == b)) {
            Some(i) => self.symbols.insert(i, h),
            None => self.symbols.push(h),
        }
    }

    pub fn rename_section(&mut self, old: &str, new: &str) {
        let h = header(new);
        if h.len() <= 3 || self.symbols.contains(&h) {
            return;
        }
        if let Some(i) = self.symbols.iter().position(|s| *s == format!("###{old}")) {
            self.symbols[i] = h;
        }
    }

    /// Removes the header only; its tickers join the section above.
    pub fn remove_section(&mut self, name: &str) {
        let h = format!("###{name}");
        self.symbols.retain(|s| *s != h);
    }

    /// Removes the header and every ticker in the section.
    pub fn delete_section_and_tickers(&mut self, name: &str) {
        let Some(h) = self.symbols.iter().position(|s| *s == format!("###{name}")) else { return };
        let end = self.end_of_section(name).unwrap_or(self.symbols.len());
        self.symbols.drain(h..end);
    }
}

/// A ticker as typed: trimmed and upper-cased (spaces inside formulas kept).
pub fn normalize(raw: &str) -> String {
    raw.trim().to_uppercase()
}

impl WatchlistFile {
    pub fn current_index(&self) -> usize {
        self.selected_list_id
            .as_ref()
            .and_then(|id| self.watchlists.iter().position(|w| &w.id == id))
            .unwrap_or(0)
    }

    pub fn current(&self) -> &Watchlist {
        &self.watchlists[self.current_index()]
    }

    /// Applies one edit, given as JSON (the shells' common format):
    /// `{"op":"add","symbol":"AAPL","section":"STOCKS"?,"list":id?}`, `remove`, `replace` (`symbol`, `with`: the
    /// row's symbol changed in place), `move` (`from`, `to`),
    /// `moveToSection` (`symbol`, `section`?), `addSection` (`name`, `before`?), `renameSection` (`old`, `name`),
    /// `removeSection` (`name`), `deleteSection` (`name`), `newList` (`name`, `id`; an id in use selects that list), `renameList` (`id`, `name`),
    /// `deleteList` (`id`), `moveList` (`id`, `by`), `select` (`id`), `addMatches` (`add_matches`). Edits to the Portfolios list are ignored.
    /// Returns whether anything changed.
    pub fn apply(&mut self, op: &serde_json::Value) -> bool {
        let before = self.clone();
        let st = |k: &str| op.get(k).and_then(|v| v.as_str()).map(String::from);
        let target = st("list").and_then(|id| self.watchlists.iter().position(|w| w.id == id)).unwrap_or(self.current_index());
        let editable = !self.watchlists[target].is_portfolios();
        let w = &mut self.watchlists[target];
        match op.get("op").and_then(|v| v.as_str()).unwrap_or("") {
            "add" if editable => w.add(&normalize(&st("symbol").unwrap_or_default()), st("section").as_deref()),
            "remove" if editable => w.remove(&st("symbol").unwrap_or_default()),
            "replace" if editable => {
                w.replace(&st("symbol").unwrap_or_default(), &normalize(&st("with").unwrap_or_default()));
            }
            "move" if editable => {
                let n = |k: &str| op.get(k).and_then(|v| v.as_u64()).map(|x| x as usize);
                if let (Some(f), Some(t)) = (n("from"), n("to")) {
                    w.move_row(f, t)
                }
            }
            "moveToSection" if editable => w.move_to_section(&st("symbol").unwrap_or_default(), st("section").as_deref()),
            "addSection" if editable => w.add_section(&st("name").unwrap_or_default(), st("before").as_deref()),
            "renameSection" if editable => w.rename_section(&st("old").unwrap_or_default(), &st("name").unwrap_or_default()),
            "removeSection" if editable => w.remove_section(&st("name").unwrap_or_default()),
            "deleteSection" if editable => w.delete_section_and_tickers(&st("name").unwrap_or_default()),
            "addMatches" => {
                if let Some((at, _)) = add_matches(&mut self.watchlists, op) {
                    self.selected_list_id = Some(self.watchlists[at].id.clone());
                }
            }
            "newList" => {
                let name = st("name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or("New List".into());
                // An id already used (the same edit applied twice, e.g. replayed on a file that kept the first) selects
                // that list: two lists with one id showed twice in the tabs and couldn't be told apart.
                if let Some(id) = st("id") {
                    if !self.watchlists.iter().any(|w| w.id == id) {
                        self.watchlists.push(Watchlist { id: id.clone(), name, symbols: vec![] });
                    }
                    self.selected_list_id = Some(id);
                }
            }
            "renameList" => {
                let name = st("name").unwrap_or_default().trim().to_string();
                if let Some(w) = self.watchlists.iter_mut().find(|w| Some(&w.id) == st("id").as_ref() && !w.is_portfolios()) {
                    if !name.is_empty() {
                        w.name = name;
                    }
                }
            }
            "deleteList" => {
                if let Some(id) = st("id") {
                    if self.watchlists.len() > 1 && id != PORTFOLIOS_ID {
                        self.watchlists.retain(|w| w.id != id);
                        if self.selected_list_id.as_ref() == Some(&id) || !self.watchlists.iter().any(|w| Some(&w.id) == self.selected_list_id.as_ref()) {
                            self.selected_list_id = self.watchlists.first().map(|w| w.id.clone());
                        }
                    }
                }
            }
            "moveList" => {
                if let Some(i) = st("id").and_then(|id| self.watchlists.iter().position(|w| w.id == id)) {
                    let j = i as i64 + op.get("by").and_then(|v| v.as_i64()).unwrap_or(0);
                    if j >= 0 && (j as usize) < self.watchlists.len() {
                        self.watchlists.swap(i, j as usize);
                    }
                }
            }
            "select" => {
                if let Some(id) = st("id").filter(|id| self.watchlists.iter().any(|w| &w.id == id)) {
                    self.selected_list_id = Some(id);
                }
            }
            _ => {}
        }
        *self != before
    }
}

/// The screener's "Add to Watchlist", the `addMatches` edit: `{"symbols":[…],"list":id}` puts them at the end of that
/// list, `{"symbols","name","id"}` in a new one named after the screen ("Name 2" when the name is taken). A symbol the
/// list has already is skipped. Returns the list and how many were added.
pub fn add_matches(lists: &mut Vec<Watchlist>, op: &Value) -> Option<(usize, usize)> {
    let st = |k: &str| op.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let symbols: Vec<&str> = op.get("symbols")?.as_array()?.iter().filter_map(Value::as_str).collect();
    let at = match st("list") {
        Some(id) => lists.iter().position(|w| w.id.eq_ignore_ascii_case(id) && !w.is_portfolios())?,
        None => {
            let id = swift_uuid(st("id")?)?;
            let base = st("name").unwrap_or(crate::screener::word("listName"));
            let taken = |n: &str| lists.iter().any(|w| w.name.to_lowercase() == n.to_lowercase());
            let name = std::iter::once(base.to_string()).chain((2..).map(|k| format!("{base} {k}"))).find(|n| !taken(n))?;
            lists.push(Watchlist { id, name, symbols: vec![] });
            lists.len() - 1
        }
    };
    let had = lists[at].symbols.len();
    for s in symbols {
        lists[at].add(&normalize(s), None);
    }
    Some((at, lists[at].symbols.len() - had))
}

/// What the screener says once `op` (`add_matches`) is applied to these lists: "Added 12 to Tech".
pub fn matches_text(lists: &[Watchlist], op: &Value) -> String {
    let mut lists = lists.to_vec();
    match add_matches(&mut lists, op) {
        Some((at, n)) => crate::screener::word(if n == 0 { "allThere" } else { "added" }).replace("{name}", &lists[at].name).replace("{n}", &n.to_string()),
        None => String::new(),
    }
}

/// `matches_text` for a shell's lists, `[{"id","name","symbols"}…]`.
pub fn matches_text_json(lists: &Value, op: &Value) -> String {
    matches_text(&lists.as_array().into_iter().flatten().filter_map(list_from).collect::<Vec<_>>(), op)
}

// MARK: - The Swift app's file and edits, exactly (LocalWatchlists, Watchlist's section edits, Store's list editing)

use crate::swift_json;
use serde_json::{json, Value};

/// A UUID as Swift's `UUID(uuidString:)` reads it (hex digits of either case, hyphens at 8, 13, 18 and 23), in the
/// upper-case form Swift writes; None when Swift wouldn't read it.
pub fn swift_uuid(s: &str) -> Option<String> {
    let b = s.as_bytes();
    if b.len() != 36 {
        return None;
    }
    for (i, c) in b.iter().enumerate() {
        let ok = if matches!(i, 8 | 13 | 18 | 23) { *c == b'-' } else { c.is_ascii_hexdigit() };
        if !ok {
            return None;
        }
    }
    Some(s.to_ascii_uppercase())
}

/// Swift's `CharacterSet.whitespaces`: tab and the space separators (Zs).
pub fn is_swift_space(c: char) -> bool {
    matches!(c, '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}')
}

/// `trimmingCharacters(in: .whitespaces)`.
pub fn swift_trim(s: &str) -> &str {
    s.trim_matches(is_swift_space)
}

/// Swift's `Watchlist.header`: "###" + the trimmed name upper-cased; None when that adds no character to "###"
/// (Swift's `h.count > 3`).
pub fn swift_header(name: &str) -> Option<String> {
    let n = swift_trim(name).to_uppercase();
    let h = format!("###{n}");
    if swift_json::characters(&h).len() > 3 { Some(h) } else { None }
}

fn list_json(w: &Watchlist) -> Value {
    json!({"id": w.id, "name": w.name, "symbols": w.symbols})
}

fn list_from(v: &Value) -> Option<Watchlist> {
    Some(Watchlist {
        id: swift_uuid(v.get("id")?.as_str()?)?,
        name: v.get("name")?.as_str()?.to_string(),
        symbols: one_row_each(v.get("symbols")?.as_array()?.iter().map(|s| s.as_str().map(String::from)).collect::<Option<Vec<_>>>()?),
    })
}

/// Swift's `JSONDecoder` reading an `Int` (whole numbers, also written with a fraction or an exponent).
fn swift_int(v: &Value) -> bool {
    v.as_i64().is_some() || v.as_u64().is_some() || v.as_f64().is_some_and(|f| f.fract() == 0.0 && f.abs() < 9.2e18)
}

/// `LocalWatchlists.load`: the lists and the selected list's id, or None when the file can't be read as Swift's
/// decoder reads it (every key required, ids valid UUIDs) or holds no list.
pub fn parse_swift(text: &str) -> Option<(Vec<Watchlist>, Option<String>)> {
    let v: Value = serde_json::from_str(text).ok()?;
    let o = v.as_object()?;
    if !swift_int(o.get("version")?) {
        return None;
    }
    let mut lists = o.get("watchlists")?.as_array()?.iter().map(list_from).collect::<Option<Vec<_>>>()?;
    if o["version"].as_f64().unwrap_or(0.0) < FILE_VERSION as f64 {
        for w in &mut lists {
            w.symbols = one_row_each(from_version_1(std::mem::take(&mut w.symbols)));
        }
    }
    let selected = match o.get("selectedListID") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(swift_uuid(s)?),
        Some(_) => return None,
    };
    if lists.is_empty() { None } else { Some((lists, selected)) }
}

/// `LocalWatchlists.save`'s text (`FILE_VERSION`, the lists, the selected id when there is one). Swift's `JSONEncoder`
/// without `.sortedKeys` wrote the keys in its per-process hash order, so any order is what the Swift app writes;
/// this writes them sorted, as with `.sortedKeys`, so the file stays the same from one save to the next.
pub fn file_text(lists: &[Watchlist], selected: Option<&str>) -> String {
    let mut top = json!({"version": FILE_VERSION, "watchlists": lists.iter().map(list_json).collect::<Vec<_>>()});
    if let Some(s) = selected {
        top["selectedListID"] = json!(s);
    }
    swift_json::encoder(&top, true)
}

impl Watchlist {
    /// SwiftUI's `move(fromOffsets:toOffset:)` on the rows.
    pub fn move_offsets(&mut self, from: &[usize], to: usize) {
        let mut idx: Vec<usize> = from.iter().copied().filter(|i| *i < self.symbols.len()).collect();
        idx.sort();
        idx.dedup();
        let moving: Vec<String> = idx.iter().map(|i| self.symbols[*i].clone()).collect();
        let before = idx.iter().filter(|i| **i < to).count();
        for i in idx.iter().rev() {
            self.symbols.remove(*i);
        }
        let at = to.saturating_sub(before).min(self.symbols.len());
        for (k, s) in moving.into_iter().enumerate() {
            self.symbols.insert(at + k, s);
        }
    }

    /// One of `Watchlist`'s section edits as Swift does it: `add` (`symbol`, `section`?), `move` (`symbol`,
    /// `section`?), `replace` (`symbol`, `with`: the row's symbol changed in place), `addSection` (`name`, `before`?), `renameSection` (`old`, `name`), `removeSection` (`name`),
    /// `deleteSection` (`name`).
    pub fn swift_edit(&mut self, op: &Value) {
        let st = |k: &str| op.get(k).and_then(Value::as_str).map(String::from);
        let name = st("name").unwrap_or_default();
        match op.get("op").and_then(Value::as_str).unwrap_or("") {
            "add" => self.add(&st("symbol").unwrap_or_default(), st("section").as_deref()),
            "move" => self.move_to_section(&st("symbol").unwrap_or_default(), st("section").as_deref()),
            "replace" => {
                self.replace(&st("symbol").unwrap_or_default(), &st("with").unwrap_or_default());
            }
            "addSection" => {
                if let Some(h) = swift_header(&name).filter(|h| !self.symbols.contains(h)) {
                    match st("before").and_then(|b| self.symbols.iter().position(|s| *s == b)) {
                        Some(i) => self.symbols.insert(i, h),
                        None => self.symbols.push(h),
                    }
                }
            }
            "renameSection" => {
                if let Some(h) = swift_header(&name).filter(|h| !self.symbols.contains(h)) {
                    let old = format!("###{}", st("old").unwrap_or_default());
                    if let Some(i) = self.symbols.iter().position(|s| *s == old) {
                        self.symbols[i] = h;
                    }
                }
            }
            "removeSection" => self.remove_section(&name),
            "deleteSection" => {
                if self.symbols.iter().any(|s| *s == format!("###{name}")) {
                    self.delete_section_and_tickers(&name)
                }
            }
            _ => {}
        }
    }
}

/// The lists and the selection the Swift Store holds (`watchlists`, `selectedListID`).
#[derive(Clone, Debug, PartialEq)]
pub struct Lists {
    pub lists: Vec<Watchlist>,
    pub selected: Option<String>,
}

impl Lists {
    pub fn from_json(v: &Value) -> Option<Lists> {
        let lists = v.get("lists")?.as_array()?.iter().map(list_from).collect::<Option<Vec<_>>>()?;
        let selected = v.get("selected").and_then(Value::as_str).and_then(swift_uuid);
        Some(Lists { lists, selected })
    }

    pub fn to_json(&self) -> Value {
        json!({"lists": self.lists.iter().map(list_json).collect::<Vec<_>>(), "selected": self.selected})
    }

    /// Store.currentList: the selected list, else the first.
    pub fn current(&self) -> Option<usize> {
        self.selected.as_ref().and_then(|id| self.lists.iter().position(|w| &w.id == id)).or(if self.lists.is_empty() { None } else { Some(0) })
    }

    fn index(&self, id: Option<&str>) -> Option<usize> {
        let id = swift_uuid(id?)?;
        self.lists.iter().position(|w| w.id == id)
    }

    /// One of Store's list edits as Swift does it. Returns the symbol to show, when the edit opens one.
    ///
    /// `addSymbol` (`raw`: spaces dropped), `add` (`raw`, `section`?: into the current list, spaces inside kept),
    /// `addToList` (`raw`, `list`, `section`?), `remove` (`symbol`), `moveRows` (`from`: offsets, `to`), `edit`
    /// (`edit`: a section edit of the current list), `addList` (`name`, `id`), `moveList` (`id`, `by`),
    /// `renameList` (`id`, `name`), `deleteList` (`id`), `deleteCurrentList`, `syncPortfolios` (`symbols`: the
    /// portfolios' chart symbols), `addMatches` (`add_matches`).
    pub fn apply(&mut self, op: &Value) -> Option<String> {
        let st = |k: &str| op.get(k).and_then(Value::as_str).map(String::from);
        let cur = self.current();
        let editable = |l: &Lists, i: usize| !l.lists[i].is_portfolios();
        match op.get("op").and_then(Value::as_str).unwrap_or("") {
            "addSymbol" => {
                let s: String = swift_trim(&st("raw").unwrap_or_default()).to_uppercase().replace(' ', "");
                let i = cur?;
                if s.is_empty() || self.lists[i].symbols.contains(&s) || !editable(self, i) {
                    return None;
                }
                self.lists[i].symbols.push(s.clone());
                return Some(s);
            }
            "add" => {
                let s = swift_trim(&st("raw").unwrap_or_default()).to_uppercase();
                if s.is_empty() {
                    return None;
                }
                if let Some(i) = cur {
                    self.lists[i].add(&s, st("section").as_deref());
                }
                return Some(s);
            }
            "addToList" => {
                let s = swift_trim(&st("raw").unwrap_or_default()).to_uppercase();
                let i = self.index(st("list").as_deref())?;
                if s.is_empty() || !editable(self, i) || self.lists[i].symbols.contains(&s) {
                    return None;
                }
                self.lists[i].add(&s, st("section").as_deref());
            }
            "remove" => {
                let i = cur?;
                if editable(self, i) {
                    self.lists[i].remove(&st("symbol").unwrap_or_default());
                }
            }
            "moveRows" => {
                let i = cur?;
                if editable(self, i) {
                    let from: Vec<usize> = op["from"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|x| x as usize)).collect()).unwrap_or_default();
                    self.lists[i].move_offsets(&from, op["to"].as_u64().unwrap_or(0) as usize);
                }
            }
            "edit" => {
                let i = cur?;
                self.lists[i].swift_edit(&op["edit"]);
            }
            "addMatches" => {
                let (at, _) = add_matches(&mut self.lists, op)?;
                self.selected = Some(self.lists[at].id.clone());
            }
            "addList" => {
                let name = st("name").unwrap_or_default();
                let id = swift_uuid(&st("id").unwrap_or_default())?;
                self.lists.push(Watchlist { id: id.clone(), name: if name.is_empty() { "New List".into() } else { name }, symbols: vec![] });
                self.selected = Some(id);
            }
            "moveList" => {
                let i = self.index(st("id").as_deref())?;
                let j = i as i64 + op["by"].as_i64().unwrap_or(0);
                if j >= 0 && (j as usize) < self.lists.len() {
                    self.lists.swap(i, j as usize);
                }
            }
            "renameList" => {
                let n = swift_trim(&st("name").unwrap_or_default()).to_string();
                let i = self.index(st("id").as_deref())?;
                if !n.is_empty() && editable(self, i) {
                    self.lists[i].name = n;
                }
            }
            "deleteList" => {
                let id = swift_uuid(&st("id").unwrap_or_default())?;
                if self.lists.len() > 1 && id != PORTFOLIOS_ID {
                    self.lists.retain(|w| w.id != id);
                    if self.lists.is_empty() || self.selected.as_deref() == Some(&id) {
                        self.selected = self.lists.first().map(|w| w.id.clone());
                    }
                }
            }
            "deleteCurrentList" => {
                let i = cur?;
                let id = self.lists[i].id.clone();
                if self.lists.len() > 1 && id != PORTFOLIOS_ID {
                    self.lists.retain(|w| w.id != id);
                    self.selected = self.lists.first().map(|w| w.id.clone());
                }
            }
            "syncPortfolios" => {
                let syms: Vec<String> = op["symbols"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                match self.lists.iter().position(|w| w.is_portfolios()) {
                    Some(i) if syms.is_empty() => {
                        if self.lists.len() > 1 {
                            self.lists.remove(i);
                            if self.selected.as_deref() == Some(PORTFOLIOS_ID) {
                                self.selected = self.lists.first().map(|w| w.id.clone());
                            }
                        }
                    }
                    Some(i) => {
                        if self.lists[i].symbols != syms || self.lists[i].name != "Portfolios" {
                            self.lists[i].symbols = syms;
                            self.lists[i].name = "Portfolios".into();
                        }
                    }
                    None if !syms.is_empty() => self.lists.push(Watchlist { id: PORTFOLIOS_ID.into(), name: "Portfolios".into(), symbols: syms }),
                    None => {}
                }
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screener_matches() {
        let id = "11111111-2222-3333-4444-555555555555";
        let mut l = Lists { lists: defaults(id.into()), selected: Some(id.into()) };
        l.lists[0].name = "Tech".into();
        let have = l.lists[0].symbols.iter().find(|s| !is_header(s)).unwrap().clone();
        let op = json!({"op": "addMatches", "symbols": [have, "ZZZA", "ZZZB"], "list": id});
        assert_eq!(matches_text(&l.lists, &op), "Added 2 to Tech");
        l.apply(&op);
        assert!(l.lists[0].symbols.ends_with(&["ZZZA".into(), "ZZZB".into()]));
        assert_eq!(matches_text(&l.lists, &op), "All of them are in Tech already");
        // A new list, named after the screen: the name is taken.
        let new = "99999999-2222-3333-4444-555555555555";
        let op = json!({"op": "addMatches", "symbols": ["ZZZA"], "name": " tech ", "id": new});
        assert_eq!(matches_text(&l.lists, &op), "Added 1 to tech 2");
        l.apply(&op);
        assert_eq!((l.lists.last().unwrap().name.as_str(), l.selected.as_deref()), ("tech 2", Some(new)));
    }
}
