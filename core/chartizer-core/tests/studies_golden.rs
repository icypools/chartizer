mod common;
use chartizer_core::indicators::{MaKind, PriceSource, Study, StudyKind, StudyStyle};
use common::*;

#[test]
fn studies_match_swift() {
    let g = golden("studies.json");
    let mut checked = 0;
    for c in g["cases"].as_array().unwrap() {
        let kind = StudyKind::from_name(c["kind"].as_str().unwrap()).expect("kind");
        let mut st = Study::new(kind);
        st.params = nums(&c["params"]);
        st.color = c["color"].as_str().unwrap().into();
        let source = c.get("source").and_then(|s| s.as_str()).map(|s| PriceSource::from_name(s).unwrap());
        let ma_type = c.get("ma_type").and_then(|s| s.as_str()).map(|s| MaKind::from_name(s).unwrap());
        if source.is_some() || ma_type.is_some() {
            st.style = Some(StudyStyle { source, ma_type, ..Default::default() });
        }
        let series = c["series"].as_str().unwrap();
        let mut bars = bars(&g["series"][series]);
        let intraday = c["intraday"].as_bool().unwrap();
        // (The answers for intraday volatility are for hourly bars.)
        if kind == StudyKind::Hv && intraday {
            bars.iter_mut().enumerate().for_each(|(i, b)| b.time = i as f64 * 3600.0);
        }
        let o = st.compute(&bars, intraday);
        let want = &c["out"];
        let tag = format!("{} {:?} {series} src={source:?} ma={ma_type:?}", kind.name(), st.params);
        let lines = want["lines"].as_array().unwrap();
        assert_eq!(o.lines.len(), lines.len(), "{tag}: line count");
        for (got, w) in o.lines.iter().zip(lines) {
            let lt = format!("{tag} / {}", got.name);
            assert_eq!(got.name, w["name"].as_str().unwrap(), "{tag}: line name");
            assert_eq!(got.color, w["color"].as_str().unwrap(), "{lt}: color");
            assert_eq!(got.style.name(), w["style"].as_str().unwrap(), "{lt}: style");
            assert_eq!(got.width, num(&w["width"]), "{lt}: width");
            assert_eq!(got.hidden, w["hidden"].as_bool().unwrap(), "{lt}: hidden");
            let wc: Option<Vec<String>> =
                w.get("colors").map(|a| a.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect());
            assert_eq!(got.colors.as_ref().map(|v| v.iter().map(|s| s.to_string()).collect::<Vec<_>>()), wc, "{lt}: colors");
            assert_same(&lt, &got.values, &nums(&w["values"]));
        }
        assert_same(&format!("{tag}: levels"), &o.levels, &nums(&want["levels"]));
        let wr = want.get("range").map(|r| (num(&r[0]), num(&r[1])));
        assert_eq!(o.range, wr, "{tag}: range");
        let wf: Vec<(usize, usize, String)> = want["fills"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| (f[0].as_u64().unwrap() as usize, f[1].as_u64().unwrap() as usize, f[2].as_str().unwrap().into()))
            .collect();
        assert_eq!(o.fills, wf, "{tag}: fills");
        checked += 1;
    }
    assert!(checked > 150, "only {checked} cases");
    println!("{checked} indicator cases match");
}
