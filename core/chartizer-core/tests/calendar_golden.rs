mod common;
use chartizer_core::indicators::{Study, StudyKind};
use chartizer_core::vwap::VwapOptions;
use chartizer_core::{calendar, volume_profile as vp, Interval};
use common::*;
use serde_json::Value;

fn iv(v: &Value) -> Interval {
    Interval::from_name(v.as_str().unwrap()).unwrap()
}

fn check_profile(tag: &str, got: Option<&vp::Profile>, want: &Value) {
    if want.is_null() {
        assert!(got.is_none(), "{tag}: Swift has no profile");
        return;
    }
    let p = got.unwrap_or_else(|| panic!("{tag}: no profile"));
    assert_eq!(p.start, num(&want["start"]), "{tag}: start");
    assert_eq!(p.end, num(&want["end"]), "{tag}: end");
    assert_eq!(p.lo, num(&want["lo"]), "{tag}: lo");
    assert_eq!(p.step, num(&want["step"]), "{tag}: step");
    assert_same(&format!("{tag}: up"), &p.rows.iter().map(|r| r.up).collect::<Vec<_>>(), &nums(&want["up"]));
    assert_same(&format!("{tag}: down"), &p.rows.iter().map(|r| r.down).collect::<Vec<_>>(), &nums(&want["down"]));
    assert_eq!(p.poc as u64, want["poc"].as_u64().unwrap(), "{tag}: poc");
    assert_eq!(p.va_low as u64, want["va_low"].as_u64().unwrap(), "{tag}: va_low");
    assert_eq!(p.va_high as u64, want["va_high"].as_u64().unwrap(), "{tag}: va_high");
}

fn check_output(tag: &str, o: &chartizer_core::indicators::StudyOutput, want: &Value) {
    let lines = want["lines"].as_array().unwrap();
    assert_eq!(o.lines.len(), lines.len(), "{tag}: line count");
    for (g, w) in o.lines.iter().zip(lines) {
        assert_eq!(g.name, w["name"].as_str().unwrap(), "{tag}: name");
        assert_eq!(g.style.name(), w["style"].as_str().unwrap(), "{tag}: style");
        assert_eq!(g.width, num(&w["width"]), "{tag}: width");
        assert_same(&format!("{tag} / {}", g.name), &g.values, &nums(&w["values"]));
    }
    let wf: Vec<(usize, usize)> =
        want["fills"].as_array().unwrap().iter().map(|f| (f[0].as_u64().unwrap() as usize, f[1].as_u64().unwrap() as usize)).collect();
    assert_eq!(o.fills.iter().map(|f| (f.0, f.1)).collect::<Vec<_>>(), wf, "{tag}: fills");
}

#[test]
fn calendar_vwap_and_profiles_match_swift() {
    let g = golden("calendar.json");
    let series = |name: &str| bars(&g["series"][name]);
    let zone = |v: &Value| if v["utc"] == true { chrono_tz::UTC } else { chrono_tz::America::New_York };

    for s in g["starts"].as_array().unwrap() {
        let (t, i, tz) = (num(&s["t"]), iv(&s["interval"]), zone(s));
        assert_eq!(calendar::period_start(t, i, tz), num(&s["start"]), "period_start({t}, {}, {tz})", i.name());
    }

    for c in g["vwap"].as_array().unwrap() {
        let mut st = Study::new(StudyKind::Vwap);
        st.params = nums(&c["params"]);
        if c.get("legacy").is_some() {
            st.vwap = None;
        } else {
            st.vwap = Some(VwapOptions {
                anchor: c["anchor"].as_str().map(String::from),
                bands: c["bands"].as_array().unwrap().iter().map(|b| b.as_bool().unwrap()).collect(),
                fill: c["fill"].as_bool().unwrap(),
            });
        }
        let name = c["series"].as_str().unwrap();
        let o = st.compute_sessions(&series(name), c["intraday"].as_bool().unwrap(), c["utc"] == true, zone(c));
        check_output(&format!("vwap {name} {:?} utc {}", c["anchor"], c["utc"]), &o, &c["out"]);
    }

    let daily = series("daily");
    for b in g["builds"].as_array().unwrap() {
        let from = b.get("from").map(num);
        let to = b.get("to").map(num);
        let p = vp::build(&daily, b["rows"].as_i64().unwrap(), num(&b["va"]), from, to);
        check_profile(&format!("build rows {} va {}", b["rows"], num(&b["va"])), p.as_ref(), &b["out"]);
    }

    for f in g["fixed"].as_array().unwrap() {
        let chart = series(f["chart"].as_str().unwrap());
        let fine_name = f["fine"].as_str().unwrap();
        let fine = if fine_name.is_empty() { None } else { Some(series(fine_name)) };
        let ps = vp::fixed(&chart, fine.as_deref(), iv(&f["interval"]), iv(&f["period"]), 24, 70.0, zone(f));
        let want = f["out"].as_array().unwrap();
        let tag = format!("fixed {} {} fine {fine_name} period {} utc {}", f["chart"], f["interval"], f["period"], f["utc"]);
        assert_eq!(ps.len(), want.len(), "{tag}: profile count");
        for (k, (p, w)) in ps.iter().zip(want).enumerate() {
            check_profile(&format!("{tag} #{k}"), Some(p), w);
        }
    }

    for m in g["meta"].as_array().unwrap() {
        let i = iv(&m["interval"]);
        assert_eq!(vp::default_period(i).name(), m["default_period"].as_str().unwrap(), "default period {}", i.name());
        assert_eq!(vp::span(i), num(&m["span"]), "span {}", i.name());
        let sources: Vec<&str> = vp::PERIODS.iter().map(|p| vp::source(*p, i).map(|x| x.name()).unwrap_or("")).collect();
        let want: Vec<&str> = m["sources"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        assert_eq!(sources, want, "sources for {}", i.name());
    }
}

#[test]
fn band_labels_like_swift() {
    use chartizer_core::format::printf_g;
    for (x, s) in [(1.0, "1"), (1.5, "1.5"), (2.25, "2.25"), (0.75, "0.75"), (3.0, "3"), (100.0, "100"), (0.1, "0.1"), (1234567.0, "1.23457e+06")] {
        assert_eq!(printf_g(x, 6), s);
    }
}
