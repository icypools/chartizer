//! Sign-in helpers: RFC 3986 encoding, OAuth 1.0a HMAC-SHA1 signing (E*TRADE), OAuth 2 state and PKCE (RFC 7636,
//! S256), and reading a pasted redirect address. Nothing here stores anything.

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ring::rand::{SecureRandom, SystemRandom};

/// RFC 3986: unreserved characters stay, everything else is percent-encoded (UTF-8).
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A query item's name or value as Foundation's `URLComponents.queryItems` writes it (the Mac's request URLs): RFC 3986
/// query characters stay, `&`, `=`, `#`, `%` and the rest are percent-encoded (UTF-8). Checked against URLComponents'
/// own output (fixtures/broker/swift-recorded.json, "queryItems").
pub fn query_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'!' | b'$' | b'\'' | b'(' | b')' | b'*' | b'+'
            | b',' | b';' | b':' | b'@' | b'/' | b'?' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// "?a=1&b=2" with the items in the order given (empty without items), encoded as `URLComponents` does.
pub fn query_string<K: AsRef<str>, V: AsRef<str>>(q: &[(K, V)]) -> String {
    if q.is_empty() {
        return String::new();
    }
    "?".to_string() + &q.iter().map(|(k, v)| format!("{}={}", query_encode(k.as_ref()), query_encode(v.as_ref()))).collect::<Vec<_>>().join("&")
}

/// The same, sorted by name (stable: equal names keep their order), as the Swift adapters sorted their parameters.
pub fn sorted_query(q: &[(&str, String)]) -> String {
    let mut q = q.to_vec();
    q.sort_by(|a, b| a.0.cmp(b.0));
    query_string(&q)
}

/// SHA-256 of some bytes (tests mask secrets with it).
pub fn sha256(b: &[u8]) -> Vec<u8> {
    ring::digest::digest(&ring::digest::SHA256, b).as_ref().to_vec()
}

/// Percent-decoding ("+" stays "+": OAuth answers use %20).
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// "a=1&b=2" → pairs, decoded.
pub fn form(s: &str) -> Vec<(String, String)> {
    s.trim()
        .split('&')
        .filter_map(|p| p.split_once('=').map(|(k, v)| (decode(k), decode(v))))
        .collect()
}

pub fn form_get(s: &str, key: &str) -> Option<String> {
    form(s).into_iter().find(|(k, _)| k == key).map(|(_, v)| v).filter(|v| !v.is_empty())
}

/// Pairs → "a=1&b=2", sorted by key, RFC 3986 encoded.
pub fn form_body(pairs: &[(&str, &str)]) -> String {
    let mut p: Vec<_> = pairs.to_vec();
    p.sort();
    p.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect::<Vec<_>>().join("&")
}

/// A query parameter of a URL (or of a bare "a=1&b=2").
pub fn query_param(url: &str, name: &str) -> Option<String> {
    let q = url.split_once('?').map(|(_, q)| q).unwrap_or(if url.contains('=') { url } else { "" });
    let q = q.split('#').next().unwrap_or("");
    form_get(q, name)
}

fn random_bytes(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    SystemRandom::new().fill(&mut b).expect("system random");
    b
}

/// An unguessable value for OAuth `state` (CSRF check): 16 random bytes, base64url.
pub fn new_state() -> String {
    URL_SAFE_NO_PAD.encode(random_bytes(16))
}

/// A nonce for OAuth 1 requests: 16 random bytes, hex.
pub fn new_nonce() -> String {
    random_bytes(16).iter().map(|b| format!("{b:02x}")).collect()
}

/// PKCE (RFC 7636): a code verifier (32 random bytes, base64url: 43 characters) and its S256 challenge.
pub fn pkce() -> (String, String) {
    let verifier = URL_SAFE_NO_PAD.encode(random_bytes(32));
    let challenge = pkce_challenge(&verifier);
    (verifier, challenge)
}

/// BASE64URL(SHA256(verifier)), no padding.
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref())
}

/// HTTP Basic credentials.
pub fn basic(user: &str, password: &str) -> String {
    format!("Basic {}", STANDARD.encode(format!("{user}:{password}")))
}

/// OAuth 1.0a (RFC 5849) with HMAC-SHA1.
pub struct OAuth1<'a> {
    pub consumer_key: &'a str,
    pub consumer_secret: &'a str,
    pub token: Option<&'a str>,
    pub token_secret: Option<&'a str>,
}

impl OAuth1<'_> {
    /// The Authorization header for a request. `url` may carry a query (it is signed); `extra` holds oauth_*
    /// parameters beyond the standard ones (oauth_callback, oauth_verifier).
    pub fn header(&self, method: &str, url: &str, extra: &[(&str, &str)], nonce: &str, timestamp: i64) -> String {
        let ts = timestamp.to_string();
        let mut oauth: Vec<(String, String)> = vec![
            ("oauth_consumer_key".into(), self.consumer_key.into()),
            ("oauth_nonce".into(), nonce.into()),
            ("oauth_signature_method".into(), "HMAC-SHA1".into()),
            ("oauth_timestamp".into(), ts),
            ("oauth_version".into(), "1.0".into()),
        ];
        if let Some(t) = self.token {
            oauth.push(("oauth_token".into(), t.into()));
        }
        for (k, v) in extra {
            oauth.push((k.to_string(), v.to_string()));
        }
        let sig = self.signature(method, url, &oauth);
        oauth.push(("oauth_signature".into(), sig));
        oauth.sort();
        "OAuth realm=\"\",".to_string() + &oauth.iter().map(|(k, v)| format!("{k}=\"{}\"", encode(v))).collect::<Vec<_>>().join(",")
    }

    /// The base64 HMAC-SHA1 signature over method, base URL and every parameter (query and oauth_*).
    pub fn signature(&self, method: &str, url: &str, oauth: &[(String, String)]) -> String {
        let (base, query) = url.split_once('?').unwrap_or((url, ""));
        let mut all: Vec<(String, String)> = oauth.to_vec();
        all.extend(form(query));
        let mut pairs: Vec<String> = all.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect();
        pairs.sort();
        let text = format!("{}&{}&{}", method.to_uppercase(), encode(base), encode(&pairs.join("&")));
        let key = format!("{}&{}", encode(self.consumer_secret), encode(self.token_secret.unwrap_or("")));
        let k = ring::hmac::Key::new(ring::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, key.as_bytes());
        STANDARD.encode(ring::hmac::sign(&k, text.as_bytes()).as_ref())
    }
}
