import XCTest
@testable import Chartizer

/// FeedDelay and IndexCFD (chartizer_core::feeds): the delay badge of ~470 symbols under six index picks, the index
/// names' kind and market, and each family's freshness line, against the Swift answers recorded before the Swift copy
/// went (fixtures/rust-core/testFeeds.json; the picks and the broker passed in, as the core takes them).
extension RustCoreTests {
    static func feedsFixture() throws -> [String: Any] {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("fixtures/rust-core/testFeeds.json")
        return try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
    }

    func testFeedDelaysAndIndexPicks() throws {
        let fx = try Self.feedsFixture()
        let clock: [String: Any] = ["t": fx["t"]!, "tz": fx["tz"]!]
        var diffs: [String] = []
        for row in fx["delays"] as! [[String: Any]] {
            let raw = row["raw"] as! String
            // Commodity names (USOIL, CL1! …) gained a choice of sources after the recording: they are checked in
            // the core's tests (index_families.rs), not against the recorded "no sources". GOLD and CORN were recorded
            // as the futures and are the listed stock and ETF since 2026-12-20 (symbols.rs, yahoo_alias).
            if IndexCFD.family(raw)?.cash.isEmpty == true || ["GOLD", "CORN"].contains(raw.split(separator: ":").last.map(String.init) ?? raw) { continue }
            var a = clock
            a["raw"] = raw
            a["choice"] = row["choice"]!
            a["live"] = row["live"]!
            let kind = RustCore.call("indexKind", a)?["r"] as? String
            if kind != row["kind"] as? String { diffs.append("kind \(raw) \(row): \(kind ?? "nil")") }
            let fam = IndexCFD.family(raw)
            let eff = kind.flatMap(IndexCFD.Kind.init(rawValue:)).flatMap { fam?.symbol($0) }
            if eff != row["effective"] as? String { diffs.append("effective \(raw) \(row): \(eff ?? "nil")") }
            a["effective"] = eff ?? NSNull()
            let d = RustCore.call("feedDelay", a)!
            let got: Any
            switch d["kind"] as? String {
            case "delayed": got = ["delayed", d["minutes"]!, d["source"]!, d["tooltip"]!]
            case "eod": got = ["eod", d["source"]!, d["tooltip"]!]
            default: got = NSNull()
            }
            if !(got as AnyObject).isEqual(row["delay"]!) { diffs.append("delay \(raw) \(row): \(got)") }
        }
        for row in fx["freshness"] as! [[String: Any]] {
            var a = clock
            a["family"] = row["family"]!
            a["kind"] = row["kind"]!
            a["via"] = row["via"]!
            let out = RustCore.call("indexFreshness", a)?["r"] as? String
            if out != row["out"] as? String { diffs.append("freshness \(row): \(out ?? "nil")") }
            let auto = RustCore.call("indexAutomatic", ["family": row["family"]!, "live": !(row["via"] is NSNull)])?["r"] as? String
            if auto != row["auto"] as? String { diffs.append("automatic \(row): \(auto ?? "nil")") }
        }
        XCTAssertEqual(diffs.count, 0, diffs.prefix(10).joined(separator: "\n"))
    }

    /// The wrappers: no pick saved and no broker in the test run, so automatic.
    func testIndexWrappers() {
        XCTAssertEqual(IndexCFD.families.map(\.name), ["Nasdaq 100", "S&P 500", "Dow Jones 30", "Russell 2000", "Nikkei 225", "KOSPI 200",
                                                       "WTI Crude Oil", "Brent Crude Oil", "Natural Gas", "Gold", "Silver", "Copper", "Platinum",
                                                       "Palladium", "Heating Oil"])
        XCTAssertEqual(IndexCFD.hip3Perps.map(\.1), ["XYZ100", "SP500", "JP225", "KR200", "CL", "BRENTOIL", "NATGAS", "GOLD", "SILVER", "COPPER",
                                                     "PLATINUM", "PALLADIUM", "HO"])
        // A commodity: its future unless the perpetual is picked; no cash market.
        XCTAssertEqual(IndexCFD.family("USOIL")?.name, "WTI Crude Oil")
        XCTAssertEqual(IndexCFD.family("CL1!")?.kinds, [.perp, .futures])
        XCTAssertEqual(IndexCFD.effective("GC1!"), "GC1!")
        XCTAssertFalse(IndexCFD.perpBacked("GC1!"))
        XCTAssertNil(IndexCFD.family("GOLD"), "GOLD is Gold.com's stock")
        XCTAssertEqual(IndexCFD.markQuoted, ["xyz:JP225", "xyz:KR200"])
        XCTAssertEqual(IndexCFD.family("JP225")?.name, "Nikkei 225")
        XCTAssertEqual(IndexCFD.family("KOSPI200")?.name, "KOSPI 200")
        XCTAssertNil(IndexCFD.family("NIKKEI"))
        XCTAssertNil(IndexCFD.family("KOSPI"))
        XCTAssertEqual(IndexCFD.effective("JP225"), "HYPERLIQUID:JP225USD.P")
        XCTAssertEqual(IndexCFD.automatic(IndexCFD.families[5]), .perp)
        XCTAssertEqual(IndexCFD.sourceTitle(IndexCFD.families[4], .perp), "Hyperliquid perp (trade.xyz JP225, mark price)")
        XCTAssertEqual(IndexCFD.families[5].kinds, [.perp, .cash])
        XCTAssertEqual(IndexCFD.family("oanda:nas100usd")?.name, "Nasdaq 100")
        XCTAssertNil(IndexCFD.family("NAS100.P"))
        XCTAssertEqual(IndexCFD.sourceTitle(IndexCFD.families[0], .perp), "Hyperliquid perp (trade.xyz XYZ100)")
        XCTAssertEqual(IndexCFD.sourceTitle(IndexCFD.families[2], .futures), "CME YM futures")
        XCTAssertEqual(FeedDelay.of("FRED:SOFR"), .endOfDay(source: "FRED"))
        XCTAssertEqual(FeedDelay.of("SAP.DE"), .delayed(minutes: 15, source: "Yahoo/Xetra"))
        XCTAssertNil(FeedDelay.of("AAPL"))
        XCTAssertEqual(FeedDelay.of("ES1!")?.tooltip, "Delayed 10 min (Yahoo/CME)")
    }
}
