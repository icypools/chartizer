//! Brokerage accounts as market-data sources, for every app.
//!
//! Read-only market data: quotes, chart history, option chains and symbol search. No order, trade, account, balance,
//! position or transfer endpoint is called or even written down in this module (`tests/broker.rs` checks the source;
//! the one documented exception is IBKR's account list, which its gateway requires before market-data snapshots).
//!
//! Secrets: the core never persists a key or token. The shell loads each broker's credential (an opaque JSON string)
//! from the OS's secure store at start and hands it over (`set_credential`); a connect or sign-in returns the new
//! credential for the shell to store. Short-lived access tokens and pending sign-ins live in memory only.
//!
//! Routing: for each capability, the first connected, switched-on broker (in the person's order) that has it and
//! carries the symbol serves it; when none does, or a request fails, the free feeds do (Yahoo, Coinbase).
//!
//! On / off: a broker is on only while it is connected (a usable credential, no sign-in needed) and the person hasn't
//! switched it off (`is_on`). Every broker ships off, as none is connected; connecting or finishing a sign-in switches
//! it on (`switch_on`), and one that isn't connected can't be switched on (`set_enabled`). prefs.json keeps only the
//! brokers switched off ("data.sources.off", as earlier versions did), so a file from an earlier version needs no
//! change: a broker it left on but that isn't connected is off. Reset to defaults switches every broker off.
//! A broker that isn't connected makes no request at all: routing, the source label, the Settings list and the test
//! call all check the connection first (tests/broker.rs `unconnected_brokers_make_no_requests`).
//!
//! Sign-ins that end (reconnect.rs): never connected, connected, or connected before and ended ("needs reconnect").
//! The end is known from the broker's own answer (a refused token: 401, oauth_problem=token_expired…; a refused refresh
//! token; the IBKR gateway's `authenticated: false`), never from a clock; it is kept in the credential ("signInEnded",
//! in the secure store with the rest), so a restart knows it without asking the broker. While a sign-in has ended the
//! broker is off and makes no request (Yahoo serves, the label says so); the app shows one "Reconnect <broker>" prompt
//! per end (dismissed: "reconnectDismissed", until the next end); reconnecting switches it back on. While the app
//! runs, `tick` keeps sign-ins alive where the broker allows it (E*TRADE's renewal, IBKR's tickle).

pub mod alpaca;
pub mod etrade;
pub mod http;
pub mod ibkr;
pub mod moomoo;
pub mod oauth;
pub mod public;
pub mod reconnect;
pub mod schwab;
pub mod tastytrade;
pub mod tradestation;
pub mod tradier;
pub mod webull;

use crate::Quote;
use chartizer_core::futures::Now;
use chartizer_core::instrument::{
    AlpacaTranslator, AssetClass, ETradeTranslator, Instrument, SchwabTranslator, SymbolTranslator, TastytradeTranslator,
    TradierTranslator, HOME_VENUES,
};
use chartizer_core::option_chain::OptionChain;
use chartizer_core::search::SearchHit;
use chartizer_core::{Bar, Interval};
use http::Transport;
pub use reconnect::{begin_reconnect, disconnected_warning, dismiss_prompt, reconnect_prompt, sign_in_state, tick, SignIn};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

// MARK: - Brokers

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BrokerId {
    Etrade,
    Tastytrade,
    Schwab,
    Tradier,
    Alpaca,
    Ibkr,
    Public,
    Webull,
    Tradestation,
    Moomoo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Capability {
    Quotes,
    Bars,
    Options,
    Search,
}

impl Capability {
    pub fn id(self) -> &'static str {
        match self {
            Capability::Quotes => "quotes",
            Capability::Bars => "bars",
            Capability::Options => "options",
            Capability::Search => "search",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Capability::Quotes => "quotes",
            Capability::Bars => "chart history",
            Capability::Options => "option chains",
            Capability::Search => "symbol search",
        }
    }
}

/// How a broker connects: pasted keys, an OAuth 1 sign-in with a pasted code, an OAuth 2 sign-in with the pasted
/// redirect address, or a gateway on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Key,
    OAuth1,
    OAuth2,
    Gateway,
}

impl Flow {
    /// A sign-in on the broker's page, finished with what the page gives back.
    pub fn in_browser(self) -> bool {
        matches!(self, Flow::OAuth1 | Flow::OAuth2)
    }
}

/// One input of a broker's setup form. `kind`: "text", "secret" (masked) or "toggle".
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: &'static str,
    pub placeholder: &'static str,
}

impl Field {
    /// Connect needs it filled in: a switch, a field with a default and the optional account ID don't have to be.
    pub fn required(&self) -> bool {
        self.kind != "toggle" && self.placeholder.is_empty() && self.key != "accountId"
    }
}

const fn field(key: &'static str, label: &'static str, kind: &'static str, placeholder: &'static str) -> Field {
    Field { key, label, kind, placeholder }
}

/// The shipped order (Defaults.dataSources).
pub const DEFAULT_ORDER: [BrokerId; 10] = [
    BrokerId::Ibkr,
    BrokerId::Schwab,
    BrokerId::Etrade,
    BrokerId::Tastytrade,
    BrokerId::Tradier,
    BrokerId::Alpaca,
    BrokerId::Public,
    BrokerId::Webull,
    BrokerId::Tradestation,
    BrokerId::Moomoo,
];

pub const ISSUES_URL: &str = "https://github.com/icypools/chartizer/issues";

impl BrokerId {
    pub const ALL: [BrokerId; 10] = [
        BrokerId::Etrade,
        BrokerId::Tastytrade,
        BrokerId::Schwab,
        BrokerId::Tradier,
        BrokerId::Alpaca,
        BrokerId::Ibkr,
        BrokerId::Public,
        BrokerId::Webull,
        BrokerId::Tradestation,
        BrokerId::Moomoo,
    ];

