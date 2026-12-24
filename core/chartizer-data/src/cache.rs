//! The cache folder's housekeeping (`net::cache_dir()`, Platform.cacheDir on the Mac and iPhone): a total size cap
//! with least-recently-used eviction, its status for Settings and AI control, and "Clear cache".
//!
//! Only the entries the feeds write are counted or removed (`ENTRIES`): on Windows and Android the folder is shared
//! with other files. A file's modification time is its last use: readers `touch` the compact files they serve (the
//! files whose freshness is the modification time itself, the crypto caps and EIA's table, are rewritten often
//! anyway). The cap is checked on writes, never per frame: at most once a minute, or at once after 8 MB were written.

use chartizer_core::lock;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

/// 200 MB.
pub const DEFAULT_LIMIT: u64 = 200 * 1024 * 1024;

/// What the feeds keep in the cache folder: logos, SEC series, financials, chart events, crypto caps and market
/// lists, the US listings, the indices' members, EIA's WTI table, and what is known of the markets (futures' contracts,
/// the exchanges' delays, the risk-free rate).
pub const ENTRIES: [&str; 10] =
    ["logos", "sec", "fin", "events", "cryptocap", "markets", "eia-rclc2.json", "crypto-markets.json", "us-listings.txt", "index-members.txt"];

static WRITTEN: AtomicU64 = AtomicU64::new(0);
static LAST_SWEEP: Mutex<f64> = Mutex::new(0.0);

/// The cap in bytes (fixed: there is no setting).
pub fn limit() -> u64 {
    DEFAULT_LIMIT
}

fn walk(p: &Path, out: &mut Vec<(PathBuf, u64, SystemTime)>) {
    let Ok(m) = std::fs::symlink_metadata(p) else { return };
    if m.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                walk(&e.path(), out);
            }
        }
    } else if m.is_file() {
        out.push((p.to_path_buf(), m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
    }
}

/// Every cache file in `dir`: path, size, last use.
pub fn files_in(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut out = vec![];
    for e in ENTRIES {
        walk(&dir.join(e), &mut out);
    }
    out
}

/// The cache folder's size: (bytes, files).
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub dir: String,
    pub bytes: u64,
    pub files: usize,
    pub limit: u64,
}

impl Status {
    pub fn to_json(&self) -> Value {
        serde_json::json!({"bytes": self.bytes, "files": self.files, "limit": self.limit, "text": self.text()})
    }

    /// "12.3 MB in 245 files (limit 200 MB)".
    pub fn text(&self) -> String {
        format!("{} in {} file{} (limit {})", size_text(self.bytes), self.files, if self.files == 1 { "" } else { "s" }, size_text(self.limit))
    }
}

/// "0 KB", "840 KB", "12.3 MB".
pub fn size_text(b: u64) -> String {
    let mb = b as f64 / 1_048_576.0;
    if mb >= 100.0 {
        format!("{:.0} MB", mb)
    } else if mb >= 1.0 {
        format!("{:.1} MB", mb)
    } else {
        format!("{:.0} KB", (b as f64 / 1024.0).ceil())
    }
}

pub fn status() -> Status {
    let dir = crate::net::cache_dir();
    let files = dir.as_deref().map(files_in).unwrap_or_default();
    Status {
        dir: dir.map(|d| d.display().to_string()).unwrap_or_default(),
        bytes: files.iter().map(|f| f.1).sum(),
        files: files.len(),
        limit: limit(),
    }
}

/// Removes the least recently used files of `dir` until it holds at most 90 % of `limit` (nothing while it is under
/// the limit). Answers (files, bytes) removed.
pub fn evict(dir: &Path, limit: u64) -> (usize, u64) {
    let mut files = files_in(dir);
    let total: u64 = files.iter().map(|f| f.1).sum();
    if total <= limit {
        return (0, 0);
    }
    files.sort_by_key(|f| f.2);
    let target = limit / 10 * 9;
    let (mut left, mut n, mut freed) = (total, 0, 0);
    for (p, size, _) in files {
        if left <= target {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            left -= size;
            n += 1;
            freed += size;
        }
    }
    (n, freed)
}

/// Keeps the folder under the cap: called after writes, checked at most once a minute unless 8 MB were written since.
pub fn note_written(bytes: u64) {
    let w = WRITTEN.fetch_add(bytes, Ordering::Relaxed) + bytes;
    let now = crate::net::now();
    {
        let mut last = lock(&LAST_SWEEP);
        if now - *last < 60.0 && w < 8 * 1024 * 1024 {
            return;
        }
        *last = now;
    }
    WRITTEN.store(0, Ordering::Relaxed);
    if let Some(d) = crate::net::cache_dir() {
        evict(&d, limit());
    }
}

