//! Plain HTTP GETs and POSTs for the feeds ported from the Swift app (FRED, CNBC, Deribit, CoinMarketCap / CoinGecko /
//! DefiLlama, EIA, Hyperliquid), each with the headers the Swift code sends, and a cache folder the shell picks
//! (`set_cache_dir`: the Mac and iOS apps pass Platform.cacheDir, so a hidden test copy never writes into the
//! installed app's caches).

use crate::DataError;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
#[cfg(feature = "native-http")]
use std::time::Duration;

/// One HTTP request, as the transport sees it.
pub struct Request<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: Option<Vec<u8>>,
    pub timeout: u64,
}

/// A request's status and body, or why it got none.
pub type Transport = Box<dyn Fn(&Request) -> Result<(u16, Vec<u8>), String> + Send + Sync>;

fn transport() -> &'static std::sync::RwLock<Option<Transport>> {
    static T: OnceLock<std::sync::RwLock<Option<Transport>>> = OnceLock::new();
    T.get_or_init(|| std::sync::RwLock::new(None))
}

/// Sends the requests through the shell's own HTTP stack instead of ureq: the Mac and iOS apps pass URLSession
/// (chartizer-ffi's `cz_set_http`), which some sites need (FRED drops connections whose TLS handshake isn't a
/// browser's or Apple's), and which follows the system's proxy, VPN and cellular settings.
pub fn set_transport(t: Option<Transport>) {
    if let Ok(mut g) = transport().write() {
        *g = t;
    }
}

fn host(url: &str) -> &str {
    url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or("")
}

/// One request through `agent`: its status and body, whatever the status, or why no answer came.
#[cfg(feature = "native-http")]
fn exchange(agent: &ureq::Agent, r: &Request) -> Result<(u16, Vec<u8>), ureq::Error> {
    let mut req = agent.request(r.method, r.url).timeout(Duration::from_secs(r.timeout));
    for (k, v) in r.headers {
        req = req.set(k, v);
    }
    let resp = match r.body.as_ref().map_or_else(|| req.clone().call(), |b| req.clone().send_bytes(b)) {
        Ok(x) | Err(ureq::Error::Status(_, x)) => x,
        Err(e) => return Err(e),
    };
    let (code, mut out) = (resp.status(), Vec::new());
    std::io::Read::read_to_end(&mut resp.into_reader(), &mut out)?;
    Ok((code, out))
}

/// A session's connections and cookies ("": every request without a session), and when it was last used.
#[cfg(feature = "native-http")]
static AGENTS: Mutex<std::collections::BTreeMap<String, (ureq::Agent, f64)>> = Mutex::new(std::collections::BTreeMap::new());

/// A connection unused for longer isn't trusted: after a sleep or a change of network it would hang until the timeout.
#[cfg(feature = "native-http")]
const IDLE: f64 = 30.0;

/// The session of the brokers' gateway on this computer (IBKR's), whose certificate is self-signed: the only one that
/// takes any certificate, and only from this computer.
pub const GATEWAY: &str = "gateway";

#[cfg(feature = "native-http")]
fn agent_for(session: &str) -> ureq::AgentBuilder {
    let b = ureq::AgentBuilder::new().max_idle_connections_per_host(6);
    if session != GATEWAY {
        return b;
    }
    #[allow(deprecated)] // ring has no post-quantum key exchange; fine for a local gateway.
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .expect("TLS versions")
        .dangerous()
        .with_custom_certificate_verifier(std::sync::Arc::new(LoopbackOnly(provider)))
        .with_no_client_auth();
    b.tls_config(std::sync::Arc::new(cfg))
}

/// Any certificate, for this computer only.
#[derive(Debug)]
#[cfg(feature = "native-http")]
struct LoopbackOnly(std::sync::Arc<rustls::crypto::CryptoProvider>);

