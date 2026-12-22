//! Symbol rules (Models.swift, `SymbolMap`): exchange-prefixed symbols ("NASDAQ:AAPL", "COINBASE:BTCUSD") to what
//! each data source expects. Also the US session of a bar time (`USSession`), the crypto market-cap series names
//! (CryptoCap.swift, `CapSeries.of`) and the CFD index names (IndexCFD.swift, the parts that need no settings).
//! Strings are handled per Unicode scalar where Swift counts Characters; the two agree unless combining marks are
//! involved.

use crate::expr::Expr;
use crate::futures::{self, FuturesInfo, Now};
use crate::portfolio::GEO_PREFIX;
use chrono::{TimeZone, Timelike, Utc};
use chrono_tz::America::New_York;

// MARK: - String helpers with Swift's semantics

/// `split(separator: ":")`: empty pieces dropped.
pub(crate) fn split<'a>(s: &'a str, c: char) -> Vec<&'a str> {
    s.split(c).filter(|p| !p.is_empty()).collect()
}
pub(crate) fn count(s: &str) -> usize {
    s.chars().count()
}
pub(crate) fn prefix(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
pub(crate) fn suffix(s: &str, n: usize) -> String {
    s.chars().skip(count(s).saturating_sub(n)).collect()
}
pub(crate) fn drop_first(s: &str, n: usize) -> String {
    s.chars().skip(n).collect()
}
pub(crate) fn drop_last(s: &str, n: usize) -> String {
    s.chars().take(count(s).saturating_sub(n)).collect()
}
/// `trimmingCharacters(in: .whitespaces)`: tab and the space separators (not newlines).
pub(crate) fn trim_ws(s: &str) -> &str {
    s.trim_matches(|c: char| {
        matches!(c, '\t' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
    })
}

// MARK: - SymbolMap

pub const CRYPTO_QUOTES: [&str; 5] = ["USD", "USDT", "USDC", "EUR", "BTC"];

pub const CRYPTO_EXCHANGES: [&str; 17] = [
    "COINBASE", "BINANCE", "BINANCEUS", "KRAKEN", "BITSTAMP", "GEMINI", "CRYPTO", "BITFINEX", "OKX", "BYBIT", "KUCOIN", "MEXC",
    "GATEIO", "BITGET", "HTX", "CRYPTOCOM", "HYPERLIQUID",
];

/// A perpetual futures market: a ".P" suffix (HYPERLIQUID:HYPEUSD.P, OKX:BTCUSDT.P).
pub fn is_perp(raw: &str) -> bool {
    raw.to_uppercase().ends_with(".P")
}

/// Exchange prefix, base and quote of a crypto symbol ("KRAKEN:KASUSD" -> KRAKEN, KAS, USD; "BTC-USD" -> "", BTC, USD).
pub fn crypto_parts(raw: &str) -> Option<(String, String, String)> {
    let r = raw.to_uppercase();
    let body = if r.ends_with(".P") { drop_last(&r, 2) } else { r };
    let parts = split(&body, ':');
    let exch = if parts.len() > 1 { parts[0] } else { "" };
    let sym = parts.last().copied().unwrap_or("");
    if sym.contains('-') {
        let p = split(sym, '-');
        return if p.len() == 2 && CRYPTO_QUOTES.contains(&p[1]) {
            Some((exch.to_string(), p[0].to_string(), p[1].to_string()))
        } else {
            None
        };
    }
    if !CRYPTO_EXCHANGES.contains(&exch) {
        return None;
    }
    for q in ["USDT", "USDC", "USD", "EUR", "BTC"] {
        if sym.ends_with(q) && count(sym) > q.len() {
            return Some((exch.to_string(), drop_last(sym, q.len()), q.to_string()));
        }
    }
    None
}

/// "BASE-QUOTE" (stablecoins shown as USD) if the symbol is crypto, else None.
pub fn crypto_product(raw: &str) -> Option<String> {
    let (_, b, q) = crypto_parts(raw)?;
    Some(format!("{b}-{}", if q == "USDT" || q == "USDC" { "USD" } else { &q }))
}

/// The listing's Yahoo suffix ("KS"); None for a US ticker, an index, an exchange rate, a future, crypto or a formula.
fn listing_suffix(raw: &str) -> Option<&str> {
    let (root, suffix) = raw.trim().rsplit_once('.')?;
    let plain = !root.is_empty() && root.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    (plain && suffix.chars().all(|c| c.is_ascii_uppercase())).then_some(suffix)
}

/// The symbol is priced in a currency without cents: Some(true) when its cheap stocks trade in tenths (yen),
/// Some(false) in whole units only (won).
pub fn centless(raw: &str) -> Option<bool> {
    match listing_suffix(raw)? {
        "KS" | "KQ" => Some(false),
        "T" => Some(true),
        _ => None,
    }
}

/// What the numbers on a symbol's price axis are: a currency ("USD", "KRW", "GBp"), "%" for a yield, "pts" for an
/// index; None when nobody says (a formula's ratio, an economic series, a portfolio). `known`: the currency its quotes
/// gave (names.rs `currency`).
pub fn price_unit(raw: &str, now: Now, known: Option<&str>) -> Option<String> {
    use crate::instrument::AssetClass;
    let u = raw.trim().to_uppercase();
    if u.starts_with("PF:") || u.starts_with("PFGEO:") {
        return None;
    }
    // An exchange rate is in its second currency (USDKRW=X; Yahoo's KRW=X is dollars in won).
    if let Some(pair) = yahoo(&u, now).strip_suffix("=X") {
        return pair.get(pair.len().checked_sub(3)?..).map(str::to_string);
    }
    let i = crate::instrument::Instrument::parse(&u, now)?;
    if i.asset_class == AssetClass::Rate || matches!(u.as_str(), "^TNX" | "^TYX" | "^FVX" | "^IRX" | "TNX" | "TYX" | "FVX" | "IRX") {
        return Some("%".into());
    }
    match i.asset_class {
        AssetClass::Econ => return None,
        // Market caps (CRYPTOCAP:TOTAL).
        _ if cap_series(&u).is_some() => return Some("USD".into()),
        AssetClass::Index => return Some("pts".into()),
        _ if u.starts_with('^') || index_family(&u).is_some() || matches!(u.as_str(), "DXY" | "DX-Y.NYB") => return Some("pts".into()),
        AssetClass::Crypto => return i.currency.clone().map(|c| if c == "USDT" || c == "USDC" { "USD".into() } else { c }),
        _ => {}
    }
    if let Some(k) = known.filter(|k| !k.is_empty()) {
        // Yahoo's name for US cents (grains).
        return Some(if k == "USX" { "US¢".into() } else { k.to_string() });
    }
    if i.asset_class != AssetClass::Equity {
        return None;
    }
    let by_suffix = match listing_suffix(&u) {
        Some("KS" | "KQ") => "KRW",
        Some("T") => "JPY",
        Some("TW" | "TWO") => "TWD",
        Some("HK") => "HKD",
        Some("SS" | "SZ") => "CNY",
        Some("L") => "GBp",
        Some("DE" | "F" | "PA" | "AS" | "MI" | "MC" | "HE") => "EUR",
        Some("SW") => "CHF",
        Some("TO" | "V") => "CAD",
        Some("AX") => "AUD",
        Some("NS" | "BO") => "INR",
        Some("SI") => "SGD",
        Some("SA") => "BRL",
        Some("ST") => "SEK",
        Some("CO") => "DKK",
        Some("OL") => "NOK",
        Some(_) => return None,
        None => "USD",
    };
    Some(by_suffix.into())
}

const CURRENCIES: [&str; 25] = [
    "USD", "EUR", "JPY", "GBP", "CHF", "CAD", "AUD", "NZD", "CNY", "CNH", "HKD", "SGD", "SEK", "NOK", "DKK", "MXN", "ZAR", "TRY",
    "INR", "KRW", "BRL", "PLN", "ILS", "TWD", "THB",
];

pub(crate) fn is_currency(s: &str) -> bool {
    CURRENCIES.contains(&s)
}

/// A commodity's other name as its continuous contract (USOIL → CL1!, SILVER → SI1!, WHEAT → ZW1!; an exchange prefix
/// dropped): the one name every list, flag and search shows for that future. Anything else unchanged.
pub fn contract_symbol(sym: &str) -> String {
    if let Some(n) = index_row_name(sym) {
        return n.to_string();
    }
    if let Some(n) = plain_name(sym) {
        return n;
    }
    let u = sym.to_uppercase();
    let body = u.rsplit(':').next().unwrap_or("");
    match yahoo_alias(body).and_then(|y| y.strip_suffix("=F")) {
        Some(root) => format!("{root}1!"),
        None => sym.to_string(),
    }
}

/// Display symbols that map to a different Yahoo ticker. A name that is also a listed ticker isn't one: GOLD is
/// Gold.com's stock and CORN Teucrium's corn ETF (their futures are GC1! and ZC1!).
pub fn yahoo_alias(sym: &str) -> Option<&'static str> {
    Some(match sym {
        "SPX500" => "^GSPC",
        "NAS100" => "^NDX",
        "US30" => "^DJI",
        "NIKKEI" | "NI225" => "^N225",
        "KOSPI" => "^KS11",
        "MOVE" => "^MOVE",
        "US03MY" => "^IRX",
        "US05Y" => "^FVX",
        "US30Y" => "^TYX",
        "VX1!" => "^VIX",
        "SILVER" => "SI=F",
        "USOIL" => "CL=F",
        "UKOIL" | "SPOTBRENT" => "BZ=F",
        "NATURALGAS" => "NG=F",
        "SOYBEAN" => "ZS=F",
        "WHEAT" => "ZW=F",
        "COPPER" => "HG=F",
        "PLATINUM" => "PL=F",
        _ => return None,
    })
}

/// Yahoo ticker for a stock / ETF / index symbol. `now` picks the Nth nearest futures contract (CL2!).
pub fn yahoo(raw: &str, now: Now) -> String {
    let u = raw.to_uppercase();
    let parts = split(&u, ':');
    let exch = if parts.len() > 1 { parts[0] } else { "" };
    let mut sym = parts.last().copied().unwrap_or("").to_string();
    let index = match sym.as_str() {
        "SPX" => Some("^GSPC"),
        "NDX" => Some("^NDX"),
        "DJI" => Some("^DJI"),
        "VIX" => Some("^VIX"),
        "RUT" => Some("^RUT"),
        "IXIC" => Some("^IXIC"),
        "DXY" => Some("DX-Y.NYB"),
        "US10Y" | "TNX" => Some("^TNX"),
        _ => None,
    };
    if let Some(i) = index {
        if ["SP", "TVC", "CBOE", "NASDAQ", "DJ", "RUSSELL", "INDEX", ""].contains(&exch) {
            return i.to_string();
        }
    }
    if let Some(a) = yahoo_alias(&sym) {
        if exch.is_empty()
            || ["TVC", "CME", "CME_MINI", "CBOT", "COMEX", "NYMEX", "CBOE", "OANDA", "FX", "CAPITALCOM", "INDEX", "PEPPERSTONE", "TOCOM", "KRX"]
                .contains(&exch)
        {
            return a.to_string();
        }
    }
    match exch {
        "TSX" => return sym.replace('.', "-") + ".TO",
        "LSE" => return sym + ".L",
        "HKEX" => return "0".repeat(4usize.saturating_sub(count(&sym))) + &sym + ".HK",
        "SSE" => return sym + ".SS",
        "SZSE" => return sym + ".SZ",
        "KRX" => return sym + ".KS",
        "TSE" => return sym + ".T",
        "EURONEXT" => return sym + ".PA",
        "MIL" => return sym + ".MI",
        "XETR" => return sym + ".DE",
        _ => {}
    }
    if sym.ends_with("1!") {
        return drop_last(&sym, 2) + "=F"; // continuous futures: CL1! -> CL=F
    }
    if let Some(c) = futures::yahoo_contract(&sym, now) {
        return c; // ZCZ6 -> ZCZ26.CBT, CL2! -> CLG27.NYM
    }
    // Currency pairs: EURUSD, FX:GBPJPY -> EURUSD=X.
    if count(&sym) == 6 && is_currency(&prefix(&sym, 3)) && is_currency(&suffix(&sym, 3)) {
        return sym + "=X";
    }
    // BRK.B -> BRK-B, but keep Yahoo's one-letter exchange suffixes (7203.T, VOD.L, SAP.F, ABC.V).
    if let Some(dot) = sym.rfind('.') {
        let after = &sym[dot + 1..];
        if count(after) == 1 && !["T", "L", "F", "V"].contains(&after) {
            sym = sym.replace('.', "-");
        }
    }
    sym
}

/// Series that come from FRED (St. Louis Fed) rather than Yahoo.
pub fn fred_alias(sym: &str) -> Option<&'static str> {
    Some(match sym {
        "US01Y" => "DGS1",
        "US02Y" => "DGS2",
        "US20Y" => "DGS20",
        "DE10Y" => "IRLTLT01DEM156N",
        "JP10Y" => "IRLTLT01JPM156N",
        "GB10Y" => "IRLTLT01GBM156N",
        "IT10Y" => "IRLTLT01ITM156N",
        "FR10Y" => "IRLTLT01FRM156N",
        _ => return None,
    })
}