    pub fn id(self) -> &'static str {
        match self {
            BrokerId::Etrade => "etrade",
            BrokerId::Tastytrade => "tastytrade",
            BrokerId::Schwab => "schwab",
            BrokerId::Tradier => "tradier",
            BrokerId::Alpaca => "alpaca",
            BrokerId::Ibkr => "ibkr",
            BrokerId::Public => "public",
            BrokerId::Webull => "webull",
            BrokerId::Tradestation => "tradestation",
            BrokerId::Moomoo => "moomoo",
        }
    }

    pub fn from_id(s: &str) -> Option<BrokerId> {
        BrokerId::ALL.into_iter().find(|b| b.id() == s.trim().to_lowercase())
    }

    pub fn title(self) -> &'static str {
        match self {
            BrokerId::Etrade => "E*TRADE",
            BrokerId::Tastytrade => "tastytrade",
            BrokerId::Schwab => "Schwab",
            BrokerId::Tradier => "Tradier",
            BrokerId::Alpaca => "Alpaca",
            BrokerId::Ibkr => "Interactive Brokers",
            BrokerId::Public => "Public",
            BrokerId::Webull => "Webull",
            BrokerId::Tradestation => "TradeStation",
            BrokerId::Moomoo => "moomoo",
        }
    }

    /// What this broker's market-data API offers.
    pub fn capabilities(self) -> &'static [Capability] {
        use Capability::*;
        match self {
            // No candle history: charts come from Yahoo.
            BrokerId::Etrade => &[Quotes, Options, Search],
            BrokerId::Tastytrade | BrokerId::Schwab | BrokerId::Tradier => &[Quotes, Bars, Options, Search],
            BrokerId::Alpaca | BrokerId::Ibkr | BrokerId::Webull | BrokerId::Tradestation | BrokerId::Moomoo => &[Quotes, Bars],
            // History by period only, not by bar size: charts come from Yahoo.
            BrokerId::Public => &[Quotes, Options],
        }
    }

    pub fn has(self, c: Capability) -> bool {
        self.capabilities().contains(&c)
    }

    /// IBKR's gateway and moomoo's OpenD are programs that run on a computer: not on a phone.
    pub fn desktop_only(self) -> Option<&'static str> {
        match self {
            BrokerId::Ibkr => Some("Desktop only: IBKR's Client Portal Gateway is a Java program that runs on a computer, not on a phone."),
            BrokerId::Moomoo => Some("Desktop only: moomoo's OpenD is a program that runs on a computer, not on a phone."),
            _ => None,
        }
    }

    pub fn flow(self) -> Flow {
        match self {
            BrokerId::Etrade => Flow::OAuth1,
            BrokerId::Schwab | BrokerId::Tradestation => Flow::OAuth2,
            BrokerId::Ibkr => Flow::Gateway,
            _ => Flow::Key,
        }
    }

    /// The setup form's inputs.
    pub fn fields(self) -> Vec<Field> {
        match self {
            BrokerId::Etrade => vec![
                field("consumerKey", "Consumer Key", "text", ""),
                field("consumerSecret", "Consumer Secret", "secret", ""),
                field("sandbox", "Sandbox Keys (Test Data)", "toggle", ""),
            ],
            BrokerId::Schwab => vec![field("appKey", "App Key", "text", ""), field("appSecret", "App Secret", "secret", "")],
            BrokerId::Tastytrade => vec![
                field("clientSecret", "OAuth Client Secret", "secret", ""),
                field("refreshToken", "Refresh Token (from Create Grant)", "secret", ""),
            ],
            BrokerId::Tradier => vec![field("token", "API Access Token", "secret", "")],
            BrokerId::Alpaca => vec![
                field("keyID", "API key ID", "text", ""),
                field("secret", "Secret Key", "secret", ""),
                field("feed", "Paid Plan with Full Market Data (SIP)", "toggle", ""),
            ],
            BrokerId::Ibkr => vec![field("gateway", "Gateway Address", "text", ibkr::DEFAULT_GATEWAY)],
            BrokerId::Public => vec![field("secret", "Secret Key", "secret", ""), field("accountId", "Account ID (Optional)", "text", "")],
            BrokerId::Webull => vec![field("appKey", "App Key", "text", ""), field("appSecret", "App Secret", "secret", "")],
            BrokerId::Tradestation => vec![field("appKey", "API Key", "text", ""), field("appSecret", "API Secret", "secret", "")],
            BrokerId::Moomoo => vec![field("gateway", "OpenD Address", "text", moomoo::DEFAULT_GATEWAY)],
        }
    }

    /// The button that starts a connection, and (sign-in flows) the box for what the broker's page gives back.
    pub fn connect_label(self) -> &'static str {
        match self {
            BrokerId::Etrade => "Sign In at E*TRADE…",
            BrokerId::Schwab => "Sign In at Schwab…",
            BrokerId::Tradestation => "Sign In at TradeStation…",
            _ => "Connect",
        }
    }
    pub fn code_label(self) -> Option<&'static str> {
        match self {
            BrokerId::Etrade => Some("Code from E*TRADE"),
            BrokerId::Schwab => Some("Address the browser ended on (https://127.0.0.1/?code=…)"),
            BrokerId::Tradestation => Some("Address the browser ended on (http://localhost:3000/?code=…)"),
            _ => None,
        }
    }

    /// What the sign-in waits for, once the broker's page is open.
    pub fn sign_in_prompt(self) -> &'static str {
        match self {
            BrokerId::Etrade => "Sign in on E*TRADE's page in your browser, accept, and paste the code it shows.",
            BrokerId::Tradestation => "Approve on TradeStation's page in your browser, then paste the address the browser ends on (it fails to load; that's expected).",
            BrokerId::Schwab => "Approve on Schwab's page in your browser, then paste the address the browser ends on (it fails to load; that's expected).",
            _ => "",
        }
    }

    /// What Settings says once it is connected.
    pub fn connected_message(self) -> &'static str {
        match self {
            BrokerId::Etrade => "Connected. E*TRADE ends sign-ins at midnight Eastern; Chartizer asks you to reconnect when it has.",
            BrokerId::Schwab => "Connected for about 7 days; Chartizer asks you to reconnect when Schwab ends the sign-in.",
            BrokerId::Tradestation => "Connected. Chartizer asks you to reconnect if TradeStation ends the sign-in.",
            BrokerId::Ibkr => "Connected to the gateway. Keep it running while you use Chartizer.",
            BrokerId::Moomoo => "Connected to OpenD. Keep it running while you use Chartizer.",
            BrokerId::Tradier | BrokerId::Alpaca => "Saved.",
            _ => "Connected.",
        }
    }

    /// Settings' texts that name the broker: its switch, help, setup and Disconnect.
    pub fn texts(self) -> Value {
        let t = self.title();
        json!({
            "use": format!("Use {t}"), "connectFirst": format!("Connect {t} to switch it on"),
            "helpTip": format!("How to get {t} API access"), "helpLabel": format!("{t} setup help"), "helpTitle": format!("Connect {t}"),
            "devPage": format!("Open {t}'s Developer Page"), "setUp": format!("Set up {t}"), "hideSetUp": format!("Hide {t} setup"),
            "disconnect": format!("Disconnect {t}"), "reconnect": format!("Reconnect {t}"),
            "prompt": self.sign_in_prompt(), "connected": self.connected_message(),
            "serves": format!("Serves: {}", self.capabilities().iter().map(|c| c.title()).collect::<Vec<_>>().join(", ")),
        })
    }

    /// One line for Settings: what the person needs and what they get.
    pub fn blurb(self) -> &'static str {
        match self {
            BrokerId::Etrade => "Real-time quotes and option chains with greeks (accept E*TRADE's real-time market data agreement; otherwise quotes are delayed). No chart history: charts stay on Yahoo. E*TRADE ends sign-ins at midnight Eastern: Chartizer then asks you to reconnect.",
            BrokerId::Tastytrade => "Quotes, chart history, options, futures. Needs a funded account and a personal OAuth client (read scope).",
            BrokerId::Schwab => "Real-time quotes, long chart history, options. Schwab ends the sign-in about every 7 days: Chartizer then asks you to reconnect.",
            BrokerId::Tradier => "Real-time quotes, chart history and options with a Tradier brokerage account's API token.",
            BrokerId::Alpaca => "Free account: IEX real-time quotes (about 2–3 % of volume) and history; full market data is a paid plan.",
            BrokerId::Ibkr => "Quotes and chart history through IBKR's Client Portal Gateway, running on this computer (IBKR Pro, with your market-data subscriptions).",
            BrokerId::Public => "Real-time quotes and option chains with greeks, with a Public brokerage account's secret key. No chart history: charts stay on Yahoo.",
            BrokerId::Webull => "Real-time quotes and chart history for US stocks and ETFs, with a Webull OpenAPI key and Webull's OpenAPI market-data subscription.",
            BrokerId::Tradestation => "Real-time quotes and long chart history at any bar size. Needs an API key from TradeStation; the sign-in normally lasts until you revoke it.",
            BrokerId::Moomoo => "Quotes and chart history through moomoo's OpenD program, running on this computer and signed in with your moomoo login.",
        }
    }

    /// How to get access, step by step.
    pub fn setup_steps(self) -> &'static [&'static str] {
        match self {
            BrokerId::Etrade => &[
                "Sign in at E*TRADE's developer site and request a consumer key and secret (a sandbox key comes first; ask for a production key to see real data).",
                "On etrade.com, accept the real-time market data agreement (otherwise quotes are delayed).",
                "Paste the key and secret here (tick Sandbox for sandbox keys), click Sign in, approve on E*TRADE's page and paste the code it shows.",
                "E*TRADE ends the sign-in at midnight Eastern (Chartizer keeps it alive until then). When it has, Chartizer offers Reconnect E*TRADE: one click opens E*TRADE's page, and you paste the code it shows (E*TRADE gives no way to hand it back by itself). Yahoo fills in meanwhile.",
            ],
            BrokerId::Tastytrade => &[
                "On my.tastytrade.com, open your profile's API page and turn on API access (needs a funded account).",
                "Create an OAuth application for personal use with the read scope, and copy its client secret.",
                "Click Create Grant to get a refresh token.",
                "Paste the client secret and the refresh token here and click Connect. It stays connected until you revoke the grant.",
            ],
            BrokerId::Schwab => &[
                "Register at Schwab's developer portal with your Schwab login and create an app with the Market Data product; set its callback URL to https://127.0.0.1.",
                "Wait until the app's status is Ready For Use (Schwab reviews it, usually within a few days).",
                "Paste the app key and secret here, click Sign in, approve in Schwab's page, then copy the address the browser ends on (it fails to load; that's expected) and paste it.",
                "Schwab's sign-in lasts about a week and can't be extended. When it ends, Chartizer offers Reconnect Schwab: one click opens Schwab's page, and you paste the address it ends on. Yahoo fills in meanwhile.",
            ],
            BrokerId::Tradier => &[
                "Open a Tradier brokerage account (the free sandbox has delayed data only).",
                "In Tradier's dashboard, open Settings → API Access and copy the account's access token.",
                "Paste it here and click Connect. The token doesn't expire until you regenerate it.",
            ],
            BrokerId::Alpaca => &[
                "Sign up at Alpaca (a free paper-trading account is enough for market data).",
                "In the dashboard, generate API keys and copy the key ID and the secret (shown once).",
                "Paste both here. Tick Paid plan only with Alpaca's paid market-data plan (full SIP feed); the free plan is IEX.",
            ],
            BrokerId::Ibkr => &[
                "Have an IBKR Pro account with the market-data subscriptions you want (data follows your IBKR subscriptions).",
                "Download IBKR's Client Portal Gateway (needs Java), unzip it and start it: bin/run.sh root/conf.yaml (Windows: bin\\run.bat root\\conf.yaml).",
                "Open https://localhost:5000 in your browser, accept the certificate warning, and sign in with your IBKR login (and two-factor).",
                "Click Connect here. Chartizer keeps the gateway's session alive; if it signs out (IBKR's nightly reset or a sign-in elsewhere), Chartizer offers Reconnect, opens the gateway's page, and switches IBKR back on by itself once you have signed in there.",
            ],
            BrokerId::Public => &[
                "Sign in at public.com and open Settings → Security → API.",
                "Generate a secret key and copy it (it is shown once; you can revoke it there at any time).",
                "Paste it here and click Connect. Chartizer reads your account's ID from Public once, because Public's quote addresses need it; type the ID in the second box to skip that.",
            ],
            BrokerId::Webull => &[
                "Sign in at webull.com with an open brokerage account, click your avatar, open Developer Console → API Keys and apply for the API service (Webull reviews it in a day or two).",
                "Register an API application with the Market Data permission, click Generate Key and copy the app key and app secret (shown once).",
                "Subscribe to market data for OpenAPI use (Nasdaq Basic or TotalView): the app's or desktop's subscription doesn't cover it.",
                "Paste both here and click Connect. If the key has two-step verification on (Webull's default), approve it within 5 minutes in the Webull app: Menu → Messages → OpenAPI Notifications. Then click Test.",
            ],
            BrokerId::Tradestation => &[
                "Ask TradeStation's Client Experience team for an API key (the API page explains how); you get a key and a secret.",
                "Paste both here and click Sign in. Approve on TradeStation's page; only market data is asked for.",
                "The browser ends on http://localhost:3000/?code=… and fails to load; that's expected. Copy that address and paste it here.",
                "The sign-in normally lasts until you revoke it. If TradeStation ends it, Chartizer offers Reconnect TradeStation. Yahoo fills in meanwhile.",
            ],
            BrokerId::Moomoo => &[
                "Download moomoo's OpenD from moomoo's OpenAPI page and start it on this computer.",
                "Sign in to OpenD with your moomoo login (the first time it asks you to accept the API agreement).",
                "Leave its API address at 127.0.0.1 and port 11111 (the default) and click Connect here. Keep OpenD running while you use Chartizer.",
            ],
        }
    }

    /// Where to start (opened in the browser).
    pub fn setup_url(self) -> &'static str {
        match self {
            BrokerId::Etrade => "https://developer.etrade.com/getting-started",
            BrokerId::Tastytrade => "https://developer.tastytrade.com",
            BrokerId::Schwab => "https://developer.schwab.com",
            BrokerId::Tradier => "https://dash.tradier.com/settings/api",
            BrokerId::Alpaca => "https://app.alpaca.markets",
            BrokerId::Ibkr => "https://www.interactivebrokers.com/campus/ibkr-api-page/cpapi-v1/",
            BrokerId::Public => "https://public.com/api/docs/quickstart",
            BrokerId::Webull => "https://developer.webull.com/apis/docs/getting-started",
            BrokerId::Tradestation => "https://api.tradestation.com/docs/",
            BrokerId::Moomoo => "https://www.moomoo.com/download/OpenAPI",
        }
    }

    /// Whether the adapter has run against a live account (the owner's E*TRADE, 2026-12); the others only against
    /// the documented API and recorded responses, which Settings says on their rows.
    pub fn tested_live(self) -> bool {
        self == BrokerId::Etrade
    }

    /// The keys a credential must hold for this broker to serve data.
    fn required(self) -> &'static [&'static str] {
        match self {
            BrokerId::Etrade => &["consumerKey", "consumerSecret", "token"],
            BrokerId::Schwab => &["appKey", "appSecret", "refreshToken"],
            BrokerId::Tastytrade => &["clientSecret", "refreshToken"],
            BrokerId::Tradier => &["token"],
            BrokerId::Alpaca => &["keyID", "secret"],
            BrokerId::Ibkr | BrokerId::Moomoo => &["gateway"],
            BrokerId::Public => &["secret"],
            BrokerId::Webull => &["appKey", "appSecret"],
            BrokerId::Tradestation => &["appKey", "appSecret", "refreshToken"],
        }
    }

    /// US stocks and ETFs only, under the symbol as listed (no translator of its own).
    fn us_stocks_only(self) -> bool {
        matches!(self, BrokerId::Public | BrokerId::Webull | BrokerId::Tradestation | BrokerId::Moomoo)
    }
}