#[cfg(feature = "native-http")]
impl rustls::client::danger::ServerCertVerifier for LoopbackOnly {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        let local = match server_name {
            rustls::pki_types::ServerName::DnsName(d) => d.as_ref().eq_ignore_ascii_case("localhost"),
            rustls::pki_types::ServerName::IpAddress(ip) => std::net::IpAddr::from(*ip).is_loopback(),
            _ => false,
        };
        if local {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("not a local gateway".into()))
        }
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// `exchange` over the session's open connections, as URLSession does it: a new one costs three round trips. One the
/// server closed meanwhile is opened again, once.
#[cfg(feature = "native-http")]
fn own_send(session: &str, reset: bool, r: &Request) -> Result<(u16, Vec<u8>), String> {
    let agent = |fresh: bool| {
        let mut g = AGENTS.lock().unwrap_or_else(|e| e.into_inner());
        let new = || agent_for(session).build();
        let e = g.entry(session.to_string()).or_insert_with(|| (new(), now()));
        let old = now() - e.1 > IDLE;
        if fresh || old {
            // (A named session keeps its cookies.)
            let jar = (!reset && !session.is_empty()).then(|| e.0.cookie_store().clone());
            e.0 = match jar {
                Some(c) => agent_for(session).cookie_store(c).build(),
                None => new(),
            };
        }
        e.1 = now();
        e.0.clone()
    };
    // (A named session's POST, such as a broker's sign-in, may count only once: it isn't sent again.)
    let again = session.is_empty() || r.method == "GET";
    let begun = now();
    match exchange(&agent(reset), r) {
        Err(ureq::Error::Transport(t)) if again && t.kind() == ureq::ErrorKind::Io && now() - begun < 1.0 => exchange(&agent(true), r),
        x => x,
    }
    .map_err(|e| e.kind().to_string())
}

#[cfg(not(feature = "native-http"))]
fn own_send(_: &str, _: bool, _: &Request) -> Result<(u16, Vec<u8>), String> {
    Err("no HTTP transport set".into())
}

/// The header that names a request's session for the shell's transport, and the one that asks for a fresh session
/// first. URLSession keeps each named session's cookies in its own in-memory jar; the shell removes these headers.
pub const SESSION_HEADER: &str = "X-Chartizer-Session";
pub const SESSION_RESET_HEADER: &str = "X-Chartizer-Session-Reset";

/// A request in a named session that keeps its cookies (Yahoo's anonymous crumb session): `reset` starts a new one
/// (fresh cookies) first. Through the shell's transport the session travels as `SESSION_HEADER`.
pub fn send_in(session: &str, reset: bool, r: &Request) -> Result<(u16, Vec<u8>), DataError> {
    logged(r, || {
        let g = transport().read().unwrap_or_else(|e| e.into_inner());
        let Some(t) = g.as_ref() else {
            drop(g);
            return own_send(session, reset, r);
        };
        if session.is_empty() {
            return t(r);
        }
        let mut headers: Vec<(&str, &str)> = r.headers.to_vec();
        headers.push((SESSION_HEADER, session));
        if reset {
            headers.push((SESSION_RESET_HEADER, "1"));
        }
        t(&Request { headers: &headers, body: r.body.clone(), ..*r })
    })
    .map_err(DataError::Network)
}

/// Sends a request (through the shell's transport when one is set) and answers its status and body.
pub fn send(r: &Request) -> Result<(u16, Vec<u8>), DataError> {
    send_in("", false, r)
}

/// What `send` answers to `r`, with the debug hooks every request of the core goes through.
fn logged(r: &Request, send: impl FnOnce() -> Result<(u16, Vec<u8>), String>) -> Result<(u16, Vec<u8>), String> {
    let out = if offline() { Err("offline (CHARTIZER_OFFLINE)".into()) } else { send() };
    log_request(r, &out);
    out
}

/// Debug hook `CHARTIZER_OFFLINE=1` (CI captures of the cache: a copy kept from an earlier run shown with no network):
/// every request the core would send fails at once as a network error, logged like one. Read once.
fn offline() -> bool {
    static OFF: OnceLock<bool> = OnceLock::new();
    *OFF.get_or_init(|| std::env::var("CHARTIZER_OFFLINE").is_ok_and(|v| !v.is_empty() && v != "0"))
}

