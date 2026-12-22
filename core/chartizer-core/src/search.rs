//! Symbol search (Store.swift searchSymbols): built-in instruments, the watchlists, then Yahoo's search, with
//! exchange names and country flags (ExchangeName). The network part lives in chartizer-data.

use crate::futures::{FuturesInfo, Now};
use crate::symbols;
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    pub symbol: String,
    pub name: String,
    pub exchange: String,
    pub kind: String,
}

impl SearchHit {
    pub fn to_json(&self) -> Value {
        json!({"symbol": self.symbol, "display": symbols::display(&self.symbol), "name": self.name, "exchange": self.exchange, "kind": self.kind})
    }
}

/// Common instruments, matched by symbol, name or keywords ("crude", "2 year", "euro"): symbol, name, kind, keywords.
pub const BUILT_IN: &[(&str, &str, &str, &str)] = &[
    ("CL1!", "Crude Oil WTI Futures", "futures", "crude oil wti usoil"),
    ("CRYPTOCAP:TOTAL", "Crypto total market cap", "index", "crypto total market cap"),
    ("CRYPTOCAP:TOTAL2", "Crypto market cap excluding BTC", "index", "crypto total2 altcoins market cap"),
    ("CRYPTOCAP:TOTAL3", "Crypto market cap excluding BTC and ETH", "index", "crypto total3 altcoins market cap"),
    ("CRYPTOCAP:OTHERS", "Crypto market cap excluding the top 10", "index", "crypto others market cap"),
    ("CRYPTOCAP:BTC.D", "Bitcoin dominance, %", "index", "bitcoin btc dominance"),
    ("CRYPTOCAP:ETH.D", "Ether dominance, %", "index", "ether eth dominance"),
    ("CRYPTOCAP:USDT.D", "Tether dominance, %", "index", "tether usdt dominance stablecoin"),
    ("CRYPTOCAP:USDT + CRYPTOCAP:USDC", "USDT + USDC market cap", "index", "stablecoin usdt usdc market cap"),
    ("BZ1!", "Brent Crude Oil Futures", "futures", "brent crude oil ukoil"),
    ("NG1!", "Natural Gas Futures", "futures", "natural gas natgas"),
    ("RB1!", "RBOB Gasoline Futures", "futures", "gasoline rbob"),
    ("GC1!", "Gold Futures", "futures", "gold xau"),
    ("SI1!", "Silver Futures", "futures", "silver xag"),
    ("HG1!", "Copper Futures", "futures", "copper"),
    ("PL1!", "Platinum Futures", "futures", "platinum"),
    ("ZC1!", "Corn Futures", "futures", "corn"),
    ("ZW1!", "Wheat Futures", "futures", "wheat"),
    ("ZS1!", "Soybean Futures", "futures", "soybeans soy"),
    ("KC1!", "Coffee Futures", "futures", "coffee"),
    ("LE1!", "Live Cattle Futures", "futures", "cattle"),
    ("ES1!", "E-mini S&P 500 Futures", "futures", "s&p sp500 spx es"),
    ("NQ1!", "E-mini Nasdaq-100 Futures", "futures", "nasdaq ndx nq"),
    ("YM1!", "E-mini Dow Futures", "futures", "dow"),
    ("RTY1!", "E-mini Russell 2000 Futures", "futures", "russell"),
    ("ZT1!", "2-Year T-Note Futures", "futures", "2 year treasury note"),
    ("ZN1!", "10-Year T-Note Futures", "futures", "10 year treasury note"),
    ("ZB1!", "30-Year T-Bond Futures", "futures", "30 year treasury bond"),
    ("VX1!", "VIX Futures", "futures", "vix volatility"),
    ("SPX", "S&P 500 Index", "index", "s&p sp500"),
    ("NDX", "Nasdaq-100 Index", "index", "nasdaq"),
    ("DJI", "Dow Jones Industrial Average", "index", "dow"),
    ("VIX", "CBOE Volatility Index", "index", "volatility"),
    ("DXY", "US Dollar Index", "index", "dollar"),
    ("US03MY", "US 3-Month Yield", "bond", "3 month 3m treasury bill"),
    ("US01Y", "US 1-Year Yield", "bond", "1 year 1y treasury"),
    ("US02Y", "US 2-Year Yield", "bond", "2 year 2y treasury"),
    ("US05Y", "US 5-Year Yield", "bond", "5 year 5y treasury"),
    ("US10Y", "US 10-Year Yield", "bond", "10 year 10y treasury"),
    ("US20Y", "US 20-Year Yield", "bond", "20 year 20y treasury"),
    ("US30Y", "US 30-Year Yield", "bond", "30 year 30y treasury"),
    ("DE10Y", "Germany 10-Year Yield", "bond", "bund germany"),
    ("JP10Y", "Japan 10-Year Yield", "bond", "jgb japan"),
    ("GB10Y", "UK 10-Year Gilt Yield", "bond", "gilt uk"),
    ("CN10Y", "China 10-Year Yield", "bond", "china"),
    ("EURUSD=X", "Euro / US Dollar", "FX", "euro eur eurusd"),
    ("USDJPY=X", "US Dollar / Japanese Yen", "FX", "yen jpy usdjpy"),
    ("GBPUSD=X", "British Pound / US Dollar", "FX", "pound sterling gbp gbpusd cable"),
    ("COINBASE:BTCUSD", "Bitcoin / US Dollar", "crypto", "bitcoin btc"),
    ("COINBASE:ETHUSD", "Ethereum / US Dollar", "crypto", "ethereum eth"),
    ("COINBASE:SOLUSD", "Solana / US Dollar", "crypto", "solana sol"),
];

