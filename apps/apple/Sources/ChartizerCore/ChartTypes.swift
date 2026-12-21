import SwiftUI

// Chart types (candles, bars, Heikin-Ashi, line, area, baseline…) and their colors. One ChartStyle is saved in
// settings.json and in each layout; Defaults.chartStyle is the shipped look (hollow white up, solid black down).

enum ChartType: String, Codable, CaseIterable, Identifiable {
    case bars = "Bars", candles = "Candles", hollow = "Hollow candles", heikinAshi = "Heikin-Ashi"
    case volumeCandles = "Volume candles", line = "Line", lineMarkers = "Line with markers", step = "Step line"
    case area = "Area", hlcArea = "HLC area", baseline = "Baseline", columns = "Columns", highLow = "High-low"
    var id: String { rawValue }

    var icon: String {
        switch self {
        case .bars: "chart.bar.xaxis"; case .candles, .volumeCandles: "chart.bar.fill"; case .hollow: "chart.bar"
        case .heikinAshi: "chart.bar.doc.horizontal"; case .line: "chart.xyaxis.line"; case .lineMarkers: "point.topleft.down.to.point.bottomright.curvepath"
        case .step: "stairs"; case .area, .hlcArea: "chart.line.uptrend.xyaxis"; case .baseline: "chart.line.flattrend.xyaxis"
        case .columns: "chart.bar"; case .highLow: "arrow.up.and.down"
        }
    }
    var usesLine: Bool { [.line, .lineMarkers, .step, .area, .hlcArea, .baseline].contains(self) }
    /// The name shown ("Hollow Candles", the core's `ChartType::label`); `rawValue` is the saved one.
    var label: String { Self.labels[rawValue] ?? rawValue }
    private static let labels = (RustCore.call("chartTypeLabels", [:]) as? [String: String]) ?? [:]
    /// The chart type menu's items (menus.rs `chart_type`): the types, then Style Settings….
    static func menuItems(current: ChartType) -> [[String: Any]] {
        RustCore.call("chartTypeMenu", ["type": current.rawValue])?["items"] as? [[String: Any]] ?? []
    }
}

struct ChartStyle: Codable, Equatable {
    var type: ChartType = .candles
    // Candles: body, border and wick colors for up and down bars, each part switchable.
    var upBody = "#FFFFFF", downBody = "#000000"
    var upBorder = "#000000", downBorder = "#000000"
    var upWick = "#000000", downWick = "#000000"
    var showBody = true, showBorder = true, showWick = true
    /// Bars, columns, hollow candles, high-low and baseline use these.
    var upColor = "#089981", downColor = "#F23645"
    /// Bars, high-low and baseline in black and white like the candles (line color, gray fills) instead of up/down colors.
    var monoBars = true
    /// Width of candle bodies and bars as a share of the space per bar.
    var thickness = 0.7
    var lineColor = "#000000", lineWidth = 1.5
    /// Fill under area / HLC area / baseline charts.
    var areaOpacity = 0.15
    /// Baseline level as a share of the visible price range (0.5 = middle).
    var baselineLevel = 0.5

    // Old settings files may lack newer keys: decode what's there and keep defaults for the rest.
    init() {}
    init(from d: Decoder) throws {
        let c = try d.container(keyedBy: CodingKeys.self)
        let x = ChartStyle()
        func v<T: Decodable>(_ k: CodingKeys, _ def: T) -> T { ((try? c.decodeIfPresent(T.self, forKey: k)) ?? nil) ?? def }
        type = v(.type, x.type); upBody = v(.upBody, x.upBody); downBody = v(.downBody, x.downBody)
        upBorder = v(.upBorder, x.upBorder); downBorder = v(.downBorder, x.downBorder)
        upWick = v(.upWick, x.upWick); downWick = v(.downWick, x.downWick)
        showBody = v(.showBody, x.showBody); showBorder = v(.showBorder, x.showBorder); showWick = v(.showWick, x.showWick)
        upColor = v(.upColor, x.upColor); downColor = v(.downColor, x.downColor); thickness = v(.thickness, x.thickness)
        lineColor = v(.lineColor, x.lineColor); lineWidth = v(.lineWidth, x.lineWidth)
        areaOpacity = v(.areaOpacity, x.areaOpacity); baselineLevel = v(.baselineLevel, x.baselineLevel)
        monoBars = v(.monoBars, x.monoBars)
    }
}

