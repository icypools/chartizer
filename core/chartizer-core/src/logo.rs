//! Which logo a ticker gets: a company logo or coin icon fetched from the web (cached by
//! chartizer-data logos.rs), a flag for bonds, rates and country indices, an icon on a tinted circle for commodities and
//! volatility, a metal's symbol for metals, else the ticker's first letter. A formula shows its first two legs. Every
//! shell draws the kind with its own toolkit; `icon` names the picture ("oil", "grain" …) and `sf` the SF Symbol the
//! Apple shells use for it.

use crate::exchanges::flag;
use crate::expr::Expr;
use crate::futures::{FuturesInfo, Now};
use crate::symbols::{cap_series, crypto_product, dvol_currency, fred_series, index_family, unsupported, yahoo};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum LogoKind {
    /// Fetched: the cache key and the sources, best first.
    Remote { key: String, urls: Vec<String> },
    /// A flag emoji.
    Flag(String),
    /// An icon on a tinted circle: (icon, SF Symbol, "#RRGGBB").
    Symbol(&'static str, &'static str, &'static str),
    /// A metal's symbol ("Au") on a metal-colored circle.
    Metal(&'static str, &'static str),
    Letter(String),
    /// An index whose country isn't known yet: its Yahoo ticker. A letter until then.
    Index(String),
    /// A formula: its first leg, half-overlapped by the second.
    Pair(Box<LogoKind>, Box<LogoKind>),
}

const BOND_PREFIX: [&str; 14] = ["US", "DE", "JP", "GB", "IT", "FR", "CN", "ES", "CA", "AU", "KR", "IN", "BR", "CH"];

/// The symbols of a formula in the order they appear (first leg first), each once.
pub fn ordered_symbols(e: &Expr) -> Vec<String> {
    fn walk(e: &Expr, out: &mut Vec<String>) {
        match e {
            Expr::Num(_) => {}
            Expr::Sym(s) => {
                if !out.contains(s) {
                    out.push(s.clone())
                }
            }
            Expr::Neg(e) => walk(e, out),
            Expr::Bin(_, a, b) => {
                walk(a, out);
                walk(b, out);
            }
        }
    }
    let mut out = vec![];
    walk(e, &mut out);
    out
}

/// "US10Y", "DE02Y", "JP30MY": two letters, two digits, an optional M, Y.
fn is_bond(sym: &str) -> bool {
    let c: Vec<char> = sym.chars().collect();
    let tail = &c[c.len().min(4)..];
    c.len() >= 5
        && c[..2].iter().all(|x| x.is_ascii_uppercase())
        && c[2..4].iter().all(|x| x.is_ascii_digit())
        && (tail == ['Y'] || tail == ['M', 'Y'])
}

fn first_letter(s: &str) -> LogoKind {
    LogoKind::Letter(s.chars().next().map(String::from).unwrap_or_default())
}

/// Percent-encodes what a URL path can't hold (Foundation's urlPathAllowed).
fn path_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"!$&'()*+,-./:;=@_~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn coin(base: &str) -> LogoKind {
    let b = base.to_lowercase();
    LogoKind::Remote { key: format!("coin-{b}"), urls: vec![format!("https://assets.coincap.io/assets/icons/{b}@2x.png")] }
}

const VOLATILITY: LogoKind = LogoKind::Symbol("volatility", "waveform.path.ecg", "#7E57C2");