/// Common FRED (St. Louis Fed) economic series, found by series id ("unrate", "FRED:UNRATE"), name or keywords
/// ("unemployment rate", "cpi"): series id, name, keywords. Charted as `FRED:<id>`; any other series typed as
/// `FRED:<id>` is offered as is, and FRED's own series search adds the rest where a key is set (chartizer-data fred.rs).
pub const FRED_SERIES: &[(&str, &str, &str)] = &[
    ("UNRATE", "Unemployment Rate", "unemployment rate jobless labor"),
    ("PAYEMS", "All Employees, Total Nonfarm", "nonfarm payrolls nfp jobs employment labor"),
    ("ICSA", "Initial Jobless Claims", "initial jobless claims unemployment insurance weekly"),
    ("CCSA", "Continued Jobless Claims", "continued continuing jobless claims unemployment insurance"),
    ("CIVPART", "Labor Force Participation Rate", "labor force participation"),
    ("JTSJOL", "Job Openings: Total Nonfarm (JOLTS)", "job openings jolts vacancies labor"),
    ("SAHMREALTIME", "Sahm Rule Recession Indicator", "sahm rule recession"),
    ("USREC", "US Recession Indicator (NBER)", "recession nber"),
    ("CPIAUCSL", "Consumer Price Index, All Items", "cpi consumer price index inflation"),
    ("CPILFESL", "Core CPI (less food and energy)", "core cpi consumer price index inflation"),
    ("PCEPI", "PCE Price Index", "pce personal consumption expenditures price inflation"),
    ("PCEPILFE", "Core PCE Price Index", "core pce personal consumption expenditures price inflation"),
    ("PPIACO", "Producer Price Index, All Commodities", "ppi producer price index inflation"),
    ("T5YIE", "5-Year Breakeven Inflation Rate", "breakeven inflation expectations 5 year"),
    ("T10YIE", "10-Year Breakeven Inflation Rate", "breakeven inflation expectations 10 year"),
    ("GDP", "Gross Domestic Product", "gdp gross domestic product output economy"),
    ("GDPC1", "Real Gross Domestic Product", "real gdp gross domestic product output economy"),
    ("A191RL1Q225SBEA", "Real GDP Growth Rate", "real gdp growth rate quarterly economy"),
    ("INDPRO", "Industrial Production Index", "industrial production output manufacturing"),
    ("RSAFS", "Retail Sales", "retail sales consumer spending"),
    ("UMCSENT", "University of Michigan Consumer Sentiment", "consumer sentiment michigan confidence"),
    ("PSAVERT", "Personal Saving Rate", "personal saving savings rate"),
    ("HOUST", "Housing Starts", "housing starts construction homes"),
    ("CSUSHPINSA", "Case-Shiller US Home Price Index", "case shiller home house prices housing"),
    ("MORTGAGE30US", "30-Year Fixed Mortgage Rate", "mortgage rate 30 year housing"),
    ("FEDFUNDS", "Federal Funds Effective Rate (monthly)", "fed funds federal funds rate interest policy"),
    ("DFF", "Federal Funds Effective Rate (daily)", "fed funds federal funds rate interest policy daily"),
    ("SOFR", "Secured Overnight Financing Rate", "sofr overnight financing repo rate"),
    ("IORB", "Interest Rate on Reserve Balances", "iorb interest reserve balances fed rate"),
    ("DGS3MO", "3-Month Treasury Constant Maturity Rate", "treasury 3 month bill yield rate"),
    ("DGS2", "2-Year Treasury Constant Maturity Rate", "treasury 2 year note yield rate"),
    ("DGS10", "10-Year Treasury Constant Maturity Rate", "treasury 10 year note yield rate"),
    ("DGS30", "30-Year Treasury Constant Maturity Rate", "treasury 30 year bond yield rate"),
    ("DFII10", "10-Year TIPS Real Yield", "tips real yield inflation indexed 10 year"),
    ("T10Y2Y", "10-Year minus 2-Year Treasury Spread", "yield curve spread 10y 2y inversion"),
    ("T10Y3M", "10-Year minus 3-Month Treasury Spread", "yield curve spread 10y 3m inversion"),
    ("BAMLH0A0HYM2", "High Yield Bond Spread (ICE BofA OAS)", "high yield junk credit spread oas"),
    ("BAMLC0A0CM", "Investment Grade Bond Spread (ICE BofA OAS)", "investment grade corporate credit spread oas"),
    ("NFCI", "Chicago Fed National Financial Conditions Index", "financial conditions nfci chicago fed"),
    ("STLFSI4", "St. Louis Fed Financial Stress Index", "financial stress index st louis fed"),
    ("M2SL", "M2 Money Supply", "m2 money supply liquidity"),
    ("WALCL", "Fed Total Assets (balance sheet)", "fed balance sheet total assets liquidity qe qt"),
    ("RRPONTSYD", "Overnight Reverse Repurchase Agreements (Fed)", "reverse repo rrp liquidity fed"),
    ("WTREGEN", "Treasury General Account", "treasury general account tga liquidity"),
    ("TOTALSL", "Consumer Credit Outstanding", "consumer credit debt loans"),
    ("GFDEBTN", "Federal Debt: Total Public Debt", "federal debt public debt government deficit"),
    ("DTWEXBGS", "Nominal Broad US Dollar Index", "dollar index broad trade weighted usd"),
    ("VIXCLS", "CBOE Volatility Index (FRED, daily close)", "vix volatility"),
    ("DCOILWTICO", "WTI Crude Oil Spot Price", "crude oil wti spot price"),
    ("IRLTLT01EAM156N", "Euro Area 10-Year Government Bond Yield", "euro area europe 10 year government bond yield"),
];

