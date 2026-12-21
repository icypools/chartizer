import XCTest
@testable import Chartizer

/// settings.json (Store.UIState) and the first-run check run in the Rust core (ui_state.rs, swift_prefs.rs): the file's
/// text, the averages' de-duplication, the appearance a file gives, the saved price scale and watchlist width, and the
/// first-run report. Their answers on broad inputs must equal the Swift code's, recorded before it was replaced as
/// digests in fixtures/file-models/settings.json (`RECORD_FILE_MODELS=settings` wrote them while the Swift code was
/// there). Reading the file is still Swift's `JSONDecoder` (the "decode" cases pin what it accepts for the core to match).
@MainActor enum SettingsCases {
    static let uuid0 = UUID(uuidString: "00000000-0000-0000-0000-0000000000AA")!
    static let colors = ["#2962FF", "#FFFFFF", "#7fe85a", "", "red", "#123", "#ABCDEF80", "é\"/\\"]
    static let numbers: [Double] = [0, 1, -1, 0.5, 0.1, 1e-7, 1e20, 123.456, -0.0, 2.5e-5, 9007199254740993, 1e16, 3.0000000000000004, 20.0005, 0.04999]

    static func ma(_ r: inout SeededRNG) -> MovingAverage {
        var m = MovingAverage(kind: MovingAverage.Kind.allCases.randomElement(using: &r)!, length: [1, 9, 20, 50, 200, 0, -3].randomElement(using: &r)!,
                              colorHex: colors.randomElement(using: &r)!)
        m.id = FileFixtures.uuid(&r)
        if Bool.random(using: &r) { m.source = PriceSource.allCases.randomElement(using: &r) }
        if Bool.random(using: &r) { m.offset = [0, 3, -2].randomElement(using: &r) }
        if Bool.random(using: &r) { m.width = numbers.randomElement(using: &r) }
        if Bool.random(using: &r) { m.dashed = Bool.random(using: &r) }
        return m
    }

    static func study(_ r: inout SeededRNG) -> Study {
        var s = Study(StudyKind.allCases.randomElement(using: &r)!)
        s.id = FileFixtures.uuid(&r)
        if Bool.random(using: &r) { s.params = s.params.map { _ in numbers.randomElement(using: &r)! } }
        if Bool.random(using: &r) { s.colorHex = colors.randomElement(using: &r)! }
        if Bool.random(using: &r) { s.paneHeight = numbers.randomElement(using: &r) }
        if Bool.random(using: &r) { s.abovePrice = Bool.random(using: &r) }
        if Bool.random(using: &r) { s.paneScale = numbers.randomElement(using: &r) }
        if Bool.random(using: &r) { s.period = ["D", "W", "bogus"].randomElement(using: &r) }
        if Bool.random(using: &r) { var v = VPOptions(); v.left = Bool.random(using: &r); v.poc = Bool.random(using: &r); s.vp = v }
        if Bool.random(using: &r) { var v = VWAPOptions(); v.anchor = ["W", "date:1700000000", "visible", nil].randomElement(using: &r)!; v.bands = [true, false, Bool.random(using: &r)]; s.vw = v }
        if Bool.random(using: &r) { var v = NetVolumeOptions(); v.allVenues = Bool.random(using: &r); s.nv = v }
        if Bool.random(using: &r) {
            var st = StudyStyle(); st.source = PriceSource.allCases.randomElement(using: &r); st.offset = [nil, 2].randomElement(using: &r)!
            st.levels = Bool.random(using: &r) ? [30, 70.5] : nil; st.precision = [nil, 3].randomElement(using: &r)!
            s.style = st
        }
        return s
    }

    static func drawing(_ r: inout SeededRNG) -> Drawing {
        var d = Drawing(tool: DrawingTool.allCases.randomElement(using: &r)!,
                        a: ChartPoint(time: Date(timeIntervalSinceReferenceDate: numbers.randomElement(using: &r)! * 1000), price: numbers.randomElement(using: &r)!),
                        b: ChartPoint(time: Date(timeIntervalSince1970: 1.7e9 + Double(Int.random(in: 0...100000, using: &r)) + 0.25), price: numbers.randomElement(using: &r)!))
        d.id = FileFixtures.uuid(&r)
        if Bool.random(using: &r) { d.c = ChartPoint(time: Date(timeIntervalSince1970: 1.6e9), price: 1.5) }
        if Bool.random(using: &r) { d.colorHex = colors.randomElement(using: &r)! }
        return d
    }

