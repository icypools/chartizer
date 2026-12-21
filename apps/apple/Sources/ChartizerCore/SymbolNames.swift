import Foundation

// Plain names for symbols: futures contracts (the Rust core's root table, with contract months decoded), the built-in
// instruments, and names Yahoo sends with quotes (company names), remembered for the session.

struct FuturesInfo: Equatable {
    let root: String
    let name: String          // "Corn"
    let exchange: String      // "CBOT"
    let month: String?        // "2nd month", "Dec 2026"; nil for the front month (N = 1)
    var nth: Int? = nil       // continuous: 1 for ZC1!, 2 for ZC2!
    var contract: (month: Int, year: Int)? = nil   // dated: ZCZ6 → (12, 2026)
    /// "Corn · Dec 2026", or just "Corn" for the front month.
    var label: String

    static func == (a: Self, b: Self) -> Bool { a.root == b.root && a.month == b.month }

    /// ZC1!, ZC2!, ZCZ6, ZCZ26, ZCZ2026, ZC=F, ZCZ26.CBT, CBOT:ZC1! (the root table and rules: futures.rs).
    static func of(_ raw: String) -> FuturesInfo? { RustCore.futuresInfo(raw) ?? nil }

    /// A futures root's name and exchange ("ZC": Corn, CBOT).
    static func root(_ root: String) -> (name: String, exchange: String)? { RustCore.futuresRoot(root) ?? nil }

    /// The Yahoo ticker of a dated contract (ZCZ6 → ZCZ26.CBT) or of the Nth nearest contract (CL2! → CLG27.NYM);
    /// nil for front months (Yahoo's ZC=F) and for exchanges Yahoo doesn't carry.
    static func yahooContract(_ raw: String, now: Date = Date()) -> String? { RustCore.optString("yahooContract", raw, now: now) ?? nil }
}

extension SymbolMap {
    /// Contract multiplier of a future (dollars per point of its quoted price); 1 when unknown.
    static func futuresMultiplier(_ s: String) -> Double { RustCore.number("multiplier", s) ?? 1 }
}

/// Names Yahoo sends with quotes: company or fund name and exchange.
final class SymbolNames: @unchecked Sendable {
    static let shared = SymbolNames()
    private let lock = NSLock()
    private var names: [String: (name: String, exchange: String?)] = [:]

    func note(_ symbol: String, name: String?, exchange: String?) {
        guard let n = name?.trimmingCharacters(in: .whitespaces), !n.isEmpty else { return }
        lock.lock(); names[symbol.uppercased()] = (n, exchange); lock.unlock()
    }

    /// The currency a symbol trades in, as the quote said ("USD", "EUR", "GBp" for pence).
    private var currencies: [String: String] = [:]
    func noteCurrency(_ symbol: String, _ cur: String?) {
        guard let c = cur?.trimmingCharacters(in: .whitespaces), !c.isEmpty else { return }
        lock.lock(); currencies[symbol.uppercased()] = c; lock.unlock()
    }
    /// What a symbol is priced in: crypto from its quote currency (stablecoins count as USD), else what its quotes
    /// said, nil when not known yet.
    func currency(_ symbol: String) -> String? {
        if let i = Instrument.parse(symbol), i.assetClass == .crypto { return ["USDT", "USDC", "USD", nil].contains(i.currency) ? "USD" : i.currency }
        lock.lock(); defer { lock.unlock() }
        return currencies[symbol.uppercased()]
    }

    private func cached(_ s: String) -> (name: String, exchange: String?)? {
        lock.lock(); defer { lock.unlock() }; return names[s.uppercased()]
    }

    /// Name, exchange and contract month (futures) for a symbol, when known.
    func describe(_ symbol: String) -> (name: String, exchange: String?, month: String?)? {
        // A row on one market (a coin on an exchange, an index's perpetual as its own row): what it is and where
        // (the core's market_label), so two rows of one instrument read apart.
        if let l = RustCore.string("marketLabel", symbol)?.split(separator: "\u{1f}", omittingEmptySubsequences: false), l.count == 2 {
            return (String(l[0]), l[1].isEmpty ? nil : String(l[1]), nil)
        }
        if let f = FuturesInfo.of(symbol) {
            return (f.name + " Futures", f.exchange, f.month)
        }
        if let b = builtInName(symbol) { return (b, cached(symbol)?.exchange, nil) }
        // Aliases of a continuous future (GOLD, USOIL → GC=F, CL=F): the contract's name, not Yahoo's "Gold Feb 27".
        let y = SymbolMap.yahoo(symbol)
        if y.hasSuffix("=F"), let f = FuturesInfo.of(String(y.dropLast(2)) + "1!") {
            return (f.name + " Futures", f.exchange, nil)
        }
        // Broker index names (NAS100, US500…): the source the app shows it from (a stock index's own name is its
        // display name, "Nasdaq 100"); a commodity's name and source.
        if let f = IndexCFD.family(symbol) {
            let k = IndexCFD.choice(symbol) ?? IndexCFD.automatic(f)
            if f.cash.isEmpty { return (f.name, IndexCFD.sourceTitle(f, k), nil) }
            return (IndexCFD.sourceTitle(f, k), nil, nil)
        }
        if let c = cached(symbol) { return (c.name, c.exchange, nil) }
        return nil
    }

    /// "Corn Futures · CBOT", "Apple Inc. · NasdaqGS".
    func legendLabel(_ symbol: String) -> String? {
        guard let d = describe(symbol) else { return nil }
        return ([d.name + (d.month.map { ", \($0)" } ?? "")] + [d.exchange].compactMap { $0 }).joined(separator: " · ")
    }
}
