import SwiftUI

// Customizable inputs and styles for every indicator and for the moving-average set:
// price source, moving-average type, offset, per-line color / width / dash / visibility, guide levels and their
// fill, value precision; plus the person's own defaults for new indicators ("Save as my default").

/// The price an indicator reads from each bar.
enum PriceSource: String, Codable, CaseIterable, Identifiable {
    case close, open, high, low, hl2, hlc3, ohlc4
    var id: String { rawValue }
    var title: String { RustCore.kindTable.sources[rawValue] ?? rawValue }
    func values(_ bars: [Bar]) -> [Double] { RustCore.sourceValues(self, bars) ?? [] }
}

extension MovingAverage.Kind {
    var title: String { RustCore.kindTable.mas[rawValue] ?? rawValue }

    /// The average of `x` over `n` bars (`volume` only for VWMA). SMA and EMA are the chart's long-standing ones.
    func compute(_ x: [Double], _ n: Int, volume: [Double] = []) -> [Double] {
        RustCore.movingAverage(self, x, max(1, n), volume: volume) ?? [Double](repeating: .nan, count: x.count)
    }
}

extension MovingAverage {
    /// The line on the chart: the average of its source, moved by its offset (one direct call).
    func values(_ bars: [Bar]) -> [Double] {
        RustCore.maValues(kind: kind, source: source ?? .close, length: length, offset: offset ?? 0, bars)
            ?? [Double](repeating: .nan, count: bars.count)
    }
    /// Length 1…2000, offset ±500, width 0.5…6.
    var validated: MovingAverage {
        var m = self
        m.length = min(max(length, 1), 2000)
        if let o = offset { m.offset = o == 0 ? nil : min(max(o, -500), 500) }
        if let w = width { m.width = min(max(w, 0.5), 6) }
        return m
    }

    /// "8 EMAs & MAs", "4 EMAs", "3 MAs".
    static func title(_ list: [MovingAverage], narrow: Bool = false) -> String {
        RustCore.maTitle(list.map(\.kind), narrow: narrow) ?? "\(list.count) MAs"
    }
}

/// One output line's look, by line name ("Upper", "Signal"…).
struct LineStyle: Codable, Hashable {
    var color: String? = nil
    var width: Double? = nil
    var dashed: Bool? = nil
    var hidden: Bool? = nil
}

/// What a person changed on an indicator beyond its numeric inputs. Every field optional: nil is the indicator's own.
struct StudyStyle: Codable, Hashable {
    var source: PriceSource? = nil
    var maType: MovingAverage.Kind? = nil
    var offset: Int? = nil
    var precision: Int? = nil
    var lines: [String: LineStyle]? = nil
    var levels: [Double]? = nil
    var showLevels: Bool? = nil
    var levelFill: Bool? = nil
    var isEmpty: Bool { self == StudyStyle() }
}

extension StudyKind {
    private var info: RustCore.KindInfo? { RustCore.kindTable.kinds[rawValue] }
    /// The price it reads, for indicators that take one (nil: fixed inputs such as high/low/volume).
    var defaultSource: PriceSource? { info?.source }
    /// The moving average it is built on, where that can be changed.
    var defaultMA: MovingAverage.Kind? { info?.ma }
    /// Takes an offset (overlays drawn on price, and the plain averages).
    var takesOffset: Bool { info?.offset ?? false }
    /// Whole-number inputs (lengths); the rest are multipliers or percentages.
    func isInteger(_ param: Int) -> Bool {
        guard let i = info, param < i.integer.count else { return true }
        return i.integer[param]
    }
}

extension Study {
    /// The settings a person can change, applied to an indicator's computed lines.
    func styled(_ out: StudyOutput) -> StudyOutput {
        guard let st = style, !st.isEmpty else { return out }
        return RustCore.styled(st, out) ?? out
    }

    var source: PriceSource? { style?.source ?? kind.defaultSource }
    var maType: MovingAverage.Kind? { style?.maType ?? kind.defaultMA }

    /// Inputs within sense: lengths at least 1 (and whole), other inputs positive.
    var validated: Study {
        var s = self
        for k in s.params.indices {
            var v = s.params[k]
            if !v.isFinite { v = k < kind.params.count ? kind.params[k].1 : 1 }
            v = kind.isInteger(k) ? max(1, min(v.rounded(), 5000)) : max(0.0001, v)
            s.params[k] = v
        }
        if var st = s.style {
            if let o = st.offset { st.offset = o == 0 ? nil : min(max(o, -500), 500) }
            if let p = st.precision { st.precision = min(max(p, 0), 8) }
            if let lv = st.levels { st.levels = lv.filter(\.isFinite).sorted() }
            s.style = st.isEmpty ? nil : st
        }
        return s
    }

    /// The indicator as shipped, ignoring the person's saved default.
    static func shipped(_ kind: StudyKind) -> Study { Study(kind) }
}

/// The person's own defaults: a template per indicator kind and their moving-average set, kept in prefs.json
/// (which syncs between Mac and iPhone). "Reset to defaults" clears them.
enum IndicatorDefaults {
    static let studiesKey = "indicator.defaults", averagesKey = "indicator.movingAverages"

    static func template(_ kind: StudyKind) -> Study? {
        guard let json = LocalPrefs.shared.stringMap(studiesKey)[kind.rawValue], let d = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(Study.self, from: d)
    }

    static func save(_ s: Study) {
        // Without its id, pane height and side, and a VWAP's date anchor (they belong to one chart): ui_state.rs.
        guard let enc = RustCore.encoded(s),
              let json = RustCore.call("indicatorTemplate", ["study": enc, "id": UUID().uuidString])?["json"] as? String else { return }
        var map = LocalPrefs.shared.stringMap(studiesKey)
        map[s.kind.rawValue] = json
        LocalPrefs.shared.set(map, forKey: studiesKey)
    }

    static func clear(_ kind: StudyKind) {
        var map = LocalPrefs.shared.stringMap(studiesKey)
        map[kind.rawValue] = nil
        LocalPrefs.shared.set(map.isEmpty ? nil : map, forKey: studiesKey)
    }

    static var averages: [MovingAverage]? {
        guard let json = LocalPrefs.shared.optionalString(averagesKey), let d = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode([MovingAverage].self, from: d)
    }

    static func saveAverages(_ list: [MovingAverage]) {
        guard let d = try? JSONEncoder().encode(list), let json = String(data: d, encoding: .utf8) else { return }
        LocalPrefs.shared.set(json, forKey: averagesKey)
    }

    /// The person's moving-average set if they saved one, else the shipped one (fresh ids).
    static var startingAverages: [MovingAverage] {
        (averages ?? Defaults.averageSet).map { var m = $0; m.id = UUID(); return m }
    }

    static func clearAverages() { LocalPrefs.shared.set(nil, forKey: averagesKey) }

    static func clearAll() {
        LocalPrefs.shared.set(nil, forKey: studiesKey)
        LocalPrefs.shared.set(nil, forKey: averagesKey)
    }
}