    static func style(_ r: inout SeededRNG) -> ChartStyle {
        var c = ChartStyle()
        if Bool.random(using: &r) { c.type = ChartType.allCases.randomElement(using: &r)! }
        if Bool.random(using: &r) { c.upBody = colors.randomElement(using: &r)! }
        if Bool.random(using: &r) { c.thickness = numbers.randomElement(using: &r)! }
        if Bool.random(using: &r) { c.showWick = false; c.monoBars = false }
        if Bool.random(using: &r) { c.lineWidth = numbers.randomElement(using: &r)! }
        return c
    }

    static func state(_ r: inout SeededRNG) -> Store.UIState {
        var u = Store.UIState()
        u.locked = Bool.random(using: &r); u.logScale = Bool.random(using: &r); u.percentScale = Bool.random(using: &r)
        u.inverted = Bool.random(using: &r); u.autoScale = Bool.random(using: &r)
        u.compareSymbols = (0..<Int.random(in: 0...3, using: &r)).map { _ in FileFixtures.tickers.randomElement(using: &r)! }
        for _ in 0..<Int.random(in: 0...3, using: &r) {
            u.drawings[FileFixtures.tickers.randomElement(using: &r)!] = (0..<Int.random(in: 0...3, using: &r)).map { _ in drawing(&r) }
        }
        if Bool.random(using: &r) { u.watchlistWidth = [149, 150, 280.5, 1e9, -1].randomElement(using: &r)! }
        if Bool.random(using: &r) { u.studies = (0..<Int.random(in: 0...4, using: &r)).map { _ in study(&r) } }
        if Bool.random(using: &r) { u.symbol = FileFixtures.tickers.randomElement(using: &r)! }
        if Bool.random(using: &r) { u.interval = Interval.allCases.randomElement(using: &r)! }
        if Bool.random(using: &r) { u.movingAverages = (0..<Int.random(in: 0...5, using: &r)).map { _ in ma(&r) } }
        if Bool.random(using: &r) { u.provider = ProviderKind.allCases.randomElement(using: &r)! }
        if Bool.random(using: &r) { u.chartStyle = style(&r) }
        if Bool.random(using: &r) { u.theme = ["paper", "midnight", "custom-x", "Paper Dark", "nope"].randomElement(using: &r)! }
        if Bool.random(using: &r) { u.appearance = AppearanceMode.allCases.randomElement(using: &r)! }
        if Bool.random(using: &r) { u.lightTheme = ["paper", "classic", "custom-1-light"].randomElement(using: &r)! }
        if Bool.random(using: &r) { u.darkTheme = ["midnight", "paper-dark", "custom-1-dark"].randomElement(using: &r)! }
        if Bool.random(using: &r) {
            var z: [String: Double] = [:]
            for _ in 0..<Int.random(in: 0...4, using: &r) { z["\(FileFixtures.uuid(&r))|\(["w", "ps", "pc", "D", "1h"].randomElement(using: &r)!)"] = numbers.randomElement(using: &r)! }
            z["*|w"] = 7.5
            u.zoom = z
        }
        return u
    }

    /// Files from older versions and broken ones.
    static let texts = ["", "{}", "[]", "null", "not json", "{\"locked\":true}",
                        "{\"locked\":false,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{}}",
                        "{\"locked\":false,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{},\"theme\":\"midnight\"}",
                        "{\"locked\":false,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{},\"chartStyle\":{\"type\":\"bars\"},\"unknown\":1}",
                        "{\"locked\":false,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{},\"chartStyle\":{\"type\":\"nope\",\"thickness\":\"x\"}}",
                        "{\"locked\":false,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{},\"interval\":\"bogus\"}",
                        "{\"locked\":false,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{},\"zoom\":{\"a|w\":5,\"b|ps\":1.25}}",
                        "{\"locked\":1,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{}}"]

    static func describe(_ v: Any) -> String {
        (try? JSONSerialization.data(withJSONObject: v, options: [.sortedKeys, .fragmentsAllowed])).map { String(decoding: $0, as: UTF8.self) } ?? "\(v)"
    }