/// A futures root's logo: the country of an index, a rate or a currency, else what the commodity is.
fn future(root: &str) -> LogoKind {
    match root {
        "VX" => VOLATILITY,
        "BTC" | "ETH" => coin(root),
        "ES" | "NQ" | "YM" | "RTY" | "EMD" | "ZT" | "Z3N" | "ZF" | "ZN" | "TN" | "ZB" | "UB" | "ZQ" | "SR3" | "SR1" | "GE" | "DX" => LogoKind::Flag(flag("US")),
        "6E" | "FESX" => LogoKind::Flag(flag("EU")),
        "6J" | "NKD" | "NIY" => LogoKind::Flag(flag("JP")),
        "6B" => LogoKind::Flag(flag("GB")),
        "6A" => LogoKind::Flag(flag("AU")),
        "6C" => LogoKind::Flag(flag("CA")),
        "6S" | "FSMI" => LogoKind::Flag(flag("CH")),
        "6N" => LogoKind::Flag(flag("NZ")),
        "6M" => LogoKind::Flag(flag("MX")),
        "6L" => LogoKind::Flag(flag("BR")),
        "FDAX" | "FGBL" | "FGBM" | "FGBS" | "FGBX" => LogoKind::Flag(flag("DE")),
        "FOAT" => LogoKind::Flag(flag("FR")),
        "FBTP" => LogoKind::Flag(flag("IT")),
        "CL" | "BZ" | "RB" | "HO" => LogoKind::Symbol("oil", "drop.fill", "#3E2723"),
        "NG" => LogoKind::Symbol("gas", "flame.fill", "#FF6D00"),
        "GC" => LogoKind::Metal("Au", "#D4AF37"),
        "SI" => LogoKind::Metal("Ag", "#A8A9AD"),
        "HG" => LogoKind::Metal("Cu", "#B87333"),
        "PL" => LogoKind::Metal("Pt", "#8E9AA6"),
        "PA" => LogoKind::Metal("Pd", "#9FA8B3"),
        "ZC" | "ZW" | "ZS" | "ZM" | "ZL" | "ZO" | "ZR" | "KE" | "MWE" => LogoKind::Symbol("grain", "leaf.fill", "#7CB342"),
        "KC" => LogoKind::Symbol("coffee", "cup.and.saucer.fill", "#6D4C41"),
        "CC" => LogoKind::Symbol("cocoa", "takeoutbag.and.cup.and.straw.fill", "#5D4037"),
        "SB" => LogoKind::Symbol("sugar", "cube.fill", "#90A4AE"),
        "CT" => LogoKind::Symbol("cotton", "cloud.fill", "#B0BEC5"),
        "LE" | "GF" | "HE" => LogoKind::Symbol("livestock", "pawprint.fill", "#8D6E63"),
        _ => LogoKind::Symbol("commodity", "shippingbox.fill", "#78909C"),
    }
}

/// The logo of a ticker, formula or series.
pub fn kind(raw: &str, now: Now) -> LogoKind {
    let u = raw.trim().to_uppercase();
    if let Some(e) = Expr::parse(&u) {
        let legs = ordered_symbols(&e);
        let a = legs.first().map(|s| kind(s, now)).unwrap_or(LogoKind::Letter("?".into()));
        return if legs.len() > 1 { LogoKind::Pair(Box::new(a), Box::new(kind(&legs[1], now))) } else { a };
    }
    let parts: Vec<&str> = u.split(':').collect();
    let sym = parts.last().copied().unwrap_or(u.as_str());

    // Volatility indices.
    if dvol_currency(&u).is_some() {
        return VOLATILITY;
    }
    // Crypto.
    if let Some(c) = cap_series(&u) {
        return match c {
            "TOTAL" | "TOTAL2" | "TOTAL3" | "OTHERS" | "OTHERS.D" => LogoKind::Symbol("globe", "globe", "#2962FF"),
            _ => coin(c.split('.').next().unwrap_or(c)),
        };
    }
    if let Some(p) = crypto_product(&u) {
        if let Some(base) = p.split('-').next() {
            return coin(base);
        }
    }
    // Bonds, yields, rates, US economic series.
    if let Some(series) = fred_series(&u) {
        if series.starts_with("IRLTLT01") && series.chars().count() >= 10 {
            let cc: String = series.chars().skip(8).take(2).collect();
            return LogoKind::Flag(flag(if cc == "EA" { "EU" } else { &cc }));
        }
        return LogoKind::Flag(flag("US"));
    }
    if is_bond(sym) && BOND_PREFIX.contains(&&sym[..2]) {
        return LogoKind::Flag(flag(&sym[..2]));
    }
    if let Some(f) = index_family(&u) {
        return LogoKind::Flag(flag(f.country));
    }
    // Futures by root: any contract of it (ZC1!, ZC2!, ZCZ6), micro and mini ones too.
    let y = yahoo(&u, now);
    if y == "^VIX" || y == "^MOVE" {
        return VOLATILITY;
    }
    // An index has its country's flag: Shanghai's and Shenzhen's by their numbers, the euro area's (which Yahoo lists in
    // Zurich) by name, any other as Yahoo says.
    let index = match &y {
        y if (y.starts_with("000") && y.ends_with(".SS")) || (y.starts_with("399") && y.ends_with(".SZ")) => "CN".into(),
        y if y.starts_with("^STOXX") => "EU".into(),
        y if y.starts_with('^') => match crate::exchanges::of(&u, now).filter(|m| m.minutes.is_some()) {
            Some(m) => m.country,
            None => return LogoKind::Index(y.clone()),
        },
        _ => String::new(),
    };
    if !index.is_empty() {
        return LogoKind::Flag(flag(&index));
    }
    let fut = FuturesInfo::of(&u, now);
    if y.ends_with("=F") || fut.is_some() {
        let root = fut.map(|f| f.root).unwrap_or_else(|| y[..y.len() - 2].to_string());
        return future(crate::futures::full_size(&root));
    }
    if y == "DX-Y.NYB" {
        return LogoKind::Flag(flag("US"));
    }
    if y.starts_with('^') || unsupported(&u) {
        return first_letter(sym);
    }
    // Stocks and ETFs.
    let enc = path_encode(&y);
    let mut urls = vec![format!("https://financialmodelingprep.com/image-stock/{enc}.png")];
    if !y.contains('.') {
        urls.push(format!("https://assets.parqet.com/logos/symbol/{enc}?format=png"));
    }
    LogoKind::Remote { key: y, urls }
}

