//! Live: `cargo test -p chartizer-data --test members -- --ignored --nocapture` (the tables themselves: baskets.rs).

use chartizer_data::members;

/// Each index has about as many members as its name says, and every sector some.
#[test]
#[ignore]
fn live() {
    let dir = std::env::temp_dir().join(format!("cz-members-{}", std::process::id()));
    chartizer_data::net::set_cache_dir(&dir.display().to_string());
    for (id, name, sector) in chartizer_core::baskets::BASKETS {
        let m = members::of(id).unwrap();
        println!("{name}: {} ({} …)", m.len(), m[0]);
        let about = match id {
            "sp500" => 495..=510,
            "nasdaq100" => 98..=104,
            _ => 10..=110,
        };
        assert!(about.contains(&m.len()) && sector == (about.end() < &500 && id != "nasdaq100"), "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