    static func answers() -> [String: String] {
        var out: [String: String] = [:]
        var r = SeededRNG(2024)
        for k in 0..<150 {
            let u = state(&r)
            out["text.\(k)"] = Store.settingsText(u) ?? "nil"
            for fam in [false, true] {
                let a = Store.resolvedAppearance(u, families: fam)
                out["appearance.\(k).\(fam)"] = "\(a.light) \(a.dark) \(a.mode.rawValue)"
            }
            out["width.\(k)"] = Store.savedWidth(u.watchlistWidth).map { "\($0)" } ?? "nil"
        }
        out["text.nan"] = { var u = Store.UIState(); u.zoom = ["x": .nan]; return Store.settingsText(u) ?? "nil" }()
        for (k, t) in texts.enumerated() {
            let u = try? JSONDecoder().decode(Store.UIState.self, from: Data(t.utf8))
            out["decode.\(k)"] = u.flatMap(Store.settingsText) ?? "nil"
            if let u { let a = Store.resolvedAppearance(u, families: false); out["decodeAppearance.\(k)"] = "\(a.light) \(a.dark) \(a.mode.rawValue)" }
        }
        for k in 0..<80 {
            var list = (0..<Int.random(in: 0...6, using: &r)).map { _ in ma(&r) }
            if !list.isEmpty { for _ in 0..<3 { var m = list.randomElement(using: &r)!; m.id = FileFixtures.uuid(&r); list.insert(m, at: Int.random(in: 0...list.count, using: &r)) } }
            out["dedupe.\(k)"] = Store.dedupedAverages(list).map { "\($0.id)" }.joined(separator: ",")
        }
        let scales: [Double] = [0, 0.04, 0.05, 0.0504, 0.0505, 1, 1.2345, 1.2355, 19.9996, 20, 25, -20.0004, -25, .nan, .infinity, -.infinity, 2.5e-4, -0.0004, 0.0005]
        for (i, s) in scales.enumerated() {
            for (j, c) in scales.enumerated() {
                let v = Store.clampedPriceScale(PriceScale(stretch: s, shift: c))
                out["scale.\(i).\(j)"] = "\(v.stretch.map { "\($0)" } ?? "nil") \(v.shift.map { "\($0)" } ?? "nil")"
            }
        }
        let none = Store.clampedPriceScale(nil)
        out["scale.nil"] = "\(none.stretch.map { "\($0)" } ?? "nil") \(none.shift.map { "\($0)" } ?? "nil")"
        for (i, w) in [nil, 0, 149.99, 150, .nan, .infinity, 300].enumerated() { out["savedWidth.\(i)"] = Store.savedWidth(w).map { "\($0)" } ?? "nil" }
        // First-run report: the shipped state, then each check failing alone, then random mixes.
        let base = FirstRunState(symbol: Defaults.symbol, interval: Defaults.interval, movingAverages: Defaults.movingAverages, studies: Defaults.studies,
                                 watchlists: LocalWatchlists.defaults, appearance: Defaults.appearance, lightTheme: Defaults.lightTheme,
                                 darkTheme: Defaults.darkTheme, chartStyle: Defaults.chartStyle, logScale: Defaults.logScale,
                                 percentScale: Defaults.percentScale, inverted: Defaults.inverted, autoScale: Defaults.autoScale,
                                 extendedHours: Defaults.extendedHours, chartTimeZone: Defaults.chartTimeZone,
                                 showLocalTime: Defaults.showLocalTime, rightMargin: Defaults.rightMargin, layerOrder: Defaults.layerOrder)
        let changes: [(inout FirstRunState) -> Void] = [
            { $0.symbol = nil }, { $0.symbol = "QQQ \"q\"" }, { $0.interval = .d1 },
            // A new chart has no averages: these start from the set "Moving Averages" adds.
            { $0.movingAverages = MovingAverage.formerSet }, { $0.movingAverages = MovingAverage.formerSet; $0.movingAverages[0].colorHex = "#000000" },
            { $0.movingAverages = MovingAverage.formerSet; $0.movingAverages[1].source = .high; $0.movingAverages[1].offset = -2 },
            { $0.movingAverages = MovingAverage.formerSet; $0.movingAverages[2].width = 3 }, { $0.studies = [Study(.rsi), Study(.macd)] }, { $0.watchlists = [Watchlist(name: "Mine", symbols: ["A"])] },
            { $0.watchlists[0].symbols.append("ZZ") }, { $0.appearance = .dark }, { $0.lightTheme = "classic" }, { $0.darkTheme = "midnight" },
            { $0.chartStyle.type = .bars }, { $0.chartStyle.thickness = 0.71 }, { $0.logScale = true }, { $0.autoScale = false }, { $0.extendedHours = false },
            { $0.chartTimeZone = "UTC" }, { $0.showLocalTime = false }, { $0.rightMargin = 0 }, { $0.layerOrder = ["volume", "ma"] },
        ]
        out["firstRun.base"] = describe(Store.firstRunReport(base))
        for (i, c) in changes.enumerated() { var s = base; c(&s); out["firstRun.\(i)"] = describe(Store.firstRunReport(s)) }
        for k in 0..<40 {
            var s = base
            for _ in 0..<Int.random(in: 1...5, using: &r) { changes.randomElement(using: &r)!(&s) }
            out["firstRunMix.\(k)"] = describe(Store.firstRunReport(s))
        }
        return out
    }
}