pub fn fred_series(raw: &str) -> Option<String> {
    let u = raw.to_uppercase();
    let parts = split(&u, ':');
    if parts.len() == 2 && (parts[0] == "FRED" || parts[0] == "ECONOMICS") {
        return Some(parts[1].to_string());
    }
    if parts.len() == 1 { fred_alias(parts[0]).map(String::from) } else { None }
}

/// CNBC symbol for US government bond yields.
pub fn cnbc_us(sym: &str) -> Option<&'static str> {
    Some(match sym {
        "US01MY" | "US1M" => "US1M",
        "US03MY" | "US3M" => "US3M",
        "US06MY" | "US6M" => "US6M",
        "US01Y" | "US1Y" => "US1Y",
        "US02Y" | "US2Y" => "US2Y",
        "US05Y" | "US5Y" => "US5Y",
        "US07Y" | "US7Y" => "US7Y",
        "US10Y" | "TNX" => "US10Y",
        "US20Y" => "US20Y",
        "US30Y" => "US30Y",
        _ => return None,
    })
}

/// CNBC symbol for government bond yields (real OHLC, unlike FRED's daily closes).
pub fn cnbc_symbol(raw: &str) -> Option<String> {
    let u = raw.to_uppercase();
    let parts = split(&u, ':');
    let exch = if parts.len() > 1 { parts[0] } else { "" };
    if !["", "TVC", "CNBC", "BONDS"].contains(&exch) {
        return None;
    }
    let sym = *parts.last()?;
    if let Some(s) = cnbc_us(sym) {
        return Some(s.to_string());
    }
    let p2 = prefix(sym, 2);
    if count(sym) == 5 && sym.ends_with("10Y") && ["DE", "GB", "JP", "FR", "IT", "CA", "AU", "CN"].contains(&p2.as_str()) {
        return Some(format!("{sym}-{p2}"));
    }
    None
}