/// Debug hook `CHARTIZER_NET_LOG=<file>`: one line per request the core sends (seconds since 1970, method, host and
/// path without the query, status, body bytes), for counting requests (scripts/resource-check.sh). Off when unset.
fn log_request(r: &Request, out: &Result<(u16, Vec<u8>), String>) {
    static LOG: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
    let log = LOG.get_or_init(|| {
        let p = std::env::var_os("CHARTIZER_NET_LOG").filter(|p| !p.is_empty())?;
        std::fs::OpenOptions::new().create(true).append(true).open(p).ok().map(Mutex::new)
    });
    let Some(f) = log else { return };
    let (code, len) = match out {
        Ok((c, b)) => (i64::from(*c), b.len()),
        Err(_) => (-1, 0),
    };
    let path = r.url.split("://").nth(1).unwrap_or(r.url).split('?').next().unwrap_or("");
    if let Ok(mut f) = f.lock() {
        let _ = std::io::Write::write_all(&mut *f, format!("{:.3} {} {path} {code} {len}\n", now(), r.method).as_bytes());
    }
}

fn ok(r: &Request) -> Result<Vec<u8>, DataError> {
    let (code, body) = send(r)?;
    if code != 200 {
        return Err(DataError::BadResponse(format!("HTTP {code} from {}", host(r.url))));
    }
    Ok(body)
}

/// The body of a GET answered with 200 (another status is an error, "HTTP 404 from host").
pub fn get(url: &str, headers: &[(&str, &str)], timeout: u64) -> Result<Vec<u8>, DataError> {
    ok(&Request { method: "GET", url, headers, body: None, timeout })
}

/// A JSON POST's answer (Hyperliquid's info endpoint).
pub fn post_json(url: &str, payload: &Value, timeout: u64) -> Result<Vec<u8>, DataError> {
    let headers = [("Content-Type", "application/json")];
    ok(&Request { method: "POST", url, headers: &headers, body: Some(payload.to_string().into_bytes()), timeout })
}

/// An answer read as JSON.
pub fn json(bytes: &[u8]) -> Option<Value> {
    chartizer_core::swift_json::parse(bytes)
}

fn dir_override() -> &'static Mutex<Option<PathBuf>> {
    static C: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

/// Where the feeds keep their cache files. Empty: keep the default.
pub fn set_cache_dir(dir: &str) {
    if dir.is_empty() {
        return;
    }
    if let Ok(mut c) = dir_override().lock() {
        *c = Some(PathBuf::from(dir));
    }
}

/// The cache folder: the one the shell set, else the user's cache folder's "chartizer".
pub fn cache_dir() -> Option<PathBuf> {
    if let Some(d) = dir_override().lock().ok().and_then(|c| c.clone()) {
        return Some(d);
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("chartizer"))
}

pub use chartizer_core::unix_now as now;

/// What most free sources are told the app is.
pub const UA: &str = "Mozilla/5.0 (Macintosh) Chartizer";

/// Seconds since 1970 of a "yyyy-MM-dd" day's midnight in New York (DateFormatter with that format and zone).
pub fn ny_day(s: &str) -> Option<f64> {
    use chrono::TimeZone;
    // DateFormatter reads "yyyy-MM-dd" loosely: "2020-1-5" and "02020-01-05" are fine, a day 32 isn't.
    let p: Vec<&str> = s.split('-').collect();
    if p.len() != 3 || p.iter().any(|x| x.is_empty() || !x.bytes().all(|b| b.is_ascii_digit())) || p[1].len() > 2 || p[2].len() > 2 || p[0].len() > 9 {
        return None;
    }
    let d = chrono::NaiveDate::from_ymd_opt(p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?)?;
    let local = d.and_hms_opt(0, 0, 0)?;
    chrono_tz::America::New_York.from_local_datetime(&local).earliest().map(|t| t.timestamp() as f64)
}

pub use chartizer_core::financials::{num as swift_num, swift_double};

