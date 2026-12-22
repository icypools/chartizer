import Foundation

/// The first-run check: on a fresh install, the app's state must equal the shipped defaults on both platforms.
/// `scripts/ios-smoke.sh` launches a fresh iOS install with CHARTIZER_SELFTEST=1, which writes this report to the
/// app's Documents/selftest.json and fails the script when anything differs.
/// What the first-run check looks at.
struct FirstRunState {
    var symbol: String?
    var interval: Interval
    var movingAverages: [CoreRecord]
    var studies: [CoreRecord]
    var watchlists: [Watchlist]
    var appearance: AppearanceMode
    var lightTheme: String, darkTheme: String
    var chartStyle: CoreRecord
    var logScale: Bool, percentScale: Bool, inverted: Bool, autoScale: Bool, extendedHours: Bool
    var chartTimeZone: String
    var showLocalTime: Bool
    var rightMargin: Int
    var layerOrder: [String]
    /// The Volume indicator is on.
    var volume = true
}

extension Store {
    @MainActor func firstRunReport() -> [String: Any] {
        Self.firstRunReport(FirstRunState(symbol: selectedSymbol, interval: interval, movingAverages: movingAverages, studies: studies,
                                          watchlists: watchlists, appearance: appearance, lightTheme: lightTheme, darkTheme: darkTheme,
                                          chartStyle: chartStyle, logScale: logScale, percentScale: percentScale, inverted: inverted,
                                          autoScale: autoScale, extendedHours: extendedHours, chartTimeZone: chartTimeZone,
                                          showLocalTime: showLocalTime, rightMargin: rightMargin, layerOrder: layerOrder, volume: volumeOn))
    }

    /// ui_state.rs `first_run_report`: each check against the shipped defaults, and the differences.
    nonisolated static func firstRunReport(_ s: FirstRunState) -> [String: Any] {
        var state: [String: Any] = [
            "interval": s.interval.rawValue, "studies": s.studies.map(\.kind),
            "watchlists": s.watchlists.map { [$0.name] + $0.symbols }, "appearance": s.appearance.rawValue,
            "lightTheme": s.lightTheme, "darkTheme": s.darkTheme, "logScale": s.logScale, "percentScale": s.percentScale,
            "inverted": s.inverted, "autoScale": s.autoScale, "extendedHours": s.extendedHours, "chartTimeZone": s.chartTimeZone,
            "showLocalTime": s.showLocalTime, "rightMargin": s.rightMargin, "layerOrder": s.layerOrder,
        ]
        state["symbol"] = s.symbol
        if !s.volume { state["volume"] = false }
        func json(_ v: some Encodable) -> Any? { RustCore.encoded(v).flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) } }
        state["movingAverages"] = json(s.movingAverages)
        state["chartStyle"] = json(s.chartStyle)
        return RustCore.call("firstRunReport", ["state": state]) ?? ["ok": false, "differences": ["the Rust core did not answer"]]
    }

    /// Debug hook CHARTIZER_SELFTEST=1: writes firstRunReport() to Documents/selftest.json a few seconds after launch.
    @MainActor func writeSelfTestIfAsked() {
        guard ProcessInfo.processInfo.environment["CHARTIZER_SELFTEST"] == "1" else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) {
            let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            if let d = try? JSONSerialization.data(withJSONObject: self.firstRunReport(), options: [.prettyPrinted]) {
                try? d.write(to: dir.appendingPathComponent("selftest.json"))
            }
        }
    }
}