/// The broker's symbol for a Chartizer symbol, or None when it doesn't carry it.
pub fn broker_symbol(s: &str, b: BrokerId, now: Now) -> Option<String> {
    let i = Instrument::parse(s, now)?;
    match b {
        // IBKR: the adapter looks up the conid itself; US stocks, ETFs and indices only.
        BrokerId::Ibkr => (matches!(i.asset_class, AssetClass::Equity | AssetClass::Index)
            && HOME_VENUES.contains(&i.venue.as_deref().unwrap_or("US")))
        .then(|| s.to_string()),
        b if b.us_stocks_only() => (i.asset_class == AssetClass::Equity
            && HOME_VENUES.contains(&i.venue.as_deref().unwrap_or("US"))
            && i.root.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .then(|| i.root.clone()),
        _ => translator(b).and_then(|t| t.symbol(&i, now)),
    }
}

fn translator(b: BrokerId) -> Option<Box<dyn SymbolTranslator>> {
    Some(match b {
        BrokerId::Etrade => Box::new(ETradeTranslator),
        BrokerId::Tastytrade => Box::new(TastytradeTranslator),
        BrokerId::Schwab => Box::new(SchwabTranslator),
        BrokerId::Tradier => Box::new(TradierTranslator),
        BrokerId::Alpaca => Box::new(AlpacaTranslator),
        BrokerId::Ibkr | BrokerId::Public | BrokerId::Webull | BrokerId::Tradestation | BrokerId::Moomoo => return None,
    })
}

/// A broker's symbol back to Chartizer's (search hits).
pub fn chart_symbol(s: &str, b: BrokerId, now: Now) -> String {
    translator(b).and_then(|t| t.instrument(s, now)).map(|i| i.symbol()).unwrap_or_else(|| s.to_string())
}

// MARK: - Credentials, status, errors

/// Everything a broker needs to sign requests: free-form string values (consumer key and secret, OAuth tokens, an API
/// token…). Stored by the shell as one secure-store item per broker, as the JSON this serializes to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Creds(pub BTreeMap<String, String>);

impl Creds {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.0.get(k).map(String::as_str).filter(|v| !v.is_empty())
    }
    pub fn set(&mut self, k: &str, v: impl Into<String>) {
        let v = v.into();
        if v.is_empty() {
            self.0.remove(k);
        } else {
            self.0.insert(k.to_string(), v);
        }
    }
    pub fn with(mut self, k: &str, v: impl Into<String>) -> Creds {
        self.set(k, v);
        self
    }
    pub fn parse(s: &str) -> Creds {
        // {"values": {…}}: how the Mac and iPhone saved it before 2026-12-22.
        let v = serde_json::from_str::<Value>(s).unwrap_or_default();
        let m = v["values"].as_object().or(v.as_object()).cloned().unwrap_or_default();
        Creds(m.into_iter().filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string()))).collect())
    }
    pub fn to_json_string(&self) -> String {
        serde_json::to_string(&self.0).unwrap_or_default()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// The value with surrounding white space removed (pasted keys).
    fn trimmed(values: &Map<String, Value>, k: &str) -> String {
        values.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    NotSetUp,
    Connected { until: Option<f64> },
    NeedsSignIn(String),
    Failed(String),
}

impl Status {
    pub fn state(&self) -> &'static str {
        match self {
            Status::NotSetUp => "notSetUp",
            Status::Connected { .. } => "connected",
            Status::NeedsSignIn(_) => "needsSignIn",
            Status::Failed(_) => "failed",
        }
    }
    pub fn is_connected(&self) -> bool {
        matches!(self, Status::Connected { .. })
    }
    /// "Connected for 6 more days", "Sign in again: …" (relative, so no time zone is needed).
    pub fn label(&self, now: f64) -> String {
        match self {
            Status::NotSetUp => "Not connected".into(),
            Status::Connected { until: None } => "Connected".into(),
            // A broker's estimate that has passed (Schwab's 7 days): still connected until the broker says otherwise.
            Status::Connected { until: Some(u) } if *u <= now => "Connected".into(),
            Status::Connected { until: Some(u) } => {
                let left = u - now;
                if left >= 2.0 * 86400.0 {
                    format!("Connected for {} more days", (left / 86400.0).floor() as i64)
                } else if left >= 2.0 * 3600.0 {
                    format!("Connected for {} more hours", (left / 3600.0).floor() as i64)
                } else {
                    format!("Connected for {} more minutes", (left / 60.0).ceil().max(1.0) as i64)
                }
            }
            Status::NeedsSignIn(why) => format!("Sign in again: {why}"),
            Status::Failed(why) => format!("Error: {why}"),
        }
    }
    pub fn to_json(&self, now: f64) -> Value {
        let until = match self {
            Status::Connected { until } => *until,
            _ => None,
        };
        let tone = match self {
            Status::NotSetUp => "plain",
            Status::Connected { .. } => "good",
            _ => "bad",
        };
        json!({"state": self.state(), "label": self.label(now), "until": until, "connected": self.is_connected(), "tone": tone})
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrokerError {
    Unsupported,
    NotConnected,
    Auth(String),
    Http(u16, String),
    Bad(String),
    Network(String),
}

impl std::fmt::Display for BrokerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BrokerError::Unsupported => write!(f, "Not offered by this broker"),
            BrokerError::NotConnected => write!(f, "Not connected"),
            BrokerError::Auth(s) | BrokerError::Bad(s) => write!(f, "{s}"),
            BrokerError::Http(c, s) => {
                if s.is_empty() {
                    write!(f, "HTTP {c}")
                } else {
                    write!(f, "HTTP {c}: {s}")
                }
            }
            BrokerError::Network(s) => write!(f, "network: {s}"),
        }
    }
}

impl std::error::Error for BrokerError {}

// MARK: - Per-call context

/// Short-lived access tokens and other per-session values (E*TRADE's last use, IBKR conids), in memory only.
#[derive(Default)]
pub struct Tokens {
    m: Mutex<HashMap<String, (String, f64)>>,
}

impl Tokens {
    /// A value that hasn't expired.
    pub fn get(&self, key: &str, now: f64) -> Option<String> {
        self.m.lock().ok()?.get(key).filter(|(_, until)| *until > now).map(|(v, _)| v.clone())
    }
    /// A value good for `ttl` seconds (an access token: a minute less than it says, at least 30 s).
    pub fn set(&self, key: &str, v: &str, ttl: f64, now: f64) {
        if let Ok(mut m) = self.m.lock() {
            m.insert(key.to_string(), (v.to_string(), now + ttl));
        }
    }
    pub fn set_token(&self, key: &str, v: &str, expires_in: f64, now: f64) {
        self.set(key, v, (expires_in - 60.0).max(30.0), now);
    }
    pub fn clear_prefix(&self, prefix: &str) {
        if let Ok(mut m) = self.m.lock() {
            m.retain(|k, _| !k.starts_with(prefix));
        }
    }
}

/// What an adapter call needs: the network, the broker's credential, the in-memory tokens and the time.
#[derive(Clone)]
pub struct Ctx {
    pub http: Arc<dyn Transport>,
    pub creds: Creds,
    pub tokens: Arc<Tokens>,
    pub now: f64,
}

impl Ctx {
    pub fn new(http: Arc<dyn Transport>, creds: Creds, now: f64) -> Ctx {
        Ctx { http, creds, tokens: Arc::new(Tokens::default()), now }
    }
    fn need(&self, k: &str) -> Result<&str, BrokerError> {
        self.creds.get(k).ok_or(BrokerError::NotConnected)
    }
}

// MARK: - Parsing helpers

/// A number or numeric string.
pub fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// An array of objects, or one object where an array is expected (several brokers do that for one result).
pub fn list(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().filter(|x| x.is_object()).collect(),
        Value::Object(_) => vec![v],
        _ => vec![],
    }
}

/// A time a broker gives, as seconds since 1970: seconds or milliseconds (a number or a numeric string), or an
/// RFC 3339 / ISO 8601 text ("2026-12-11T20:59:59.123Z").
pub fn time_of(v: &Value) -> Option<f64> {
    let t = num(v).or_else(|| v.as_str().and_then(|s| chrono::DateTime::parse_from_rfc3339(s.trim()).ok()).map(|d| d.timestamp_millis() as f64 / 1000.0))?;
    if !t.is_finite() || t <= 0.0 {
        return None;
    }
    Some(if t > 1e11 { t / 1000.0 } else { t })
}

