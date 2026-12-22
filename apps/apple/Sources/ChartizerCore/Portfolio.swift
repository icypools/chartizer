import Foundation

// Portfolios as symbols ("PF:NAME", "PFGEO:NAME"): the Rust core's (portfolio.rs, portfolios.rs, the router). Here:
// portfolios.json and what a change of it does to the Store.

/// portfolios.json's text, next to the watchlists; synced like them.
enum PortfoliosFile {
    private static var url: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("portfolios.json") }
    static var text: String {
        get { UserFile.read(url).map { String(decoding: $0, as: UTF8.self) } ?? "" }
        set {
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            UserFile.write(Data(newValue.utf8), to: url)
        }
    }
}

extension Store {
    /// After the portfolios change (nil: as the app starts): "PF:" symbols chart from the new ones, and the watchlists,
    /// the layouts and the charts follow (portfolios.rs `follow`).
    func portfoliosChanged(from old: String?) {
        var a: [String: Any] = ["new": portfolios]
        if let old { a["old"] = old; a["layouts"] = layoutsFile }
        guard let r = RustCore.call("portfoliosChanged", a) else { return }
        if let e = r["listEdit"] as? [String: Any] { applyListEdit(e) }
        guard old != nil else { return }
        if let t = r["layouts"] as? String { setLayouts(t) }
        guard let chart = r["chart"] as? [String: Any] else { return }
        var to: [String: String] = [:]
        for p in chart["renames"] as? [[String]] ?? [] where p.count == 2 { to[p[0]] = p[1] }
        if let s = selectedSymbol, let n = to[s] { selectedSymbol = n }
        let compares: [String] = compareSymbols.map { to[$0] ?? $0 }
        if compares != compareSymbols { compareSymbols = compares }
        Task { await reloadAll() }
    }

    /// Charts a portfolio as the window asks (portfolio_desk.rs `chart`): with its index compared and Net Dollar Volume
    /// on or off, when it says.
    func chartPortfolio(_ v: [String: Any]) {
        guard let symbol = v["symbol"] as? String else { return }
        if selectedSymbol != symbol { selectedSymbol = symbol }
        if let geo = v["geo"] as? String, let on = v["compare"] as? Bool {
            if on { addCompare(geo) } else if compareSymbols.contains(geo) { compareSymbols.removeAll { $0 == geo } }
        }
        if let on = v["netVolume"] as? Bool, on != studies.contains(where: { $0.kind == .netVolume }) {
            if on { studies.append(newStudy(.netVolume)) } else { studies.removeAll { $0.kind == .netVolume } }
        }
    }
}
