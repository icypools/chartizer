use chartizer_core::curve_view::{self, index_at, parse_overlays, toggled, CurveContract, Overlay};
use chartizer_core::futures::{CurveSpec, Now};
use chartizer_core::timezones::exchange_zone;

#[test]
fn demo_curve_view() {
    let now = 1.765e9;
    let spec = CurveSpec::of("CL1!", Now::new(now, exchange_zone("CL1!"))).unwrap();
    let cs = curve_view::demo(&spec, now);
    assert_eq!(cs.len(), 24);
    let v = curve_view::view(Some(&spec), &cs, &parse_overlays("1Y,1M"), now, 860.0, 300.0, true, Some(3));
    assert_eq!(v["title"], "WTI Crude Oil Futures Curve");
    assert_eq!(v["summary"][3][1], "Contango");
    assert_eq!(v["overlays"][1]["on"], true);
    assert_eq!(v["overlays"][0]["on"], false);
    assert_eq!(v["tip"]["lines"].as_array().unwrap().len(), 3);
    assert_eq!(v["tip"]["text"].as_str().unwrap().lines().count(), 4);
    assert_eq!(v["table"]["rows"].as_array().unwrap().len(), 24);
    assert!(v["empty"].is_null());
}

#[test]
fn closes_labels_and_hit_testing() {
    let c = CurveContract { symbol: "CLF27.NYM".into(), month: 1_798_761_600.0, last: 70.0, closes: vec![(100.0, 60.0), (200.0, 65.0)] };
    assert_eq!(c.label(), "Jan '27");
    assert_eq!(c.close_on_or_before(150.0), Some(60.0));
    assert_eq!(c.close_on_or_before(50.0), None);
    assert_eq!(parse_overlays("3M, 1W"), vec![Overlay::W1, Overlay::M3]);
    assert_eq!(toggled("1M", "1Y"), "1M,1Y");
    assert_eq!(toggled("1Y,1M", "1M"), "1Y");
    assert_eq!(toggled("1M", "1M"), "");
    // 3 contracts over 860 wide: dots at 24, 410, 796.
    assert_eq!(index_at(3, 860.0, 30.0), Some(0));
    assert_eq!(index_at(3, 860.0, 400.0), Some(1));
    assert_eq!(index_at(3, 860.0, 1300.0), None);
    let v = curve_view::view(None, &[c], &[], 0.0, 400.0, 200.0, false, None);
    assert!(v["empty"].is_string());
}