pub fn str_of(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

/// 00:00 New York of the day a time falls on there (where the chart keeps a daily bar).
pub fn ny_day_start(t: f64) -> Option<f64> {
    use chrono::TimeZone;
    let d = chrono_tz::America::New_York.timestamp_opt(t as i64, 0).single()?.date_naive();
    chrono_tz::America::New_York.from_local_datetime(&d.and_hms_opt(0, 0, 0)?).earliest().map(|x| x.timestamp() as f64)
}

/// The largest supported bar size that divides the timeframe's minutes (Interval.base(from:)).
pub fn base_minutes(interval: Interval, supported: &[i64]) -> i64 {
    match interval.minutes() {
        Some(m) => supported.iter().copied().filter(|s| m % s == 0).max().unwrap_or(1),
        None => supported.iter().copied().max().unwrap_or(1),
    }
}

/// The listed expiry nearest the one asked for; without one, the first one ahead (else the first listed), as the Mac's
/// adapters pick it (the Mac is the reference on every platform).
pub fn pick_expiry(expiries: &[f64], expiry: Option<f64>, now: f64) -> Option<f64> {
    let first = expiries.iter().copied().find(|e| *e > now).or(expiries.first().copied())?;
    match expiry {
        Some(x) => expiries.iter().copied().reduce(|a, b| if (b - x).abs() < (a - x).abs() { b } else { a }),
        None => Some(first),
    }
}

fn sort_contracts(v: &mut [chartizer_core::option_chain::OptionContract]) {
    v.sort_by(|a, b| a.strike.total_cmp(&b.strike));
}

/// A chain in the shape every adapter returns (US equity options: Black-Scholes-Merton, 100 shares).
#[allow(clippy::too_many_arguments)]
pub fn chain(
    chart_symbol: &str,
    underlying: f64,
    expiries: Vec<f64>,
    expiry: f64,
    mut calls: Vec<chartizer_core::option_chain::OptionContract>,
    mut puts: Vec<chartizer_core::option_chain::OptionContract>,
    source: &str,
    rate: f64,
    now: f64,
) -> OptionChain {
    sort_contracts(&mut calls);
    sort_contracts(&mut puts);
    OptionChain {
        symbol: chart_symbol.to_string(),
        underlying,
        expiries,
        expiry,
        calls,
        puts,
        source: source.to_string(),
        as_of: now,
        rate,
        yield_: 0.0,
        model: chartizer_core::options::OptionModel::Bsm,
        multiplier: 100.0,
        currency: "USD".into(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn contract(
    id: String,
    right: chartizer_core::options::OptionRight,
    strike: f64,
    expiry: f64,
    bid: Option<f64>,
    ask: Option<f64>,
    last: Option<f64>,
    change: Option<f64>,
    volume: Option<f64>,
    open_interest: Option<f64>,
    source_iv: Option<f64>,
) -> chartizer_core::option_chain::OptionContract {
    chartizer_core::option_chain::OptionContract {
        id,
        right,
        strike,
        expiry,
        bid,
        ask,
        last,
        change,
        volume: volume.map(|v| v as i64),
        open_interest: open_interest.map(|v| v as i64),
        source_iv,
        iv: None,
        greeks: None,
        theo: None,
    }
}

// MARK: - Dispatch

/// Quotes by broker symbol (upper-cased keys).
pub fn quotes(b: BrokerId, ctx: &Ctx, syms: &[String]) -> Result<HashMap<String, Quote>, BrokerError> {
    match b {
        BrokerId::Etrade => etrade::quotes(ctx, syms),
        BrokerId::Tastytrade => tastytrade::quotes(ctx, syms),
        BrokerId::Schwab => schwab::quotes(ctx, syms),
        BrokerId::Tradier => tradier::quotes(ctx, syms),
        BrokerId::Alpaca => alpaca::quotes(ctx, syms),
        BrokerId::Ibkr => ibkr::quotes(ctx, syms),
        BrokerId::Public => public::quotes(ctx, syms),
        BrokerId::Webull => webull::quotes(ctx, syms),
        BrokerId::Tradestation => tradestation::quotes(ctx, syms),
        BrokerId::Moomoo => moomoo::quotes(ctx, syms),
    }
}

/// Bars for a broker symbol, at the broker's nearest bar size (the caller resamples).
pub fn bars(b: BrokerId, ctx: &Ctx, sym: &str, interval: Interval) -> Result<Vec<Bar>, BrokerError> {
    match b {
        BrokerId::Tastytrade => tastytrade::bars(ctx, sym, interval),
        BrokerId::Schwab => schwab::bars(ctx, sym, interval),
        BrokerId::Tradier => tradier::bars(ctx, sym, interval),
        BrokerId::Alpaca => alpaca::bars(ctx, sym, interval),
        BrokerId::Ibkr => ibkr::bars(ctx, sym, interval),
        BrokerId::Webull => webull::bars(ctx, sym, interval),
        BrokerId::Tradestation => tradestation::bars(ctx, sym, interval),
        BrokerId::Moomoo => moomoo::bars(ctx, sym, interval),
        BrokerId::Etrade | BrokerId::Public => Err(BrokerError::Unsupported),
    }
}

/// Bars for the chart, as the Mac's adapters return them: resampled to the timeframe unless the broker's bar size is
/// already it (each adapter's own test, kept as the Mac had it).
pub fn chart_bars(b: BrokerId, ctx: &Ctx, sym: &str, interval: Interval) -> Result<Vec<Bar>, BrokerError> {
    let bars = bars(b, ctx, sym, interval)?;
    Ok(as_chart_bars(b, bars, interval))
}

/// A broker's bars resampled to the timeframe unless its bar size is already it.
pub fn as_chart_bars(b: BrokerId, bars: Vec<Bar>, interval: Interval) -> Vec<Bar> {
    let m = interval.minutes();
    let keep = match b {
        BrokerId::Tradier => interval == Interval::D1,
        BrokerId::Alpaca => interval == Interval::D1 || (m.is_some_and(|m| m < 60) && m == Some(base_minutes(interval, &[1, 5, 15, 30]))),
        BrokerId::Schwab => interval == Interval::D1 || (m.is_some() && m == Some(base_minutes(interval, &[1, 5, 10, 15, 30]))),
        BrokerId::Ibkr => {
            interval == Interval::D1 || interval == Interval::W1 || (m.is_some() && interval.is_intraday() && m == Some(base_minutes(interval, &[1, 5, 15, 30, 60, 240])))
        }
        BrokerId::Tastytrade => {
            let (period, _) = tastytrade::candle_period(interval);
            (period == "1d" || period == format!("{}m", m.unwrap_or(0))) && (interval == Interval::D1 || m.is_some())
        }
        BrokerId::Webull => interval == Interval::D1 || (interval.is_intraday() && m.is_some() && m == Some(base_minutes(interval, &webull::SIZES))),
        BrokerId::Tradestation => interval == Interval::D1 || tradestation::bars_request(interval).3.is_some(),
        BrokerId::Moomoo => interval == Interval::D1 || (interval.is_intraday() && m.is_some() && m == Some(base_minutes(interval, &moomoo::SIZES))),
        BrokerId::Etrade | BrokerId::Public => true,
    };
    if keep {
        return bars;
    }
    chartizer_core::bars::resample(&bars, interval, chrono_tz::America::New_York)
}

pub fn option_chain(b: BrokerId, ctx: &Ctx, underlying: &str, chart_symbol: &str, expiry: Option<f64>, rate: f64) -> Result<OptionChain, BrokerError> {
    match b {
        BrokerId::Etrade => etrade::option_chain(ctx, underlying, chart_symbol, expiry, rate),
        BrokerId::Tastytrade => tastytrade::option_chain(ctx, underlying, chart_symbol, expiry, rate),
        BrokerId::Schwab => schwab::option_chain(ctx, underlying, chart_symbol, expiry, rate),
        BrokerId::Tradier => tradier::option_chain(ctx, underlying, chart_symbol, expiry, rate),
        BrokerId::Public => public::option_chain(ctx, underlying, chart_symbol, expiry, rate),
        _ => Err(BrokerError::Unsupported),
    }
}

pub fn search(b: BrokerId, ctx: &Ctx, q: &str) -> Result<Vec<SearchHit>, BrokerError> {
    match b {
        BrokerId::Etrade => etrade::search(ctx, q),
        BrokerId::Tastytrade => tastytrade::search(ctx, q),
        BrokerId::Schwab => schwab::search(ctx, q),
        BrokerId::Tradier => tradier::search(ctx, q),
        _ => Err(BrokerError::Unsupported),
    }
}

// MARK: - Hub: credentials in memory, order, status, routing

/// A sign-in between its two steps (in memory only, dropped after 15 minutes).
#[derive(Clone, Debug)]
struct Pending {
    values: Creds,
    state: String,
    verifier: Option<String>,
    started: f64,
}

#[derive(Default)]
struct Hub {
    creds: HashMap<BrokerId, Creds>,
    statuses: HashMap<BrokerId, Status>,
    order: Vec<BrokerId>,
    off: HashSet<BrokerId>,
    served: HashMap<String, HashMap<&'static str, String>>,
    pending: HashMap<BrokerId, Pending>,
    /// Credentials changed by a request (E*TRADE's last use) for the shell to put back in its secure store.
    saves: Vec<(BrokerId, Creds)>,
    /// Brokers a connection switched on since the shell last asked (the Mac and iPhone keep prefs.json themselves).
    switched_on: Vec<BrokerId>,
    /// Bumped on every change the Settings page or the chart's source label should show.
    version: u64,
}

fn hub() -> &'static Mutex<Hub> {
    static H: OnceLock<Mutex<Hub>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(Hub { order: DEFAULT_ORDER.to_vec(), ..Default::default() }))
}

fn with_hub<R>(f: impl FnOnce(&mut Hub) -> R) -> R {
    let mut g = hub().lock().unwrap_or_else(|e| e.into_inner());
    f(&mut g)
}

/// Short-lived access tokens, conids and notes, shared by the hub and the shells' broker calls.
pub fn tokens() -> Arc<Tokens> {
    static T: OnceLock<Arc<Tokens>> = OnceLock::new();
    T.get_or_init(|| Arc::new(Tokens::default())).clone()
}

static TRANSPORT: Mutex<Option<Arc<dyn Transport>>> = Mutex::new(None);

/// Replaces the network for every broker (tests); None restores it.
pub fn set_transport(t: Option<Arc<dyn Transport>>) {
    if let Ok(mut g) = TRANSPORT.lock() {
        *g = t;
    }
}

fn transport(b: BrokerId) -> Arc<dyn Transport> {
    if let Some(t) = TRANSPORT.lock().ok().and_then(|g| g.clone()) {
        return t;
    }
    static NET: OnceLock<Arc<http::Net>> = OnceLock::new();
    static LOCAL: OnceLock<Arc<http::LocalGateway>> = OnceLock::new();
    // moomoo's OpenD isn't HTTP: its adapter opens its own connection to this computer and ignores this.
    if b == BrokerId::Ibkr {
        LOCAL.get_or_init(|| Arc::new(http::LocalGateway::new())).clone()
    } else {
        NET.get_or_init(|| Arc::new(http::Net::new())).clone()
    }
}

fn now_t() -> f64 {
    crate::now().t
}

fn ctx_for(b: BrokerId, creds: Creds, now: f64) -> Ctx {
    Ctx { http: transport(b), creds, tokens: tokens(), now }
}

/// The credential holds what the broker needs to serve data (the Swift adapters' `init?` checks).
pub fn usable(b: BrokerId, c: &Creds) -> bool {
    b.required().iter().all(|k| c.get(k).is_some())
}

/// The status a credential implies when nothing has happened yet this session: not set up, connected, or (the broker
/// said so earlier, `reconnect::ENDED`) needing a reconnect. No clock decides it; Schwab's "until" is only the shown
/// estimate of its refresh token's week.
fn implied_status(b: BrokerId, c: Option<&Creds>, _now: f64) -> Status {
    let Some(c) = c.filter(|c| usable(b, c)) else { return Status::NotSetUp };
    if c.get(reconnect::ENDED).is_some() {
        return Status::NeedsSignIn(reconnect::ended_text(b).into());
    }
    match b {
        BrokerId::Schwab => {
            let issued = c.get("refreshIssued").and_then(|s| s.parse::<f64>().ok());
            Status::Connected { until: issued.map(|i| i + schwab::REFRESH_LIFETIME) }
        }
        _ => Status::Connected { until: None },
    }
}

/// Connected: a usable credential and no sign-in needed (a failed request still counts: the next one may work).
fn connected_in(h: &Hub, b: BrokerId, now: f64) -> bool {
    h.creds.get(&b).is_some_and(|c| usable(b, c)) && !matches!(status_in(h, b, now), Status::NeedsSignIn(_) | Status::NotSetUp)
}

fn status_in(h: &Hub, b: BrokerId, now: f64) -> Status {
    let implied = implied_status(b, h.creds.get(&b), now);
    match h.statuses.get(&b) {
        // A sign-in that ran out overrides an older "connected".
        Some(Status::Connected { .. }) if !implied.is_connected() => implied,
        Some(s) if implied != Status::NotSetUp => s.clone(),
        _ => implied,
    }
}

pub fn status(b: BrokerId) -> Status {
    let now = now_t();
    with_hub(|h| status_in(h, b, now))
}

/// A status the shell knows (a sign-in that just finished).
pub fn set_status(b: BrokerId, s: Status) {
    with_hub(|h| {
        if h.statuses.get(&b) != Some(&s) {
            h.statuses.insert(b, s);
            h.version += 1;
        }
    });
}

/// Puts the credential the shell loaded from the secure store in memory (None or empty: forgets it).
pub fn set_credential(b: BrokerId, c: Option<Creds>) {
    with_hub(|h| {
        match c.filter(|c| !c.is_empty()) {
            Some(c) => {
                h.creds.insert(b, c);
            }
            None => {
                h.creds.remove(&b);
            }
        }
        h.statuses.remove(&b);
        h.version += 1;
    });
    // A new (or no) credential: what the broker answered before says nothing about it (no back-off carried over).
    crate::fresh::with(|t| t.forget(b.title()));
    tokens().clear_prefix(&format!("{}:", b.id()));
    crate::shelf::sources_changed();
}

/// Forgets the credential, tokens and any sign-in under way. The shell deletes its secure-store item.
pub fn disconnect(b: BrokerId) {
    set_credential(b, None);
    with_hub(|h| {
        h.pending.remove(&b);
        h.served.retain(|_, m| {
            m.retain(|_, s| s != b.title());
            !m.is_empty()
        });
    });
}

pub fn version() -> u64 {
    with_hub(|h| h.version)
}

pub fn order() -> Vec<BrokerId> {
    with_hub(|h| h.order.clone())
}

/// The brokers the person switched off (as saved; a broker that isn't connected is off whatever this says).
pub fn disabled() -> HashSet<BrokerId> {
    with_hub(|h| h.off.clone())
}

/// Connected (see `connected_in`): only then can the broker be switched on.
pub fn is_connected(b: BrokerId) -> bool {
    let now = now_t();
    with_hub(|h| connected_in(h, b, now))
}

/// On: connected and not switched off. The one rule for every switch, the routing and AI control.
pub fn is_on(b: BrokerId) -> bool {
    let now = now_t();
    with_hub(|h| connected_in(h, b, now) && !h.off.contains(&b))
}

/// The brokers that are off now (switched off, or not connected), sorted by id.
pub fn off_now() -> Vec<BrokerId> {
    let mut v: Vec<BrokerId> = BrokerId::ALL.into_iter().filter(|b| !is_on(*b)).collect();
    v.sort_by_key(|b| b.id());
    v
}

/// The person's switch. Switching on a broker that isn't connected is refused (nothing changes).
pub fn set_enabled(b: BrokerId, on: bool) -> Result<(), String> {
    if on && !is_connected(b) {
        return Err(not_connected_text(b));
    }
    let mut off = disabled();
    if on {
        off.remove(&b);
    } else {
        off.insert(b);
    }
    set_order(order(), off);
    Ok(())
}

/// Why a broker can't be switched on.
pub fn not_connected_text(b: BrokerId) -> String {
    if sign_in_state(b) == SignIn::NeedsReconnect {
        return format!("{} needs reconnecting ({}): the person reconnects it from the app's prompt or Settings → Data Sources", b.title(), reconnect::ended_text(b));
    }
    format!("{} isn't connected: connect it in Settings → Data Sources first", b.title())
}

/// A connection or a finished sign-in switches the broker on (and tells the shell, `take_switched_on`).
pub fn switch_on(b: BrokerId) {
    with_hub(|h| {
        h.off.remove(&b);
        if !h.switched_on.contains(&b) {
            h.switched_on.push(b);
        }
        h.version += 1;
    });
    crate::shelf::sources_changed();
}

/// The brokers a connection switched on since the last call, for a shell that saves prefs.json itself.
pub fn take_switched_on() -> Vec<BrokerId> {
    with_hub(|h| std::mem::take(&mut h.switched_on))
}

/// Every broker off (the shipped state, which no connection has changed yet).
pub fn default_off() -> HashSet<BrokerId> {
    BrokerId::ALL.into_iter().collect()
}

/// Reset to defaults: the shipped order, every broker off (connections are kept; switch one on to use it).
pub fn reset_order() {
    set_order(DEFAULT_ORDER.to_vec(), default_off());
}

/// Order from a list of ids: unknown ids dropped, missing brokers appended in their shipped place.
pub fn normalize_order(ids: &[String]) -> Vec<BrokerId> {
    let mut o: Vec<BrokerId> = Vec::new();
    for b in ids.iter().filter_map(|s| BrokerId::from_id(s)) {
        if !o.contains(&b) {
            o.push(b);
        }
    }
    for b in DEFAULT_ORDER {
        if !o.contains(&b) {
            o.push(b);
        }
    }
    o
}

pub fn set_order(o: Vec<BrokerId>, off: HashSet<BrokerId>) {
    let ids: Vec<String> = o.iter().map(|b| b.id().to_string()).collect();
    let o = normalize_order(&ids);
    with_hub(|h| {
        if h.order != o || h.off != off {
            h.order = o;
            h.off = off;
            h.version += 1;
            crate::shelf::sources_changed();
        }
    });
}

/// Set up: keys or a sign-in are saved for it, one the broker has since ended included ("Sign in again"). These are
/// the "Connected" section of the list, the ones the person ranks; the rest sit below it, unranked.
fn set_up_in(h: &Hub, b: BrokerId, now: f64) -> bool {
    !matches!(status_in(h, b, now), Status::NotSetUp)
}

/// The set-up brokers ahead of the rest, each group keeping its order (the list every app shows).
fn set_up_first(order: Vec<BrokerId>, set_up: impl Fn(&BrokerId) -> bool) -> Vec<BrokerId> {
    let (mut top, rest): (Vec<BrokerId>, Vec<BrokerId>) = order.into_iter().partition(|b| set_up(b));
    top.extend(rest);
    top
}

/// The set-up brokers in the person's order: the "Connected" section, the only ones that are ranked and moved.
pub fn ranked() -> Vec<BrokerId> {
    let now = now_t();
    with_hub(|h| h.order.iter().copied().filter(|b| set_up_in(h, *b, now)).collect())
}

// Order and on / off live in prefs.json ("data.sources", "data.sources.off"), as on the Mac, so they sync with the
// other preferences. Only these two keys are touched; the rest of the file is kept.
pub const ORDER_KEY: &str = "data.sources";
pub const OFF_KEY: &str = "data.sources.off";

/// Reads the order and on / off from prefs.json in `dir`.
pub fn load_order(dir: &Path) {
    let v: Value = std::fs::read_to_string(dir.join("prefs.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let ids: Vec<String> = v[ORDER_KEY].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let off: HashSet<BrokerId> = v[OFF_KEY].as_array().map(|a| a.iter().filter_map(|x| x.as_str().and_then(BrokerId::from_id)).collect()).unwrap_or_default();
    set_order(normalize_order(&ids), off);
}

/// The two prefs.json keys as they stand; null: the shipped value, so the key goes.
pub fn order_prefs() -> Map<String, Value> {
    let (o, off) = (order(), disabled());
    let mut ids: Vec<&str> = off.iter().map(|b| b.id()).collect();
    ids.sort();
    let order = if o == DEFAULT_ORDER.to_vec() { Value::Null } else { json!(o.iter().map(|b| b.id()).collect::<Vec<_>>()) };
    Map::from_iter([(ORDER_KEY.to_string(), order), (OFF_KEY.to_string(), if ids.is_empty() { Value::Null } else { json!(ids) })])
}

/// Writes the order and on / off to prefs.json in `dir` (the shipped order and nothing switched off remove the keys),
/// whole (`userfile::save`). A prefs.json that doesn't read is moved aside first, never written over.
pub fn save_order(dir: &Path) -> std::io::Result<()> {
    use chartizer_core::userfile;
    let path = dir.join("prefs.json");
    let mut m: Map<String, Value> = match userfile::load(&path) {
        userfile::Loaded::Text(t) => serde_json::from_str::<Value>(&t).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default(),
        userfile::Loaded::Missing | userfile::Loaded::Damaged(Some(_)) => Map::new(),
        userfile::Loaded::Damaged(None) => return Err(std::io::Error::other("prefs.json didn't read, so it is left as it is")),
    };
    for (k, v) in order_prefs() {
        if v.is_null() {
            m.remove(&k);
        } else {
            m.insert(k, v);
        }
    }
    userfile::save(&path, &serde_json::to_string_pretty(&Value::Object(m)).unwrap_or_default())
}

/// Connected, switched-on brokers offering `cap`, in the person's order, each with its call context.
pub fn active(cap: Capability) -> Vec<(BrokerId, Ctx)> {
    let now = now_t();
    let picks: Vec<(BrokerId, Creds)> = with_hub(|h| {
        h.order
            .iter()
            .copied()
            .filter(|b| !h.off.contains(b) && b.has(cap) && connected_in(h, *b, now))
            .filter_map(|b| h.creds.get(&b).map(|c| (b, c.clone())))
            .collect()
    });
    picks.into_iter().map(|(b, c)| (b, ctx_for(b, c, now))).collect()
}

/// True when some broker could serve `cap` (no network).
pub fn any_active(cap: Capability) -> bool {
    !active(cap).is_empty()
}

fn record(symbol: &str, cap: Capability, source: &str) {
    with_hub(|h| {
        let e = h.served.entry(symbol.to_uppercase()).or_default();
        if e.get(cap.id()).map(String::as_str) != Some(source) {
            e.insert(cap.id(), source.to_string());
            h.version += 1;
        }
    });
}

/// The free feed served `symbol` for `cap` (for the source label, which shows whether or not a broker is in play).
pub fn note_fallback(symbol: &str, cap: Capability) {
    record(symbol, cap, "Yahoo");
}

/// After a broker call: a credential value the call wants saved (E*TRADE's last use, kept in the credential as the
/// Mac keeps it) goes into the hub's copy and the shell's queue (`take_saves`).
fn note_saves(b: BrokerId, ctx: &Ctx) {
    let Some(t) = ctx.tokens.get(etrade::SAVE_LAST_USE, ctx.now) else { return };
    ctx.tokens.clear_prefix(etrade::SAVE_LAST_USE);
    with_hub(|h| {
        let Some(c) = h.creds.get_mut(&b) else { return };
        if c.get("token") != ctx.creds.get("token") {
            return;
        }
        c.set("lastUse", t);
        let c = c.clone();
        h.saves.retain(|(x, _)| *x != b);
        h.saves.push((b, c));
    });
}

/// The credentials to write back to the secure store since the last call (each broker's latest).
pub fn take_saves() -> Vec<(BrokerId, Creds)> {
    with_hub(|h| std::mem::take(&mut h.saves))
}

/// A failed request: a refused sign-in has ended (reconnect.rs: kept, prompted once, no more requests); anything else
/// is shown and the next source is tried.
fn failed(b: BrokerId, e: &BrokerError) {
    match e {
        BrokerError::Auth(_) => reconnect::ended(b),
        BrokerError::Unsupported => {}
        e => set_status(b, Status::Failed(e.to_string())),
    }
}

fn succeeded(b: BrokerId) {
    let failed = with_hub(|h| matches!(h.statuses.get(&b), Some(Status::Failed(_))));
    if failed {
        with_hub(|h| {
            h.statuses.remove(&b);
            h.version += 1;
        });
    }
}

/// Which source served what for `symbol`: {"quotes": "Schwab", "bars": "Yahoo", …}.
pub fn sources(symbol: &str) -> HashMap<&'static str, String> {
    with_hub(|h| h.served.get(&symbol.to_uppercase()).cloned().unwrap_or_default())
}

/// Whether a connected broker gave `symbol`'s last quote (pace.rs asks those more often: one batched request).
pub fn quoted_by_broker(symbol: &str) -> bool {
    sources(symbol).get("quotes").is_some_and(|q| q != "Yahoo")
}

/// "Yahoo · pre-market", "Schwab · after hours" or "E*TRADE · after hours · Yahoo history", for the chart's source
/// label of a stock, ETF, index or future (the routed symbols; `crate::source::label` covers every symbol): the live
/// quote's source (the freshest, fresh.rs) and the session of its newest price as that source gives it (none when it
/// doesn't say), and the history's source when it differs. Yahoo for what nothing has served yet.
pub fn label(symbol: &str) -> String {
    let s = sources(symbol);
    let q = s.get("quotes").or_else(|| s.get("bars")).cloned().unwrap_or_else(|| "Yahoo".into());
    let h = s.get("bars").cloned().unwrap_or_else(|| "Yahoo".into());
    let session = s.get(SESSION).filter(|_| s.contains_key("quotes")).map(|x| format!(" · {}", session_text(x))).unwrap_or_default();
    if q == h {
        format!("{q}{session}")
    } else {
        format!("{q}{session} · {h} history")
    }
}

/// Quotes from the brokers, in order, for the symbols they carry (chart symbol → quote). Symbols left out go to the
/// free feeds. (The router picks between these and Yahoo by freshness, `route_quotes_by` and fresh.rs.)
pub fn route_quotes(symbols: &[String]) -> HashMap<String, Quote> {
    route_quotes_by(symbols)
        .into_iter()
        .map(|(s, (b, q))| {
            record(&s, Capability::Quotes, b.title());
            (s, q)
        })
        .collect()
}

/// Quotes from the brokers, in order, with the broker that gave each: for each symbol the first broker that carries
/// it and answers. A broker backing off for a symbol whose timestamp has stopped moving (fresh.rs) isn't asked and
/// its last quote stands in; one that fails gives way to the next broker, then Yahoo.
pub fn route_quotes_by(symbols: &[String]) -> HashMap<String, (BrokerId, Quote)> {
    let mut out: HashMap<String, (BrokerId, Quote)> = HashMap::new();
    let act = active(Capability::Quotes);
    if act.is_empty() {
        return out;
    }
    let now = crate::now();
    for (b, ctx) in act {
        let left: Vec<&String> = symbols.iter().filter(|s| !out.contains_key(*s)).collect();
        if left.is_empty() {
            break;
        }
        let mut map: HashMap<String, String> = HashMap::new();
        for s in left {
            if broker_symbol(s, b, now).is_none() {
                continue;
            }
            let held = crate::fresh::with(|t| if t.due(s, b.title()) { None } else { t.cached(s, b.title()) });
            match held {
                Some(q) => {
                    out.insert(s.clone(), (b, q));
                }
                None => {
                    if let Some(bs) = broker_symbol(s, b, now) {
                        map.insert(bs.to_uppercase(), s.clone());
                    }
                }
            }
        }
        if map.is_empty() {
            continue;
        }
        // Inside the broker's request limits, whatever the pace asks for: over budget, this poll goes to the next
        // broker or Yahoo.
        if !quote_budget(b) {
            continue;
        }
        let keys: Vec<String> = map.keys().cloned().collect();
        let r = quotes(b, &ctx, &keys);
        note_saves(b, &ctx);
        let mut got: HashMap<String, Quote> = HashMap::new();
        match r {
            Ok(q) => {
                if !q.is_empty() {
                    succeeded(b);
                }
                for (k, v) in q {
                    if let Some(s) = map.get(&k.to_uppercase()) {
                        got.insert(s.clone(), v);
                    }
                }
            }
            Err(e) => failed(b, &e),
        }
        crate::fresh::with(|t| {
            for s in map.values() {
                t.observe(s, b.title(), got.get(s).copied());
            }
        });
        out.extend(got.into_iter().map(|(s, q)| (s, (b, q))));
    }
    out
}

/// Quote requests allowed to a broker in an hour, kept under what each publishes or is known to allow
/// (E*TRADE's market calls: 4 a second and 14,000 an hour by its developer guide; Schwab: 120 a minute; IBKR's
/// snapshot: 10 a second; tastytrade publishes no number and asks for "reasonable" use). One request carries a whole
/// batch of symbols (E*TRADE: 50).
fn quote_limit(b: BrokerId) -> usize {
    match b {
        BrokerId::Etrade | BrokerId::Tastytrade => 12_000,
        BrokerId::Ibkr => 18_000,
        _ => 5_400,
    }
}

/// Whether one more quote request to `b` fits its hourly limit now (counted when it does). The pace (pace.rs) keeps
/// the asks a second low; this is the cap on a long session with many windows.
fn quote_budget(b: BrokerId) -> bool {
    use std::collections::VecDeque;
    use std::time::{Duration, Instant};
    static SENT: OnceLock<Mutex<HashMap<&'static str, VecDeque<Instant>>>> = OnceLock::new();
    let Ok(mut m) = SENT.get_or_init(Default::default).lock() else { return true };
    let q = m.entry(b.id()).or_default();
    let now = Instant::now();
    while q.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(3600)) {
        q.pop_front();
    }
    if q.len() >= quote_limit(b) {
        return false;
    }
    q.push_back(now);
    true
}

/// The source that served `symbol`'s quote and the session of its newest price (from the source's own fields), for
/// the label (noted whether or not a broker is in play: with none, the label says Yahoo and Yahoo's session).
pub fn note_quote(symbol: &str, source: &str, session: Option<&str>) {
    record(symbol, Capability::Quotes, source);
    with_hub(|h| {
        let e = h.served.entry(symbol.to_uppercase()).or_default();
        let now = session.map(str::to_string);
        if e.get(SESSION).cloned() != now {
            match now {
                Some(x) => e.insert(SESSION, x),
                None => e.remove(SESSION),
            };
            h.version += 1;
        }
    });
}

/// The key the quote's session is kept under in `sources`.
pub const SESSION: &str = "session";

/// Words for a quote's session in the label.
pub fn session_text(s: &str) -> &str {
    match s {
        "pre" => "pre-market",
        "regular" => "market hours",
        "post" => "after hours",
        "overnight" => "overnight",
        "closed" => "market closed",
        x => x,
    }
}

/// Bars from the first broker that has them for this symbol (resampled to the timeframe, not yet cleaned).
pub fn route_bars(symbol: &str, interval: Interval) -> Option<Vec<Bar>> {
    let now = crate::now();
    for (b, ctx) in active(Capability::Bars) {
        let Some(bs) = broker_symbol(symbol, b, now) else { continue };
        // As the Mac's adapters gave them: at the broker's own bar size where that is the timeframe, else resampled.
        let r = chart_bars(b, &ctx, &bs, interval);
        note_saves(b, &ctx);
        match r {
            Ok(v) if !v.is_empty() => {
                succeeded(b);
                record(symbol, Capability::Bars, b.title());
                return Some(v);
            }
            Ok(_) => {}
            Err(e) => failed(b, &e),
        }
    }
    None
}

/// The option chain from the first connected broker that has one for this symbol, priced.
pub fn route_option_chain(symbol: &str, expiry: Option<f64>, rate: f64) -> Option<OptionChain> {
    let now = crate::now();
    for (b, ctx) in active(Capability::Options) {
        let Some(u) = broker_symbol(symbol, b, now) else { continue };
        let r = option_chain(b, &ctx, &u, symbol, expiry, rate);
        note_saves(b, &ctx);
        match r {
            Ok(mut c) if !c.calls.is_empty() || !c.puts.is_empty() => {
                succeeded(b);
                c.price(now.t);
                record(symbol, Capability::Options, b.title());
                return Some(c);
            }
            Ok(_) => {}
            Err(e) => failed(b, &e),
        }
    }
    None
}

/// Symbol search from the first connected broker with results, in Chartizer's symbols.
pub fn route_search(q: &str) -> Vec<SearchHit> {
    let now = crate::now();
    for (b, ctx) in active(Capability::Search) {
        let r = search(b, &ctx, q);
        note_saves(b, &ctx);
        if let Ok(hits) = r {
            if !hits.is_empty() {
                return hits.into_iter().map(|h| SearchHit { symbol: chart_symbol(&h.symbol, b, now), ..h }).collect();
            }
        }
    }
    vec![]
}

/// Which connected brokers would serve `symbol`, per capability, in order (Settings and the MCP-free shells' "why
/// this source" line).
pub fn route_info(symbol: &str) -> Value {
    let now = crate::now();
    let caps = [Capability::Quotes, Capability::Bars, Capability::Options, Capability::Search];
    let mut out = Map::new();
    for c in caps {
        let list: Vec<Value> = active(c)
            .into_iter()
            .filter_map(|(b, _)| broker_symbol(symbol, b, now).map(|s| json!({"broker": b.id(), "title": b.title(), "brokerSymbol": s})))
            .collect();
        out.insert(c.id().into(), Value::Array(list));
    }
    json!({"symbol": symbol, "routes": out, "fallback": "Yahoo", "served": sources(symbol), "label": crate::source::label(symbol)})
}

// MARK: - Connecting

/// The result of a connect or a finished sign-in: the credential for the shell to put in the secure store.
pub struct Connected {
    pub creds: Creds,
    pub message: String,
}

fn values_flag(values: &Map<String, Value>, k: &str) -> bool {
    match values.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => matches!(s.as_str(), "1" | "true" | "sip" | "yes"),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0) != 0.0,
        _ => false,
    }
}

