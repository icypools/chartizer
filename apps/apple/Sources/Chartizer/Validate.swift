import Foundation

// Bar-data check across every feed and timeframe, through the app's own data code:
//   CHARTIZER_VALIDATE=1 <app>/Contents/MacOS/Chartizer   (prints a table and quits; run it in a test copy)
// For each symbol and timeframe: bar count and span, median spacing against the expected one, flat bars
// (open = high = low = close), candles whose high/low don't contain open and close, duplicate or out-of-order
// times, spikes, and the largest jump in standard deviations of the bar-to-bar change (a seam between sources shows
// up here). The feeds, the checks and the table are chartizer_core::validate (core/chartizer-core/src/validate.rs);
// this fetches through the app's own networking, the free sources alone.

enum DataValidation {
    @MainActor static func run() async {
        // CHARTIZER_VALIDATE="SYMBOL|tf|time prefix": print the bars around a time instead of the table.
        if let spec = ProcessInfo.processInfo.environment["CHARTIZER_VALIDATE"], spec.contains("|") {
            let f = spec.split(separator: "|").map(String.init)
            let iv = Interval(rawValue: f[1]) ?? Defaults.interval
            let b = (try? await RustRoute.bars(f[0], iv, brokers: false)) ?? []
            let df = DateFormatter(); df.dateFormat = "yyyy-MM-dd HH:mm"; df.timeZone = TimeZone(identifier: "UTC")
            if let i = b.firstIndex(where: { df.string(from: $0.time).hasPrefix(f.count > 2 ? f[2] : "") }) {
                for x in b[max(0, i - 4)...min(b.count - 1, i + 4)] {
                    print(df.string(from: x.time), x.open, x.high, x.low, x.close, x.volume)
                }
            }
            return
        }
        let list = RustCore.call("validateList", [:]) ?? [:]
        let symbols = (list["symbols"] as? [[String]]) ?? []
        let intervals = ((list["intervals"] as? [String]) ?? []).compactMap(Interval.init(rawValue:))
        var rows: [[String: Any]] = []
        for pair in symbols where pair.count == 2 {
            for iv in intervals {
                var row: [String: Any] = ["feed": pair[0], "symbol": pair[1], "interval": iv.rawValue]
                do { row["bars"] = RustCore.enc(try await RustRoute.bars(pair[1], iv, brokers: false)) }
                catch { row["error"] = "\(error)".prefix(60).description }
                rows.append(row)
            }
        }
        print(RustCore.call("validateReport", ["rows": rows])?["text"] as? String ?? "validation failed", terminator: "")
        fflush(stdout)
    }
}