/// Deribit volatility index currency for DVOL symbols.
pub fn dvol_currency(raw: &str) -> Option<&'static str> {
    let u = raw.to_uppercase();
    if u == "DERIBIT:DVOL" || u == "DVOL" {
        return Some("BTC");
    }
    if u == "DERIBIT:ETHDVOL" || u == "ETHDVOL" {
        return Some("ETH");
    }
    None
}

/// Symbols with no free data source yet (computed crypto market caps).
pub fn unsupported(raw: &str) -> bool {
    let u = raw.to_uppercase();
    u.starts_with("CRYPTOCAP:") && cap_series(&u).is_none()
}

/// The name of a crypto market-cap series ("TOTAL", "BTC.D", "ETH").
pub fn cap_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "TOTAL" => "Crypto total market cap",
        "TOTAL2" => "Crypto market cap excluding BTC",
        "TOTAL3" => "Crypto market cap excluding BTC and ETH",
        "OTHERS" => "Crypto market cap excluding the top 10",
        "BTC.D" => "Bitcoin dominance, %",
        "ETH.D" => "Ether dominance, %",
        "USDT.D" => "Tether dominance, %",
        "USDC.D" => "USD Coin dominance, %",
        "OTHERS.D" => "Dominance of coins outside the top 10, %",
        "BTC" => "Bitcoin market cap",
        "ETH" => "Ether market cap",
        "USDT" => "Tether market cap",
        "USDC" => "USD Coin market cap",
        _ => return None,
    })
}