/// Webull's answer when the key has to be approved in its app first.
pub const WEBULL_TWO_STEP: &str = "Saved. If the key has two-step verification on, approve it within 5 minutes in the Webull app (Menu → Messages → OpenAPI Notifications), then choose Test Connection.";

/// Key and gateway brokers: checks what can be checked, then keeps the credential in memory.
pub fn connect(b: BrokerId, values: &Map<String, Value>) -> Result<Connected, BrokerError> {
    let now = now_t();
    let t = |k: &str| Creds::trimmed(values, k);
    let (creds, message) = match b {
        BrokerId::Tradier => {
            let tok = t("token");
            if tok.is_empty() {
                return Err(BrokerError::Bad("Enter the API access token".into()));
            }
            (Creds::default().with("token", tok), b.connected_message().to_string())
        }
        BrokerId::Alpaca => {
            let (k, s) = (t("keyID"), t("secret"));
            if k.is_empty() || s.is_empty() {
                return Err(BrokerError::Bad("Enter the key ID and the secret".into()));
            }
            let feed = if values_flag(values, "feed") { "sip" } else { "iex" };
            (Creds::default().with("keyID", k).with("secret", s).with("feed", feed), b.connected_message().to_string())
        }
        BrokerId::Tastytrade => {
            let (cs, rt) = (t("clientSecret"), t("refreshToken"));
            if cs.is_empty() || rt.is_empty() {
                return Err(BrokerError::Bad("Enter both values".into()));
            }
            let c = Creds::default().with("clientSecret", cs).with("refreshToken", rt);
            tokens().clear_prefix("tastytrade:");
            tastytrade::access_token(&ctx_for(b, c.clone(), now))?;
            (c, "Connected.".to_string())
        }
        BrokerId::Ibkr => {
            let g = t("gateway");
            let g = if g.is_empty() { ibkr::DEFAULT_GATEWAY.to_string() } else { g };
            if !http::is_loopback_url(&g) {
                return Err(BrokerError::Bad("The gateway must run on this computer (https://localhost:5000)".into()));
            }
            let c = Creds::default().with("gateway", g);
            ibkr::check_sign_in(&ctx_for(b, c.clone(), now))?;
            (c, b.connected_message().to_string())
        }
        BrokerId::Public => {
            let sec = t("secret");
            if sec.is_empty() {
                return Err(BrokerError::Bad("Enter the secret key".into()));
            }
            let c = Creds::default().with("secret", sec).with("accountId", t("accountId"));
            tokens().clear_prefix("public:");
            public::access_token(&ctx_for(b, c.clone(), now))?;
            (c, "Connected.".to_string())
        }
        BrokerId::Webull => {
            let (k, s) = (t("appKey"), t("appSecret"));
            if k.is_empty() || s.is_empty() {
                return Err(BrokerError::Bad("Enter the app key and the app secret".into()));
            }
            let c = Creds::default().with("appKey", k).with("appSecret", s);
            tokens().clear_prefix("webull:");
            // The two-step check's token, where the key has it; a key without the check connects as it is.
            match webull::create_token(&ctx_for(b, c.clone(), now)) {
                Ok(Some(tok)) => (
                    c.with("accessToken", tok),
                    WEBULL_TWO_STEP.to_string(),
                ),
                Err(e @ BrokerError::Auth(_)) => return Err(e),
                _ => (c, "Saved.".to_string()),
            }
        }
        BrokerId::Moomoo => {
            let g = t("gateway");
            let g = if g.is_empty() { moomoo::DEFAULT_GATEWAY.to_string() } else { g };
            moomoo::address(&g)?;
            let c = Creds::default().with("gateway", g);
            moomoo::check_sign_in(&ctx_for(b, c.clone(), now))?;
            (c, b.connected_message().to_string())
        }
        BrokerId::Etrade | BrokerId::Schwab | BrokerId::Tradestation => return Err(BrokerError::Bad(format!("Use {}", b.connect_label()))),
    };
    set_credential(b, Some(creds.clone()));
    set_status(b, Status::Connected { until: None });
    switch_on(b);
    Ok(Connected { creds, message })
}

