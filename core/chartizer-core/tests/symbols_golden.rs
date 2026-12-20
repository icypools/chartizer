mod common;
use chartizer_core::futures::{self, CurveSpec, CurveStructure, FuturesInfo, Now};
use chartizer_core::instrument::{
    occ_parse, swift_description, translator_named, translators, ETradeTranslator, IbkrTranslator, Instrument,
};
use chartizer_core::symbols::{self as sm, IndexFamily, IndexKind, UsSession, INDEX_FAMILIES};
use common::*;
use serde_json::{json, Value};

fn opt(s: Option<impl Into<String>>) -> Value {
    s.map(|x| Value::String(x.into())).unwrap_or(Value::Null)
}

fn hex(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}

/// The same shape the Swift exporter writes: absent fields left out.
fn inst(i: Option<&Instrument>) -> Value {
    let Some(i) = i else { return Value::Null };
    let mut m = serde_json::Map::new();
    let mut put = |k: &str, v: Value| {
        if !v.is_null() {
            m.insert(k.into(), v);
        }
    };
    put("class", json!(i.asset_class.name()));
    put("root", json!(i.root));
    put("venue", opt(i.venue.clone()));
    put("currency", opt(i.currency.clone()));
    put("continuous", i.continuous.map(|x| json!(x)).unwrap_or(Value::Null));
    put("contract_month", i.contract_month.map(|x| json!(x)).unwrap_or(Value::Null));
    put("contract_year", i.contract_year.map(|x| json!(x)).unwrap_or(Value::Null));
    put("expiry", opt(i.expiry.clone()));
    put("right", opt(i.right.map(|r| r.code())));
    put("strike", opt(i.strike.map(hex)));
    put("perp", if i.perp { json!(true) } else { Value::Null });
    put("symbol", json!(i.symbol()));
    put("occ", opt(chartizer_core::instrument::occ_symbol(i, false)));
    put("occ_padded", opt(chartizer_core::instrument::occ_symbol(i, true)));
    Value::Object(m)
}

fn fut(f: Option<FuturesInfo>) -> Value {
    let Some(f) = f else { return Value::Null };
    json!({"root": f.root, "name": f.name, "exchange": f.exchange, "month": opt(f.month.clone()),
           "nth": f.nth.map(|x| json!(x)).unwrap_or(Value::Null),
           "contract": f.contract.map(|(m, y)| json!([m, y])).unwrap_or(Value::Null), "label": f.label()})
}

fn curve(c: Option<CurveSpec>) -> Value {
    let Some(c) = c else { return Value::Null };
    json!({"root": c.root, "exchange": c.exchange, "name": c.name, "months": c.months, "count": c.count})
}

fn check(tag: &str, got: Value, want: &Value) {
    assert_eq!(&got, want, "{tag}");
}