/// Short name for display: every exchange prefix stripped ("FRED:SOFR - FRED:IORB" -> "SOFR - IORB"), a stock
/// index's broker names as the index ("Nasdaq 100").
pub fn display(raw: &str) -> String {
    // A stock index under any of its broker names: its plain name (NAS100 -> "Nasdaq 100"); the source pill says
    // which market the chart shows.
    if let Some(f) = feed_family(raw).filter(|f| !f.is_commodity()) {
        return f.name.to_string();
    }
    // Its perpetual or cash index added as a row of its own: the index too (the line under it says "Pinned").
    let u = raw.trim().to_uppercase();
    if let Some(f) = INDEX_FAMILIES.iter().find(|f| !f.is_commodity() && f.perp == Some(u.as_str())).or_else(|| IndexFamily::of_pinned_cash(&u)) {
        return f.name.to_string();
    }
    if !raw.contains(':') {
        return raw.to_string();
    }
    // A portfolio: the name the user gave it ("Sixty Forty", not SIXTY_FORTY).
    if let Some((name, geo)) = crate::portfolio::name_of(raw) {
        return if geo { name + " (geometric)" } else { name };
    }
    if raw.to_uppercase().starts_with(GEO_PREFIX) {
        return drop_first(raw, count(GEO_PREFIX)) + " (geometric)";
    }
    // The regex [A-Za-z_]+: — a run of those characters followed by ':' goes, with the colon.
    let c: Vec<char> = raw.chars().collect();
    let word = |x: char| x.is_ascii_alphabetic() || x == '_';
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if word(c[i]) {
            let mut j = i;
            while j < c.len() && word(c[j]) {
                j += 1;
            }
            if j < c.len() && c[j] == ':' {
                i = j + 1;
            } else {
                out.extend(&c[i..j]);
                i = j;
            }
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// A company (stock/ETF on Yahoo) that can have earnings: not an index, future, FX pair, crypto, bond, macro series or
/// formula.
pub fn has_financials(raw: &str, now: Now) -> bool {
    if crypto_product(raw).is_some()
        || cap_series(raw).is_some()
        || cnbc_symbol(raw).is_some()
        || fred_series(raw).is_some()
        || dvol_currency(raw).is_some()
        || Expr::parse(raw).is_some()
        || raw.ends_with('!')
        || FuturesInfo::of(raw, now).is_some()
    {
        return false;
    }
    let y = yahoo(raw, now);
    !y.starts_with('^') && !y.ends_with("=F") && !y.ends_with("=X") && !y.contains("-USD")
}

/// US-listed stock or ETF on Yahoo (has pre/post-market sessions).
pub fn has_extended_session(raw: &str, now: Now) -> bool {
    if crypto_product(raw).is_some()
        || cap_series(raw).is_some()
        || cnbc_symbol(raw).is_some()
        || fred_series(raw).is_some()
        || dvol_currency(raw).is_some()
        || Expr::parse(raw).is_some()
    {
        return false;
    }
    let y = yahoo(raw, now);
    !y.starts_with('^') && !y.ends_with("=F") && !y.ends_with("=X") && !y.contains('.')
}

/// Crypto market-cap series (CryptoCap.swift): "CRYPTOCAP:TOTAL", "CRYPTOCAP:BTC.D", or the bare dominance / TOTAL names.
pub fn cap_series(raw: &str) -> Option<&'static str> {
    const ALL: [&str; 13] = ["TOTAL", "TOTAL2", "TOTAL3", "OTHERS", "BTC.D", "ETH.D", "USDT.D", "USDC.D", "OTHERS.D", "BTC", "ETH", "USDT", "USDC"];
    let up = raw.to_uppercase();
    let u = trim_ws(&up);
    if let Some(rest) = u.strip_prefix("CRYPTOCAP:") {
        return ALL.iter().find(|s| **s == rest).copied();
    }
    let s = ALL.iter().find(|s| **s == u).copied()?;
    if s.ends_with(".D") || ["TOTAL", "TOTAL2", "TOTAL3"].contains(&s) { Some(s) } else { None }
}

// MARK: - US session

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsSession {
    Regular,
    Pre,
    Post,
    Overnight,
}

/// The price that moves the chart's newest bar between reloads (Store.patchLastBar). On an intraday chart (`bar_secs`:
/// the bar's length; 0 on daily and longer) the quote's extended-hours price (`ext`, traded at `ext_time`) when that
/// trade falls inside the newest bar and the regular price (traded at `price_time`) came before the bar: the bar is
/// an extended-hours one. Otherwise the regular price. Decided from the quote's own times, not from hours of the day:
/// without them, the regular price. (Without this the regular close was written over the after-hours candle, and the
/// chart flipped between the two at every reload.)
pub fn live_close(bar_time: f64, bar_secs: f64, price: f64, price_time: Option<f64>, ext: Option<f64>, ext_time: Option<f64>) -> f64 {
    let Some(e) = ext.filter(|e| e.is_finite() && *e > 0.0) else { return price };
    let Some(et) = ext_time.filter(|t| t.is_finite()) else { return price };
    if !(bar_secs > 0.0) || !bar_time.is_finite() {
        return price;
    }
    let in_bar = et >= bar_time && et < bar_time + bar_secs;
    let regular_before = price_time.is_none_or(|t| t < bar_time);
    if in_bar && regular_before { e } else { price }
}

/// The live quote of the chart's symbol, as far as the chart needs it (chartizer_data's Quote; Quote in Models.swift):
/// the regular price and when it traded, the extended-hours price and when it traded, and the session of the
/// source's newest price ("pre", "regular", "post", "overnight", "closed"), each as the source says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveQuote {
    pub price: f64,
    pub time: Option<f64>,
    pub ext: Option<f64>,
    pub ext_time: Option<f64>,
    pub session: Option<String>,
}