/// The economic-data hits for a typed query (lowercased `lq`, as typed `raw`): the curated FRED series whose id, name
/// or keywords match, and a `FRED:<id>` (or `ECONOMICS:<id>`) typed in full when no curated series is that one.
fn fred_hits(raw: &str, lq: &str, prefix: impl Fn(&str, &str) -> bool, long_enough: bool) -> Vec<SearchHit> {
    let mut out: Vec<SearchHit> = vec![];
    for (id, name, words) in FRED_SERIES {
        let sym = format!("FRED:{id}");
        if prefix(&id.to_lowercase(), lq) || prefix(&sym.to_lowercase(), lq) || (long_enough && (name.to_lowercase().contains(lq) || words.contains(lq))) {
            out.push(SearchHit { symbol: sym, name: name.to_string(), exchange: "🇺🇸 FRED".into(), kind: "econ".into() });
        }
    }
    let u = raw.to_uppercase();
    if let Some((p, id)) = u.split_once(':') {
        let id_ok = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if (p == "FRED" || p == "ECONOMICS") && id_ok {
            let sym = format!("FRED:{id}");
            if !out.iter().any(|h| h.symbol == sym) {
                let name = FRED_SERIES.iter().find(|r| r.0 == id).map(|r| r.1).unwrap_or("").to_string();
                out.insert(0, SearchHit { symbol: sym, name, exchange: "🇺🇸 FRED".into(), kind: "econ".into() });
            }
        }
    }
    out
}

/// A curated FRED series' name ("FRED:UNRATE" → "Unemployment Rate").
pub fn fred_name(symbol: &str) -> Option<&'static str> {
    let id = symbols::fred_series(symbol)?;
    FRED_SERIES.iter().find(|r| r.0 == id).map(|r| r.1)
}

pub(crate) const BY_CODE: &[(&str, &str, &str)] = &[
    ("NMS", "🇺🇸", "NASDAQ"),
    ("NGM", "🇺🇸", "NASDAQ"),
    ("NCM", "🇺🇸", "NASDAQ"),
    ("NAS", "🇺🇸", "NASDAQ"),
    ("NYQ", "🇺🇸", "NYSE"),
    ("PCX", "🇺🇸", "NYSE Arca"),
    ("ASE", "🇺🇸", "NYSE American"),
    ("BTS", "🇺🇸", "Cboe BZX"),
    ("PNK", "🇺🇸", "OTC"),
    ("OQB", "🇺🇸", "OTC"),
    ("OQX", "🇺🇸", "OTC"),
    ("JPX", "🇯🇵", "Tokyo"),
    ("TYO", "🇯🇵", "Tokyo"),
    ("OSA", "🇯🇵", "Osaka"),
    ("TAI", "🇹🇼", "Taiwan"),
    ("TWO", "🇹🇼", "Taipei Exchange"),
    ("KSC", "🇰🇷", "Korea"),
    ("KOE", "🇰🇷", "KOSDAQ"),
    ("HKG", "🇭🇰", "Hong Kong"),
    ("SHH", "🇨🇳", "Shanghai"),
    ("SHZ", "🇨🇳", "Shenzhen"),
    ("LSE", "🇬🇧", "London"),
    ("IOB", "🇬🇧", "London IOB"),
    ("GER", "🇩🇪", "Xetra"),
    ("FRA", "🇩🇪", "Frankfurt"),
    ("XETRA", "🇩🇪", "Xetra"),
    ("STU", "🇩🇪", "Stuttgart"),
    ("PAR", "🇫🇷", "Euronext Paris"),
    ("AMS", "🇳🇱", "Euronext Amsterdam"),
    ("BRU", "🇧🇪", "Euronext Brussels"),
    ("MIL", "🇮🇹", "Milan"),
    ("MCE", "🇪🇸", "Madrid"),
    ("EBS", "🇨🇭", "SIX Swiss"),
    ("STO", "🇸🇪", "Stockholm"),
    ("CPH", "🇩🇰", "Copenhagen"),
    ("OSL", "🇳🇴", "Oslo"),
    ("HEL", "🇫🇮", "Helsinki"),
    ("TOR", "🇨🇦", "Toronto"),
    ("VAN", "🇨🇦", "TSX Venture"),
    ("CNQ", "🇨🇦", "CSE"),
    ("ASX", "🇦🇺", "ASX"),
    ("NZE", "🇳🇿", "NZX"),
    ("NSI", "🇮🇳", "India NSE"),
    ("BSE", "🇮🇳", "India BSE"),
    ("SES", "🇸🇬", "Singapore"),
    ("SAO", "🇧🇷", "B3 São Paulo"),
    ("MEX", "🇲🇽", "Mexico"),
    ("JNB", "🇿🇦", "Johannesburg"),
    ("TLV", "🇮🇱", "Tel Aviv"),
    ("SAU", "🇸🇦", "Saudi"),
    ("CME", "🇺🇸", "CME"),
    ("NYM", "🇺🇸", "NYMEX"),
    ("CMX", "🇺🇸", "COMEX"),
    ("CBT", "🇺🇸", "CBOT"),
    ("NYB", "🇺🇸", "ICE US"),
    ("ICE", "🇺🇸", "ICE"),
    ("CBO", "🇺🇸", "Cboe"),
    ("CCY", "🌐", "FX"),
    ("CCC", "🌐", "Crypto"),
    ("SNP", "🇺🇸", "S&P"),
    ("DJI", "🇺🇸", "Dow Jones"),
    ("WCB", "🇺🇸", "Cboe"),
    ("NIM", "🇺🇸", "NASDAQ"),
];

