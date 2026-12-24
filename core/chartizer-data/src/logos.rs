//! Ticker logos' disk cache and its refresh. A cached logo is kept and shown; after `RECHECK` its source is asked again in the
//! background with the stamp it sent the image with (a 304 means unchanged), else the body's hash is compared with the
//! one stored: only a changed logo is handed back to be downsampled and stored (and redrawn). A failure keeps the old logo and
//! tries again a day later. A logo no source has is remembered as a miss for `RECHECK` too.
//!
//! Files in `<cache>/logos`: `<name>.png` (the image the app scaled to `PX`), `<name>.meta` (`{"checked", "hash", "url", "etag", "modified", "discs", "px"}`),
//! `<name>.miss`. The app decodes them; the core fetches, decides and keeps the files.

use chartizer_core::lock;
use crate::{cache, net};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;

/// A kept logo's longer side in pixels: the largest a list draws, on a phone's screen (30 points, three pixels each) or a
/// computer's (22, two each).
pub const PX: u64 = if cfg!(any(target_os = "ios", target_os = "android")) { 96 } else { 48 };

/// A cached logo is checked again after a week.
pub const RECHECK: f64 = 7.0 * 86_400.0;
/// After a failed check, the next one is a day later.
const RETRY: f64 = 86_400.0;

static CHECKED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn dir() -> Option<PathBuf> {
    net::cache_dir().map(|d| d.join("logos"))
}

/// A key as a file name ("BRK-B", "coin-btc"; "/" and ":" become "_", as the Swift cache named them).
pub fn file_name(key: &str) -> String {
    key.replace(['/', ':'], "_")
}

fn path(key: &str, ext: &str) -> Option<PathBuf> {
    dir().map(|d| d.join(format!("{}.{ext}", file_name(key))))
}

/// FNV-1a over the source's bytes: enough to tell a changed image from the same one.
pub fn hash(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for x in b {
        h ^= *x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub checked: f64,
    pub hash: Option<String>,
    pub url: Option<String>,
    /// The source's own label of this version.
    pub stamp: net::Stamp,
    /// The discs drawn behind it (chartizer_core::logo `discs`).
    pub discs: Option<serde_json::Value>,
    /// Its size; None: kept before it was noted.
    pub px: Option<u64>,
}

/// What is known of a cached logo.
pub fn meta(key: &str) -> Meta {
    read_meta(key).unwrap_or_default()
}

fn read_meta(key: &str) -> Option<Meta> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path(key, "meta")?).ok()?).ok()?;
    let text = |k: &str| v[k].as_str().map(String::from);
    let stamp = net::Stamp { etag: text("etag"), modified: text("modified") };
    let mut m = Meta { checked: v["checked"].as_f64()?, hash: text("hash"), url: text("url"), stamp, discs: v.get("discs").filter(|d| d.is_object()).cloned(), px: v["px"].as_u64() };
    if m.px != Some(PX) {
        // Of another size: shown until its source is asked for the whole image again.
        (m.checked, m.hash, m.stamp) = (0.0, None, net::Stamp::default());
    }
    Some(m)
}

fn write_meta(key: &str, m: &Meta) {
    if let Some(p) = path(key, "meta") {
        cache::write(&p, serde_json::json!({"checked": m.checked, "hash": m.hash, "url": m.url, "etag": m.stamp.etag, "modified": m.stamp.modified, "discs": m.discs, "px": m.px}).to_string().as_bytes());
    }
}

fn mtime(p: &PathBuf) -> Option<f64> {
    std::fs::metadata(p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs_f64())
}

/// What the disk holds for a logo: its image file, whether no source had one (a recent miss), and whether a
/// background check is due (the image was last checked over `RECHECK` ago, and not yet in this run).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lookup {
    pub png: Option<PathBuf>,
    pub miss: bool,
    pub due: bool,
}