impl LiveQuote {
    /// `{"price","time"?,"ext"?,"extTime"?,"session"?}`; None without a price.
    pub fn from_json(v: &serde_json::Value) -> Option<LiveQuote> {
        let n = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).filter(|x| x.is_finite());
        Some(LiveQuote { price: n("price")?, time: n("time"), ext: n("ext"), ext_time: n("extTime"), session: v.get("session").and_then(|s| s.as_str()).map(str::to_string) })
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({"price": self.price, "time": self.time, "ext": self.ext, "extTime": self.ext_time, "session": self.session})
    }
}

/// The extended-hours price a chart whose bars span the whole regular session (daily and longer: `intraday` false)
/// shows as a dotted line beside its regular close, with the session it is from ("pre", "post", "overnight"; None
/// when the source names none). Only when the quote's newest price is an extended-hours one, as the quote itself
/// says: its session is pre-market, after hours or overnight, or its extended-hours trade is later than its regular
/// one. Never in the regular session, never on intraday charts (their newest bar is the extended-hours bar), and not
/// when the price equals the regular close. No hours of the day are involved.
pub fn extended_price(intraday: bool, q: &LiveQuote) -> Option<(f64, Option<String>)> {
    if intraday {
        return None;
    }
    let e = q.ext.filter(|e| e.is_finite() && *e > 0.0)?;
    let session = q.session.as_deref();
    if session == Some("regular") || !(q.price.is_finite() && q.price > 0.0) || e == q.price {
        return None;
    }
    let ext_session = matches!(session, Some("pre" | "post" | "overnight"));
    let newer = match (q.ext_time, q.time) {
        (Some(et), Some(t)) => et > t,
        (Some(_), None) => true,
        _ => false,
    };
    // Both known and the extended trade older than the regular one: the regular price is the newest.
    let older = matches!((q.ext_time, q.time), (Some(et), Some(t)) if et < t);
    (newer || (ext_session && !older)).then(|| (e, session.filter(|_| ext_session).map(str::to_string)))
}

/// The US overnight session's windows (Blue Ocean ATS, where Nasdaq-listed and other NMS stocks and ETFs trade 8 PM to
/// 4 AM New York time, the nights of Sunday to Thursday) that overlap the day before `t` to three days after it, as
/// (start, end) in seconds since 1970. Yahoo's trading periods don't include it, so this is the one table of hours
/// for it (exchange holidays aside: a night without trades just shows no overnight price).
pub fn us_overnight_periods(t: f64) -> Vec<(f64, f64)> {
    use chrono::{Datelike, Duration, Weekday};
    let Some(d) = Utc.timestamp_opt(t.floor() as i64, 0).single() else { return vec![] };
    let day = d.with_timezone(&New_York).date_naive();
    let at = |d: chrono::NaiveDate, h: u32| New_York.from_local_datetime(&d.and_hms_opt(h, 0, 0)?).earliest().map(|x| x.timestamp() as f64);
    (-1..=3)
        .filter_map(|k| {
            let d = day + Duration::days(k);
            if matches!(d.weekday(), Weekday::Fri | Weekday::Sat) {
                return None;
            }
            Some((at(d, 20)?, at(d + Duration::days(1), 4)?))
        })
        .collect()
}

/// Whether `t` falls in the US overnight session (`us_overnight_periods`).
pub fn in_us_overnight(t: f64) -> bool {
    us_overnight_periods(t).iter().any(|(a, b)| t >= *a && t < *b)
}

