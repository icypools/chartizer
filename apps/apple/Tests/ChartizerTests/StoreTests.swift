import XCTest
@testable import Chartizer

/// The app's windows as the core tells them (Store.swift), offline in the test run's data folder.
@MainActor final class StoreTests: XCTestCase {
    override class func setUp() { if ProcessInfo.processInfo.environment["CHARTIZER_LIVE"] != "1" { setenv("CHARTIZER_OFFLINE", "1", 1) } }

    override func setUpWithError() throws {
        try XCTSkipIf(Platform.dataDir == nil, "run with CHARTIZER_DATA_DIR")
    }

    func testAWindowFollowsTheCore() {
        let s = Core.shared.front
        XCTAssertEqual(Core.shared.windows.count, 1)
        XCTAssertFalse(s.symbol.isEmpty)
        XCTAssertFalse(s.listPanel.list("rows").isEmpty)
        let was = s.interval, touched = s.touched
        s.interval = was == "W" ? "D" : "W"
        XCTAssertNotEqual(s.interval, was)
        XCTAssertGreaterThan(s.touched, touched)
        s.undo()
        XCTAssertEqual(s.interval, was)
        s.symbol = "MSFT"
        XCTAssertEqual(s.chart.symbol, "MSFT")
        s.edit(["cmd": "lock", "on": true])
        XCTAssertTrue(s.drawState.on("locked"))
    }

    func testANewWindowAndClosingIt() {
        let id = RustCore.answer("windowOpen", ["from": Core.shared.front.id]).id, s = Core.shared.store(id)
        XCTAssertEqual(s.symbol, Core.shared.front.symbol)
        s.does("preset", ["preset": ["groups": [2, 2]]])
        XCTAssertEqual(s.charts.count, 4)
        _ = Core.shared.closed(s)
        XCTAssertNil(Core.shared.known(id))
    }

    func testSettingsAreTheCores() {
        XCTAssertEqual(Core.shared.pref("draw.railCollapsed") as? Bool, false)
        Core.shared.setPrefs(["draw.railCollapsed": true])
        XCTAssertEqual(Core.shared.pref("draw.railCollapsed") as? Bool, true)
        Core.shared.setPrefs(["draw.railCollapsed": NSNull()])
        XCTAssertEqual(Core.shared.pref("draw.railCollapsed") as? Bool, false)
    }

    /// A secret the core hands over is kept (a test copy's file, never the Keychain) and given back at the next launch.
    func testSecretsAreKept() {
        Secrets.keep([["account": "test.item", "secret": "abc"]])
        XCTAssertEqual(Keychain.read("test.item"), "abc")
        Secrets.keep([["account": "test.item", "secret": ""]])
        XCTAssertNil(Keychain.read("test.item"))
    }
}
