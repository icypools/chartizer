import Foundation
@testable import Chartizer

/// The option core's calls the recordings go through and the apps don't make themselves (the app loads priced chains
/// with "optLoad").
extension OptionsProvider {
    /// A Yahoo v7 options answer to a chain (not priced yet).
    static func parseYahoo(_ data: Data, symbol: String, rate: Double, now: Date) throws -> OptionChain {
        try RustOptions.chain(RustCore.call("optYahoo", ["body": data.base64EncodedString(), "symbol": symbol, "rate": RustCore.hex(rate),
                                                         "t": RustCore.hex(now.timeIntervalSince1970)]))
    }

    /// Deribit's book summary to the chain of the expiry nearest `expiry` (the first one ahead of `now` when nil).
    static func parseDeribit(_ data: Data, symbol: String, cur: String, expiry: Date?, now: Date) throws -> OptionChain {
        var a: [String: Any] = ["body": data.base64EncodedString(), "symbol": symbol, "cur": cur, "t": RustCore.hex(now.timeIntervalSince1970)]
        a["expiry"] = expiry.map { RustCore.hex($0.timeIntervalSince1970) } ?? NSNull()
        return try RustOptions.chain(RustCore.call("optDeribit", a))
    }

    static func closeOf(_ utcMidnight: Date) -> Date { day("closeOf", utcMidnight) }
    static func closeOf(nyDay d: Date) -> Date { day("closeOfNy", d) }
    static func utcDay(_ d: Date) -> Date { day("utcDay", d) }

    private static func day(_ op: String, _ d: Date) -> Date {
        RustCore.num(RustCore.call("optDay", ["op": op, "t": RustCore.hex(d.timeIntervalSince1970)])?["r"]).map { Date(timeIntervalSince1970: $0) } ?? d
    }
}

extension StrategyBuild {
    static func realizedVol(_ closes: [Double]) -> Double? {
        RustCore.num(RustCore.call("optNum", ["op": "realizedVol", "closes": RustCore.enc(closes)])?["r"])
    }
}
