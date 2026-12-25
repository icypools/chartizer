//! The disc behind a logo follows its ink: white marks on transparency (QQQ's) show on light themes too.

use chartizer_core::logo::{logo_disc, logo_ink, LogoInk};

/// 24 × 24 straight RGBA: `ink` opaque pixels of grey `v`, the rest transparent.
fn logo(v: u8, ink: usize) -> Vec<u8> {
    (0..576).flat_map(|i| if i < ink { [v, v, v, 255] } else { [0, 0, 0, 0] }).collect()
}

#[test]
fn ink_and_disc() {
    assert_eq!(logo_ink(&logo(255, 244)), LogoInk::Light, "QQQ: white marks, 332 of 576 transparent");
    assert_eq!(logo_ink(&logo(10, 300)), LogoInk::Dark);
    assert_eq!(logo_ink(&logo(150, 300)), LogoInk::Mixed);
    assert_eq!(logo_ink(&logo(255, 576)), LogoInk::Opaque);
    assert_eq!(logo_ink(&logo(0, 0)), LogoInk::Mixed);
    let grey = 66.0 / 255.0;
    assert_eq!(logo_disc(false, LogoInk::Light), (grey, grey, grey, 1.0));
    for i in [LogoInk::Dark, LogoInk::Mixed, LogoInk::Opaque] {
        assert_eq!(logo_disc(false, i), (1.0, 1.0, 1.0, 1.0));
    }
    assert_eq!(logo_disc(true, LogoInk::Dark).3, 0.85);
    assert_eq!(logo_disc(true, LogoInk::Opaque).3, 0.85);
    assert_eq!(logo_disc(true, LogoInk::Light).3, 0.08);
}