pub(crate) const BY_SUFFIX: &[(&str, &str, &str)] = &[
    ("T", "🇯🇵", "Tokyo"),
    ("TW", "🇹🇼", "Taiwan"),
    ("TWO", "🇹🇼", "Taipei Exchange"),
    ("KS", "🇰🇷", "Korea"),
    ("KQ", "🇰🇷", "KOSDAQ"),
    ("HK", "🇭🇰", "Hong Kong"),
    ("SS", "🇨🇳", "Shanghai"),
    ("SZ", "🇨🇳", "Shenzhen"),
    ("L", "🇬🇧", "London"),
    ("DE", "🇩🇪", "Xetra"),
    ("F", "🇩🇪", "Frankfurt"),
    ("PA", "🇫🇷", "Euronext Paris"),
    ("AS", "🇳🇱", "Euronext Amsterdam"),
    ("MI", "🇮🇹", "Milan"),
    ("MC", "🇪🇸", "Madrid"),
    ("SW", "🇨🇭", "SIX Swiss"),
    ("TO", "🇨🇦", "Toronto"),
    ("V", "🇨🇦", "TSX Venture"),
    ("AX", "🇦🇺", "ASX"),
    ("NS", "🇮🇳", "India NSE"),
    ("BO", "🇮🇳", "India BSE"),
    ("SI", "🇸🇬", "Singapore"),
    ("SA", "🇧🇷", "B3 São Paulo"),
    ("ST", "🇸🇪", "Stockholm"),
    ("CO", "🇩🇰", "Copenhagen"),
    ("OL", "🇳🇴", "Oslo"),
    ("HE", "🇫🇮", "Helsinki"),
    ("TA", "🇮🇱", "Tel Aviv"),
];
fn flag(p: &(&str, &str, &str)) -> String {
    format!("{} {}", p.1, p.2)
}

/// Where a symbol trades, as a short name with a country flag ("🇯🇵 Tokyo", "🇺🇸 NASDAQ"). `code` is Yahoo's
/// exchange code when known; otherwise it's worked out from the symbol.
pub fn exchange_name(symbol: &str, code: Option<&str>, display: Option<&str>, now: Now) -> String {
    if let Some(c) = code.map(str::to_uppercase) {
        if let Some(p) = BY_CODE.iter().find(|p| p.0 == c) {
            if c == "CCC" || c == "CCY" {
                return format!("{} {}", p.1, display.unwrap_or(p.2));
            }
            return flag(p);
        }
    }
    if symbols::cap_series(symbol).is_some() {
        return "🌐 CoinMarketCap".into();
    }
    if let Some((exch, _, _)) = symbols::crypto_parts(symbol) {
        let e = if exch.is_empty() { "Crypto".to_string() } else { titlecase(&exch).replace("Okx", "OKX") };
        return format!("🌐 {e}");
    }
    if symbols::dvol_currency(symbol).is_some() {
        return "🌐 Deribit".into();
    }
    if symbols::fred_series(symbol).is_some() {
        return "🇺🇸 FRED".into();
    }
    if symbols::cnbc_symbol(symbol).is_some() {
        return "🌐 Bonds (CNBC)".into();
    }
    let y = symbols::yahoo(symbol, now);
    let fut = FuturesInfo::of(symbol, now).or_else(|| y.strip_suffix("=F").and_then(|r| FuturesInfo::of(&format!("{r}1!"), now)));
    if let Some(f) = fut {
        return format!("🇺🇸 {}", f.exchange);
    }
    if y.ends_with("=F") || symbol.ends_with('!') {
        return format!("🇺🇸 Futures{}", display.map(|d| format!(" · {d}")).unwrap_or_default());
    }
    if y.ends_with("=X") {
        return "🌐 FX".into();
    }
    if let Some(dot) = y.rfind('.') {
        if let Some(p) = BY_SUFFIX.iter().find(|p| p.0 == &y[dot + 1..]) {
            return flag(p);
        }
    }
    if let Some(d) = display.filter(|d| !d.is_empty()) {
        return d.to_string();
    }
    if y.starts_with('^') { "Index".into() } else { String::new() }
}

