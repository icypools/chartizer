import XCTest
@testable import Chartizer

/// The MCP tool list the Mac serves (names, descriptions, input schemas, mutates) comes from the Rust core's registry
/// (CoreControl.tools). core/chartizer-ffi/tests/fixtures/swift-tools.json holds the list as the Mac served it when
/// Control.swift still defined it; this test fails when the served list moves away from it (a deliberate change:
/// `RECORD_SWIFT_TOOLS=1 swift test --filter ControlToolsTests` rewrites the file). Every tool has a runner: the core,
/// or an AppCommand here.
@MainActor final class ControlToolsTests: XCTestCase {
    static var fixture: URL {
        URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../../core/chartizer-ffi/tests/fixtures/swift-tools.json").standardizedFileURL
    }

    func testToolListMatchesFixture() throws {
        let tools = CoreControl.tools.sorted { ($0["name"] as? String ?? "") < ($1["name"] as? String ?? "") }
        let data = try JSONSerialization.data(withJSONObject: tools, options: [.prettyPrinted, .sortedKeys])
        if ProcessInfo.processInfo.environment["RECORD_SWIFT_TOOLS"] != nil {
            try (data + Data("\n".utf8)).write(to: Self.fixture)
            return
        }
        let recorded = try JSONSerialization.jsonObject(with: Data(contentsOf: Self.fixture)) as! [[String: Any]]
        let now = try JSONSerialization.jsonObject(with: data) as! [[String: Any]]
        XCTAssertEqual(recorded.count, now.count)
        for (a, b) in zip(recorded, now) { XCTAssertEqual(a as NSDictionary, b as NSDictionary, "\(b["name"] ?? "")") }
    }

    func testEveryToolRuns() {
        let names = Set(CoreControl.tools.compactMap { $0["name"] as? String })
        let here = Set(AppCommands.all.map(\.name))
        let core: Set<String> = CoreControl.runByCore.union(CoreControl.runOnChart).union(CoreControl.runOnHistory)
        XCTAssertEqual(names.subtracting(here).subtracting(core), [], "tools nothing runs")
        XCTAssertEqual(here.subtracting(names), [], "commands the core doesn't list")
        XCTAssertEqual(here.intersection(CoreControl.runByCore), [], "run twice")
        XCTAssertEqual(here.intersection(CoreControl.runOnChart), [], "run twice")
        XCTAssertEqual(CoreControl.runByCore.intersection(CoreControl.runOnChart), [], "run twice")
        XCTAssertEqual(here.intersection(CoreControl.runOnHistory), [], "run twice")
        XCTAssertTrue(CoreControl.runByCore.allSatisfy { !CoreControl.mutates($0) })
    }

    func testArgumentChecks() throws {
        XCTAssertThrowsError(try CoreControl.check("get_zoom", ["bogus": 1])) {
            XCTAssertEqual(String(describing: $0), "get_zoom doesn't take bogus; it takes: chart")
        }
        XCTAssertThrowsError(try CoreControl.check("nope", [:])) { XCTAssertEqual(String(describing: $0), "Unknown command nope") }
        // The app's own rules check the rest: the arguments come back as given.
        XCTAssertEqual(try CoreControl.check("set_pane_interval", ["timeframe": "1d", "chart": 2.0])["timeframe"] as? String, "1d")
    }
}

/// What an agent can reach never includes secrets or the AI-control switch.
@MainActor final class ControlSecretsTests: XCTestCase {
    func testNoToolSetsSecrets() {
        let text = String(describing: CoreControl.tools).lowercased()
        for word in ["aicontrol", "ai_control\"", "password", "fred_key\"", "api_key", "secret"] {
            XCTAssertFalse(text.contains(word), word)
        }
        XCTAssertFalse(CoreControl.runByCore.contains("set_setting"))
    }

    /// The core's settings runner (control/mac_settings.rs) as the Mac drives it: whether keys, the
    /// FRED key and the AI-control switch are set can be read, never their values, and none of them can be changed.
    func testSettingsKeepSecrets() {
        let settings: [String: Any] = ["fred_key_set": true, "ai_control": true, "flash_ticks": false]
        func run(_ name: String, _ args: [String: Any]) -> [String: Any] {
            CoreControl.call(["command": name, "args": args, "state": ["macSettings": settings, "shellUndo": true]])
        }
        for key in ["fred_key_set", "broker_status"] {
            let r = run("set_setting", ["section": "data", "key": key, "value": "x"])
            XCTAssertEqual(r["error"] as? String, "\(key) can only be changed by the person in Settings")
        }
        XCTAssertEqual(run("set_setting", ["section": "ai", "key": "ai_control", "value": "false"])["error"] as? String,
                       "ai_control can only be changed by the person in Settings")
        for (sec, key) in [("data", "fred_key"), ("data", "secContact"), ("ai", "aiControl"), ("data", "api_key")] {
            let r = run("set_setting", ["section": sec, "key": key, "value": "x"])
            XCTAssertTrue((r["error"] as? String)?.hasPrefix("No setting") == true, key)
        }
        let all = run("get_settings", [:])
        XCTAssertEqual(all["ok"] as? Bool, true)
        let data = ((all["result"] as? [String: Any])?["data"] as? [String: Any])?["settings"] as? [String: Any]
        for key in ["fred_key_set"] {
            XCTAssertEqual((data?[key] as? [String: Any])?["value"] as? Bool, true, key)
            XCTAssertEqual((data?[key] as? [String: Any])?["settable"] as? Bool, false, key)
        }
        // A setting that can change comes back as a change for the Store, and nothing else does.
        let r = run("set_setting", ["section": "general", "key": "flash_ticks", "value": "true"])
        XCTAssertEqual((r["changes"] as? [String: Any])?["macSettings"] as? [String: Bool], ["flash_ticks": true])
    }
}