impl UsSession {
    pub fn name(self) -> &'static str {
        match self {
            UsSession::Regular => "regular",
            UsSession::Pre => "pre",
            UsSession::Post => "post",
            UsSession::Overnight => "overnight",
        }
    }

    /// Regular 9:30–16:00 New York time, pre 4:00–9:30, post 16:00–20:00, else overnight. `t`: seconds since 1970.
    pub fn of(t: f64) -> UsSession {
        let d = Utc.timestamp_opt(t.floor() as i64, 0).unwrap().with_timezone(&New_York);
        match d.hour() * 60 + d.minute() {
            570..=959 => UsSession::Regular,
            240..=569 => UsSession::Pre,
            960..=1199 => UsSession::Post,
            _ => UsSession::Overnight,
        }
    }
}

// MARK: - CFD index names

/// Where a CFD index name's prices come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexKind {
    Perp,
    Futures,
    Cash,
}

impl IndexKind {
    pub const ALL: [IndexKind; 3] = [IndexKind::Perp, IndexKind::Futures, IndexKind::Cash];
    pub fn name(self) -> &'static str {
        match self {
            IndexKind::Perp => "perp",
            IndexKind::Futures => "futures",
            IndexKind::Cash => "cash",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            IndexKind::Perp => "Perpetual",
            IndexKind::Futures => "Futures",
            IndexKind::Cash => "Cash index",
        }
    }
}

/// A stock index under its broker names (NAS100, US500 …) and its markets.
#[derive(Clone, Copy, Debug)]
pub struct IndexFamily {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub cash: &'static str,
    pub futures: Option<&'static str>,
    pub perp: Option<&'static str>,
    /// Where the index is (its flag in a watchlist row).
    pub country: &'static str,
    /// Automatic takes the perpetual even when a connected broker carries the future (the owner's order for the
    /// Asian indices: perpetual, then futures, then the cash index).
    pub perp_first: bool,
}

impl IndexFamily {
    pub fn symbol(&self, k: IndexKind) -> Option<&'static str> {
        match k {
            IndexKind::Perp => self.perp,
            IndexKind::Futures => self.futures,
            IndexKind::Cash => Some(self.cash).filter(|c| !c.is_empty()),
        }
    }
    /// A commodity (WTI, gold …): a future and a perpetual, no cash index.
    pub fn is_commodity(&self) -> bool {
        self.cash.is_empty()
    }
    pub fn kinds(&self) -> Vec<IndexKind> {
        IndexKind::ALL.into_iter().filter(|k| self.symbol(*k).is_some()).collect()
    }
    /// What "Add one source as its own watchlist row" adds: the source's own symbol, the cash index pinned
    /// (TVC:SPX), since plain SPX is the index's one row and follows its source pill.
    pub fn row_symbol(&self, k: IndexKind) -> Option<String> {
        let s = self.symbol(k)?;
        Some(if k == IndexKind::Cash && !self.is_commodity() { format!("{}:{s}", PINNED_CASH) } else { s.to_string() })
    }
    /// The family whose cash index this pinned row is (TVC:SPX), if any.
    pub fn of_pinned_cash(raw: &str) -> Option<&'static IndexFamily> {
        let u = raw.trim().to_uppercase();
        let cash = u.strip_prefix(PINNED_CASH)?.strip_prefix(':')?;
        INDEX_FAMILIES.iter().find(|f| !f.is_commodity() && f.cash == cash)
    }
}

/// The exchange prefix of a cash index added as a row of its own.
const PINNED_CASH: &str = "TVC";

/// HIP-3 market -> the base it's listed under (HYPERLIQUID:<base>USD.P).
pub const HIP3_PERPS: [(&str, &str); 13] = [
    ("xyz:XYZ100", "XYZ100"), ("xyz:SP500", "SP500"), ("xyz:JP225", "JP225"), ("xyz:KR200", "KR200"),
    // Commodities (the commodity families below).
    ("xyz:CL", "CL"), ("xyz:BRENTOIL", "BRENTOIL"), ("xyz:NATGAS", "NATGAS"), ("xyz:GOLD", "GOLD"), ("xyz:SILVER", "SILVER"),
    ("xyz:COPPER", "COPPER"), ("xyz:PLATINUM", "PLATINUM"), ("xyz:PALLADIUM", "PALLADIUM"), ("xyz:HO", "HO"),
];

/// HIP-3 markets that trade only a few times an hour: their quote is the venue's mark price (Hyperliquid's
/// `markPx`, from its oracle and book), polled, not the last trade, and they're not streamed trade by trade. Their
/// bars are Hyperliquid's own candles (last trades): the venue serves no mark-price candles.
pub const HIP3_MARK_QUOTED: [&str; 2] = ["xyz:JP225", "xyz:KR200"];

/// Whether a Hyperliquid market id ("xyz:JP225") is quoted at its mark price.
pub fn hip3_mark_quoted(coin: &str) -> bool {
    HIP3_MARK_QUOTED.contains(&coin)
}