fn titlecase(s: &str) -> String {
    let l = s.to_lowercase();
    let mut c = l.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The kind of instrument a bare symbol is ("crypto", "bond", "futures", "FX", "index", "econ" or "").
pub fn instrument_kind(s: &str, now: Now) -> &'static str {
    if symbols::crypto_product(s).is_some() {
        return "crypto";
    }
    if symbols::cnbc_symbol(s).is_some() {
        return "bond";
    }
    if s.ends_with("1!") || s.ends_with("2!") || s.ends_with("=F") || FuturesInfo::of(s, now).is_some() {
        return "futures";
    }
    if s.ends_with("=X") {
        return "FX";
    }
    if symbols::yahoo(s, now).starts_with('^') {
        return "index";
    }
    if symbols::fred_series(s).is_some() {
        return "econ";
    }
    ""
}

/// Name of a built-in instrument, e.g. US10Y → "US 10-Year Yield".
pub fn built_in_name(s: &str) -> Option<&'static str> {
    let u = s.to_uppercase();
    BUILT_IN.iter().find(|r| r.0.to_uppercase() == u || symbols::display(r.0).to_uppercase() == u).map(|r| r.1)
}

/// Adds a hit, or gives a known one the name a later source has when it had none.
pub fn add_hit(out: &mut Vec<SearchHit>, h: SearchHit) {
    if let Some(e) = out.iter_mut().find(|e| e.symbol == h.symbol) {
        if e.name.is_empty() && !h.name.is_empty() {
            e.name = h.name;
            e.exchange = h.exchange;
            if e.kind.is_empty() {
                e.kind = h.kind;
            }
        }
    } else {
        out.push(h);
    }
}

/// A typed symbol or formula as a chart's or a compare's symbol: capitals, no spaces.
pub fn typed(raw: &str) -> String {
    raw.split_whitespace().collect::<String>().to_uppercase()
}

/// Which result row Return opens after the list changes (the online answers coming in after the instant ones): the top
/// one, unless the person moved the pick with the arrow keys for this query, then the row with the symbol they moved
/// to (the top one when it is gone). A match the instant list had first must not keep the pick when better ones come.
pub fn pick_after_update(moved_to: Option<&str>, symbols: &[&str]) -> usize {
    moved_to.and_then(|m| symbols.iter().position(|s| *s == m)).unwrap_or(0)
}

#[cfg(test)]
mod pick_tests {
    #[test]
    fn top_unless_moved() {
        // Typed "ANT": the instant list had a watchlist match (name "…Constant Maturity") first; Yahoo's answer puts ANT on top.
        assert_eq!(super::pick_after_update(None, &["ANT", "ANTD", "DGS3MO"]), 0);
        assert_eq!(super::pick_after_update(Some("DGS3MO"), &["ANT", "ANTD", "DGS3MO"]), 2);
        assert_eq!(super::pick_after_update(Some("GONE"), &["ANT"]), 0);
    }
}

/// The instant part of a search: built-in instruments and the watchlists' symbols, with no network.
pub fn search_local(q: &str, watchlist: &[String], now: Now) -> Vec<SearchHit> {
    let raw = q.trim();
    if raw.is_empty() {
        return vec![];
    }
    let lq = raw.to_lowercase();
    let mut out = vec![];
    for (sym, name, kind, words) in BUILT_IN {
        // A stock index's own row comes from its family below.
        if symbols::index_row_name(sym).is_some() {
            continue;
        }
        let disp = symbols::display(sym).to_lowercase();
        if disp.starts_with(&lq)
            || sym.to_lowercase().starts_with(&lq)
            || (lq.chars().count() >= 2 && (name.to_lowercase().contains(&lq) || words.contains(lq.as_str())))
        {
            add_hit(&mut out, SearchHit { symbol: sym.to_string(), name: name.to_string(), exchange: exchange_name(sym, None, None, now), kind: kind.to_string() });
        }
    }
    // The stock indices under their one name (SPX500, shown as "S&P 500"), found by any of their names (US500, SPX, NDX …) or
    // by name; commodities by their contract (UKOIL finds BZ1!).
    if lq.chars().count() >= 2 {
        for f in symbols::INDEX_FAMILIES.iter() {
            let names = f.aliases.iter().copied().chain([f.cash].into_iter().filter(|c| !c.is_empty()));
            if f.name.to_lowercase().contains(&lq) || names.into_iter().any(|a| a.to_lowercase().trim_start_matches('^').starts_with(&lq)) {
                let sym = symbols::contract_symbol(f.aliases[0]);
                if !out.iter().any(|h: &SearchHit| h.symbol == sym) {
                    let name = if f.is_commodity() { f.name.to_string() } else { "Stock index: perpetual, futures or cash".to_string() };
                    add_hit(&mut out, SearchHit { symbol: sym.clone(), name, exchange: exchange_name(&sym, None, None, now), kind: instrument_kind(&sym, now).into() });
                }
            }
        }
    }
    for h in fred_hits(raw, &lq, |s, p| s.starts_with(p), lq.chars().count() >= 2) {
        add_hit(&mut out, h);
    }
    for s in watchlist {
        if s.starts_with("###") || !symbols::display(s).to_lowercase().starts_with(&lq) {
            continue;
        }
        // Futures by what the contract is ("Corn · Dec 2026"), as the watchlist shows them.
        let name = built_in_name(s).map(str::to_string).or_else(|| crate::names::futures_label(s, now)).unwrap_or_default();
        add_hit(&mut out, SearchHit { symbol: s.clone(), name, exchange: exchange_name(s, None, None, now), kind: instrument_kind(s, now).into() });
    }
    out
}

