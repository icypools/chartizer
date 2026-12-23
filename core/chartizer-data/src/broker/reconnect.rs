//! Sign-ins that end, for every broker: the state (never connected / connected / needs reconnect), the keep-alive while
//! the app runs, the one prompt per end, and the reconnect. The shells only render it (a banner at the top of the
//! window, "Reconnect" in Settings → Data Sources) and send the person to the broker's own page in the system browser.
//!
//! | Broker | What ends | How often | Silent refresh | What the person does |
//! |---|---|---|---|---|
//! | E*TRADE | access token | idle 2 h (renewable), midnight US Eastern (not) | `renew_access_token` after 90 idle minutes | Reconnect: approve on E*TRADE's page, paste the code ("oob") |
//! | Schwab | refresh token | about 7 days | access token (30 min) from the refresh token | Reconnect: approve on Schwab's page, paste the address it ends on |
//! | tastytrade | nothing on a schedule (grant deleted, secret regenerated) | — | access token (15 min) | paste a new refresh token from Create Grant |
//! | IBKR | gateway session | idle ~5 min, daily reset | /tickle every minute | Reconnect: sign in at the gateway's page; Chartizer notices by itself |
//! | Tradier, Alpaca | nothing (until the token or keys are regenerated) | — | — | paste the new token / keys |
//! | Public | nothing (until the secret key is revoked) | — | access token (1 h) from the secret key | paste a new secret key |
//! | Webull | the two-step token after 15 idle days | — | — | Connect again and approve in the Webull app |
//! | TradeStation | refresh token: never by default (daily on a key set to rotating tokens) | — | access token (20 min) | Reconnect: approve on TradeStation's page, paste the address it ends on |
//! | moomoo | OpenD's own sign-in | when OpenD says so | — | sign in to OpenD, then Connect |
//!
//! The end is the broker's answer (`BrokerError::Auth`, from `http::sign_in_refused` and each adapter's refresh), never
//! a clock. Nothing here sees a password: the person signs in on the broker's page, in the system browser.

use super::{
    connected_in, ctx_for, etrade, ibkr, now_t, set_status, status_in, switch_on, tokens, usable, with_hub, BrokerError, BrokerId, Creds, Flow,
    Pending, Status,
};
use serde_json::{json, Map, Value};

/// Credential flag: the broker ended this sign-in (kept in the secure store with the credential).
pub const ENDED: &str = "signInEnded";
/// Credential flag: the person dismissed the prompt for this end.
pub const DISMISSED: &str = "reconnectDismissed";
/// How long an IBKR reconnect waits for the person to sign in at the gateway's page.
pub const SIGN_IN_WAIT: f64 = 15.0 * 60.0;
/// The keep-alive's pace: every minute, every 5 seconds while a gateway reconnect waits.
pub const TICK: f64 = 60.0;
pub const TICK_WAITING: f64 = 5.0;

/// Where a broker's sign-in stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    NeverConnected,
    Connected,
    /// Connected before; the broker ended the sign-in.
    NeedsReconnect,
}

impl SignIn {
    pub fn of(st: &Status) -> SignIn {
        match st {
            Status::NotSetUp => SignIn::NeverConnected,
            Status::NeedsSignIn(_) => SignIn::NeedsReconnect,
            Status::Connected { .. } | Status::Failed(_) => SignIn::Connected,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            SignIn::NeverConnected => "neverConnected",
            SignIn::Connected => "connected",
            SignIn::NeedsReconnect => "needsReconnect",
        }
    }
}

pub fn sign_in_state(b: BrokerId) -> SignIn {
    SignIn::of(&super::status(b))
}

/// Why the broker's data stopped, in the person's words.
pub fn ended_text(b: BrokerId) -> &'static str {
    match b {
        BrokerId::Etrade => "E*TRADE ended the sign-in (it does each midnight Eastern)",
        BrokerId::Schwab => "Schwab ended the sign-in (it does about every 7 days)",
        BrokerId::Tastytrade => "tastytrade refused the saved grant",
        BrokerId::Ibkr => "the IBKR gateway signed out",
        BrokerId::Tradier => "Tradier refused the saved token",
        BrokerId::Alpaca => "Alpaca refused the saved keys",
        BrokerId::Public => "Public refused the saved secret key",
        BrokerId::Webull => "Webull refused the saved keys",
        BrokerId::Tradestation => "TradeStation ended the sign-in",
        BrokerId::Moomoo => "OpenD isn't signed in",
    }
}

/// How a reconnect finishes: "paste" (E*TRADE's code, Schwab's address: neither API hands it back to an app by itself
/// here), "auto" (IBKR: noticed by the keep-alive once the person has signed in at the gateway) or "form" (a new token
/// or keys in Settings → Data Sources).
pub fn finish_kind(b: BrokerId) -> &'static str {
    match b.flow() {
        Flow::OAuth1 | Flow::OAuth2 => "paste",
        Flow::Gateway => "auto",
        Flow::Key => "form",
    }
}