final class SettingsModelTests: XCTestCase {
    @MainActor func testSettings() {
        let answers = SettingsCases.answers()
        if ProcessInfo.processInfo.environment["RECORD_FILE_MODELS"] == "settings" { FileFixtures.save("settings", answers.mapValues(FileFixtures.fnv)) }
        guard let rec = FileFixtures.load("settings") else { return XCTFail("no recorded Swift answers for settings") }
        XCTAssertEqual(Set(rec.keys), Set(answers.keys), "settings: cases")
        let bad = answers.filter { rec[$0.key] != FileFixtures.fnv($0.value) }.map(\.key).sorted()
        XCTAssertEqual(bad, [], "settings: differs from the Swift answers")
    }

    /// The chart style's shipped defaults come from the core; the struct's own initial values must agree.
    func testChartStyleDefaults() { XCTAssertEqual(Defaults.chartStyle, ChartStyle()) }
}

/// IndicatorDefaults: a study saved as the person's default for its kind and read back (the template drops what belongs
/// to one chart: pane height and side, a VWAP's date anchor). Recorded in fixtures/file-models/indicator-defaults.json.
@MainActor enum IndicatorDefaultCases {
    static func answers() -> [String: String] {
        var out: [String: String] = [:]
        var r = SeededRNG(515)
        let enc = JSONEncoder(); enc.outputFormatting = [.prettyPrinted, .sortedKeys]
        let saved = LocalPrefs.shared.stringMap(IndicatorDefaults.studiesKey)
        for k in 0..<120 {
            var s = SettingsCases.study(&r)
            if k % 3 == 0 { s.paneHeight = 120; s.abovePrice = true }
            if k % 4 == 0 { var v = s.vw ?? VWAPOptions(); v.anchor = ["date:1700000000", "date:", "W", "xdate:1"].randomElement(using: &r)!; s.vw = v }
            IndicatorDefaults.save(s)
            var t = IndicatorDefaults.template(s.kind)
            let fresh = t.map { $0.id != s.id } ?? false
            t?.id = SettingsCases.uuid0
            out["template.\(k)"] = "\(fresh) " + (t.flatMap { try? enc.encode($0) }.map { String(decoding: $0, as: UTF8.self) } ?? "nil")
        }
        LocalPrefs.shared.set(saved.isEmpty ? nil : saved, forKey: IndicatorDefaults.studiesKey)
        return out
    }
}

final class IndicatorDefaultsModelTests: XCTestCase {
    @MainActor func testTemplates() {
        let answers = IndicatorDefaultCases.answers()
        if ProcessInfo.processInfo.environment["RECORD_FILE_MODELS"] == "indicator-defaults" { FileFixtures.save("indicator-defaults", answers.mapValues(FileFixtures.fnv)) }
        guard let rec = FileFixtures.load("indicator-defaults") else { return XCTFail("no recorded Swift answers for indicator-defaults") }
        XCTAssertEqual(Set(rec.keys), Set(answers.keys))
        XCTAssertEqual(answers.filter { rec[$0.key] != FileFixtures.fnv($0.value) }.map(\.key).sorted(), [])
    }
}

