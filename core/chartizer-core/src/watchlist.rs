//! Watchlists: watchlists.json, in the same format on every platform, so files can be synced or imported between
//! devices, and every edit of it. "###NAME" rows are section headers; a section holds every ticker below its header
//! until the next one.

use crate::swift_json;
use serde_json::{json, Value};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Watchlist {
    /// An upper-case UUID.
    pub id: String,
    pub name: String,
    pub symbols: Vec<String>,
}

/// The "Portfolios" list's fixed id (kept up to date by the app; read-only in the watchlist).
pub const PORTFOLIOS_ID: &str = "0F0F0F0F-0000-4000-8000-00000000F0F0";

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

/// A random (version 4) UUID in upper case, from `bytes` of randomness.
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

pub fn from_version_1(symbol: String) -> String {
    match symbol.as_str() {
        "GOLD" => "GC1!".into(),
        "CORN" => "ZC1!".into(),
        _ => symbol,
    }
}

impl WatchlistFile {
    /// watchlists.json as stored (`json`), or the first-run lists when it is empty or doesn't read.
    pub fn stored(json: &str) -> WatchlistFile {
        WatchlistFile::parse(json).unwrap_or_else(|| {
            let id = new_id();
            WatchlistFile { version: FILE_VERSION, watchlists: defaults(id.clone()), selected_list_id: Some(id) }
        })
    }
    pub fn parse(json: &str) -> Option<WatchlistFile> {
        let mut f: WatchlistFile = serde_json::from_str(json).ok()?;
        for w in &mut f.watchlists {
            let rows = std::mem::take(&mut w.symbols);
            w.symbols = one_row_each(if f.version < FILE_VERSION { rows.into_iter().map(from_version_1).collect() } else { rows });
        }
        f.version = FILE_VERSION;
        if f.watchlists.is_empty() { None } else { Some(f) }
    }
    /// The file's text, keys sorted, so it stays the same from one save to the next.
    pub fn to_json(&self) -> String {
        let lists: Vec<Value> = self.watchlists.iter().map(|w| json!({"id": w.id, "name": w.name, "symbols": w.symbols})).collect();
        let mut top = json!({"version": FILE_VERSION, "watchlists": lists});
        if let Some(s) = &self.selected_list_id {
            top["selectedListID"] = json!(s);
        }
        swift_json::encoder(&top, true)
    }
}

// MARK: - Editing