#[test]
fn symbols_match_swift() {
    let g = golden("symbols.json");
    let tz: chrono_tz::Tz = g["tz"].as_str().unwrap().parse().unwrap();
    let now = Now::new(num(&g["now"]), tz);

    for r in g["symbols"].as_array().unwrap() {
        let raw = r["raw"].as_str().unwrap();
        let t = |k: &str| format!("{raw:?}: {k}");
        check(&t("is_perp"), json!(sm::is_perp(raw)), &r["is_perp"]);
        check(&t("crypto_parts"), sm::crypto_parts(raw).map(|(a, b, c)| json!([a, b, c])).unwrap_or(Value::Null), &r["crypto_parts"]);
        check(&t("crypto_product"), opt(sm::crypto_product(raw)), &r["crypto_product"]);
        check(&t("yahoo"), json!(sm::yahoo(raw, now)), &r["yahoo"]);
        check(&t("fred"), opt(sm::fred_series(raw)), &r["fred"]);
        check(&t("cnbc"), opt(sm::cnbc_symbol(raw)), &r["cnbc"]);
        check(&t("dvol"), opt(sm::dvol_currency(raw)), &r["dvol"]);
        check(&t("unsupported"), json!(sm::unsupported(raw)), &r["unsupported"]);
        check(&t("display"), json!(sm::display(raw)), &r["display"]);
        check(&t("has_financials"), json!(sm::has_financials(raw, now)), &r["has_financials"]);
        check(&t("has_extended"), json!(sm::has_extended_session(raw, now)), &r["has_extended"]);
        check(&t("multiplier"), json!(hex(futures::multiplier(raw, now))), &r["multiplier"]);
        check(&t("cap"), opt(sm::cap_series(raw)), &r["cap"]);
        check(&t("futures"), fut(FuturesInfo::of(raw, now)), &r["futures"]);
        check(&t("yahoo_contract"), opt(futures::yahoo_contract(raw, now)), &r["yahoo_contract"]);
        check(&t("curve"), curve(CurveSpec::of(raw, now)), &r["curve"]);
        check(&t("index_family"), opt(sm::index_family(raw).map(|f| f.name)), &r["index_family"]);
        check(&t("occ"), inst(occ_parse(raw).as_ref()), &r["occ"]);
        let i = Instrument::parse(raw, now);
        check(&t("instrument"), inst(i.as_ref()), &r["instrument"]);
        check(&t("reparsed"), inst(i.as_ref().and_then(|i| Instrument::parse(&i.symbol(), now)).as_ref()), &r["reparsed"]);
        for tr in translators() {
            let w = &r["translators"][tr.provider()];
            let tt = |k: &str| format!("{raw:?}: {} {k}", tr.provider());
            check(&tt("from"), inst(tr.instrument(raw, now).as_ref()), &w["from"]);
            let Some(i) = &i else {
                assert!(w.get("symbol").is_none(), "{}", tt("symbol"));
                continue;
            };
            let s = tr.symbol(i, now);
            check(&tt("symbol"), opt(s.clone()), &w["symbol"]);
            check(&tt("lookup"), json!(tr.needs_lookup(i)), &w["lookup"]);
            check(&tt("back"), inst(s.and_then(|s| tr.instrument(&s, now)).as_ref()), &w["back"]);
            if tr.provider() == "IBKR" {
                check(&tt("key"), IbkrTranslator.search_key(i).map(|k| json!(k)).unwrap_or(Value::Null), &w["key"]);
            }
        }
    }

    for c in g["contracts"].as_array().unwrap() {
        let raw = c["raw"].as_str().unwrap();
        let t = num(&c["t"]);
        check(&format!("yahoo_contract({raw}, {t})"), opt(futures::yahoo_contract(raw, Now::new(t, tz))), &c["out"]);
    }

    for c in g["curves"].as_array().unwrap() {
        let root = c["root"].as_str().unwrap();
        let t = num(&c["t"]);
        let spec = CurveSpec::of(&format!("{root}1!"), now).unwrap();
        let got: Vec<Value> = spec.contracts(t).into_iter().map(|(s, m)| json!([s, hex(m)])).collect();
        check(&format!("contracts({root}, {t})"), Value::Array(got), &c["out"]);
    }

    for s in g["sessions"].as_array().unwrap() {
        let t = num(&s["t"]);
        assert_eq!(UsSession::of(t).name(), s["s"].as_str().unwrap(), "session at {t}");
    }

    for s in g["structures"].as_array().unwrap() {
        let p = nums(&s["prices"]);
        let c = CurveStructure::new(&p);
        check(&format!("structure {p:?}"), json!({"label": c.label, "up": c.up, "down": c.down, "flat": c.flat}),
              &json!({"label": s["label"], "up": s["up"], "down": s["down"], "flat": s["flat"]}));
    }

    for d in g["doubles"].as_array().unwrap() {
        let x = num(&d["x"]);
        assert_eq!(swift_description(x), d["desc"].as_str().unwrap(), "description of {x:e}");
        if let Some(e) = d.get("etrade") {
            assert_eq!(ETradeTranslator::strike(x), e.as_str().unwrap(), "E*TRADE strike {x:e}");
        }
    }

    // Families added after the recording (declared here, checked in tests/index_families.rs); the recorded ones
    // must answer as recorded.
    const ADDED: [&str; 11] = [
        "Nikkei 225", "KOSPI 200", "WTI Crude Oil", "Brent Crude Oil", "Natural Gas", "Gold", "Silver", "Copper", "Platinum", "Palladium", "Heating Oil",
    ];
    let recorded: Vec<&IndexFamily> = INDEX_FAMILIES.iter().filter(|f| !ADDED.contains(&f.name)).collect();
    assert_eq!(recorded.len() + ADDED.len(), INDEX_FAMILIES.len());
    let titles = g["index_titles"].as_array().unwrap();
    let mut k = 0;
    for f in recorded.iter().copied() {
        for kind in IndexKind::ALL {
            let w = &titles[k];
            k += 1;
            assert_eq!((f.name, kind.name()), (w["family"].as_str().unwrap(), w["kind"].as_str().unwrap()));
            assert_eq!(sm::index_source_title(f, kind), w["title"].as_str().unwrap(), "{} {}", f.name, kind.name());
        }
    }
    assert_eq!(k, titles.len());
    let fams: Vec<Value> = recorded
        .iter()
        .map(|f| {
            json!({"name": f.name, "kinds": f.kinds().iter().map(|k| k.name()).collect::<Vec<_>>(),
                   "symbols": IndexKind::ALL.iter().map(|k| opt(f.symbol(*k))).collect::<Vec<_>>()})
        })
        .collect();
    check("families", Value::Array(fams), &g["families"]);

    for n in g["named"].as_array().unwrap() {
        let name = n["name"].as_str().unwrap();
        check(&format!("named {name:?}"), opt(translator_named(name).map(|t| t.provider())), &n["provider"]);
    }
}
