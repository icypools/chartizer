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

/// The rows of list `list` that show, in order: every section header, and the tickers outside collapsed sections.
/// `collapsed` holds the saved keys ("<list id>|<SECTION>", prefs.json "watchlist.collapsed"). Each row: its place in
/// the whole list (`index`), its `symbol`, and for a header its `section` name and whether it is `collapsed`.
pub fn shown_rows(symbols: &[String], list: &str, collapsed: &[String]) -> serde_json::Value {
    let mut hidden = false;
    let mut out = vec![];
    for (index, s) in symbols.iter().enumerate() {
        if let Some(name) = section(s) {
            hidden = is_collapsed(list, name, collapsed);
            out.push(serde_json::json!({"index": index, "symbol": s, "section": name, "collapsed": hidden}));
        } else if !hidden {
            out.push(serde_json::json!({"index": index, "symbol": s}));
        }
    }
    serde_json::Value::Array(out)
}

/// A collapsed section's saved key.
pub fn collapse_key(list: &str, name: &str) -> String {
    format!("{list}|{}", name.trim().to_uppercase())
}

pub fn is_collapsed(list: &str, name: &str, collapsed: &[String]) -> bool {
    let k = collapse_key(list, name);
    collapsed.iter().any(|c| *c == k || c.to_uppercase() == k.to_uppercase())
}

/// The saved keys after section `name` is collapsed or expanded (`to`; none: the other way round), sorted.
pub fn set_collapsed(list: &str, name: &str, to: Option<bool>, collapsed: &[String]) -> Vec<String> {
    let k = collapse_key(list, name);
    let on = to.unwrap_or(!is_collapsed(list, name, collapsed));
    let mut out: Vec<String> = collapsed.iter().filter(|c| c.to_uppercase() != k.to_uppercase()).cloned().collect();
    if on {
        out.push(k);
    }
    out.sort();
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
        let st = |k: &str| op.get(k).and_then(Value::as_str).map(String::from);
        if !list_edit(&mut self.watchlists, &mut self.selected_list_id, op) {
            let at = index_of(&self.watchlists, st("list").as_deref()).unwrap_or(self.current_index());
            if let Some(w) = self.watchlists.get_mut(at).filter(|w| !w.is_portfolios()) {
                w.edit(op);
            }
        }
        *self != before
    }
}

fn index_of(lists: &[Watchlist], id: Option<&str>) -> Option<usize> {
    let id = id?;
    lists.iter().position(|w| w.id.eq_ignore_ascii_case(id))
}