pub const INDEX_FAMILIES: [IndexFamily; 15] = [
    IndexFamily {
        name: "Nasdaq 100",
        aliases: &["NAS100", "US100", "USTEC", "USTECH", "NDX100", "NAS100USD", "USTECH100"],
        cash: "NDX",
        futures: Some("NQ1!"),
        perp: Some("HYPERLIQUID:XYZ100USD.P"),
        country: "US",
        perp_first: false,
    },
    IndexFamily {
        name: "S&P 500",
        aliases: &["SPX500", "US500", "SP500", "USA500", "SPX500USD", "US500USD"],
        cash: "SPX",
        futures: Some("ES1!"),
        perp: Some("HYPERLIQUID:SP500USD.P"),
        country: "US",
        perp_first: false,
    },
    IndexFamily {
        name: "Dow Jones 30",
        aliases: &["US30", "DJ30", "WS30", "USA30", "US30USD"],
        cash: "DJI",
        futures: Some("YM1!"),
        perp: None,
        country: "US",
        perp_first: false,
    },
    IndexFamily {
        name: "Russell 2000",
        aliases: &["US2000", "RUSSELL2000", "US2K", "US2000USD"],
        cash: "RUT",
        futures: Some("RTY1!"),
        perp: None,
        country: "US",
        perp_first: false,
    },
    // Plain NIKKEI / NI225 / ^N225 stay the cash index, KOSPI / ^KS11 the KOSPI Composite: only these names pick.
    IndexFamily {
        name: "Nikkei 225",
        aliases: &["JP225", "JPN225", "NIKKEI225", "JP225USD"],
        cash: "^N225",
        futures: Some("NKD1!"),
        perp: Some("HYPERLIQUID:JP225USD.P"),
        country: "JP",
        perp_first: true,
    },
    IndexFamily {
        name: "KOSPI 200",
        aliases: &["KR200", "KOSPI200", "KR200USD"],
        cash: "^KS200",
        futures: None,
        perp: Some("HYPERLIQUID:KR200USD.P"),
        country: "KR",
        perp_first: true,
    },
    // Commodities: the front-month future (a connected broker's, else Yahoo's, 10 minutes late) or trade.xyz's
    // perpetual on Hyperliquid (live around the clock, history from 2026). No cash market here (`cash` is empty).
    // Automatic stays on the future: a perpetual isn't the front contract (natural gas's stood 13% from NG1! on
    // 2026-12-19) and has a year of history; it is the pick for a live price and the fallback when the future
    // doesn't answer.
    IndexFamily {
        name: "WTI Crude Oil",
        aliases: &["USOIL", "CL1!"],
        cash: "",
        futures: Some("CL1!"),
        perp: Some("HYPERLIQUID:CLUSD.P"),
        country: "",
        perp_first: false,
    },
    IndexFamily {
        name: "Brent Crude Oil",
        aliases: &["UKOIL", "SPOTBRENT", "BZ1!"],
        cash: "",
        futures: Some("BZ1!"),
        perp: Some("HYPERLIQUID:BRENTOILUSD.P"),
        country: "",
        perp_first: false,
    },
    IndexFamily {
        name: "Natural Gas",
        aliases: &["NATURALGAS", "NG1!"],
        cash: "",
        futures: Some("NG1!"),
        perp: Some("HYPERLIQUID:NATGASUSD.P"),
        country: "",
        perp_first: false,
    },
    IndexFamily {
        name: "Gold",
        aliases: &["GC1!"],
        cash: "",
        futures: Some("GC1!"),
        perp: Some("HYPERLIQUID:GOLDUSD.P"),
        country: "",
        perp_first: false,
    },
    IndexFamily {
        name: "Silver",
        aliases: &["SILVER", "SI1!"],
        cash: "",
        futures: Some("SI1!"),
        perp: Some("HYPERLIQUID:SILVERUSD.P"),
        country: "",
        perp_first: false,
    },
    IndexFamily {
        name: "Copper",
        aliases: &["COPPER", "HG1!"],
        cash: "",
        futures: Some("HG1!"),
        perp: Some("HYPERLIQUID:COPPERUSD.P"),
        country: "",
        perp_first: false,
    },
    IndexFamily {
        name: "Platinum",
        aliases: &["PLATINUM", "PL1!"],
        cash: "",
        futures: Some("PL1!"),
        perp: Some("HYPERLIQUID:PLATINUMUSD.P"),
        country: "",
        perp_first: false,
    },
    IndexFamily {
        name: "Palladium",
        aliases: &["PA1!"],
        cash: "",
        futures: Some("PA1!"),
        perp: Some("HYPERLIQUID:PALLADIUMUSD.P"),
        country: "",
        perp_first: false,
    },
    IndexFamily {
        name: "Heating Oil",
        aliases: &["HO1!"],
        cash: "",
        futures: Some("HO1!"),
        perp: Some("HYPERLIQUID:HOUSD.P"),
        country: "",
        perp_first: false,
    },
];

/// Cash indices CNBC serves with their full history where Yahoo keeps only days of it (Yahoo's ^KS200 has
/// intraday bars but no daily ones): (symbol, CNBC's symbol, minutes late, exchange, name, currency).
pub const CNBC_INDICES: [(&str, &str, i64, &str, &str, &str); 1] = [("^KS200", ".KS200", 20, "KRX", "KOSPI 200 Index", "KRW")];

/// CNBC's symbol for a cash index it serves (^KS200 → .KS200); not a bond (`cnbc_symbol`).
pub fn cnbc_index(raw: &str) -> Option<&'static str> {
    let u = raw.trim().to_uppercase();
    CNBC_INDICES.iter().find(|i| i.0 == u).map(|i| i.1)
}