/// Local and quick (no network): marks the image as just used.
pub fn lookup(key: &str, now: f64) -> Lookup {
    let (Some(png), Some(miss)) = (path(key, "png"), path(key, "miss")) else { return Lookup::default() };
    if let Some(t) = mtime(&png) {
        // A logo cached before the checks existed: its file's time is when it was fetched.
        let meta = read_meta(key).unwrap_or_else(|| {
            let m = Meta { checked: t, ..Meta::default() };
            write_meta(key, &m);
            m
        });
        cache::touch(&png);
        let seen = lock(&CHECKED).as_ref().is_some_and(|s| s.contains(key));
        return Lookup { png: Some(png), miss: false, due: !seen && now - meta.checked >= RECHECK };
    }
    let miss = mtime(&miss).is_some_and(|t| now - t < RECHECK);
    Lookup { png: None, miss, due: false }
}

/// A fetch's outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum Fetch {
    /// A new or changed image: its bytes, what to keep of it, which of the URLs served it.
    New { bytes: Vec<u8>, meta: Meta, index: usize },
    /// The cached logo is still current (304, or the same bytes).
    Unchanged,
    /// No source answered with an image (a check keeps the old logo; a first fetch notes a miss).
    Failed,
}

/// Fetches a logo from `urls`, beginning at `start` (the app asks again from the next one when an image doesn't
/// decode). `check`: a background re-check of a cached logo (conditional, compared with the stored hash).
pub fn fetch(key: &str, urls: &[String], start: usize, check: bool, now: f64) -> Fetch {
    let meta = read_meta(key).unwrap_or_default();
    if check {
        lock(&CHECKED).get_or_insert_with(HashSet::new).insert(key.to_string());
    }
    for (i, u) in urls.iter().enumerate().skip(start) {
        let mut headers = vec![("User-Agent", net::UA)];
        // Only the source the cached image came from knows its stamp.
        if check && meta.url.as_ref() == Some(u) {
            headers.extend(meta.stamp.etag.as_deref().map(|e| ("If-None-Match", e)));
            headers.extend(meta.stamp.modified.as_deref().map(|m| ("If-Modified-Since", m)));
        }
        let Ok(a) = net::send_stamped(&net::Request { method: "GET", url: u, headers: &headers, body: None, timeout: 12 }) else { continue };
        match a.status {
            304 if check => {
                write_meta(key, &Meta { checked: now, ..meta });
                return Fetch::Unchanged;
            }
            200 if a.body.len() > 100 => {
                let new = Meta { checked: now, hash: Some(hash(&a.body)), url: Some(u.clone()), stamp: a.stamp, discs: None, px: Some(PX) };
                if check && meta.hash == new.hash {
                    write_meta(key, &Meta { discs: meta.discs, ..new });
                    return Fetch::Unchanged;
                }
                return Fetch::New { bytes: a.body, meta: new, index: i };
            }
            _ => continue,
        }
    }
    if check {
        write_meta(key, &Meta { checked: now - RECHECK + RETRY, ..meta });
    } else if let Some(p) = path(key, "miss") {
        cache::write(&p, b"");
    }
    Fetch::Failed
}

/// Keeps a fetched logo: the shell's downsampled image and what is known of it.
pub fn store(key: &str, png: &[u8], meta: &Meta) -> bool {
    let Some(p) = path(key, "png") else { return false };
    let ok = cache::write(&p, png);
    write_meta(key, meta);
    if let Some(m) = path(key, "miss") {
        let _ = std::fs::remove_file(m);
    }
    ok
}

/// Notes that no source had a logo (the first fetch's image didn't decode from any of them).
pub fn note_miss(key: &str) {
    if let Some(p) = path(key, "miss") {
        cache::write(&p, b"");
    }
}

/// Forgets which logos were checked in this run ("Clear cache").
pub fn forget() {
    *lock(&CHECKED) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_hashes() {
        assert_eq!(file_name("BRK/B:X"), "BRK_B_X");
        assert_eq!(hash(b"abc"), hash(b"abc"));
        assert_ne!(hash(b"abc"), hash(b"abd"));
    }
}
