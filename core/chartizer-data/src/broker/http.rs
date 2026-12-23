//! HTTP for the broker adapters, behind a trait so tests replay recorded responses (dummy values) instead of the
//! network. Secrets travel only in headers or POST bodies, never in a URL, so a URL in an error message or log is safe.

use super::BrokerError;
use serde_json::Value;
#[cfg(feature = "native-http")]
use std::sync::Arc;
#[cfg(feature = "native-http")]
use std::time::Duration;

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

/// The internet, through ureq with the system's usual certificate checks (without the `native-http` feature, as in
/// the Mac and iOS slices, nothing: their shells always pass their own transport).
pub struct Net {
    #[cfg(feature = "native-http")]
    agent: ureq::Agent,
}

#[cfg(not(feature = "native-http"))]
impl Net {
    pub fn new() -> Net {
        Net {}
    }
}

#[cfg(not(feature = "native-http"))]
impl Transport for Net {
    fn send(&self, _: &Req) -> Result<Resp, String> {
        Err("no HTTP transport set".into())
    }
}

#[cfg(feature = "native-http")]

impl Net {
    pub fn new() -> Net {
        Net { agent: ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).user_agent("Chartizer").build() }
    }
    fn with_agent(agent: ureq::Agent) -> Net {
        Net { agent }
    }
}

impl Default for Net {
    fn default() -> Self {
        Net::new()
    }
}

#[cfg(feature = "native-http")]
impl Transport for Net {
    fn send(&self, r: &Req) -> Result<Resp, String> {
        let mut q = self.agent.request(r.method, &r.url);
        for (k, v) in &r.headers {
            q = q.set(k, v);
        }
        let res = match &r.body {
            Some(b) => q.send_string(b),
            None => q.call(),
        };
        match res {
            Ok(resp) => {
                let status = resp.status();
                Ok(Resp { status, body: resp.into_string().map_err(|e| e.to_string())? })
            }
            Err(ureq::Error::Status(code, resp)) => Ok(Resp { status: code, body: resp.into_string().unwrap_or_default() }),
            Err(ureq::Error::Transport(t)) => Err(t.kind().to_string()),
        }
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
/// is accepted, but only for loopback hosts: a request to any other host is refused before it is sent, and the TLS
/// verifier refuses other server names too.
pub struct LocalGateway {
    inner: Net,
}

impl LocalGateway {
    #[cfg(feature = "native-http")]
    pub fn new() -> LocalGateway {
        #[allow(deprecated)] // ring has no post-quantum key exchange; fine for market data and a local gateway.
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .expect("TLS versions")
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(LoopbackOnly(provider)))
            .with_no_client_auth();
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).user_agent("Chartizer").tls_config(Arc::new(cfg)).build();
        LocalGateway { inner: Net::with_agent(agent) }
    }
    /// Without `native-http` the shell's transport sends (and checks) everything.
    #[cfg(not(feature = "native-http"))]
    pub fn new() -> LocalGateway {
        LocalGateway { inner: Net::new() }
    }
}

impl Default for LocalGateway {
    fn default() -> Self {
        LocalGateway::new()
    }
}

impl Transport for LocalGateway {
    fn send(&self, r: &Req) -> Result<Resp, String> {
        if !is_loopback_url(&r.url) {
            return Err("the IBKR gateway must run on this computer (localhost)".into());
        }
        self.inner.send(r)
    }
}

#[derive(Debug)]
#[cfg(feature = "native-http")]
struct LoopbackOnly(Arc<rustls::crypto::CryptoProvider>);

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
        self.routes.lock().unwrap().push((fragment.to_string(), status, body.to_string()));
        self
    }
    pub fn requests(&self) -> Vec<Req> {
        self.seen.lock().unwrap().clone()
    }
}

impl Transport for Fake {
    fn send(&self, r: &Req) -> Result<Resp, String> {
        self.seen.lock().unwrap().push(r.clone());
        let routes = self.routes.lock().unwrap();
        routes
            .iter()
            .find(|(f, _, _)| r.url.contains(f.as_str()))
            .map(|(_, s, b)| Resp { status: *s, body: b.clone() })
            .ok_or_else(|| format!("no fake route for {}", r.url))
    }
}

/// A GET with a broker's short-lived access token; a refused one is dropped and the request made once more with a fresh
/// one, so only a refused refresh token ends the sign-in.
pub(super) fn token_get(ctx: &super::Ctx, key: &str, token: fn(&super::Ctx) -> Result<String, BrokerError>, url: &str) -> Result<Value, BrokerError> {
    let send = || json(ctx.http.as_ref(), &Req::get(url.to_string()).header("Authorization", format!("Bearer {}", token(ctx)?)).header("Accept", "application/json"));
    let cached = ctx.tokens.get(key, ctx.now).is_some();
    match send() {
        Err(BrokerError::Auth(_)) if cached => {
            ctx.tokens.clear_prefix(key);
            send()
        }
        r => r,
    }
}
