import Foundation

/// Debug hooks for the iOS UI tests (ios/UITests). They run only when the variables are set; a normal launch has none.
///
/// - `CHARTIZER_UITEST=<file path>`: about four times a second, the state a gesture changes (watchlist sections,
///   layouts, zoom, price-axis stretch, drawings, magnet, payoff zoom, tick flashes) is written there as JSON, so a
///   test can check what a long-press, pinch or drag did. A simulator app can write a path on the Mac, which the test
///   runner reads.
/// - `CHARTIZER_FAKE_TICKS=1`: the first symbols of the current watchlist and the chart's symbol tick up and down
///   every 0.6 s, so the price flash can be seen when markets are closed.
@MainActor
enum UITestProbe {
    private static var started = false

    static func start(_ store: Store) {
        let env = ProcessInfo.processInfo.environment
        guard !started, env["CHARTIZER_UITEST"] != nil || env["CHARTIZER_FAKE_TICKS"] != nil else { return }
        started = true
        if let path = env["CHARTIZER_UITEST"] {
            Task { @MainActor in
                var last = Data()
                while true {
                    let d = snapshot(store)
                    if d != last { try? d.write(to: URL(fileURLWithPath: path), options: .atomic); last = d }
                    try? await Task.sleep(for: .milliseconds(250))
                }
            }
        }
        if env["CHARTIZER_FAKE_TICKS"] == "1" {
            Task { @MainActor in
                var up = true
                while true {
                    try? await Task.sleep(for: .milliseconds(600))
                    let listed: [String] = (store.currentList?.symbols ?? []).filter { !Watchlist.isHeader($0) }
                    var syms: [String] = Array(listed.prefix(8))
                    if let s = store.selectedSymbol { syms.append(s) }
                    for s in Set(syms) {
                        guard let q = store.quotes[s] else { continue }
                        var n = Quote(price: q.price * (up ? 1.0005 : 0.9995), previousClose: q.previousClose)
                        n.ext = q.ext; n.extLabel = q.extLabel
                        store.quotes[s] = n
                    }
                    up.toggle()
                }
            }
        }
    }

    static func snapshot(_ store: Store) -> Data {
        let sym = store.selectedSymbol ?? ""
        let list = store.currentList
        var sections: [String: [String]] = [:], section = "", top: [String] = []
        for s in list?.symbols ?? [] {
            if Watchlist.isHeader(s) { section = String(s.dropFirst(3)); sections[section] = [] }
            else if section.isEmpty { top.append(s) } else { sections[section, default: []].append(s) }
        }
        let strategy = RustCore.call("optionsState", ["desk": store.options.id])?["strategy"] as? [String: Any]
        let view = strategy?["view"] as? [String: Any]
        let layouts = store.layoutMenu
        let d: [String: Any] = [
            "symbol": sym,
            "interval": store.interval.rawValue,
            "bars": store.bars.count,
            "lists": store.watchlists.map(\.name),
            "list": list?.name ?? "",
            "sections": sections, "top": top,
            "layout": layouts.text("name"),
            "layouts": layouts.list("layouts").map { $0.text("name") },
            "zoom": store.zoomBars,
            "paneScales": store.studies.compactMap { s in s.number("paneScale").map { [s.kind: $0] } },
            "studies": store.studies.map(\.kind),
            "drawings": (store.drawings[sym] ?? []).count,
            "tool": store.activeTool?.name ?? "",
            "magnet": MagnetState.shared.mode,
            "chartType": store.chartType.rawValue,
            "legs": (strategy?["legs"] as? [Any])?.count ?? 0,
            "payoff": view.map { ["lo": $0["lo"] ?? 0, "hi": $0["hi"] ?? 0] } ?? [:],
            "flash": store.cell(sym).flash.seq,
            "listFlashes": (list?.symbols ?? []).filter { !Watchlist.isHeader($0) }.prefix(8).map { store.cell($0).flash.seq }.reduce(0, +),
        ]
        return (try? JSONSerialization.data(withJSONObject: d, options: [.sortedKeys])) ?? Data()
    }
}
