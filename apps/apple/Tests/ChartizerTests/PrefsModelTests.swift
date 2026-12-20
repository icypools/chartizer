import XCTest
@testable import Chartizer

/// prefs.json's keys, how the app reads each one (type checks and shipped defaults) and the file's text run in the Rust
/// core (prefs.rs, swift_prefs.rs). The answers on broad inputs (every key with values of every JSON type, missing,
/// malformed and unknown keys, random mixes) must equal what the Swift code gave before it was replaced, recorded as
/// digests in fixtures/file-models/prefs.json (written by the call sites' casts on LocalPrefs before the core took
/// over: every key has one reading now, prefs.rs `read`). "defaults" is every value Defaults.swift held.
protocol PrefsEngine {
    /// Every key as the app reads it from a prefs.json with this text.
    func reads(_ text: String) -> [String: String]
    /// The text written after these changes to a prefs.json with this text ("nil": nothing written).
    func written(_ text: String, _ ops: [(String, Any?)]) -> String
}

enum PrefsCases {
    static let keys = ["chart.eth", "tf.favorites", "chart.hidden", "chart.layers", "chart.timeZone", "chart.timeZoneRecents",
                       "chart.showLocalTime", "chart.rightMargin", "chart.extHoursColor", "chart.extHoursOpacity",
                       "watchlist.collapsed", "watchlist.colWidths", "watchlist.futuresNames", "flashTicks", "aiControl",
                       "secContact", "fin.tab", "settings.section", "curve.overlays", "options.columns", "options.columns.phone",
                       "options.strikes", "options.allStrikes", "options.twoSided", "options.strategyWidth", "crypto.feeds",
                       "index.feeds", "draw.magnet", "draw.railCollapsed", "data.sources", "data.sources.off", "themes.families",
                       "sync.enabled", "sync.bookmark", "indicator.defaults", "indicator.movingAverages"]

    static let values = ["true", "false", "0", "1", "2", "-1", "6", "6.0", "6.5", "-0.0", "1e20", "1.0", "430", "0.04",
                         "9223372036854775807", "9007199254740993", "\"\"", "\"x\"", "\"Earnings\"", "\"Options\"", "\"ai\"",
                         "\"1M,6M\"", "\"exchange\"", "\" a@b.c \"", "\"e\\u0301 /\\\" 😀\"", "null", "[]", "[\"a\"]", "[1,2,3]",
                         "[130,84,66]", "[130.5,true,3]", "[1.5,\"x\",3]", "[\"5m\",\"D\",\"bogus\",\"D\"]", "[\"W\",\"1m\"]",
                         "[\"oi\",\"bid\",\"nope\"]", "[\"etrade\",\"tastytrade\",\"schwab\",\"tradier\",\"alpaca\"]",
                         "[\"etrade\",\"tastytrade\",\"schwab\",\"tradier\",\"alpaca\",\"ibkr\"]", "[\"alpaca\",\"ibkr\"]",
                         "{}", "{\"BTC\":\"kraken\",\"ETH\":\"coinbase\"}", "{\"a\":1}", "{\"RSI\":\"{\\\"k\\\":1}\"}", "[[1]]"]

    static func texts() -> [String] {
        var out = ["", "{}", "[]", "null", "not json", "\"str\"", "5", "{\"a\":1e400}", "{\"flashTicks\":false,}",
                   "{\"flashTicks\" : false, \"flashTicks\" : true}", "{\"unknown.key\":{\"deep\":[1,{\"x\":null}]}}"]
        for k in keys { for v in values { out.append("{\"\(k)\":\(v)}") } }
        var r = SeededRNG(77)
        for _ in 0..<80 {
            let n = Int.random(in: 1...10, using: &r)
            let pairs = (0..<n).map { _ in "\"\((keys + ["other", "z.unknown", "A", "_"]).randomElement(using: &r)!)\":\(values.randomElement(using: &r)!)" }
            out.append("{" + pairs.joined(separator: ",") + "}")
        }
        return out
    }

    static func ops(_ r: inout SeededRNG) -> [(String, Any?)] {
        let vals: [Any?] = [true, false, 6, -3, 6.5, 0.1, 430.0, 1e20, 1e-7, "x", "ünï/\"\n", "", [130.0, 84, 66], ["a", "b"],
                            [String](), ["k": "v", "B": "w"], [String: String](), nil, Double.nan, ["RSI": "{\"id\":1}"]]
        let n = Int.random(in: 0...5, using: &r)
        return (0..<n).map { _ in ((keys + ["new.key", "Zed", "a10", "a9"]).randomElement(using: &r)!, vals.randomElement(using: &r)!) }
    }

    static func answers(_ e: PrefsEngine) -> [String: String] {
        var out: [String: String] = [:]
        var r = SeededRNG(91)
        for (i, t) in texts().enumerated() {
            out["read.\(i)"] = e.reads(t).sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" }.joined(separator: "\n")
            out["text.\(i)"] = e.written(t, ops(&r))
        }
        out["defaults"] = defaultsDescription()
        return out
    }

    static func d(_ x: Double) -> String { "\(x)" }