/// The continuous future two names of one instrument share (USOIL and CL1! are both "CL=F"; GOLD and GC1!), or the
/// stock index (SPX, SPX500 and US500 are all the S&P 500), or None for a symbol that isn't a name of one. Such names
/// read the same contract from the same sources, so a list shows the instrument once.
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
/// name of a future already in the list is dropped (the first stays where it is), and so is a repeated row.
pub fn one_row_each(symbols: Vec<String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    symbols
        .into_iter()
        .map(|s| if is_header(&s) { s } else { crate::symbols::contract_symbol(&s) })
        .filter(|s| {
            let k = if is_header(s) { s.clone() } else { instrument_key(s).unwrap_or_else(|| s.clone()) };
            let new = !seen.contains(&k);
            if new {
                seen.push(k);
            }
            new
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

    /// Whether it has a row for the instrument, under this name or another.
    pub fn has(&self, symbol: &str) -> bool {
        let symbol = crate::symbols::contract_symbol(symbol);
        let key = instrument_key(&symbol);
        self.symbols.iter().any(|s| *s == symbol || (key.is_some() && instrument_key(s) == key))
    }

    /// Adds a ticker below the row `after`, else at the end of a section, else at the very end. No duplicates.
    pub fn add_after(&mut self, symbol: &str, section: Option<&str>, after: Option<&str>) {
        let symbol = &crate::symbols::contract_symbol(symbol);
        if symbol.is_empty() || self.has(symbol) {
            return;
        }
        let below = after.and_then(|a| self.symbols.iter().position(|s| s.eq_ignore_ascii_case(a))).map(|i| i + 1);
        match below.or_else(|| section.and_then(|n| self.end_of_section(n))) {
            Some(at) => self.symbols.insert(at, symbol.to_string()),
            None => self.symbols.push(symbol.to_string()),
        }
    }

    pub fn add(&mut self, symbol: &str, section: Option<&str>) {
        self.add_after(symbol, section, None);
    }

    pub fn remove(&mut self, symbol: &str) {
        self.symbols.retain(|s| !s.eq_ignore_ascii_case(symbol));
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

    /// Applies one edit, given as JSON:
    /// `{"op":"add","symbol":"AAPL","section":"STOCKS"?,"list":id?}`, `remove`, `replace` (`symbol`, `with`: the
    /// row's symbol changed in place) and the other row edits (`Watchlist::edit`), `newList` (`name`, `id`; an id in
    /// use selects that list), `renameList` (`id`, `name`), `deleteList` (`id`), `moveList` (`id`, `by`), `select`
    /// (`id`), `addMatches` (`add_matches`). Edits to the Portfolios list are ignored. Returns whether anything changed.
    pub fn apply(&mut self, op: &Value) -> bool {
        let before = self.clone();
        if !self.edit_lists(op) {
            let at = self.index_of(op["list"].as_str()).unwrap_or(self.current_index());
            if let Some(w) = self.watchlists.get_mut(at).filter(|w| !w.is_portfolios()) {
                w.edit(op);
            }
        }
        *self != before
    }

    /// A list by its name or id, in any case.
    pub fn find(&self, name: &str) -> Option<usize> {
        let n = name.trim();
        self.watchlists.iter().position(|w| w.name.to_lowercase() == n.to_lowercase() || w.id.eq_ignore_ascii_case(n))
    }

    fn index_of(&self, id: Option<&str>) -> Option<usize> {
        let id = id?;
        self.watchlists.iter().position(|w| w.id.eq_ignore_ascii_case(id))
    }

    /// The edits of the lists themselves (not of one list's rows): `newList` (`name`, `id`: an id in use selects that
    /// list), `renameList` (`id`, `name`), `deleteList` (`id`), `moveList` (`id`, `by`), `select` (`id`), `addMatches`
    /// (`add_matches`), `syncPortfolios` (`symbols`: `sync_portfolios`; `renames`, `[[from, to]]`, first). False for
    /// any other.
    fn edit_lists(&mut self, op: &Value) -> bool {
        let st = |k: &str| op.get(k).and_then(Value::as_str);
        let at = self.index_of(st("id"));
        match st("op").unwrap_or("") {
            "addMatches" => {
                if let Some((at, _)) = self.add_matches(op) {
                    self.selected_list_id = Some(self.watchlists[at].id.clone());
                }
            }
            // An id already used (the same edit applied twice, e.g. replayed on a file that kept the first) selects that
            // list: two lists with one id showed twice in the tabs and couldn't be told apart.
            "newList" => {
                if let Some(id) = st("id").map(|i| uuid(i).unwrap_or(i.into())) {
                    if at.is_none() {
                        let name = Some(st("name").unwrap_or("").trim()).filter(|n| !n.is_empty()).unwrap_or("New List");
                        self.watchlists.push(Watchlist { id: id.clone(), name: name.into(), symbols: vec![] });
                    }
                    self.selected_list_id = Some(id);
                }
            }
            "renameList" => {
                let name = st("name").unwrap_or("").trim();
                if let Some(w) = at.map(|i| &mut self.watchlists[i]).filter(|w| !w.is_portfolios() && !name.is_empty()) {
                    w.name = name.into();
                }
            }
            "deleteList" => {
                if let Some(i) = at.filter(|i| self.watchlists.len() > 1 && !self.watchlists[*i].is_portfolios()) {
                    self.watchlists.remove(i);
                    if self.index_of(self.selected_list_id.as_deref()).is_none() {
                        self.selected_list_id = self.watchlists.first().map(|w| w.id.clone());
                    }
                }
            }
            "moveList" => {
                let j = at.map(|i| i as i64 + op["by"].as_i64().unwrap_or(0));
                if let (Some(i), Some(j)) = (at, j.filter(|j| *j >= 0 && (*j as usize) < self.watchlists.len())) {
                    let l = self.watchlists.remove(i);
                    self.watchlists.insert(j as usize, l);
                }
            }
            "select" => {
                if let Some(i) = at {
                    self.selected_list_id = Some(self.watchlists[i].id.clone());
                }
            }
            "syncPortfolios" => {
                let symbols = crate::texts(&op["symbols"]);
                for r in op["renames"].as_array().into_iter().flatten() {
                    if let (Some(from), Some(to)) = (r[0].as_str(), r[1].as_str()) {
                        self.watchlists.iter_mut().flat_map(|w| &mut w.symbols).filter(|s| *s == from).for_each(|s| *s = to.into());
                    }
                }
                self.sync_portfolios(symbols);
            }
            _ => return false,
        }
        true
    }

    /// Keeps the "Portfolios" list equal to the saved portfolios' `symbols`: there once one exists, gone when none is left
    /// (unless it is the only list).
    fn sync_portfolios(&mut self, symbols: Vec<String>) {
        match self.watchlists.iter().position(Watchlist::is_portfolios) {
            Some(i) if symbols.is_empty() => {
                if self.watchlists.len() > 1 {
                    self.watchlists.remove(i);
                    if self.selected_list_id.as_deref() == Some(PORTFOLIOS_ID) {
                        self.selected_list_id = self.watchlists.first().map(|w| w.id.clone());
                    }
                }
            }
            Some(i) => (self.watchlists[i].symbols, self.watchlists[i].name) = (symbols, "Portfolios".into()),
            None if !symbols.is_empty() => self.watchlists.push(Watchlist { id: PORTFOLIOS_ID.into(), name: "Portfolios".into(), symbols }),
            None => {}
        }
    }

    /// The screener's "Add to Watchlist", the `addMatches` edit: `{"symbols":[…],"list":id}` puts them at the end of that
    /// list, `{"symbols","name","id"}` in a new one named after the screen ("Name 2" when the name is taken). A symbol the
    /// list has already is skipped. Returns the list and how many were added.
    fn add_matches(&mut self, op: &Value) -> Option<(usize, usize)> {
        let st = |k: &str| op.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
        let symbols: Vec<&str> = op.get("symbols")?.as_array()?.iter().filter_map(Value::as_str).collect();
        let at = match st("list") {
            Some(id) => self.watchlists.iter().position(|w| w.id.eq_ignore_ascii_case(id) && !w.is_portfolios())?,
            None => {
                let id = uuid(st("id")?)?;
                let base = st("name").unwrap_or(crate::words::w("screener.listName"));
                let taken = |n: &str| self.watchlists.iter().any(|w| w.name.to_lowercase() == n.to_lowercase());
                let name = crate::format::free_name(base, taken);
                self.watchlists.push(Watchlist { id, name, symbols: vec![] });
                self.watchlists.len() - 1
            }
        };
        let had = self.watchlists[at].symbols.len();
        for s in symbols {
            self.watchlists[at].add(&normalize(s), None);
        }
        Some((at, self.watchlists[at].symbols.len() - had))
    }
}

/// What the screener says once `op` (`add_matches`) is applied to these lists: "Added 12 to Tech".
pub fn matches_text(lists: &[Watchlist], op: &Value) -> String {
    let mut f = WatchlistFile { version: FILE_VERSION, watchlists: lists.to_vec(), selected_list_id: None };
    match f.add_matches(op) {
        Some((at, n)) => crate::words::w(if n == 0 { "screener.allThere" } else { "screener.added" }).replace("{name}", &f.watchlists[at].name).replace("{n}", &n.to_string()),
        None => String::new(),
    }
}

/// A UUID (hex digits of either case, hyphens at 8, 13, 18 and 23) in upper case; None when it isn't one.
pub fn uuid(s: &str) -> Option<String> {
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

impl Watchlist {
    /// Rows dragged together: `from` their places, `to` (may be the row count) counted before they leave.
    fn move_rows(&mut self, from: &[usize], to: usize) {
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
    /// row's symbol changed in place), `move` (`from`: a row or several, `to`), `moveToSection` (`symbol`,
    /// `section`?), `moveStep` (`symbol`, `by`), `addSection` (`name`, `before`?), `renameSection` (`old`, `name`),
    /// `removeSection` (`name`), `deleteSection` (`name`: with its tickers).
    pub fn edit(&mut self, op: &Value) {
        let st = |k: &str| op.get(k).and_then(Value::as_str).unwrap_or("");
        let section = op.get("section").and_then(Value::as_str);
        match st("op") {
            "add" => self.add_after(&normalize(st("symbol")), section, op["after"].as_str()),
            "remove" => self.remove(st("symbol")),
            "replace" => {
                self.replace(st("symbol"), &normalize(st("with")));
            }
            // One step past the next ticker up (`by` -1) or down (1); section headers aren't steps.
            "moveStep" => {
                let is = |s: &String| !is_header(s);
                let Some(i) = self.symbols.iter().position(|s| s == st("symbol")) else { return };
                let to = match op["by"].as_i64() {
                    Some(-1) => self.symbols[..i].iter().rposition(is),
                    _ => self.symbols[i + 1..].iter().position(is).map(|k| i + k + 2),
                };
                if let Some(t) = to {
                    self.move_rows(&[i], t)
                }
            }
            "move" => {
                let row = |v: &Value| v.as_u64().map(|x| x as usize);
                let from: Vec<usize> = op["from"].as_array().map_or_else(|| row(&op["from"]).into_iter().collect(), |a| a.iter().filter_map(row).collect());
                if let Some(to) = row(&op["to"]) {
                    self.move_rows(&from, to);
                }
            }
            "moveToSection" => self.move_to_section(st("symbol"), section),
            "addSection" => self.add_section(st("name"), op.get("before").and_then(Value::as_str)),
            "renameSection" => self.rename_section(st("old"), st("name")),
            "removeSection" => self.remove_section(st("name")),
            "deleteSection" => self.delete_section_and_tickers(st("name")),
            _ => {}
        }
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
        let mut l = WatchlistFile { version: FILE_VERSION, watchlists: defaults(id.into()), selected_list_id: Some(id.into()) };
        l.watchlists[0].name = "Tech".into();
        let have = l.watchlists[0].symbols.iter().find(|s| !is_header(s)).unwrap().clone();
        let op = json!({"op": "addMatches", "symbols": [have, "ZZZA", "ZZZB"], "list": id});
        assert_eq!(matches_text(&l.watchlists, &op), "Added 2 to Tech");
        l.apply(&op);
        assert!(l.watchlists[0].symbols.ends_with(&["ZZZA".into(), "ZZZB".into()]));
        assert_eq!(matches_text(&l.watchlists, &op), "All of them are in Tech already");
        // A new list, named after the screen: the name is taken.
        let new = "99999999-2222-3333-4444-555555555555";
        let op = json!({"op": "addMatches", "symbols": ["ZZZA"], "name": " tech ", "id": new});
        assert_eq!(matches_text(&l.watchlists, &op), "Added 1 to tech 2");
        l.apply(&op);
        assert_eq!((l.watchlists.last().unwrap().name.as_str(), l.selected_list_id.as_deref()), ("tech 2", Some(new)));
    }
}
