import SwiftUI

/// One entry of a future's contract menu (the core's futures.rs `contract_choices`).
struct ContractChoice: Equatable, Identifiable {
    /// GC1!, GC2!, GCG27.
    let symbol: String
    /// "Front Month", "Next Month", "3rd Month"; a dated contract's month, "Feb 2027".
    let label: String
    /// The month a later continuous contract charts today.
    let detail: String?
    let continuous: Bool
    let current: Bool
    var id: String { symbol }

    /// "Next Month · Apr 2027 (GC2!)", "Feb 2027 (GCG27)".
    var title: String { "\(label)\(detail.map { " · \($0)" } ?? "") (\(symbol))" }
}

enum ContractChoices {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var memo: [String: [ContractChoice]] = [:]
    nonisolated(unsafe) private static var memoDay = 0

    /// The contracts a futures symbol can be switched to: the front, next and third month, then the dated ones.
    /// Empty for anything that isn't a future with other contracts. Kept per symbol for the day (contracts roll).
    static func of(_ symbol: String, now: Date = Date()) -> [ContractChoice] {
        let day = Int(now.timeIntervalSince1970 / 86400)
        lock.lock()
        if day != memoDay { memo.removeAll(); memoDay = day }
        let hit = memo[symbol]
        lock.unlock()
        if let hit { return hit }
        var a = RustCore.clock(now); a["raw"] = symbol
        let rows = ((RustCore.call("contractChoices", a)?["r"] as? [String: Any])?["choices"] as? [[String: Any]]) ?? []
        let out = rows.compactMap { d -> ContractChoice? in
            guard let s = d["symbol"] as? String, let l = d["label"] as? String else { return nil }
            return ContractChoice(symbol: s, label: l, detail: d["detail"] as? String, continuous: d["continuous"] as? Bool ?? false,
                                  current: d["current"] as? Bool ?? false)
        }
        lock.lock()
        if memo.count >= 1024 { memo.removeAll(keepingCapacity: true) }
        memo[symbol] = out
        lock.unlock()
        return out
    }
}

/// The contract menu's items: front, next and third month, a divider, the dated contracts; the symbol's own checked.
struct ContractMenuItems: View {
    let symbol: String
    let pick: (String) -> Void

    var body: some View {
        let all = ContractChoices.of(symbol)
        ForEach(all.filter(\.continuous)) { c in MenuChoice(c.title, selected: c.current) { pick(c.symbol) } }
        Divider()
        ForEach(all.filter { !$0.continuous }) { c in MenuChoice(c.title, selected: c.current) { pick(c.symbol) } }
    }
}

extension Store {
    /// A watchlist row switched to another contract, in place; the chart follows when it shows that row.
    func switchContract(row: String, to contract: String) {
        guard row != contract else { return }
        editCurrentList { $0.apply(["op": "replace", "symbol": row, "with": contract]) }
        if selectedSymbol == row { selectedSymbol = contract }
    }
}