/// Reading settings.json: the core's reading (ui_state.rs `settings_load`, which the app's typed state is built from)
/// against Foundation's `JSONDecoder` on Store.UIState itself, on valid files bent every way: keys missing, null or of
/// another type, numbers as whole or fractional doubles, lower-case and broken UUIDs, unknown enum values and keys,
/// trailing commas, repeated keys, numbers out of a double's range.
@MainActor enum SettingsReadCases {
    static func mutate(_ v: Any, _ r: inout SeededRNG, depth: Int = 0) -> Any? {
        let swaps: [Any?] = [nil, NSNull(), "x", 6, 6.5, 6.0, true, [Any](), [String: Any](), "11111111-2222-4333-8444-55555555555a", "Candles",
                             "EMA", "bogus", -1, 1e20, [1, 2], ["a"], ["k": 1.5]]
        if depth > 0 && Int.random(in: 0..<4, using: &r) == 0 { return swaps.randomElement(using: &r)! }
        if var o = v as? [String: Any], !o.isEmpty {
            let k = o.keys.sorted().randomElement(using: &r)!
            if let n = mutate(o[k]!, &r, depth: depth + 1) { o[k] = n } else { o[k] = nil }
            if Int.random(in: 0..<6, using: &r) == 0 { o["unknownKey"] = 1 }
            return o
        }
        if var a = v as? [Any], !a.isEmpty {
            let i = Int.random(in: 0..<a.count, using: &r)
            if let n = mutate(a[i], &r, depth: depth + 1) { a[i] = n } else { a.remove(at: i) }
            return a
        }
        if let s = v as? String, s.count == 36, s.contains("-") { return [s.lowercased(), String(s.dropLast()), s + "0"].randomElement(using: &r)! }
        if let n = v as? NSNumber, !(v is Bool) { return [n.doubleValue + 0.5, n.doubleValue.rounded(), 1e300, -0.0].randomElement(using: &r)! }
        return swaps.randomElement(using: &r)!
    }

    static func texts() -> [String] {
        var r = SeededRNG(8080)
        var out = SettingsCases.texts + ["{\"locked\":false,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{},}",
                                         "{\"locked\":false,\"locked\":true,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{}}",
                                         "\u{FEFF}{\"locked\":false,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{}}",
                                         "{\"locked\":false,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{},\"watchlistWidth\":1e-400}",
                                         "{\"locked\":false,\"logScale\":false,\"percentScale\":false,\"inverted\":false,\"autoScale\":true,\"compareSymbols\":[],\"drawings\":{},\"zoom\":{\"a\":1e400}}"]
        for _ in 0..<400 {
            let u = SettingsCases.state(&r)
            guard let t = RustCore.encoded(u), let o = try? JSONSerialization.jsonObject(with: Data(t.utf8)) else { continue }
            var m: Any = o
            for _ in 0..<Int.random(in: 0...3, using: &r) { m = mutate(m, &r) ?? m }
            if let d = try? JSONSerialization.data(withJSONObject: m, options: [.fragmentsAllowed]) { out.append(String(decoding: d, as: UTF8.self)) }
        }
        return out
    }
}

final class SettingsReadTests: XCTestCase {
    @MainActor func testReadsAsSwiftsDecoder() {
        var bad: [String] = [], read = 0
        for t in SettingsReadCases.texts() {
            let swift = (try? JSONDecoder().decode(Store.UIState.self, from: Data(t.utf8))).flatMap(Store.settingsText)
            let core = Store.decodeUIState(Data(t.utf8)).flatMap(Store.settingsText)
            if swift != nil { read += 1 }
            if swift != core { bad.append(t) }
        }
        XCTAssertEqual(bad, [])
        XCTAssertGreaterThan(read, 100, "enough files still readable after the changes")
    }

    /// The enums' raw values the core checks settings.json against are the Swift enums' cases.
    func testEnumValues() {
        guard let e = RustCore.call("uiEnums", [:]) else { return XCTFail("no answer") }
        func eq(_ k: String, _ v: [String]) { XCTAssertEqual(e[k] as? [String], v, k) }
        eq("StudyKind", StudyKind.allCases.map(\.rawValue)); eq("MovingAverage.Kind", MovingAverage.Kind.allCases.map(\.rawValue))
        eq("PriceSource", PriceSource.allCases.map(\.rawValue)); eq("DrawingTool", DrawingTool.allCases.map(\.rawValue))
        eq("ChartType", ChartType.allCases.map(\.rawValue)); eq("Interval", Interval.allCases.map(\.rawValue))
        eq("ProviderKind", ProviderKind.allCases.map(\.rawValue)); eq("AppearanceMode", AppearanceMode.allCases.map(\.rawValue))
        eq("VPStyle", VPStyle.allCases.map(\.rawValue)); eq("NetVolumeOptions.Mode", NetVolumeOptions.Mode.allCases.map(\.rawValue))
    }
}