/// The family of an index name, with or without a broker prefix (CAPITALCOM:NAS100, OANDA:NAS100USD).
pub fn index_family(raw: &str) -> Option<&'static IndexFamily> {
    feed_family(raw).filter(|f| !f.is_commodity())
}

/// The family of a name with a choice of markets: an index name (`index_family`) or a commodity's (USOIL, GOLD,
/// CL1!, GC1! …).
pub fn feed_family(raw: &str) -> Option<&'static IndexFamily> {
    let r = raw.to_uppercase();
    if r.ends_with(".P") {
        return None;
    }
    let parts = split(&r, ':');
    if parts.len() > 2 {
        return None;
    }
    let sym = *parts.last()?;
    if parts.len() == 2
        && ![
            "CAPITALCOM", "OANDA", "PEPPERSTONE", "FOREXCOM", "FX", "ICMARKETS", "FPMARKETS", "EIGHTCAP", "BLACKBULL", "VANTAGE", "FXCM", "SAXO",
            "IG", "TVC", "CURRENCYCOM", "TRADENATION", "BITGET",
        ]
        .contains(&parts[0])
    {
        return None;
    }
    INDEX_FAMILIES.iter().find(|f| f.aliases.contains(&sym))
}

/// The app's own name for a symbol typed as Yahoo spells it: ^VIX is VIX, DX-Y.NYB is DXY, EURUSD=X is EURUSD, GC=F is
/// GC1!: a name that maps back to that same Yahoo ticker. None for anything else (a symbol pinned to an exchange too).
pub fn plain_name(raw: &str) -> Option<String> {
    let u = raw.trim().to_uppercase();
    if u.contains(':') {
        return None;
    }
    let now = crate::names::now();
    let candidate = if let Some(r) = u.strip_suffix("=F") {
        format!("{r}1!")
    } else if let Some(r) = u.strip_suffix("=X") {
        r.to_string()
    } else if let Some(r) = u.strip_prefix('^') {
        r.to_string()
    } else if u == "DX-Y.NYB" {
        "DXY".to_string()
    } else {
        return None;
    };
    (candidate != u && !candidate.is_empty() && yahoo(&candidate, now) == u).then_some(candidate)
}

/// The one name a stock index goes by in lists and search (its first alias: SPX500, NAS100, US30, US2000, JP225,
/// KR200), for any of its broker names or its cash index (SPX, ^GSPC, NDX …): the source pill picks perpetual, futures
/// or cash. None for anything else: a symbol pinned to an exchange stays its own row, commodities go by their contract
/// (`contract_symbol`).
pub fn index_row_name(raw: &str) -> Option<&'static str> {
    let f = feed_family(raw).or_else(|| {
        // A cash index pinned to an exchange (TVC:SPX) stays a row of its own.
        let b = raw.trim().to_uppercase();
        if b.contains(':') {
            return None;
        }
        INDEX_FAMILIES.iter().find(|f| !f.is_commodity() && (f.cash == b || f.aliases.iter().any(|a| yahoo_alias(a) == Some(b.as_str()))))
    })?;
    (!f.is_commodity()).then(|| f.aliases[0])
}

/// "Hyperliquid perp (trade.xyz XYZ100)", "CME NQ futures", "Nasdaq 100 cash index".
pub fn index_source_title(f: &IndexFamily, k: IndexKind) -> String {
    match k {
        IndexKind::Perp => {
            let base = f.perp.and_then(crypto_parts).map(|p| p.1).unwrap_or_default();
            if HIP3_PERPS.iter().any(|(coin, b)| *b == base && hip3_mark_quoted(coin)) {
                format!("Hyperliquid perp (trade.xyz {base}, mark price)")
            } else {
                format!("Hyperliquid perp (trade.xyz {base})")
            }
        }
        IndexKind::Futures => {
            let root = f.futures.map(|s| s.replace("1!", "")).unwrap_or_default();
            // A commodity's own exchange (NYMEX CL, COMEX GC); the index futures are CME's.
            let exchange = if f.is_commodity() { crate::futures::ROOTS.iter().find(|r| r.0 == root).map(|r| r.2).unwrap_or("CME") } else { "CME" };
            format!("{exchange} {root} futures")
        }
        IndexKind::Cash => format!("{} cash index", f.name),
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn price_units() {
        let n = crate::names::now();
        let u = |s: &str| price_unit(s, n, None).unwrap_or_default();
        for (s, want) in [
            ("SPY", "USD"), ("BRK-B", "USD"), ("000660.KS", "KRW"), ("7203.T", "JPY"), ("VOD.L", "GBp"), ("SAP.DE", "EUR"),
            ("^GSPC", "pts"), ("^N225", "pts"), ("^TNX", "%"), ("US10Y", "%"), ("COINBASE:BTCUSD", "USD"), ("BTC-USD", "USD"),
            ("USDKRW=X", "KRW"), ("EURUSD", "USD"), ("FRED:UNRATE", ""), ("AAPL/MSFT", ""), ("PF:SIXTY_FORTY", ""),
        ] {
            assert_eq!(u(s), want, "{s}");
        }
        assert_eq!(price_unit("ZC1!", n, Some("USX")).as_deref(), Some("US¢"));
        assert_eq!(price_unit("CL1!", n, Some("USD")).as_deref(), Some("USD"));
    }
}
