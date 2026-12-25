mod common;
use chartizer_core::sync::merge_json;
use common::*;

#[test]
fn merge_matches_swift() {
    let g = golden("sync.json");
    for c in g["cases"].as_array().unwrap() {
        let lo: Vec<&str> = c["local_only"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        let got = merge_json(c["base"].as_str(), c["local"].as_str().unwrap(), c["remote"].as_str().unwrap(), c["local_newer"].as_bool().unwrap(), &lo)
            .unwrap();
        // Byte for byte the text the Mac wrote.
        assert_eq!(got, c["out"].as_str().unwrap(), "merge {c}");
    }
}