/// The broker ended the sign-in (its answer refused the token): kept in the credential (the app saves it, so a
/// restart knows), the prompt armed again (once per end), no more requests, and its records dropped so the source label
/// says what serves now (Yahoo). Only a connected broker's sign-in can end; nothing happens otherwise.
///
/// `used`: what the refused request was signed with. The answer to one from before a new sign-in ends nothing.
pub(super) fn ended(b: BrokerId, used: &Creds) {
    let bare = |c: &Creds| Creds(c.0.iter().filter(|(k, _)| !matches!(k.as_str(), ENDED | DISMISSED | "lastUse")).map(|(k, v)| (k.clone(), v.clone())).collect());
    let changed = with_hub(|h| {
        let Some(mut c) = h.creds.get(&b).cloned() else { return false };
        if !usable(b, &c) || c.get(ENDED).is_some() || bare(&c) != bare(used) {
            return false;
        }
        c.set(ENDED, "1");
        c.set(DISMISSED, "");
        h.keep(b, c);
        h.statuses.insert(b, Status::NeedsSignIn(ended_text(b).into()));
        h.served.retain(|_, m| {
            m.retain(|_, s| s != b.title());
            !m.is_empty()
        });
        h.version += 1;
        true
    });
    if changed {
        tokens().clear_prefix(&format!("{}:", b.id()));
    }
}

/// The prompt to show now, if any: the first broker (in the person's order) whose sign-in has ended, that the person
/// hasn't switched off or dismissed the prompt for, and that this device can use (`mobile`: not IBKR).
/// `{"broker","text","detail","button": label | null,"code": the label of the field for what the broker's page gives back |
/// null}`: the button, then the field while someone is at the sign-in.
pub fn reconnect_prompt(mobile: bool) -> Option<Value> {
    let now = now_t();
    with_hub(|h| {
        let b = h.order.iter().copied().find(|b| {
            !(mobile && b.desktop_only().is_some())
                && !h.off.contains(b)
                && matches!(status_in(h, *b, now), Status::NeedsSignIn(_))
                && h.creds.get(b).is_some_and(|c| usable(*b, c) && c.get(DISMISSED).is_none())
        })?;
        let waiting = h.pending.get(&b).is_some_and(|p| now - p.started < SIGN_IN_WAIT);
        Some(prompt_json(b, waiting))
    })
}

/// "E*TRADE not connected", for the chart's source label once the prompt is closed: the brokers whose sign-in has
/// ended and whose prompt the person dismissed (the prompt itself says it for the others), that are switched on and
/// usable on this device. A click on it opens Settings → Data Sources.
pub fn disconnected_warning(mobile: bool) -> Option<String> {
    let now = now_t();
    let names: Vec<&str> = with_hub(|h| {
        h.order
            .iter()
            .copied()
            .filter(|b| {
                !(mobile && b.desktop_only().is_some())
                    && !h.off.contains(b)
                    && matches!(status_in(h, *b, now), Status::NeedsSignIn(_))
                    && h.creds.get(b).is_some_and(|c| usable(*b, c) && c.get(DISMISSED).is_some())
            })
            .map(|b| b.title())
            .collect()
    });
    match names.as_slice() {
        [] => None,
        [one] => Some(format!("{one} not connected")),
        [first, rest @ ..] => Some(format!("{first} and {} more not connected", rest.len())),
    }
}

