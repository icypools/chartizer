import XCTest
@testable import Chartizer

/// Magnet mode: the point a drawing gets is the snapped high/low/open/close that was previewed, wherever the click
/// event reports the pointer, and the bar under the pointer is the nearest one (bars are centred on their index).
final class MagnetTests: XCTestCase {
    @MainActor func testCommandFlipsMagnetMode() {
        let m = MagnetState.shared
        let saved = m.mode
        defer { m.mode = saved; m.held = false }
        m.mode = false; m.held = false; XCTAssertFalse(m.active)
        m.held = true; XCTAssertTrue(m.active)
        m.mode = true; XCTAssertFalse(m.active)        // with magnet mode on, ⌘ places freely
        m.held = false; XCTAssertTrue(m.active)
    }
}
