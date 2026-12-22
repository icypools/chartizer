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
        XCTAssertEqual(here.subtracting(names), [], "commands the core doesn't list")
        // What the app doesn't run itself, the core does: none of its own left without a runner.
        let left = names.subtracting(here).filter { CoreControl.call(["command": $0, "check": true])["kind"] as? String == "shell" }
        XCTAssertEqual(left, [], "tools nothing runs")
    }

    func testArgumentChecks() throws {
        XCTAssertThrowsError(try CoreControl.check("get_zoom", ["bogus": 1])) {
            XCTAssertEqual(String(describing: $0), "get_zoom doesn't take bogus; it takes: chart")
        }
        XCTAssertThrowsError(try CoreControl.check("nope", [:])) { XCTAssertEqual(String(describing: $0), "Unknown command nope") }
        // A window command's come back normalized, with who runs it.
        let c = try CoreControl.check("set_pane_interval", ["timeframe": "1d", "chart": 2.0])
        XCTAssertEqual(c.args["timeframe"] as? String, "D")
        XCTAssertEqual(c.kind, "shell")
        XCTAssertTrue(c.mutates)
        XCTAssertEqual(try CoreControl.check("undo", [:]).kind, "history")
    }
}

/// What an agent can reach never includes secrets or the AI-control switch.
@MainActor final class ControlSecretsTests: XCTestCase {
    func testNoToolSetsSecrets() {
        let text = String(describing: CoreControl.tools).lowercased()
        for word in ["aicontrol", "ai_control\"", "password", "fred_key\"", "api_key", "secret"] {
            XCTAssertFalse(text.contains(word), word)
        }
    }
}