/// The edits of the lists themselves (not of one list's rows), the same for every app: `newList` (`addList`; `name`,
/// `id`: an id in use selects that list), `renameList` (`id`, `name`), `deleteList` (`id`), `moveList` (`id`, `by`),
/// `select` (`id`), `addMatches` (`add_matches`), `syncPortfolios` (`symbols`: `sync_portfolios`; `renames`, `[[from, to]]`, first). False for any other.
fn list_edit(lists: &mut Vec<Watchlist>, selected: &mut Option<String>, op: &Value) -> bool {
    let st = |k: &str| op.get(k).and_then(Value::as_str);
    let at = index_of(lists, st("id"));
    match st("op").unwrap_or("") {
        "addMatches" => {
            if let Some((at, _)) = add_matches(lists, op) {
                *selected = Some(lists[at].id.clone());
            }
        }
        // An id already used (the same edit applied twice, e.g. replayed on a file that kept the first) selects that
        // list: two lists with one id showed twice in the tabs and couldn't be told apart.
        "newList" | "addList" => {
            if let Some(id) = st("id").map(|i| swift_uuid(i).unwrap_or(i.into())) {
                if at.is_none() {
                    let name = Some(swift_trim(st("name").unwrap_or(""))).filter(|n| !n.is_empty()).unwrap_or("New List");
                    lists.push(Watchlist { id: id.clone(), name: name.into(), symbols: vec![] });
                }
                *selected = Some(id);
            }
        }
        "renameList" => {
            let name = swift_trim(st("name").unwrap_or(""));
            if let Some(w) = at.map(|i| &mut lists[i]).filter(|w| !w.is_portfolios() && !name.is_empty()) {
                w.name = name.into();
            }
        }
        "deleteList" => {
            if let Some(i) = at.filter(|i| lists.len() > 1 && !lists[*i].is_portfolios()) {
                lists.remove(i);
                if index_of(lists, selected.as_deref()).is_none() {
                    *selected = lists.first().map(|w| w.id.clone());
                }
            }
        }
        "moveList" => {
            let j = at.map(|i| i as i64 + op["by"].as_i64().unwrap_or(0));
            if let (Some(i), Some(j)) = (at, j.filter(|j| *j >= 0 && (*j as usize) < lists.len())) {
                lists.swap(i, j as usize);
            }
        }
        "select" => {
            if let Some(i) = at {
                *selected = Some(lists[i].id.clone());
            }
        }
        "syncPortfolios" => {
            let symbols = op["symbols"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
            for r in op["renames"].as_array().into_iter().flatten() {
                if let (Some(from), Some(to)) = (r[0].as_str(), r[1].as_str()) {
                    lists.iter_mut().flat_map(|w| &mut w.symbols).filter(|s| *s == from).for_each(|s| *s = to.into());
                }
            }
            sync_portfolios(lists, selected, symbols);
        }
        _ => return false,
    }
    true
}

/// Keeps the "Portfolios" list equal to the saved portfolios' `symbols`: there once one exists, gone when none is left
/// (unless it is the only list).
pub fn sync_portfolios(lists: &mut Vec<Watchlist>, selected: &mut Option<String>, symbols: Vec<String>) {
    match lists.iter().position(Watchlist::is_portfolios) {
        Some(i) if symbols.is_empty() => {
            if lists.len() > 1 {
                lists.remove(i);
                if selected.as_deref() == Some(PORTFOLIOS_ID) {
                    *selected = lists.first().map(|w| w.id.clone());
                }
            }
        }
        Some(i) => (lists[i].symbols, lists[i].name) = (symbols, "Portfolios".into()),
        None if !symbols.is_empty() => lists.push(Watchlist { id: PORTFOLIOS_ID.into(), name: "Portfolios".into(), symbols }),
        None => {}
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

/// A shell's lists, `[{"id","name","symbols"}…]`.
pub fn lists_from(lists: &Value) -> Vec<Watchlist> {
    lists.as_array().into_iter().flatten().filter_map(list_from).collect()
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

    /// One edit of the list's rows: `add` (`symbol`, `section`?), `remove` (`symbol`), `replace` (`symbol`, `with`: the
    /// row's symbol changed in place), `move` (`from`, `to`: rows; or as `moveToSection`), `moveToSection` (`symbol`,
    /// `section`?), `addSection` (`name`, `before`?), `renameSection` (`old`, `name`), `removeSection` (`name`),
    /// `deleteSection` (`name`: with its tickers).
    pub fn edit(&mut self, op: &Value) {
        let st = |k: &str| op.get(k).and_then(Value::as_str).unwrap_or("");
        let section = op.get("section").and_then(Value::as_str);
        let row = |k: &str| op.get(k).and_then(Value::as_u64).map(|x| x as usize);
        match st("op") {
            "add" => self.add(&normalize(st("symbol")), section),
            "remove" => self.remove(st("symbol")),
            "replace" => {
                self.replace(st("symbol"), &normalize(st("with")));
            }
            "move" if op.get("from").is_some() => {
                if let (Some(f), Some(t)) = (row("from"), row("to")) {
                    self.move_row(f, t)
                }
            }
            "move" | "moveToSection" => self.move_to_section(st("symbol"), section),
            "addSection" => self.add_section(st("name"), op.get("before").and_then(Value::as_str)),
            "renameSection" => self.rename_section(st("old"), st("name")),
            "removeSection" => self.remove_section(st("name")),
            "deleteSection" => self.delete_section_and_tickers(st("name")),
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

    /// One of Store's list edits. Returns the symbol to show, when the edit opens one.
    ///
    /// `addSymbol` (`raw`: spaces dropped), `add` (`raw`, `section`?: into the current list, spaces inside kept),
    /// `addToList` (`raw`, `list`, `section`?), `remove` (`symbol`), `moveRows` (`from`: offsets, `to`), `edit`
    /// (`edit`: an edit of the current list's rows, `Watchlist::edit`), `deleteCurrentList`, and the edits of the lists
    /// themselves (`list_edit`). The read-only Portfolios list takes none of the first six.
    pub fn apply(&mut self, op: &Value) -> Option<String> {
        if list_edit(&mut self.lists, &mut self.selected, op) {
            return None;
        }
        let st = |k: &str| op.get(k).and_then(Value::as_str).unwrap_or("");
        let section = op.get("section").and_then(Value::as_str);
        let raw = swift_trim(st("raw")).to_uppercase();
        let name = st("op");
        let at = if name == "addToList" { index_of(&self.lists, op.get("list").and_then(Value::as_str)) } else { self.current() };
        if name == "deleteCurrentList" {
            let id = self.lists[at?].id.clone();
            list_edit(&mut self.lists, &mut self.selected, &json!({"op": "deleteList", "id": id}));
            return None;
        }
        let list = at.map(|i| &mut self.lists[i]).filter(|w| !w.is_portfolios());
        match name {
            "addSymbol" => {
                let s = raw.replace(' ', "");
                let w = list?;
                let n = w.symbols.len();
                w.add(&s, None);
                return (w.symbols.len() > n).then_some(s);
            }
            // (The symbol opens whether or not the list takes it.)
            "add" => {
                if let Some(w) = list {
                    w.add(&raw, section);
                }
                return Some(raw).filter(|s| !s.is_empty());
            }
            "addToList" => list?.add(&raw, section),
            "remove" => list?.remove(st("symbol")),
            "moveRows" => {
                let from: Vec<usize> = op["from"].as_array().into_iter().flatten().filter_map(|x| x.as_u64().map(|x| x as usize)).collect();
                list?.move_offsets(&from, op["to"].as_u64().unwrap_or(0) as usize);
            }
            "edit" => list?.edit(&op["edit"]),
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsed_sections_hide_their_rows() {
        let l: Vec<String> = ["SPY", "###Stocks", "AAPL", "###CRYPTO", "BTC"].map(String::from).to_vec();
        let on = set_collapsed("L", "Stocks", None, &[]);
        assert_eq!(on, ["L|STOCKS"]);
        let rows = shown_rows(&l, "L", &on);
        let at: Vec<u64> = rows.as_array().unwrap().iter().map(|r| r["index"].as_u64().unwrap()).collect();
        assert_eq!(at, [0, 1, 3, 4]);
        assert_eq!((&rows[1]["collapsed"], &rows[2]["collapsed"]), (&serde_json::json!(true), &serde_json::json!(false)));
        // Another list's section of the same name stays open; a key saved in the file's own case still counts.
        assert_eq!(shown_rows(&l, "M", &on).as_array().unwrap().len(), 5);
        assert!(is_collapsed("L", "STOCKS", &["L|Stocks".into()]));
        assert!(set_collapsed("L", "STOCKS", None, &["L|Stocks".into()]).is_empty());
        assert_eq!(set_collapsed("L", "STOCKS", Some(true), &on), on);
    }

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