/// Sign-in, step 1: the page to open in the system browser. What step 2 needs (E*TRADE's request token and secret,
/// Schwab's state and, where a broker supports it, the PKCE verifier) stays in memory here.
pub fn begin_oauth(b: BrokerId, values: &Map<String, Value>) -> Result<Value, BrokerError> {
    let now = now_t();
    let t = |k: &str| Creds::trimmed(values, k);
    let state = oauth::new_state();
    let (url, values, verifier) = match b {
        BrokerId::Etrade => {
            let (ck, cs) = (t("consumerKey"), t("consumerSecret"));
            if ck.is_empty() || cs.is_empty() {
                return Err(BrokerError::Bad("Enter the consumer key and secret".into()));
            }
            let sandbox = values_flag(values, "sandbox");
            let (tok, sec) = etrade::request_token(transport(b).as_ref(), &ck, &cs, sandbox, now)?;
            let url = etrade::authorize_url(&ck, &tok);
            let v = Creds::default()
                .with("consumerKey", ck)
                .with("consumerSecret", cs)
                .with("sandbox", if sandbox { "1" } else { "" })
                .with("requestToken", tok)
                .with("requestSecret", sec);
            (url, v, None)
        }
        BrokerId::Schwab => {
            let (k, s) = (t("appKey"), t("appSecret"));
            if k.is_empty() || s.is_empty() {
                return Err(BrokerError::Bad("Enter the app key and secret".into()));
            }
            // Schwab documents no PKCE for its individual API, so none is sent (state only).
            let pkce = if schwab::SUPPORTS_PKCE { Some(oauth::pkce()) } else { None };
            let url = schwab::authorize_url(&k, &state, pkce.as_ref().map(|p| p.1.as_str()));
            (url, Creds::default().with("appKey", k).with("appSecret", s), pkce.map(|p| p.0))
        }
        BrokerId::Tradestation => {
            let (k, s) = (t("appKey"), t("appSecret"));
            if k.is_empty() || s.is_empty() {
                return Err(BrokerError::Bad("Enter the API key and secret".into()));
            }
            (tradestation::authorize_url(&k, &state), Creds::default().with("appKey", k).with("appSecret", s), None)
        }
        _ => return Err(BrokerError::Bad(format!("{} connects with a key, not a browser sign-in", b.title()))),
    };
    let pkce = verifier.is_some();
    with_hub(|h| {
        h.pending.insert(b, Pending { values, state: state.clone(), verifier, started: now });
    });
    Ok(json!({"authorizeUrl": url, "state": state, "pkce": pkce, "prompt": b.sign_in_prompt(), "codeLabel": b.code_label()}))
}