/// The letter shown in place of a fetched logo until it is there.
pub fn placeholder(key: &str) -> String {
    key.trim_start_matches("coin-").chars().take(1).flat_map(char::to_uppercase).collect()
}

impl LogoKind {
    /// `{"kind": "remote", "key", "urls", "text": the letter until it has loaded}`, `{"kind": "flag", "text"}`, `{"kind": "symbol", "icon", "sf", "color"}`,
    /// `{"kind": "metal", "text", "color"}`, `{"kind": "letter", "text"}` (with "key": until more is known of it),
    /// `{"kind": "pair", "a", "b"}`.
    pub fn to_json(&self) -> Value {
        match self {
            LogoKind::Remote { key, urls } => json!({"kind": "remote", "key": key, "urls": urls, "text": placeholder(key)}),
            LogoKind::Flag(t) => json!({"kind": "flag", "text": t, "code": crate::exchanges::flag_code(t)}),
            LogoKind::Symbol(icon, sf, color) => json!({"kind": "symbol", "icon": icon, "sf": sf, "color": color}),
            LogoKind::Metal(t, color) => json!({"kind": "metal", "text": t, "color": color}),
            LogoKind::Letter(t) => json!({"kind": "letter", "text": t}),
            LogoKind::Index(key) => json!({"kind": "letter", "text": key.trim_start_matches('^').chars().next().map(String::from), "key": key}),
            LogoKind::Pair(a, b) => json!({"kind": "pair", "a": a.to_json(), "b": b.to_json()}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(s: &str) -> LogoKind {
        kind(s, Now::new(1_780_000_000.0, chrono_tz::UTC))
    }

    #[test]
    fn kinds() {
        assert_eq!(k("^GDAXI"), LogoKind::Index("^GDAXI".into()), "until its country is known");
        for (key, country) in [("^GDAXI", "DE"), ("^N225", "JP"), ("^KS11", "KR"), ("^KS200", "KR"), ("^IBEX", "ES")] {
            crate::exchanges::note(key, crate::exchanges::Market { minutes: Some(15), country: country.into(), ..Default::default() });
        }
        assert_eq!((k("^IBEX"), k("SSE:000001"), k("^STOXX50E")), (LogoKind::Flag("🇪🇸".into()), LogoKind::Flag("🇨🇳".into()), LogoKind::Flag("🇪🇺".into())));
        assert_eq!(
            k("AAPL"),
            LogoKind::Remote {
                key: "AAPL".into(),
                urls: vec!["https://financialmodelingprep.com/image-stock/AAPL.png".into(), "https://assets.parqet.com/logos/symbol/AAPL?format=png".into()]
            }
        );
        assert!(matches!(k("COINBASE:BTCUSD"), LogoKind::Remote { ref key, .. } if key == "coin-btc"));
        assert!(matches!(k("CRYPTOCAP:ETH.D"), LogoKind::Remote { ref key, .. } if key == "coin-eth"));
        assert_eq!(k("CRYPTOCAP:TOTAL2"), LogoKind::Symbol("globe", "globe", "#2962FF"));
        assert_eq!(k("US10Y"), LogoKind::Flag("🇺🇸".into()));
        assert_eq!(k("DE10Y"), LogoKind::Flag("🇩🇪".into()));
        assert_eq!(k("NAS100"), LogoKind::Flag("🇺🇸".into()));
        assert_eq!(k("^GDAXI"), LogoKind::Flag("🇩🇪".into()));
        // The ticker without its caret is a fund listed in New York.
        assert!(matches!(k("DAX"), LogoKind::Remote { .. }));
        assert_eq!(k("^N225"), LogoKind::Flag("🇯🇵".into()));
        assert_eq!(k("^KS11"), LogoKind::Flag("🇰🇷".into()));
        assert_eq!(k("^KS200"), LogoKind::Flag("🇰🇷".into()));
        assert_eq!(k("VIX"), LogoKind::Symbol("volatility", "waveform.path.ecg", "#7E57C2"));
        assert_eq!(k("CL1!"), LogoKind::Symbol("oil", "drop.fill", "#3E2723"));
        assert_eq!(k("ZCZ26"), LogoKind::Symbol("grain", "leaf.fill", "#7CB342"));
        // Every contract of a root, micro or later, has the root's.
        assert_eq!(k("MES1!"), LogoKind::Flag("🇺🇸".into()));
        assert_eq!((k("MCL1!"), k("CL3!")), (k("CL1!"), k("CL1!")));
        assert_eq!(k("6E1!"), LogoKind::Flag("🇪🇺".into()));
        assert_eq!((k("VX2!"), k("^VIX")), (k("VIX"), k("VIX")));
        assert_eq!(k("GC1!"), LogoKind::Metal("Au", "#D4AF37"));
        assert!(matches!(k("AAPL/MSFT"), LogoKind::Pair(..)));
        assert_eq!(k("AAPL/MSFT").to_json()["b"]["key"], "MSFT");
        assert_eq!(k("7203.T").to_json()["urls"].as_array().map(|a| a.len()), Some(1));
        assert_eq!(path_encode("A B^"), "A%20B%5E");
    }

    /// Windows draws flag emoji as letters, so it bundles a picture of every flag the core itself names (logos): a new
    /// country here needs its PNG there (THIRD_PARTY.md says how). An exchange's country without one shows its letters.
    #[test]
    fn windows_bundles_every_flag() {
        let code = crate::exchanges::flag_code;
        let mut symbols: Vec<String> = BOND_PREFIX.iter().map(|p| format!("{p}10Y")).collect();
        symbols.extend(crate::futures::ROOTS.iter().map(|r| format!("{}1!", r.0)));
        symbols.extend(["SPX", "UNRATE", "DE10Y", "JP10Y", "GB10Y", "IT10Y", "FR10Y", "FRED:IRLTLT01EAM156N", "SSE:000001", "^STOXX50E"].map(String::from));
        let mut codes: Vec<String> = symbols
            .iter()
            .filter_map(|s| match k(s) {
                LogoKind::Flag(f) => code(&f),
                _ => None,
            })
            .collect();
        codes.sort();
        codes.dedup();
        assert!(codes.len() > 15);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/windows/Chartizer/Assets/Flags");
        let missing: Vec<&String> = codes.iter().filter(|c| !dir.join(format!("{c}.png")).exists()).collect();
        assert!(missing.is_empty(), "no flag image in {} for {missing:?}", dir.display());
    }
}

/// How a fetched logo reads against the disc behind it: dark or light marks on transparency, something in between, or
/// an opaque image (its own background). QQQ's logo, white marks on transparency, vanished on the light themes' white
/// disc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogoInk {
    Dark,
    Light,
    Mixed,
    Opaque,
}

/// Classifies straight (not premultiplied) RGBA pixels; 24 × 24 is plenty.
pub fn logo_ink(rgba: &[u8]) -> LogoInk {
    let (mut lum, mut weight, mut transparent) = (0.0, 0.0, 0usize);
    let n = rgba.len() / 4;
    for p in rgba.chunks_exact(4) {
        let a = p[3] as f64 / 255.0;
        if a < 0.1 {
            transparent += 1;
            continue;
        }
        let (r, g, b) = (p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0);
        lum += (0.2126 * r + 0.7152 * g + 0.0722 * b) * a;
        weight += a;
    }
    if transparent < n / 10 {
        return LogoInk::Opaque;
    }
    if weight <= 0.0 {
        return LogoInk::Mixed;
    }
    match lum / weight {
        l if l < 0.4 => LogoInk::Dark,
        l if l > 0.8 => LogoInk::Light,
        _ => LogoInk::Mixed,
    }
}

/// The disc behind a logo as (r, g, b, alpha), 0–1. Light themes: white, unless the ink is light (dark grey #424242).
/// Dark themes: no white disc, unless the logo is dark ink (or opaque), which would vanish: a softer light disc then
/// (white at 85 %); the rest a faint one (white at 8 %).
pub fn logo_disc(dark: bool, ink: LogoInk) -> (f64, f64, f64, f64) {
    match (dark, ink) {
        (false, LogoInk::Light) => (66.0 / 255.0, 66.0 / 255.0, 66.0 / 255.0, 1.0),
        (false, _) => (1.0, 1.0, 1.0, 1.0),
        (true, LogoInk::Dark | LogoInk::Opaque) => (1.0, 1.0, 1.0, 0.85),
        (true, _) => (1.0, 1.0, 1.0, 0.08),
    }
}

/// The discs of a logo from its pixels, for the shells that aren't in Rust: `{"light", "dark"}`, each [r, g, b, a] in
/// 0–255. `premultiplied`: the colors already carry their alpha.
pub fn discs(rgba: &[u8], premultiplied: bool) -> Value {
    let straight: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|p| match p[3] {
            a if premultiplied && a > 0 => [p[0], p[1], p[2]].map(|c| (c as u32 * 255 / a as u32).min(255) as u8).into_iter().chain([a]).collect::<Vec<_>>(),
            _ => p.to_vec(),
        })
        .collect();
    let ink = if rgba.is_empty() { LogoInk::Opaque } else { logo_ink(&straight) };
    let disc = |dark| {
        let (r, g, b, a) = logo_disc(dark, ink);
        [r, g, b, a].map(|x| (x * 255.0).round() as u8)
    };
    json!({"light": disc(false), "dark": disc(true)})
}

#[cfg(test)]
mod disc_tests {
    use super::*;

    /// 24 × 24 pixels, `ink` of them in this grey, the rest clear.
    fn logo(grey: u8, ink: usize) -> Vec<u8> {
        (0..576).flat_map(|i| if i < ink { [grey, grey, grey, 255] } else { [0; 4] }).collect()
    }

    #[test]
    fn a_disc_the_ink_shows_on() {
        // QQQ's white marks on transparency vanished on a white disc.
        assert_eq!(discs(&logo(255, 244), true), json!({"light": [66, 66, 66, 255], "dark": [255, 255, 255, 20]}));
        assert_eq!(discs(&logo(10, 300), true), json!({"light": [255, 255, 255, 255], "dark": [255, 255, 255, 217]}));
        // Half see-through white, premultiplied, is still light ink.
        let half: Vec<u8> = (0..576).flat_map(|i| if i < 244 { [128, 128, 128, 128] } else { [0; 4] }).collect();
        assert_eq!(discs(&half, true)["light"], json!([66, 66, 66, 255]));
        assert_eq!(discs(&[], false)["dark"], json!([255, 255, 255, 217]));
        assert_eq!(placeholder("coin-btc"), "B");
    }
}