fn prompt_json(b: BrokerId, waiting: bool) -> Value {
    let then = match finish_kind(b) {
        "paste" => format!("Reconnect opens {}'s page in your browser; approve there and paste what it gives back.", b.title()),
        "auto" => "Reconnect opens the gateway's page in your browser; sign in there and Chartizer switches it back on by itself.".to_string(),
        _ => format!("Reconnect opens Settings → Data Sources to paste a new one from {}.", b.title()),
    };
    json!({
        "broker": b.id(),
        "text": format!("{}. Yahoo fills in until you reconnect.", capitalized(ended_text(b))),
        "detail": then,
        "button": (b.code_label().is_none() || !waiting).then(|| b.reconnect_label()),
        "code": b.code_label().filter(|_| waiting),
    })
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The person closed the prompt: it stays closed until the broker ends a later sign-in (kept in the credential).
pub fn dismiss_prompt(b: BrokerId) {
    with_hub(|h| {
        let Some(mut c) = h.creds.get(&b).cloned() else { return };
        if c.get(ENDED).is_none() || c.get(DISMISSED).is_some() {
            return;
        }
        c.set(DISMISSED, "1");
        h.keep(b, c);
        h.version += 1;
    });
}

/// Reconnect, step 1, from the prompt or Settings: with the keys already in the credential, nothing to type.
/// E*TRADE and Schwab: the broker's approve page (`authorizeUrl`) for the system browser, finished with the pasted code
/// (`finish_oauth`). IBKR: the gateway's page; the keep-alive notices the sign-in and switches it on. Key brokers:
/// `finish: "form"` (the shell opens Settings → Data Sources).
pub fn begin_reconnect(b: BrokerId) -> Result<Value, BrokerError> {
    let now = now_t();
    let c = with_hub(|h| h.creds.get(&b).cloned()).filter(|c| usable(b, c)).ok_or(BrokerError::NotConnected)?;
    let mut out = match b.flow() {
        Flow::OAuth1 | Flow::OAuth2 => {
            let keys: &[&str] = if b.flow() == Flow::OAuth1 { &["consumerKey", "consumerSecret", "sandbox"] } else { &["appKey", "appSecret"] };
            let values: Map<String, Value> = keys.iter().filter_map(|k| c.get(k).map(|v| (k.to_string(), json!(v)))).collect();
            super::begin_oauth(b, &values)?
        }
        Flow::Gateway => {
            let page = ibkr::sign_in_page(&ctx_for(b, c.clone(), now));
            with_hub(|h| {
                h.pending.insert(b, Pending { values: c.clone(), state: String::new(), verifier: None, started: now });
                h.version += 1;
            });
            json!({"authorizeUrl": page, "prompt": "Sign in at the gateway's page in your browser. Chartizer switches Interactive Brokers back on by itself when you have."})
        }
        // moomoo's OpenD has no page to open: the person signs in to OpenD, then clicks Connect.
        Flow::Key if b == BrokerId::Moomoo => {
            json!({"prompt": "Sign in to OpenD on this computer, then click Connect for moomoo in Settings → Data Sources.", "setupUrl": b.setup_url()})
        }
        Flow::Key => json!({"prompt": format!("Paste a new one from {} in Settings → Data Sources.", b.title()), "setupUrl": b.setup_url()}),
    };
    out["finish"] = json!(finish_kind(b));
    Ok(out)
}

/// The keep-alive, called by the shell about once a minute while the app runs (`TICK`; its answer is the delay to the
/// next call) and once at start, off the UI thread (it may wait for the network). Only brokers that are on make
/// requests: E*TRADE renews a token idle for 90 minutes (`etrade::renew_due`), IBKR tickles its gateway; a refusal is
/// the end of the sign-in (`ended`). A gateway reconnect under way is checked every few seconds until the person has
/// signed in (then the broker is connected and switched on again) or 15 minutes pass. Schwab, tastytrade, Tradier and
/// Alpaca need nothing between requests (their access tokens are refreshed when a request needs one).
pub fn tick() -> f64 {
    let now = now_t();
    let mut next = TICK;
    // A sign-in nobody finished is over: its code field goes.
    with_hub(|h| {
        let n = h.pending.len();
        h.pending.retain(|_, p| now - p.started < SIGN_IN_WAIT);
        h.version += u64::from(h.pending.len() < n);
    });
    for b in BrokerId::ALL {
        let (creds, on, pending) = with_hub(|h| {
            (h.creds.get(&b).cloned(), connected_in(h, b, now) && !h.off.contains(&b), h.pending.contains_key(&b))
        });
        let Some(creds) = creds.filter(|c| usable(b, c)) else { continue };
        if b == BrokerId::Ibkr && creds.get(ENDED).is_some() {
            if pending {
                next = TICK_WAITING;
                if ibkr::check_sign_in(&ctx_for(b, creds.clone(), now)).is_ok() {
                    reconnected(b, creds);
                }
            }
            continue;
        }
        if !on {
            continue;
        }
        let ctx = ctx_for(b, creds, now);
        let r = match b {
            BrokerId::Etrade if etrade::renew_due(etrade::last_use(&ctx), now) => etrade::renew(&ctx),
            BrokerId::Ibkr => ibkr::keep_session(&ctx),
            _ => continue,
        };
        super::note_saves(b, &ctx);
        if let Err(e) = r {
            super::failed(b, &ctx, &e);
        }
    }
    next
}

/// A gateway sign-in noticed: the flags cleared (saved), connected and switched on again. Not when the person
/// disconnected or changed it (`was`) meanwhile.
fn reconnected(b: BrokerId, was: Creds) {
    let same = with_hub(|h| {
        if h.creds.get(&b) != Some(&was) {
            return false;
        }
        let mut c = was;
        c.set(ENDED, "");
        c.set(DISMISSED, "");
        h.pending.remove(&b);
        h.keep(b, c);
        true
    });
    if !same {
        return;
    }
    set_status(b, Status::Connected { until: None });
    switch_on(b);
}