/// Sign-in, step 2: the pasted code (or redirect address) → the credential, returned for the secure store.
pub fn finish_oauth(b: BrokerId, code: &str) -> Result<Connected, BrokerError> {
    let now = now_t();
    let p = with_hub(|h| h.pending.get(&b).cloned()).filter(|p| now - p.started < 15.0 * 60.0);
    let Some(p) = p else { return Err(BrokerError::Auth(format!("Start the {} sign-in first", b.title()))) };
    let http = transport(b);
    // Set after the credential (which clears the broker's in-memory tokens): Schwab's fresh access token.
    let mut access: Option<(String, f64)> = None;
    let (creds, message) = match b {
        BrokerId::Etrade => {
            let v = &p.values;
            let get = |k: &str| v.get(k).unwrap_or("").to_string();
            let sandbox = v.get("sandbox") == Some("1");
            let (tok, sec) = etrade::access_token(
                http.as_ref(),
                &get("consumerKey"),
                &get("consumerSecret"),
                sandbox,
                &get("requestToken"),
                &get("requestSecret"),
                code.trim(),
                now,
            )?;
            let c = Creds::default()
                .with("consumerKey", get("consumerKey"))
                .with("consumerSecret", get("consumerSecret"))
                .with("sandbox", if sandbox { "1" } else { "" })
                .with("token", tok)
                .with("tokenSecret", sec)
                .with("tokenDay", etrade::et_day(now))
                .with("lastUse", (now as i64).to_string());
            (c, b.connected_message().to_string())
        }
        BrokerId::Schwab => {
            let code = schwab::code_from(code, Some(&p.state))?;
            let (k, s) = (p.values.get("appKey").unwrap_or(""), p.values.get("appSecret").unwrap_or(""));
            let tok = schwab::exchange_code(http.as_ref(), k, s, &code, p.verifier.as_deref())?;
            let c = Creds::default()
                .with("appKey", k)
                .with("appSecret", s)
                .with("refreshToken", tok.refresh)
                .with("refreshIssued", (now as i64).to_string());
            access = Some((tok.access, tok.expires_in));
            (c, b.connected_message().to_string())
        }
        BrokerId::Tradestation => {
            let code = tradestation::code_from(code, Some(&p.state))?;
            let (k, s) = (p.values.get("appKey").unwrap_or(""), p.values.get("appSecret").unwrap_or(""));
            let tok = tradestation::exchange_code(http.as_ref(), k, s, &code)?;
            let c = Creds::default().with("appKey", k).with("appSecret", s).with("refreshToken", tok.refresh);
            access = Some((tok.access, tok.expires_in));
            (c, b.connected_message().to_string())
        }
        _ => return Err(BrokerError::Bad(format!("{} connects with a key, not a browser sign-in", b.title()))),
    };
    with_hub(|h| {
        h.pending.remove(&b);
    });
    set_credential(b, Some(creds.clone()));
    match (b, access) {
        (BrokerId::Schwab, Some((a, exp))) => tokens().set_token(schwab::ACCESS_KEY, &a, exp, now),
        (BrokerId::Tradestation, Some((a, exp))) => tokens().set_token(tradestation::ACCESS_KEY, &a, exp, now),
        // A fresh E*TRADE token needs no renewal for 90 minutes.
        (BrokerId::Etrade, _) => etrade::note_use(&tokens(), creds.get("token").unwrap_or(""), now),
        _ => {}
    }
    let until = implied_status(b, Some(&creds), now);
    set_status(b, until);
    switch_on(b);
    Ok(Connected { creds, message })
}

