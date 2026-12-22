import XCTest
@testable import Chartizer

/// Magnet mode: the button's setting (prefs.json "draw.magnet"), or ⌘ while it is held.
final class MagnetTests: XCTestCase {
    @MainActor func testCommandTurnsMagnetOn() {
        let m = MagnetState.shared, p = LocalPrefs.shared
        let saved = p.bool("draw.magnet")
        func set(_ on: Bool) { p.set(on, forKey: "draw.magnet"); m.reload() }
        defer { m.held = false; set(saved) }
        set(false); m.held = false; XCTAssertFalse(m.active)
        m.held = true; XCTAssertTrue(m.active)
        set(true); XCTAssertTrue(m.active)
        m.held = false; XCTAssertTrue(m.active)
    }
}
