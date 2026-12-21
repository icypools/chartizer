import XCTest
@testable import Chartizer

/// The futures contract menu (FuturesContracts.swift over the core's `contract_choices`) and a watchlist row
/// switched to another contract in place.
final class FuturesContractTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_797_865_200)     // 2026-12-21 15:00 UTC

    func testChoices() {
        let c = ContractChoices.of("GC1!", now: now)
        XCTAssertEqual(c.prefix(5).map(\.symbol), ["GC1!", "GC2!", "GC3!", "GCG27", "GCJ27"])
        XCTAssertEqual(c.prefix(4).map(\.title), ["Front Month (GC1!)", "Next Month · Apr 2027 (GC2!)", "3rd Month · Jun 2027 (GC3!)", "Feb 2027 (GCG27)"])
        XCTAssertEqual(c.filter(\.current).map(\.symbol), ["GC1!"])
        XCTAssertEqual(c.filter(\.continuous).count, 3)
        XCTAssertEqual(ContractChoices.of("GCJ27", now: now).filter(\.current).map(\.symbol), ["GCJ27"])
        XCTAssertEqual(ContractChoices.of("USOIL", now: now).first?.symbol, "CL1!")
        for s in ["AAPL", "COINBASE:BTCUSD", "NAS100", "FDAX1!", ""] { XCTAssertTrue(ContractChoices.of(s, now: now).isEmpty, s) }
    }

    func testRowSwitchedInPlace() {
        var w = Watchlist(name: "W", symbols: ["###METALS", "GC1!", "SI1!", "AAPL"])
        w.apply(["op": "replace", "symbol": "GC1!", "with": "GCG27"])
        XCTAssertEqual(w.symbols, ["###METALS", "GCG27", "SI1!", "AAPL"])
        w.apply(["op": "replace", "symbol": "GCG27", "with": "SI1!"])      // already a row: one row per symbol
        XCTAssertEqual(w.symbols, ["###METALS", "SI1!", "AAPL"])
    }
}
