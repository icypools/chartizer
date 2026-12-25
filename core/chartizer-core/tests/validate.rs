//! The bar-data check (CHARTIZER_VALIDATE) as the Swift app computed it (recorded in
//! tests/fixtures/validate.json): random walks on every checked timeframe with spikes, flat runs, bad candles and
//! out-of-order times injected, close-only series, spacing ties, short and empty series, an error row, and the
//! printed table.

use chartizer_core::validate::{check, table, Row};
use chartizer_core::{Bar, Interval};
use serde_json::{json, Value};

fn num(v: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(v.as_str().unwrap(), 16).unwrap())
}

fn hex(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}

#[test]
fn as_swift_did() {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/validate.json");
    let a: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut rows = vec![];
    for c in a["cases"].as_array().unwrap() {
        let (feed, sym) = (c["feed"].as_str().unwrap(), c["symbol"].as_str().unwrap());
        let iv = Interval::from_name(c["interval"].as_str().unwrap()).unwrap();
        let r = match c["bars"].as_array() {
            Some(b) => {
                let bars: Vec<Bar> = b
                    .iter()
                    .map(|x| Bar { time: num(&x["t"]), open: num(&x["o"]), high: num(&x["h"]), low: num(&x["l"]), close: num(&x["c"]), volume: num(&x["v"]) })
                    .collect();
                check(feed, sym, iv, &bars)
            }
            None => Row { error: c["error"].as_str().map(String::from), ..Row::new(feed, sym, iv) },
        };
        let got = json!({"n": r.n, "span": r.span, "spacing": r.spacing, "flat": hex(r.flat), "bad": r.bad, "order": r.order,
                         "jump": hex(r.jump), "jumpAt": r.jump_at, "spikes": r.spikes, "problems": r.problems()});
        assert_eq!(got, c["row"], "{feed} {sym}");
        rows.push(r);
    }
    assert_eq!(table(&rows), a["table"].as_str().unwrap());
}