    /// Every shipped default (Defaults.swift), as text.
    static func defaultsDescription() -> String {
        typealias D = Defaults
        var lines: [String] = []
        lines.append("symbol=\(D.symbol) dataSources=\(D.dataSources) former=\(D.formerDataSources) section=\(D.settingsSection)")
        lines.append("interval=\(D.interval.rawValue)")
        lines.append("ma=" + D.movingAverages.map { "\($0.kind.rawValue)/\($0.length)/\($0.colorHex)/\(String(describing: $0.source))/\(String(describing: $0.offset))/\(String(describing: $0.width))/\(String(describing: $0.dashed))" }.joined(separator: ","))
        lines.append("studies=\(D.studies.count) locked=\(D.locked) log=\(D.logScale) pct=\(D.percentScale) inv=\(D.inverted) auto=\(D.autoScale)")
        lines.append("eth=\(D.extendedHours) flash=\(D.flashTicks) grid=\(D.gridSync.symbol),\(D.gridSync.interval),\(D.gridSync.crosshair),\(D.gridSync.time)")
        lines.append("showWatchlist=\(D.showWatchlist) futuresNames=\(D.showFuturesNames) rate=\(d(D.optionRate)) strikes=\(D.optionStrikes)")
        lines.append("allStrikes=\(D.optionAllStrikes) twoSided=\(D.optionTwoSidedOnly) stratWidth=\(d(D.optionStrategyWidth)) icloud=\(D.iCloudSync)")
        lines.append("phone=\(D.optionColumnsPhone.map(\.rawValue)) greeks=\(D.optionColumnsPhoneGreeks.map(\.rawValue)) days=\(d(D.optionDays))")
        lines.append("columns=\(D.optionColumns.map(\.rawValue)) ai=\(D.aiControl) magnet=\(D.magnetMode) theme=\(D.chartTheme)")
        lines.append("appearance=\(D.appearance.rawValue) light=\(D.lightTheme) dark=\(D.darkTheme) rail=\(D.toolRailCollapsed)")
        lines.append("extColor=\(D.extHoursColor) extOpacity=\(d(D.extHoursOpacity)) layers=\(D.layerOrder) tz=\(D.chartTimeZone)")
        lines.append("localTime=\(D.showLocalTime) margin=\(D.rightMargin) start=\(d(D.portfolioStartValue)) venues=\(D.excludedVenues)")
        lines.append("fraction=\(d(D.watchlistFraction)) favorites=\(D.favoriteIntervals.map(\.rawValue)) fin=\(D.financialsTab) curve=\(D.curveOverlays)")
        lines.append("colWidths=\(Store.defaultColWidths.map { d(Double($0)) })")
        return lines.joined(separator: "\n")
    }

    static func describe(_ a: [String]) -> String { a.joined(separator: "\u{1F}") }
    static func describe(_ m: [String: String]) -> String { m.sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" }.joined(separator: "\u{1F}") }
}

/// The app's reads now: LocalPrefs' typed accessors over the core's `resolved` map, and the core's text.
struct RustPrefs: PrefsEngine {
    func reads(_ text: String) -> [String: String] {
        let p = LocalPrefs(text: text)
        typealias C = PrefsCases
        var o: [String: String] = [:]
        o["chart.eth"] = "\(p.bool("chart.eth"))"
        o["tf.favorites"] = C.describe(p.strings("tf.favorites").compactMap(Interval.init(rawValue:)).map(\.rawValue))
        for k in ["chart.hidden", "chart.layers", "chart.timeZoneRecents", "watchlist.collapsed", "options.columns", "options.columns.phone",
                  "data.sources", "data.sources.off"] { o[k] = C.describe(p.strings(k)) }
        for k in ["chart.timeZone", "chart.extHoursColor", "secContact", "fin.tab", "settings.section", "curve.overlays"] { o[k] = p.string(k) }
        for k in ["chart.showLocalTime", "watchlist.futuresNames", "flashTicks", "aiControl", "options.allStrikes", "options.twoSided",
                  "draw.magnet", "draw.railCollapsed", "themes.families", "sync.enabled"] { o[k] = "\(p.bool(k))" }
        o["chart.rightMargin"] = "\(p.int("chart.rightMargin"))"
        o["options.strikes"] = "\(p.int("options.strikes"))"
        o["chart.extHoursOpacity"] = C.d(p.double("chart.extHoursOpacity"))
        o["options.strategyWidth"] = C.d(p.double("options.strategyWidth"))
        o["watchlist.colWidths"] = C.describe(p.doubles("watchlist.colWidths").map(C.d))
        for k in ["crypto.feeds", "index.feeds", "indicator.defaults"] { o[k] = C.describe(p.stringMap(k)) }
        o["sync.bookmark"] = p.optionalString("sync.bookmark") ?? "<nil>"
        o["indicator.movingAverages"] = p.optionalString("indicator.movingAverages") ?? "<nil>"
        return o
    }

    func written(_ text: String, _ ops: [(String, Any?)]) -> String {
        let p = LocalPrefs(text: text)
        for (k, v) in ops { p.set(v, forKey: k) }
        return p.fileText() ?? "nil"
    }
}

final class PrefsModelTests: XCTestCase {
    func testPrefs() {
        guard let rec = FileFixtures.load("prefs") else { return XCTFail("no recorded Swift answers for prefs") }
        let answers = PrefsCases.answers(RustPrefs())
        // After a deliberate change of a shipped default (every read prints them): RECORD_FILE_MODELS=prefs.
        if ProcessInfo.processInfo.environment["RECORD_FILE_MODELS"] == "prefs" { FileFixtures.save("prefs", answers.mapValues(FileFixtures.fnv)) }
        XCTAssertEqual(Set(rec.keys), Set(answers.keys), "prefs: cases")
        let bad = answers.filter { rec[$0.key] != FileFixtures.fnv($0.value) }.map(\.key).sorted()
        XCTAssertEqual(bad, [], "prefs: differs from the Swift answers")
    }
}