/// True when most bars have no range (open = high = low = close): the source only publishes closes, so the chart
/// draws a line whatever type is chosen. Derived from the data each time, never saved.
func isCloseOnly(_ bars: [Bar], symbol: String) -> Bool {
    let n = min(bars.count, 200)
    // Thin crypto markets have many single-trade minutes; those are real candles, not a close-only feed.
    guard n > 0, SymbolMap.cryptoProduct(symbol) == nil, !IndexCFD.perpBacked(symbol) else { return false }
    let flat = bars.suffix(n).filter { $0.high == $0.low }.count
    return Double(flat) / Double(n) > 0.8
}

/// Heikin-Ashi bars for drawing, computed once per bar set instead of on every frame (the chart redraws on each hover,
/// scroll and zoom with the same bars). An entry is found by the bars' storage, which it keeps alive, so no other array
/// can take that address while it's cached; changed bars are new storage, so a tick or a reload recomputes.
enum HeikinAshiCache {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var entries: [(input: [Bar], output: [Bar])] = []

    static func bars(_ b: [Bar]) -> [Bar] {
        let id = b.withUnsafeBufferPointer { $0.baseAddress }
        lock.lock()
        if let i = entries.firstIndex(where: { $0.input.count == b.count && $0.input.withUnsafeBufferPointer { $0.baseAddress } == id }) {
            let out = entries[i].output
            if i > 0 { entries.insert(entries.remove(at: i), at: 0) }
            lock.unlock()
            return out
        }
        lock.unlock()
        let out = heikinAshi(b)
        lock.lock()
        entries.insert((b, out), at: 0)
        if entries.count > 4 { entries.removeLast() }       // a few charts (grid cells) at a time
        lock.unlock()
        return out
    }
}

/// Heikin-Ashi bars: averaged candles that smooth out noise. Used for drawing only; the price axis and
/// last-price label keep the real close.
func heikinAshi(_ b: [Bar]) -> [Bar] { RustCore.heikinAshi(b) ?? b }

// MARK: - Picker and style settings

/// Chart-type menu for the top bar.
struct ChartTypeMenu: View {
    @Environment(Store.self) private var store
    @StateVar private var showStyle = false
    private var forcedLine: Bool {
        if store.chartStyle.type.usesLine { return false }
        guard let sym = store.barsSymbol else { return false }
        return isCloseOnly(store.bars, symbol: sym)
    }

    var body: some View {
        HStack(spacing: 2) {
            Menu {
                CoreMenuItems(items: ChartType.menuItems(current: store.chartStyle.type)) { id in
                    if id == "style" { showStyle = true } else if let t = ChartType(rawValue: String(id.dropFirst(5))) { store.chartStyle.type = t }
                }
            } label: {
                Image(systemName: store.chartStyle.type.icon)
            }
            .borderlessMenu().menuIndicator(.hidden).fixedSize()
            .opacity(forcedLine ? 0.45 : 1)
            .tip("Chart type: \(store.chartStyle.type.label)")
            if forcedLine {
                Text("Line (close-only data)").font(.caption2).foregroundStyle(.secondary).fixedSize()
                    .tip("This series only has closing prices, so it's drawn as a line. Your chart type is unchanged.")
            }
            Button { showStyle.toggle() } label: { Image(systemName: "slider.horizontal.3") }
                .buttonStyle(.borderless).tip("Chart style settings")
                .popover(isPresented: $showStyle, arrowEdge: .bottom) { ChartStyleSettings().environment(store) }
        }
    }
}

struct ChartStyleSettings: View {
    @Environment(Store.self) private var store

    private func color(_ kp: WritableKeyPath<ChartStyle, String>) -> Binding<Color> {
        Binding(get: { Color(hex: ThemeState.shared.current.apply(store.chartStyle)[keyPath: kp]) }, set: { store.chartStyle[keyPath: kp] = $0.hexString })
    }
    private func flag(_ kp: WritableKeyPath<ChartStyle, Bool>) -> Binding<Bool> {
        Binding(get: { store.chartStyle[keyPath: kp] }, set: { store.chartStyle[keyPath: kp] = $0 })
    }
    private func num(_ kp: WritableKeyPath<ChartStyle, Double>) -> Binding<Double> {
        Binding(get: { store.chartStyle[keyPath: kp] }, set: { store.chartStyle[keyPath: kp] = $0 })
    }