/// Yahoo's search answer (v1/finance/search) as hits: crypto as Coinbase pairs, futures as continuous 1! symbols,
/// option contracts left out.
pub fn parse_yahoo_search(v: &Value, now: Now) -> Vec<SearchHit> {
    let mut out = vec![];
    for q in v["quotes"].as_array().into_iter().flatten() {
        let Some(s) = q["symbol"].as_str() else { continue };
        let ty = q["quoteType"].as_str().unwrap_or("");
        if ty == "OPTION" {
            continue;
        }
        let mut sym = s.to_string();
        let kind = match ty {
            "CRYPTOCURRENCY" => {
                sym = format!("COINBASE:{}", s.replace('-', ""));
                "crypto".to_string()
            }
            "FUTURE" => {
                if let Some(r) = s.strip_suffix("=F") {
                    sym = format!("{r}1!");
                }
                "futures".into()
            }
            "INDEX" => "index".into(),
            "CURRENCY" => "FX".into(),
            "ETF" => "ETF".into(),
            "MUTUALFUND" => "fund".into(),
            "EQUITY" => "stock".into(),
            other => other.to_lowercase(),
        };
        let mut name = q["shortname"].as_str().or(q["longname"].as_str()).unwrap_or("").to_string();
        // "Micro Gold Futures,Feb-2027": the continuous 1! symbol has no fixed month; drop it.
        if kind == "futures" {
            strip_contract_month(&mut name);
        }
        let exchange = exchange_name(s, q["exchange"].as_str(), q["exchDisp"].as_str(), now);
        add_hit(&mut out, SearchHit { symbol: sym, name, exchange, kind });
    }
    out
}