/// Swift's `as? Bool` on a JSONSerialization value: booleans, and the numbers 0 and 1.
pub fn swift_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => match n.as_f64() {
            Some(x) if x == 1.0 => Some(true),
            Some(x) if x == 0.0 => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// `as? [[Any]]`: an array whose every element is an array (else nothing).
pub fn arrays(v: &Value) -> Option<Vec<&Vec<Value>>> {
    v.as_array()?.iter().map(|x| x.as_array()).collect()
}

/// Swift's `split(separator:)`: the pieces between separators, empty ones left out.
pub fn swift_split(s: &str, sep: char) -> Vec<&str> {
    s.split(sep).filter(|x| !x.is_empty()).collect()
}

/// `as? [[String: Any]]`: an array whose every element is an object (else nothing).
pub fn objects(v: &Value) -> Option<Vec<&serde_json::Map<String, Value>>> {
    v.as_array()?.iter().map(|x| x.as_object()).collect()
}

/// A time as DateFormatter writes it in New York with `format` (chrono's spelling).
pub fn ny_format(t: f64, format: &str) -> String {
    use chrono::TimeZone;
    chrono_tz::America::New_York.timestamp_opt(t.floor() as i64, 0).single().map(|d| d.format(format).to_string()).unwrap_or_default()
}

/// Percent-encodes a query value as URLComponents' queryItems do (the ASCII it keeps checked against Foundation:
/// letters, digits and !$'()*+,-./:;?@_~; the rest, UTF-8 bytes included, as %XX).
pub fn query_encode(s: &str) -> String {
    encode_keeping(s, b"!$'()*+,-./:;?@_~")
}

/// `addingPercentEncoding(withAllowedCharacters: .urlPathAllowed)`: letters, digits and !$&'()*+,-./;=@_~ kept.
pub fn path_encode(s: &str) -> String {
    encode_keeping(s, b"!$&'()*+,-./;=@_~")
}

fn encode_keeping(s: &str, keep: &[u8]) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || keep.contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// ISO8601DateFormatter with `.withInternetDateTime` and `.withFractionalSeconds`: "2020-01-02T03:04:05.678Z" or with a
/// "+01:00" offset; the fraction is required and cut to milliseconds; a day past the month's end or hour 24 roll over
/// (as ICU's lenient calendar does). The seconds come out as Foundation computes them (milliseconds / 1000 made a time
/// since 2001, then read back since 1970).
pub fn iso8601_ms(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| -> Option<i64> {
        let t = b.get(r)?;
        if t.is_empty() || !t.iter().all(|c| c.is_ascii_digit()) {
            return None;
        }
        std::str::from_utf8(t).ok()?.parse().ok()
    };
    if b.len() < 21 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'.' {
        return None;
    }
    let (y, mo, d, h, mi, sec) = (digits(0..4)?, digits(5..7)?, digits(8..10)?, digits(11..13)?, digits(14..16)?, digits(17..19)?);
    let mut i = 20;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == 20 {
        return None;
    }
    let frac = &s[20..i];
    let ms: i64 = format!("{:0<3}", &frac[..frac.len().min(3)]).parse().ok()?;
    let offset = match &b[i..] {
        [b'Z'] => 0,
        [sign @ (b'+' | b'-'), _, _, b':', _, _] => {
            let (oh, om) = (digits(i + 1..i + 3)?, digits(i + 4..i + 6)?);
            if oh > 23 || om > 59 {
                return None;
            }
            (oh * 3600 + om * 60) * if *sign == b'-' { -1 } else { 1 }
        }
        _ => return None,
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 24 || mi > 59 || sec > 59 {
        return None;
    }
    let first = chrono::NaiveDate::from_ymd_opt(y as i32, mo as u32, 1)?;
    let days = first.signed_duration_since(chrono::NaiveDate::from_ymd_opt(1970, 1, 1)?).num_days() + d - 1;
    let ms_1970 = ((days * 86_400 + h * 3600 + mi * 60 + sec - offset) * 1000 + ms) as f64;
    Some((ms_1970 / 1000.0 - 978_307_200.0) + 978_307_200.0)
}
