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

/// True when most bars have no range: the source only publishes closes, so the chart draws a line whatever type is
/// chosen (theme.rs). Derived from the data each time, never saved.
func isCloseOnly(_ bars: [Bar], symbol: String) -> Bool {
    RustCore.call("closeOnly", ["flat": bars.suffix(200).map { $0.high == $0.low }, "symbol": symbol, "perp": IndexCFD.perpBacked(symbol)])?["r"] as? Bool ?? false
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
                .buttonStyle(.borderless).tip(W("chartStyleSettings"))
                .popover(isPresented: $showStyle, arrowEdge: .bottom) { ChartStyleSettings().environment(store) }
        }
    }
}

/// The chart style settings: the theme picker, then the core's rows (style_ui.rs) with this platform's controls.
struct ChartStyleSettings: View {
    @Environment(Store.self) private var store

    private static func json(_ s: ChartStyle) -> [String: Any] {
        ((try? JSONSerialization.jsonObject(with: JSONEncoder().encode(s))) as? [String: Any]) ?? [:]
    }
    private var page: [String: Any] {
        RustCore.call("stylePage", [
            "style": Self.json(store.chartStyle), "applied": Self.json(ThemeState.shared.current.apply(store.chartStyle)),
            "prefs": ["chart.extHoursColor": store.extHoursColor, "chart.extHoursOpacity": store.extHoursOpacity, "chart.overnightOpacity": store.overnightOpacity] as [String: Any],
            "tint": ThemeState.shared.current.sessionTint,
        ]) ?? [:]
    }

    /// A row's change: the core says what to save, in the chart's style or in the preferences.
    private func edit(_ row: String, _ value: Any) {
        guard let e = RustCore.call("styleEdit", ["row": row, "value": value]) else { return }
        if e["reset"] as? Bool == true { store.chartStyle = Defaults.chartStyle }
        if let patch = e["style"] as? [String: Any],
           let d = try? JSONSerialization.data(withJSONObject: Self.json(store.chartStyle).merging(patch) { $1 }),
           let s = try? JSONDecoder().decode(ChartStyle.self, from: d) { store.chartStyle = s }
        let p = e["prefs"] as? [String: Any] ?? [:]
        if let c = p["chart.extHoursColor"] as? String { store.extHoursColor = c }
        if let o = p["chart.extHoursOpacity"] as? Double { store.extHoursOpacity = o }
        if let o = p["chart.overnightOpacity"] as? Double { store.overnightOpacity = o }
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
        let p = page
        let rows = p["rows"] as? [[String: Any]] ?? []
        // The candle parts, bars and line share one grid (their colors line up); the rest are rows of their own.
        let inGrid = ["columns", "part", "colors", "toggle", "line"]
        return VStack(alignment: .leading, spacing: 10) {
            Text(W("theme")).font(.headline)
            ThemePicker(columns: 3)
            Divider()
            ForEach(Array(rows.prefix { !inGrid.contains($0["kind"] as? String ?? "") }.enumerated()), id: \.offset) { _, r in plainRow(r) }
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 8) {
                ForEach(Array(rows.filter { inGrid.contains($0["kind"] as? String ?? "") }.enumerated()), id: \.offset) { _, r in gridRow(r) }
            }
            ForEach(Array(rows.drop { !inGrid.contains($0["kind"] as? String ?? "") }.filter { !inGrid.contains($0["kind"] as? String ?? "") }.enumerated()), id: \.offset) { _, r in plainRow(r) }
            HStack {
                Spacer()
                Button(p["reset"] as? String ?? "") { edit("reset", true) }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private func gridRow(_ r: [String: Any]) -> some View {
        let id = r["id"] as? String ?? "", label = r["label"] as? String ?? ""
        switch r["kind"] as? String {
        case "columns":
            GridRow {
                Text("").gridColumnAlignment(.leading)
                Text(r["up"] as? String ?? "").font(.caption).foregroundStyle(.secondary)
                Text(r["down"] as? String ?? "").font(.caption).foregroundStyle(.secondary)
            }
        case "part":
            GridRow { partToggle(label, Binding(get: { r["shown"] as? Bool != false }, set: { edit(id, $0) })); swatch(r["up"]); swatch(r["down"]) }
        case "colors":
            GridRow {
                Text(label).lineLimit(1).fixedSize()
                swatch(r["up"]).disabled(r["enabled"] as? Bool == false)
                swatch(r["down"]).disabled(r["enabled"] as? Bool == false)
            }
        case "toggle":
            let on = Binding(get: { r["value"] as? Bool == true }, set: { edit(id, $0) })
            #if os(macOS)
            GridRow { Text(""); Toggle(label, isOn: on).gridCellColumns(2) }
            #else
            // The label in the grid's first column, as the rows above and below.
            GridRow { Text(label); Toggle(label, isOn: on).labelsHidden().gridCellColumns(2) }
            #endif
        case "line":
            let w = r["width"] as? [String: Any] ?? [:]
            GridRow {
                Text(label)
                swatch(["id": id, "color": r["color"] ?? ""])
                Stepper(w["text"] as? String ?? "", value: Binding(get: { w["value"] as? Double ?? 1 }, set: { edit(w["id"] as? String ?? "", $0) }),
                        in: (w["min"] as? Double ?? 0.5)...(w["max"] as? Double ?? 5), step: w["step"] as? Double ?? 0.5)
                    .fixedSize().help(r["help"] as? String ?? "")
            }
        default: EmptyView()
        }
    }

    @ViewBuilder private func plainRow(_ r: [String: Any]) -> some View {
        let id = r["id"] as? String ?? "", label = r["label"] as? String ?? ""
        switch r["kind"] as? String {
        case "choice":
            let picker = Picker(label, selection: Binding(get: { r["value"] as? String ?? "" }, set: { edit(id, $0) })) {
                ForEach(Array((r["options"] as? [[String: String]] ?? []).enumerated()), id: \.offset) { _, o in Text(o["title"] ?? "").tag(o["value"] ?? "") }
            }
            #if os(macOS)
            picker.frame(width: 260)
            #else
            HStack { Text(label); Spacer(); picker }
            #endif
        case "percent":
            HStack {
                // One line always: "Bar Thickness" wrapped in the phone's 100 pt column.
                Text(label).lineLimit(1).fixedSize().frame(minWidth: 100, alignment: .leading)
                Slider(value: Binding(get: { r["value"] as? Double ?? 0 }, set: { edit(id, $0) }), in: (r["min"] as? Double ?? 0)...(r["max"] as? Double ?? 100))
                Text(r["text"] as? String ?? "").monospacedDigit().frame(width: 40, alignment: .trailing)
            }
        case "tint":
            HStack {
                Text(label)
                Spacer()
                ColorPicker("", selection: Binding(get: { Color(hex: r["color"] as? String ?? "") }, set: { edit(id, $0.hexString) }), supportsOpacity: false)
                    .labelsHidden().help(r["help"] as? String ?? "")
                if r["custom"] as? Bool == true {
                    Button(r["reset"] as? String ?? "") { edit(id, "") }.buttonStyle(.borderless).font(.caption)
                }
            }
        case "divider": Divider()
        default: EmptyView()
        }
    }

    private func swatch(_ v: Any?) -> some View {
        let s = v as? [String: Any] ?? [:]
        return ColorPicker("", selection: Binding(get: { Color(hex: s["color"] as? String ?? "") }, set: { edit(s["id"] as? String ?? "", $0.hexString) })).labelsHidden()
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