/// Writes a cache file (a temporary file renamed over it), then checks the cap.
pub fn write(path: &Path, bytes: &[u8]) -> bool {
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let tmp = path.with_extension("part");
    let ok = std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    note_written(bytes.len() as u64);
    ok
}

/// A source's answer kept in a file, and since when it stands: the file while it is younger than `secs`, else `fetch`'s,
/// written; with no answer the old file beats nothing (None: ask again next time).
pub fn fetched(path: Option<PathBuf>, secs: f64, fetch: impl FnOnce() -> Result<Vec<u8>, crate::DataError>) -> Result<(Vec<u8>, Option<f64>), crate::DataError> {
    let now = crate::net::now();
    let read = || std::fs::read(path.as_ref()?).ok();
    if let Some(a) = path.as_deref().and_then(age).filter(|a| *a < secs) {
        if let Some(b) = read() {
            return Ok((b, Some(now - a)));
        }
    }
    match fetch() {
        Ok(b) => {
            if let Some(p) = &path {
                write(p, &b);
            }
            Ok((b, Some(crate::net::now())))
        }
        Err(e) => read().map(|b| (b, None)).ok_or(e),
    }
}

/// The file of one symbol (or company …) in a kind's folder.
pub(crate) fn file(kind: &str, name: &str) -> Option<PathBuf> {
    let safe = |c: char| if c.is_ascii_alphanumeric() || ".-=^".contains(c) { c } else { '_' };
    Some(crate::net::cache_dir()?.join(kind).join(format!("{}.json", name.chars().map(safe).collect::<String>())))
}

/// Writes what the core made of a source's answer, a JSON object, with since when it stands.
pub(crate) fn keep(path: &Option<PathBuf>, fetched: f64, mut v: Value) {
    v["fetched"] = fetched.into();
    if let Some(p) = path {
        write(p, v.to_string().as_bytes());
    }
}

/// `keep`'s file as `read` makes of it, and since when it stands; marked as just used.
pub(crate) fn kept<T>(path: &Option<PathBuf>, read: impl FnOnce(&Value) -> Option<T>) -> Option<(T, f64)> {
    let p = path.as_ref()?;
    let v = crate::net::json(&std::fs::read(p).ok()?)?;
    let got = (read(&v)?, v["fetched"].as_f64()?);
    touch(p);
    Some(got)
}

/// Marks a cache file as just used (eviction removes the least recently used first).
pub fn touch(path: &Path) {
    if let Ok(f) = std::fs::File::options().append(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Seconds since a file was written or used; None when it is missing.
pub fn age(path: &Path) -> Option<f64> {
    let m = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(SystemTime::now().duration_since(m).map(|d| d.as_secs_f64()).unwrap_or(0.0))
}

/// "Clear cache": removes every cache file and the feeds' in-memory copies of them (financials, events, SEC series,
/// dividends, logos' state). Answers (files, bytes) removed.
pub fn clear() -> (usize, u64) {
    crate::forget_cached();
    let Some(dir) = crate::net::cache_dir() else { return (0, 0) };
    let files = files_in(&dir);
    let (mut n, mut freed) = (0, 0);
    for (p, size, _) in files {
        if std::fs::remove_file(&p).is_ok() {
            n += 1;
            freed += size;
        }
    }
    (n, freed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_least_recently_used_first() {
        let d = std::env::temp_dir().join(format!("cz-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sec")).unwrap();
        std::fs::create_dir_all(d.join("other")).unwrap();
        let old = SystemTime::now() - std::time::Duration::from_secs(3600);
        for i in 0..10 {
            let p = d.join("sec").join(format!("{i}.json"));
            std::fs::write(&p, vec![0u8; 1000]).unwrap();
            let f = std::fs::File::options().append(true).open(&p).unwrap();
            f.set_modified(old + std::time::Duration::from_secs(i * 10)).unwrap();
        }
        std::fs::write(d.join("other").join("keep.bin"), vec![0u8; 50_000]).unwrap();
        // The newest is used now: it stays even though it was written first.
        touch(&d.join("sec").join("0.json"));
        assert_eq!(files_in(&d).len(), 10, "only the cache's own entries count");
        let (n, freed) = evict(&d, 5000);
        assert_eq!((n, freed), (6, 6000));
        let left: Vec<String> = std::fs::read_dir(d.join("sec")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left.len(), 4);
        assert!(left.contains(&"0.json".to_string()) && left.contains(&"9.json".to_string()) && !left.contains(&"1.json".to_string()));
        assert!(d.join("other").join("keep.bin").exists());
        assert_eq!(evict(&d, 5000), (0, 0));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size_text(0), "0 KB");
        assert_eq!(size_text(1500), "2 KB");
        assert_eq!(size_text(12_900_000), "12.3 MB");
        assert_eq!(size_text(DEFAULT_LIMIT), "200 MB");
    }
}