/// "CL1!", "6E1!", "BTC1!": a continuous future typed as root + 1!/2!.
pub fn is_continuous_future(q: &str) -> bool {
    let u = q.to_uppercase();
    let Some(root) = u.strip_suffix("1!").or_else(|| u.strip_suffix("2!")) else { return false };
    (1..=4).contains(&root.len()) && root.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Crypto search hits, one per exchange that lists the coin (Store.search): "BTC / US Dollar" on
/// "🌐 Kraken", perpetuals as "perp".
pub fn crypto_hits(pairs: &[crate::crypto::Pair]) -> Vec<SearchHit> {
    pairs
        .iter()
        .map(|p| SearchHit {
            symbol: p.symbol(),
            name: format!("{} / {}{}", p.base, if p.quote == "USD" { "US Dollar" } else { &p.quote }, if p.perp { " perpetual" } else { "" }),
            exchange: format!("🌐 {}", p.venue.title()),
            kind: if p.perp { "perp" } else { "crypto" }.into(),
        })
        .collect()
}

/// Drops a trailing contract month (",Feb-2027", ", Dec-26") from a futures name, as Swift's
/// `,\s*[A-Z][a-z]{2}-\d{2,4}$` did on the names `JSONSerialization` read (NSStrings, so ICU's rules: `$` also
/// matches before one final line terminator, which stays).
pub fn strip_contract_month(name: &mut String) {
    let body_end = name.len() - final_terminator(name).len();
    let c: Vec<(usize, char)> = name[..body_end].char_indices().collect();
    let digits = c.iter().rev().take_while(|(_, ch)| decimal_digit(*ch)).count().min(5);
    if !(2..=4).contains(&digits) || c.len() < digits + 4 {
        return;
    }
    let m = c.len() - digits;
    let (u, l1, l2, dash) = (c[m - 4].1, c[m - 3].1, c[m - 2].1, c[m - 1].1);
    if dash != '-' || !u.is_ascii_uppercase() || !l1.is_ascii_lowercase() || !l2.is_ascii_lowercase() {
        return;
    }
    let mut i = m - 4;
    while i > 0 && icu_space(c[i - 1].1) {
        i -= 1;
    }
    if i > 0 && c[i - 1].1 == ',' {
        name.replace_range(c[i - 1].0..body_end, "");
    }
}

/// ICU's `\s` (White_Space).
fn icu_space(c: char) -> bool {
    c.is_whitespace()
}

/// The line terminator at the end of `s` that ICU's `$` may stand before ("\r\n", "\n", "\r", …), or "".
fn final_terminator(s: &str) -> &str {
    if s.ends_with("\r\n") {
        return &s[s.len() - 2..];
    }
    match s.chars().last() {
        Some(c @ ('\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')) => &s[s.len() - c.len_utf8()..],
        _ => "",
    }
}

/// ICU's `\d` (Unicode decimal digits, Nd): each script's run of ten.
fn decimal_digit(c: char) -> bool {
    const ZEROS: &[u32] = &[
        0x30, 0x660, 0x6F0, 0x7C0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66, 0xDE6, 0xE50, 0xED0, 0xF20, 0x1040, 0x1090,
        0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80, 0x1A90, 0x1B50, 0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50,
        0xABF0, 0xFF10, 0x104A0, 0x10D30, 0x11066, 0x110F0, 0x11136, 0x111D0, 0x112F0, 0x11450, 0x114D0, 0x11650, 0x116C0, 0x11730,
        0x118E0, 0x11950, 0x11C50, 0x11D50, 0x11DA0, 0x16A60, 0x16AC0, 0x16B50, 0x1E140, 0x1E2F0, 0x1E950, 0x1FBF0,
    ];
    let u = c as u32;
    ZEROS.iter().any(|z| (*z..z + 10).contains(&u)) || (0x1D7CE..=0x1D7FF).contains(&u)
}

// MARK: - The Mac and iOS search, step by step (Store.swift searchSymbols)

/// Swift's `trimmingCharacters(in: .whitespaces)`: tabs and space separators (Zs) at both ends; newlines stay.
pub fn trim_spaces(s: &str) -> &str {
    let sp = |c: char| matches!(c, '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}');
    s.trim_matches(sp)
}

/// Swift's `hasPrefix`, by Characters (a prefix that ends inside a Character doesn't count).
fn has_prefix(s: &str, p: &str) -> bool {
    if !s.starts_with(p) {
        return false;
    }
    if p.is_empty() || s.len() == p.len() {
        return true;
    }
    let next = s[p.len()..].chars().next().unwrap();
    let last = p.chars().last().unwrap();
    !(crate::swift_json::extends(next) || last == '\u{200D}' || (last == '\r' && next == '\n'))
}

fn builtin_matches(sym: &str, name: &str, words: &str, lq: &str) -> bool {
    let disp = symbols::display(sym).to_lowercase();
    has_prefix(&disp, lq)
        || has_prefix(&sym.to_lowercase(), lq)
        || (crate::swift_json::characters(lq).len() >= 2 && (name.to_lowercase().contains(lq) || words.contains(lq)))
}

/// What a typed query matches without the network: the built-in instruments (as hits), the watchlist symbols whose
/// display starts with it (in order, repeats kept: the caller names them), and the continuous future to look up
/// (root + 1!/2! that no built-in matched).
pub struct Matches {
    pub builtin: Vec<SearchHit>,
    pub watchlist: Vec<SearchHit>,
    pub continuous: Option<String>,
}

pub fn matches(q: &str, watchlist: &[String], now: Now) -> Matches {
    let raw = trim_spaces(q);
    if raw.is_empty() {
        return Matches { builtin: vec![], watchlist: vec![], continuous: None };
    }
    let lq = raw.to_lowercase();
    let mut builtin: Vec<SearchHit> = vec![];
    for (sym, name, kind, words) in BUILT_IN {
        // A stock index's own row comes from its family below.
        if symbols::index_row_name(sym).is_some() {
            continue;
        }
        if builtin_matches(sym, name, words, &lq) && !builtin.iter().any(|h| h.symbol == *sym) {
            builtin.push(SearchHit { symbol: sym.to_string(), name: name.to_string(), exchange: exchange_name(sym, None, None, now), kind: kind.to_string() });
        }
    }
    for h in fred_hits(raw, &lq, has_prefix, crate::swift_json::characters(&lq).len() >= 2) {
        if !builtin.iter().any(|b| b.symbol == h.symbol) {
            builtin.push(h);
        }
    }
    let wl = watchlist
        .iter()
        .filter(|s| !s.starts_with("###") && has_prefix(&symbols::display(s).to_lowercase(), &lq))
        .map(|s| SearchHit { symbol: s.clone(), name: String::new(), exchange: exchange_name(s, None, None, now), kind: instrument_kind(s, now).into() })
        .collect();
    let uq = raw.to_uppercase();
    let continuous = (swift_continuous(&uq) && !builtin.iter().any(|h| h.symbol == uq)).then_some(uq);
    Matches { builtin, watchlist: wl, continuous }
}

/// `^[A-Z0-9]{1,4}[12]!$` on the typed query (a Swift String, whose `$` is the very end).
fn swift_continuous(uq: &str) -> bool {
    let Some(root) = uq.strip_suffix("1!").or_else(|| uq.strip_suffix("2!")) else { return false };
    (1..=4).contains(&root.len()) && root.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// The instant results: built-ins, then the named watchlist symbols, each symbol once.
pub fn local(builtin: Vec<SearchHit>, watchlist: Vec<SearchHit>) -> Vec<SearchHit> {
    let mut out: Vec<SearchHit> = vec![];
    for h in builtin.into_iter().chain(watchlist) {
        if !out.iter().any(|e| e.symbol == h.symbol) {
            out.push(h);
        }
    }
    out
}

/// A crypto directory pair as a hit: "BTC / US Dollar" on "🌐 Kraken", perpetuals as "perp".
pub fn crypto_hit(symbol: &str, base: &str, quote: &str, perp: bool, venue_title: &str) -> SearchHit {
    SearchHit {
        symbol: symbol.to_string(),
        name: format!("{} / {}{}", base, if quote == "USD" { "US Dollar" } else { quote }, if perp { " perpetual" } else { "" }),
        exchange: format!("🌐 {venue_title}"),
        kind: if perp { "perp" } else { "crypto" }.into(),
    }
}

/// Yahoo's chart answer for a continuous future as its hit: its short name (else "CL continuous futures") and the
/// exchange it names. None when the answer has no result.
pub fn continuous_hit(uq: &str, chart: &Value, now: Now) -> Option<SearchHit> {
    let res = chart.get("chart")?.as_object()?.get("result")?.as_array()?;
    if !res.iter().all(Value::is_object) {
        return None;
    }
    let meta = res.first()?.get("meta").filter(|m| m.is_object());
    let field = |k: &str| meta.and_then(|m| m[k].as_str());
    let root: String = { let mut c: Vec<char> = uq.chars().collect(); c.truncate(c.len().saturating_sub(2)); c.into_iter().collect() };
    let name = field("shortName").map(str::to_string).unwrap_or_else(|| format!("{root} continuous futures"));
    Some(SearchHit { symbol: uq.to_string(), name, exchange: exchange_name(uq, field("exchangeName"), None, now), kind: "futures".into() })
}

/// Yahoo's search answer as hits in its order, repeats kept; None when it has no list of quotes (as Swift's
/// `as? [[String: Any]]` gave none when one entry isn't an object).
pub fn yahoo_hits(v: &Value, now: Now) -> Option<Vec<SearchHit>> {
    let quotes = v.as_object()?.get("quotes")?.as_array()?;
    if !quotes.iter().all(Value::is_object) {
        return None;
    }
    let mut out = vec![];
    for q in quotes {
        let one = parse_yahoo_search(&json!({ "quotes": [q] }), now);
        out.extend(one);
    }
    Some(out)
}

/// Orders search results (the owner's rule, 2026-12-19): the symbol typed exactly first, then stocks and ETFs, then
/// futures, indexes and the other listed instruments, then crypto and perpetuals; inside a group by how well the
/// hit matches (symbol starts with the query, a word of the name starts with it, anything else). The sort is stable,
/// so the sources' own order (Yahoo's relevance, FRED's popularity) breaks ties.
pub fn rank(hits: &mut [SearchHit], q: &str) {
    let lq = trim_spaces(q).to_lowercase();
    if lq.is_empty() {
        return;
    }
    let key = |h: &SearchHit| -> (u8, u8) {
        let disp = symbols::display(&h.symbol).to_lowercase();
        let sym = h.symbol.to_lowercase();
        // "BTC" typed: COINBASE:BTCUSD is not the symbol itself; "AAPL" or "CL1!" is.
        if disp == lq || sym == lq {
            return (0, 0);
        }
        let group = match h.kind.as_str() {
            "" | "stock" | "ETF" | "fund" | "equity" => 1,
            "crypto" | "perp" => 3,
            _ => 2,
        };
        let bare = sym.rsplit(':').next().unwrap_or(&sym);
        let quality = if disp.starts_with(&lq) || bare.starts_with(&lq) {
            0
        } else if h.name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&lq)) || h.name.to_lowercase().starts_with(&lq) {
            1
        } else {
            2
        };
        (group, quality)
    };
    hits.sort_by_cached_key(key);
}

/// The full search from what was fetched, ranked (`rank`); before ranking in Swift's order: built-ins, the continuous future in front, the named
/// watchlist symbols, crypto, FRED's own series search (with a key), then Yahoo's hits (a hit without a name takes a
/// later one's).
pub fn assemble(
    builtin: Vec<SearchHit>,
    continuous: Option<SearchHit>,
    watchlist: Vec<SearchHit>,
    crypto: Vec<SearchHit>,
    fred: Vec<SearchHit>,
    yahoo: Vec<SearchHit>,
    q: &str,
) -> Vec<SearchHit> {
    let mut out: Vec<SearchHit> = vec![];
    for h in builtin {
        add_hit(&mut out, h);
    }
    if let Some(c) = continuous {
        if !out.iter().any(|h| h.symbol == c.symbol) {
            out.insert(0, c);
        }
    }
    for h in watchlist.into_iter().chain(crypto).chain(fred).chain(yahoo) {
        add_hit(&mut out, h);
    }
    rank(&mut out, q);
    out
}
