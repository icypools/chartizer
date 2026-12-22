import SwiftUI

// Chart types (candles, bars, Heikin-Ashi, line, area, baseline…) and their colors: the core's (theme.rs, style_ui.rs).
// One style is saved in settings.json and in each layout; Defaults.chartStyle is the shipped look.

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
}

// MARK: - Picker and style settings

/// Chart-type menu for the top bar.
struct ChartTypeMenu: View {
    @Environment(Store.self) private var store
    @StateVar private var showStyle = false

    var body: some View {
        let type = store.chartType
        let b = RustCore.call("chartTypeButton", ["type": type.rawValue, "symbol": store.barsSymbol ?? "", "flat": store.bars.suffix(200).map { $0.high == $0.low }]) ?? [:]
        HStack(spacing: 2) {
            Menu {
                CoreMenuItems(items: RustCore.call("chartTypeMenu", ["type": type.rawValue])?.list("items") ?? []) { id in
                    if id == "style" { showStyle = true } else { store.runMenu(id) }
                }
            } label: {
                Image(systemName: type.icon)
            }
            .borderlessMenu().menuIndicator(.hidden).fixedSize()
            .opacity(b["note"] is String ? 0.45 : 1)
            .tip(b.text("tip"))
            if let note = b["note"] as? String {
                Text(note).font(.caption2).foregroundStyle(.secondary).fixedSize().tip(b.text("noteTip"))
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

    /// A row's change: the core says what to save, in the chart's style or in the preferences.
    private func edit(_ row: String, _ value: Any) {
        guard let e = RustCore.call("styleEdit", ["row": row, "value": value]) else { return }
        if e["reset"] as? Bool == true || e["style"] is [String: Any] {
            store.edit(["cmd": "setChartStyle", "style": e["style"] ?? NSNull(), "reset": e["reset"] as? Bool == true])
        }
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
        let p = store.chartAnswer(["cmd": "stylePage"])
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
