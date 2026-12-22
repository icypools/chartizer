import XCTest
@testable import Chartizer

final class SyncMergeTests: XCTestCase {
    @MainActor func testDuplicateAveragesAreDropped() {
        let a = MovingAverage(kind: .ema, length: 20, colorHex: "#111")
        let b = MovingAverage(kind: .ema, length: 20, colorHex: "#111")
        let c = MovingAverage(kind: .sma, length: 20, colorHex: "#111")
        XCTAssertEqual(Store.dedupedAverages([a, b, c]).map(\.id), [a.id, c.id])
    }
}

/// Two devices sharing one folder through CloudSync.pass, in temporary folders.
@MainActor final class SyncPassTests: XCTestCase {
    private var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("chartizer-sync-\(UUID().uuidString)", isDirectory: true)
        for d in ["a", "b", "folder", "a/.sync-base", "b/.sync-base"] {
            try FileManager.default.createDirectory(at: root.appendingPathComponent(d), withIntermediateDirectories: true)
        }
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: root) }

    private func url(_ dir: String, _ name: String = "watchlists.json") -> URL { root.appendingPathComponent(dir).appendingPathComponent(name) }

    private func lists(selected: String) -> Data {
        Data("""
        {"selectedListID":"\(selected)","version":1,"watchlists":[
          {"id":"L1","name":"One","symbols":["SPY","QQQ"]},{"id":"L2","name":"Two","symbols":["AAPL"]}]}
        """.utf8)
    }

    @discardableResult private func pass(_ device: String) throws -> [String] {
        try CloudSync.pass(local: root.appendingPathComponent(device), folder: root.appendingPathComponent("folder"),
                           base: root.appendingPathComponent(device).appendingPathComponent(".sync-base")).changed
    }

    /// Devices that differ only in a device-only key (the selected watchlist) settle: nothing is written after the
    /// first passes, and each keeps its own selection. Before, they rewrote the folder in turn on every pass.
    func testDeviceOnlyDifferencesSettle() throws {
        try lists(selected: "L1").write(to: url("a"))
        try lists(selected: "L2").write(to: url("b"))
        for _ in 0..<3 { try pass("a"); try pass("b") }
        let folderBefore = try Data(contentsOf: url("folder"))
        let modBefore = try url("folder").resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
        for _ in 0..<3 {
            XCTAssertEqual(try pass("a"), [])
            XCTAssertEqual(try pass("b"), [])
        }
        XCTAssertEqual(try Data(contentsOf: url("folder")), folderBefore)
        XCTAssertEqual(try url("folder").resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate, modBefore)
        func selected(_ d: String) throws -> String? {
            (try JSONSerialization.jsonObject(with: Data(contentsOf: url(d))) as? [String: Any])?["selectedListID"] as? String
        }
        XCTAssertEqual(try selected("a"), "L1")
        XCTAssertEqual(try selected("b"), "L2")
    }

    /// A real change on one device still reaches the other, which keeps its own selection.
    func testSharedChangeStillSyncs() throws {
        try lists(selected: "L1").write(to: url("a"))
        try lists(selected: "L2").write(to: url("b"))
        for _ in 0..<2 { try pass("a"); try pass("b") }
        var edited = try JSONSerialization.jsonObject(with: Data(contentsOf: url("a"))) as! [String: Any]
        var wl = edited["watchlists"] as! [[String: Any]]
        wl[1]["symbols"] = ["AAPL", "MSFT"]
        edited["watchlists"] = wl
        try JSONSerialization.data(withJSONObject: edited, options: [.sortedKeys]).write(to: url("a"))
        try pass("a"); try pass("b")
        let b = try JSONSerialization.jsonObject(with: Data(contentsOf: url("b"))) as! [String: Any]
        XCTAssertEqual(((b["watchlists"] as! [[String: Any]])[1]["symbols"] as! [String]), ["AAPL", "MSFT"])
        XCTAssertEqual(b["selectedListID"] as? String, "L2")
    }
}
