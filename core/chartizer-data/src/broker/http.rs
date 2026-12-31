//! HTTP for the broker adapters, behind a trait so tests replay recorded responses (dummy values) instead of the
//! network. Secrets travel only in headers or POST bodies, never in a URL, so a URL in an error message or log is safe.

use chartizer_core::lock;
use super::BrokerError;
use crate::{net, DataError};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Req {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

impl Req {
    pub fn get(url: impl Into<String>) -> Req {
        Req { method: "GET", url: url.into(), headers: vec![], body: None }
    }
    pub fn post(url: impl Into<String>, body: Option<String>) -> Req {
        Req { method: "POST", url: url.into(), headers: vec![], body }
    }
    pub fn header(mut self, k: &str, v: impl Into<String>) -> Req {
        self.headers.push((k.to_string(), v.into()));
        self
    }
    /// A header's value (tests).
    pub fn header_value(&self, k: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resp {
    pub status: u16,
    pub body: String,
}

pub trait Transport: Send + Sync {
    /// The response, whatever its status; Err only when no response came (network, TLS).
    fn send(&self, r: &Req) -> Result<Resp, String>;
}

/// The brokers' requests, sent as every request of the core is (net.rs).
pub struct Net;

fn send(session: &str, r: &Req) -> Result<Resp, String> {
    let mut headers: Vec<(&str, &str)> = r.headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    headers.push(("User-Agent", net::APP_UA));
    let req = net::Request { method: r.method, url: &r.url, headers: &headers, body: r.body.as_ref().map(|b| b.clone().into_bytes()), timeout: 15 };
    match net::send_in(session, false, &req) {
        Ok((status, body)) => Ok(Resp { status, body: String::from_utf8_lossy(&body).into_owned() }),
        Err(DataError::Network(e, _)) => Err(e),
        Err(e) => Err(e.to_string()),
    }
}

impl Transport for Net {
    fn send(&self, r: &Req) -> Result<Resp, String> {
        send("brokers", r)
    }
}

/// True for localhost, 127.0.0.0/8 and ::1: the only hosts the gateway transport talks to.
pub fn is_loopback_url(url: &str) -> bool {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or("");
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = if let Some(h) = authority.strip_prefix('[') {
        h.split(']').next().unwrap_or("")
    } else {
        authority.rsplit_once(':').map(|(h, _)| h).unwrap_or(authority)
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>().map(|ip| ip.is_loopback()).unwrap_or(false)
}

/// HTTPS to IBKR's Client Portal Gateway running on this computer. Its certificate is self-signed, so any certificate
/// is accepted (`net::GATEWAY`), but only for loopback hosts: a request to any other host is refused before it is sent,
/// and the certificate check refuses other server names too.
pub struct LocalGateway;

impl Transport for LocalGateway {
    fn send(&self, r: &Req) -> Result<Resp, String> {
        if !is_loopback_url(&r.url) {
            return Err("the IBKR gateway must run on this computer (localhost)".into());
        }
        send(net::GATEWAY, r)
    }
}

/// The JSON body of a 2xx response. 401 is a refused sign-in (the hub then asks for a new one).
pub fn json(http: &dyn Transport, r: &Req) -> Result<Value, BrokerError> {
    let body = text(http, r)?;
    if body.trim().is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    serde_json::from_str(&body).map_err(|_| BrokerError::Bad("The broker's answer wasn't JSON".into()))
}

/// The body of a 2xx response as text.
pub fn text(http: &dyn Transport, r: &Req) -> Result<String, BrokerError> {
    let resp = http.send(r).map_err(BrokerError::Network)?;
    if let Some(why) = sign_in_refused(resp.status, &resp.body) {
        return Err(BrokerError::Auth(why));
    }
    if !(200..300).contains(&resp.status) {
        let snippet: String = resp.body.chars().take(200).collect();
        return Err(BrokerError::Http(resp.status, snippet));
    }
    Ok(resp.body)
}

/// The broker's own answer that the sign-in has ended or was refused: HTTP 401, or an OAuth 1 `oauth_problem` about the
/// token (E*TRADE: token_expired, token_rejected, token_revoked…) whatever the status. The reason is the broker's
/// problem code when it gives one (never the body itself: it could echo a token).
pub fn sign_in_refused(status: u16, body: &str) -> Option<String> {
    let problem = body.split(['&', '?', '\n', ' ', '"', ',']).find_map(|p| p.trim().strip_prefix("oauth_problem=")).map(|p| {
        p.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>()
    });
    let token_problem = problem.as_deref().is_some_and(|p| p.starts_with("token_") || p.starts_with("consumer_key_") || p == "permission_denied");
    match (status, problem) {
        (401, Some(p)) if !p.is_empty() => Some(format!("the broker ended the sign-in ({p})")),
        (401, _) => Some("the broker refused the sign-in (401)".into()),
        (_, Some(p)) if token_problem => Some(format!("the broker ended the sign-in ({p})")),
        _ => None,
    }
}

/// Replays canned responses by URL prefix, and records the requests (offline tests; dummy values only).
#[derive(Default)]
pub struct Fake {
    pub routes: std::sync::Mutex<Vec<(String, u16, String)>>,
    pub seen: std::sync::Mutex<Vec<Req>>,
}

impl Fake {
    pub fn new() -> Fake {
        Fake::default()
    }
    /// The answer to requests whose URL contains `fragment` (the first route that matches wins).
    pub fn on(self, fragment: &str, status: u16, body: &str) -> Fake {
        lock(&self.routes).push((fragment.to_string(), status, body.to_string()));
        self
    }
    pub fn requests(&self) -> Vec<Req> {
        lock(&self.seen).clone()
    }
}

impl Transport for Fake {
    fn send(&self, r: &Req) -> Result<Resp, String> {
        lock(&self.seen).push(r.clone());
        let routes = lock(&self.routes);
        routes
            .iter()
            .find(|(f, _, _)| r.url.contains(f.as_str()))
            .map(|(_, s, b)| Resp { status: *s, body: b.clone() })
            .ok_or_else(|| format!("no fake route for {}", r.url))
    }
}

/// What a sign-in's code is exchanged for.
pub struct TokenPair {
    pub refresh: String,
    pub access: String,
    pub expires_in: f64,
}

impl TokenPair {
    /// From a token answer; `secs`: how long its access token lasts when it doesn't say.
    pub(super) fn read(o: &Value, secs: f64) -> Option<TokenPair> {
        let t = |k: &str| super::str_of(&o[k]).map(String::from);
        Some(TokenPair { refresh: t("refresh_token")?, access: t("access_token")?, expires_in: super::num(&o["expires_in"]).unwrap_or(secs) })
    }
}

/// The short-lived access token kept in memory under `key`, else the one `ask` is answered with (`field`; good for
/// `secs` when the answer doesn't say). An answer with one of the statuses `ends`, or without a token, ends the
/// sign-in (`why`), as a 401 does.
pub(super) fn access(
    ctx: &super::Ctx,
    key: &str,
    field: &str,
    secs: f64,
    ends: &[u16],
    why: &str,
    ask: impl FnOnce() -> Result<Req, BrokerError>,
) -> Result<String, BrokerError> {
    if let Some(t) = ctx.tokens.get(key, ctx.now) {
        return Ok(t);
    }
    let refused = || BrokerError::Auth(why.into());
    let o = json(ctx.http.as_ref(), &ask()?).map_err(|e| match e {
        BrokerError::Http(s, _) if ends.contains(&s) => refused(),
        e => e,
    })?;
    let t = super::str_of(&o[field]).ok_or_else(refused)?;
    ctx.tokens.set_token(key, t, super::num(&o["expires_in"]).unwrap_or(secs), ctx.now);
    Ok(t.to_string())
}

/// A GET with a broker's short-lived access token (`token_send`).
pub(super) fn token_get(ctx: &super::Ctx, key: &str, token: fn(&super::Ctx) -> Result<String, BrokerError>, url: &str) -> Result<Value, BrokerError> {
    token_send(ctx, key, token, Req::get(url))
}

/// `r` with a broker's short-lived access token; a refused one is dropped and the request made once more with a fresh
/// one, so only a refused refresh token ends the sign-in.
pub(super) fn token_send(ctx: &super::Ctx, key: &str, token: fn(&super::Ctx) -> Result<String, BrokerError>, r: Req) -> Result<Value, BrokerError> {
    let r = r.header("Accept", "application/json");
    let send = || json(ctx.http.as_ref(), &r.clone().header("Authorization", format!("Bearer {}", token(ctx)?)));
    let cached = ctx.tokens.get(key, ctx.now).is_some();
    match send() {
        Err(BrokerError::Auth(_)) if cached => {
            ctx.tokens.clear_prefix(key);
            send()
        }
        r => r,
    }
}