/// The requests of `test` and what they say, for a credential the caller holds (the Mac and iPhone keep theirs).
pub fn test_with(b: BrokerId, ctx: &Ctx) -> Result<String, BrokerError> {
    let now = crate::now();
    match b {
        BrokerId::Ibkr => ibkr::check_sign_in(ctx)?,
        BrokerId::Moomoo => moomoo::check_sign_in(ctx)?,
        _ => {}
    }
    let sym = broker_symbol("SPY", b, now).unwrap_or_else(|| "SPY".into());
    Ok(match quotes(b, ctx, std::slice::from_ref(&sym))?.get(&sym.to_uppercase()) {
        Some(q) => format!("Connected: SPY {}", chartizer_core::format::fmt(q.price)),
        None => "Connected, but no quote for SPY came back (check your market-data subscriptions).".into(),
    })
}

/// One quote through the broker (or the gateway's sign-in check): "Connected: SPY 512.30".
pub fn test(b: BrokerId) -> Result<String, BrokerError> {
    let now = crate::now();
    let creds = with_hub(|h| h.creds.get(&b).cloned()).filter(|c| usable(b, c)).ok_or(BrokerError::NotConnected)?;
    // An ended sign-in makes no request: reconnect first.
    if creds.get(reconnect::ENDED).is_some() {
        return Err(BrokerError::Auth(format!("{}: reconnect {} first", reconnect::ended_text(b), b.title())));
    }
    let ctx = ctx_for(b, creds, now.t);
    match test_with(b, &ctx) {
        Ok(said) => {
            let implied = implied_status(b, Some(&ctx.creds), now.t);
            set_status(b, implied);
            Ok(said)
        }
        Err(e) => {
            failed(b, &e);
            Err(e)
        }
    }
}

/// Every broker for the Settings page: what it is, its form, its status, order and on / off. `mobile`: marks the
/// desktop-only ones unavailable.
pub fn sources_json(mobile: bool) -> Value {
    let now = now_t();
    let (order, on, statuses, pending, set_up) = with_hub(|h| {
        let st: Vec<(BrokerId, Status)> = BrokerId::ALL.iter().map(|b| (*b, status_in(h, *b, now))).collect();
        let on: HashMap<BrokerId, (bool, bool)> =
            BrokerId::ALL.iter().map(|b| (*b, (connected_in(h, *b, now), connected_in(h, *b, now) && !h.off.contains(b)))).collect();
        let set_up: HashSet<BrokerId> = BrokerId::ALL.iter().copied().filter(|b| set_up_in(h, *b, now)).collect();
        (h.order.clone(), on, st, h.pending.keys().copied().collect::<HashSet<_>>(), set_up)
    });
    // Two sections: "Connected" (set up, ranked in the person's order), then "Not connected" (no rank).
    let order = set_up_first(order, |b| set_up.contains(b));
    let shown: Vec<BrokerId> = order.into_iter().filter(|b| !mobile || b.desktop_only().is_none()).collect();
    let ranked = shown.iter().filter(|b| set_up.contains(b)).count();
    let mut rows: Vec<Value> = shown
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let st = statuses.iter().find(|(x, _)| x == b).map(|(_, s)| s.clone()).unwrap_or(Status::NotSetUp);
            let (connected, enabled) = on.get(b).copied().unwrap_or_default();
            let mut r = row(*b, &st, now, (i < ranked).then_some(i + 1), enabled, connected, true, pending.contains(b));
            r["canUp"] = json!(i > 0 && i < ranked);
            r["canDown"] = json!(i + 1 < ranked);
            r
        })
        .collect();
    if mobile {
        for b in BrokerId::ALL.iter().filter(|b| b.desktop_only().is_some()) {
            rows.push(row(*b, &Status::NotSetUp, now, None, false, false, false, false));
        }
    }
    // The section's heading, on its first row (the shell shows it above that row).
    for (i, r) in rows.iter_mut().enumerate() {
        r["heading"] = match i {
            0 if ranked > 0 => json!("Connected"),
            _ if i == ranked => json!("Not Connected"),
            _ => Value::Null,
        };
    }
    json!({
        "sources": rows,
        // How many of them are ranked: the rows with a `position` (1 … ranked), the "Connected" section.
        "ranked": ranked,
        "issuesUrl": ISSUES_URL,
        "version": version(),
    })
}

/// `enabled`: the switch is on (`is_on`); `switchable`: connected, so the switch can be used (otherwise it is shown off
/// and can't be changed: the setup's Connect or Sign in is the way to switch it on).
#[allow(clippy::too_many_arguments)]
fn row(b: BrokerId, st: &Status, now: f64, position: Option<usize>, enabled: bool, switchable: bool, available: bool, signing_in: bool) -> Value {
    json!({
        "id": b.id(),
        "title": b.title(),
        // "2. Schwab": its rank and name.
        "name": position.map_or(b.title().to_string(), |n| format!("{n}. {}", b.title())),
        "position": position,
        "blurb": b.blurb(),
        "steps": b.setup_steps().iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect::<Vec<_>>(),
        "setupUrl": b.setup_url(),
        "fields": b.fields().iter().map(|f| json!({"key": f.key, "label": f.label, "kind": f.kind, "placeholder": f.placeholder, "required": f.required()})).collect::<Vec<_>>(),
        "connectLabel": b.connect_label(),
        "codeLabel": b.code_label(),
        "signingIn": signing_in,
        "status": if available { st.to_json(now) } else { json!({"state": "notSetUp", "label": b.desktop_only(), "tone": "plain"}) },
        // Keys or a sign-in are saved: Test Connection and Disconnect show.
        "setUp": *st != Status::NotSetUp,
        // The broker ended the sign-in: Reconnect shows.
        "reconnect": SignIn::of(st) == SignIn::NeedsReconnect,
        // "connected", "needsReconnect" (connected before, the broker ended the sign-in) or "neverConnected".
        "signIn": SignIn::of(st).id(),
        "reconnectLabel": format!("Reconnect {}", b.title()),
        "texts": b.texts(),
        "enabled": enabled,
        "switchable": switchable,
        "available": available,
        "testedLive": b.tested_live(),
    })
}