    var body: some View {
        #if os(macOS)
        ScrollView { content.padding(16) }
            .frame(width: 400)
            .frame(maxHeight: 720)
            .fixedSize(horizontal: false, vertical: true)
        #else
        content.padding(16)
        #endif
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Theme").font(.headline)
            ThemePicker(columns: 3)
            Divider()
            Picker("Type", selection: Binding(get: { store.chartStyle.type }, set: { store.chartStyle.type = $0 })) {
                ForEach(ChartType.allCases) { Text($0.label).tag($0) }
            }
            .frame(width: 260)
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 8) {
                GridRow {
                    Text("").gridColumnAlignment(.leading)
                    Text("Up").font(.caption).foregroundStyle(.secondary)
                    Text("Down").font(.caption).foregroundStyle(.secondary)
                }
                GridRow { partToggle("Body", flag(\.showBody)); picker(\.upBody); picker(\.downBody) }
                GridRow { partToggle("Border", flag(\.showBorder)); picker(\.upBorder); picker(\.downBorder) }
                GridRow { partToggle("Wick", flag(\.showWick)); picker(\.upWick); picker(\.downWick) }
                GridRow { Text("Bars, Baseline").lineLimit(1).fixedSize(); picker(\.upColor).disabled(store.chartStyle.monoBars); picker(\.downColor).disabled(store.chartStyle.monoBars) }
                GridRow { Text(""); Toggle("Black and White", isOn: flag(\.monoBars)).gridCellColumns(2) }
                GridRow {
                    Text("Line")
                    picker(\.lineColor)
                    Stepper(String(format: "%.1f pt", store.chartStyle.lineWidth), value: num(\.lineWidth), in: 0.5...5, step: 0.5)
                        .fixedSize()
                }
            }
            LabeledSlider(title: "Bar Thickness", value: num(\.thickness), range: 0.1...1)
            LabeledSlider(title: "Area Fill", value: num(\.areaOpacity), range: 0...0.6)
            LabeledSlider(title: "Baseline Level", value: num(\.baselineLevel), range: 0...1)
            Divider()
            ExtendedHoursSettings()
            HStack {
                Spacer()
                Button("Reset to Defaults") {
                    store.chartStyle = Defaults.chartStyle
                    store.extHoursColor = Defaults.extHoursColor; store.extHoursOpacity = Defaults.extHoursOpacity
                    store.overnightOpacity = Defaults.overnightOpacity
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func picker(_ kp: WritableKeyPath<ChartStyle, String>) -> some View {
        ColorPicker("", selection: color(kp)).labelsHidden()
    }
}

/// A candle part's on/off: a checkbox on the Mac; on iOS the name and a switch, the name on one line
/// ("Border" broke into "Bor-der" next to the wide iOS switch).
@ViewBuilder private func partToggle(_ title: String, _ on: Binding<Bool>) -> some View {
    #if os(macOS)
    Toggle(title, isOn: on)
    #else
    HStack(spacing: 8) {
        Text(title).lineLimit(1).fixedSize()
        Spacer(minLength: 4)
        Toggle(title, isOn: on).labelsHidden()
    }
    #endif
}

private struct LabeledSlider: View {
    let title: String
    @Binding var value: Double
    let range: ClosedRange<Double>
    var body: some View {
        HStack {
            // One line always: "Bar Thickness" wrapped in the phone's 100 pt column.
            Text(title).lineLimit(1).fixedSize().frame(minWidth: 100, alignment: .leading)
            Slider(value: $value, in: range)
            Text(String(format: "%.0f%%", value * 100)).monospacedDigit().frame(width: 40, alignment: .trailing)
        }
    }
}

/// Color of the pre/post-market and overnight shading, the pre/post-market opacity and the overnight one (8 PM–4 AM).
struct ExtendedHoursSettings: View {
    @Environment(Store.self) private var store
    var body: some View {
        @Bindable var store = store
        let theme = ThemeState.shared.current
        HStack {
            Text("Extended Hours")
            Spacer()
            ColorPicker("", selection: Binding(get: { Color(hex: store.extHoursColor.isEmpty ? theme.sessionTint : store.extHoursColor) },
                                               set: { store.extHoursColor = $0.hexString }), supportsOpacity: false).labelsHidden()
            if !store.extHoursColor.isEmpty {
                Button("Theme Color") { store.extHoursColor = "" }.buttonStyle(.borderless).font(.caption)
            }
        }
        HStack {
            Text("Opacity")
            Slider(value: $store.extHoursOpacity, in: 0...40, step: 1)
            Text("\(Int(store.extHoursOpacity))%").monospacedDigit().frame(width: 36, alignment: .trailing)
        }
        HStack {
            Text("Overnight")
            Slider(value: $store.overnightOpacity, in: 0...40, step: 1)
            Text("\(Int(store.overnightOpacity))%").monospacedDigit().frame(width: 36, alignment: .trailing)
        }
    }
}
