import SwiftUI

// Indicator library: overlays drawn on the price chart and oscillators drawn in panes below it.
// All computed locally from the chart's bars by the Rust core (indicators.rs, ta.rs); NaN where there isn't enough
// history yet.

enum StudyKind: String, Codable, CaseIterable, Identifiable {
    // Overlays
    case bb = "Bollinger Bands", keltner = "Keltner Channels", donchian = "Donchian Channels", envelope = "Envelope"
    case vwap = "VWAP", supertrend = "SuperTrend", psar = "Parabolic SAR", ichimoku = "Ichimoku Cloud"
    case wma = "Weighted MA", hma = "Hull MA", vwma = "Volume-weighted MA", dema = "Double EMA", tema = "Triple EMA"
    case linreg = "Linear Regression"
    case vpVisible = "Volume Profile (Visible Range)", vpFixed = "Volume Profile (Fixed Period)"
    // Panes
    case rsi = "RSI", macd = "MACD", stoch = "Stochastic", stochRSI = "Stochastic RSI", atr = "ATR", adx = "ADX / DMI"
    case cci = "CCI", willr = "Williams %R", mfi = "Money Flow Index", obv = "On-Balance Volume", cmf = "Chaikin Money Flow"
    case roc = "Rate of Change", mom = "Momentum", ao = "Awesome Oscillator", trix = "TRIX", aroon = "Aroon"
    case hv = "Historical Volatility", bbPct = "Bollinger %B", bbWidth = "Bollinger BandWidth", relVol = "Relative Volume"
    case ultimate = "Ultimate Oscillator", chaikinOsc = "Chaikin Oscillator"
    case netVolume = "Net Dollar Volume"

    var id: String { rawValue }

    /// Its metadata, in the Rust core's table (indicators.rs), read once.
    private var info: RustCore.KindInfo? { RustCore.kindTable.kinds[rawValue] }

    var overlay: Bool { info?.overlay ?? false }

    /// Short name for the legend ("BB", "RSI").
    var short: String { info?.short ?? rawValue }

    var keywords: String { info?.keywords ?? "" }

    /// Parameter names and defaults.
    var params: [(String, Double)] { info?.params ?? [] }

    var defaultColor: String { info?.color ?? Palette.orange }
}

struct Study: Codable, Identifiable, Hashable {
    var id = UUID()
    var kind: StudyKind
    var params: [Double]
    var colorHex: String
    /// Height of its pane below the chart, once the user has resized it.
    var paneHeight: Double? = nil
    /// Its pane sits above the price chart (the price chart is a pane like the others and can move).
    var abovePrice: Bool? = nil
    /// Its pane's price scale stretched on the axis (1 = fitted; 2 = twice the span, so flatter).
    var paneScale: Double? = nil
    /// Volume profiles: the period of a fixed profile (an Interval; nil = the next timeframe up from the chart's),
    /// and the drawing options.
    var period: String? = nil
    var vp: VPOptions? = nil
    var vpOptions: VPOptions { vp ?? VPOptions() }
    /// VWAP: anchor, bands (nil on VWAPs saved before anchors: no bands, session / year anchor).
    var vw: VWAPOptions? = nil
    var vwapOptions: VWAPOptions { vw ?? VWAPOptions(bands: [false, false, false]) }
    /// Net Dollar Volume: mode, venues, filter.
    var nv: NetVolumeOptions? = nil
    var netVolumeOptions: NetVolumeOptions { nv ?? NetVolumeOptions() }
    /// Source, moving-average type, offset, line styles, levels and precision the person changed (IndicatorStyle.swift).
    var style: StudyStyle? = nil
    func profilePeriod(chart: Interval) -> Interval { period.flatMap(Interval.init(rawValue:)) ?? VolumeProfile.defaultPeriod(for: chart) }

    init(_ kind: StudyKind) {
        self.kind = kind; params = kind.params.map(\.1); colorHex = kind.defaultColor
        if kind == .vwap { vw = VWAPOptions() }
    }

    func p(_ i: Int) -> Double { i < params.count ? params[i] : (i < kind.params.count ? kind.params[i].1 : 0) }
    func n(_ i: Int) -> Int { max(1, Int(p(i).rounded())) }
    var title: String {
        if kind == .vpVisible { return "VPVR \(n(0))" }
        if kind == .vwap { return vwapOptions.anchor.map { "VWAP " + VWAPAnchor($0, intraday: false).label } ?? "VWAP" }
        if kind == .vpFixed { return "VP \(period ?? "auto") \(n(0))" }
        let ps = params.map { $0 == $0.rounded() ? String(Int($0)) : String(format: "%g", $0) }
        return ps.isEmpty ? kind.short : "\(kind.short) \(ps.joined(separator: " "))"
    }
}

struct StudyLine {
    enum Style { case line, histogram, dots, dashed, stepped }
    var name: String
    var values: [Double]
    var colorHex: String
    var style: Style = .line
    var width: CGFloat = 1.3
    /// Per-bar colors for histograms (e.g. MACD rising/falling); nil = colorHex.
    var colors: [String]? = nil
    /// Turned off in the indicator's settings: not drawn and not in the legend.
    var hidden = false
}

struct StudyOutput {
    var lines: [StudyLine] = []
    var levels: [Double] = []                    // dashed horizontal guides (30/70…)
    var range: (Double, Double)? = nil            // fixed pane scale (0…100)
    var fills: [(Int, Int, String)] = []          // shade between two lines (indices) with a color
    /// Shade between the outer guide levels (nil: on for fixed-scale oscillators such as RSI).
    var levelFill: Bool? = nil
    /// Decimals for values in the legend and on the axis (nil: by size).
    var precision: Int? = nil
    /// A short remark after the legend values, with more in its tooltip (Net Dollar Volume: venues counted).
    var note: String? = nil
    var noteDetail: String? = nil
}

extension Study {
    /// Every study of a chart on one bar set (the chart's recompute, once per data change): one call to the Rust core
    /// for all of them, the same results as `compute` on each. Volume profiles give an empty output (VolumeProfile.swift;
    /// ChartView builds and draws them).
    static func computeAll(_ studies: [Study], _ bars: [Bar], intraday: Bool, utcSessions: Bool = false) -> [StudyOutput] {
        let batch = studies.indices.filter { studies[$0].kind != .vpVisible && studies[$0].kind != .vpFixed }
        var out = [StudyOutput](repeating: StudyOutput(), count: studies.count)
        guard !batch.isEmpty, let r = RustCore.studies(batch.map { studies[$0] }, bars, intraday: intraday, utc: utcSessions) else { return out }
        for (k, i) in batch.enumerated() { out[i] = r[k] }
        return out
    }

    /// `utcSessions`: 24-hour markets (crypto) start a new VWAP session at 00:00 UTC instead of New York midnight.
    func compute(_ bars: [Bar], intraday: Bool, utcSessions: Bool = false) -> StudyOutput {
        Self.computeAll([self], bars, intraday: intraday, utcSessions: utcSessions)[0]
    }
}

// MARK: - Picker and settings UI

/// Searchable indicator list (⌘/ or the Indicators button). Click to add.
struct IndicatorPicker: View {
    @Environment(Store.self) private var store
    var onEditMAs: () -> Void = {}
    @StateVar private var query = ""

    /// The built-in indicators (the moving-average set and the volume) the search matches: key, name, short name.
    private var builtinMatches: [(key: String, name: String, short: String)] {
        let all = [("ma", "Moving Averages", "MA"), ("volume", "Volume", "Vol"), ("events", "Earnings & Dividends", "Events")]
        let q = query.lowercased().trimmingCharacters(in: .whitespaces)
        return all.filter { q.isEmpty || $0.1.lowercased().contains(q) || $0.2.lowercased().contains(q) }.map { (key: $0.0, name: $0.1, short: $0.2) }
    }

    private var matches: [StudyKind] {
        let q = query.lowercased().trimmingCharacters(in: .whitespaces)
        guard !q.isEmpty else { return StudyKind.allCases }
        return StudyKind.allCases.filter { $0.rawValue.lowercased().contains(q) || $0.short.lowercased().contains(q) || $0.keywords.contains(q) }
    }

    #if os(iOS)
    @Environment(\.dismiss) private var dismiss

    /// The phone: a full-height list with search, what's on the chart (tap to edit, swipe to remove), then the library.
    var body: some View {
        List {
            if query.isEmpty, !store.studies.isEmpty || store.hasBuiltin("ma") || store.hasBuiltin("volume") || store.hasBuiltin("events") {
                Section("On the Chart") {
                    ForEach(store.studies) { st in
                        NavigationLink {
                            StudySettings(id: st.id).frame(maxWidth: .infinity)
                                .navigationTitle(st.title).navigationBarTitleDisplayMode(.inline)
                        } label: { LabeledContent(st.title, value: st.kind.overlay ? "price chart" : "pane") }
                        .swipeActions { Button("Remove", role: .destructive) { removeAfterEditing { store.removeStudy(st.id) } } }
                    }
                    if store.hasBuiltin("ma") {
                        NavigationLink {
                            MovingAverageEditor(isHidden: { store.hiddenSeries.contains("ma:\($0)") }, toggleHidden: { store.toggleHidden("ma:\($0)") })
                                .navigationTitle("Moving Averages").navigationBarTitleDisplayMode(.inline)
                        } label: { LabeledContent("Moving Averages", value: "\(store.movingAverages.count)") }
                        .swipeActions { Button("Remove", role: .destructive) { removeAfterEditing { store.removeBuiltin("ma") } } }
                    }
                    if store.hasBuiltin("volume") {
                        LabeledContent("Volume", value: "price chart")
                            .swipeActions { Button("Remove", role: .destructive) { store.removeBuiltin("volume") } }
                    }
                    if store.hasBuiltin("events") {
                        LabeledContent("Earnings & Dividends", value: "bubbles")
                            .swipeActions { Button("Remove", role: .destructive) { store.removeBuiltin("events") } }
                    }
                }
            }
            phoneBuiltins()
            phoneSection("On the price chart", matches.filter(\.overlay))
            phoneSection("Below the chart", matches.filter { !$0.overlay })
        }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search indicators")
        .navigationTitle("Indicators").navigationBarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
    }

    /// The moving averages and the volume, to add back once removed.
    @ViewBuilder private func phoneBuiltins() -> some View {
        if !builtinMatches.isEmpty {
            Section("Moving Averages, Volume and Events") {
                ForEach(builtinMatches, id: \.key) { b in
                    Button { store.addBuiltin(b.key) } label: {
                        HStack {
                            Text(b.name).foregroundStyle(.primary)
                            Spacer()
                            if store.hasBuiltin(b.key) { Text("added").font(.caption).foregroundStyle(.secondary) }
                            Image(systemName: "plus.circle").foregroundStyle(.tint)
                        }
                    }
                    .disabled(store.hasBuiltin(b.key))
                }
            }
        }
    }

    @ViewBuilder private func phoneSection(_ title: String, _ kinds: [StudyKind]) -> some View {
        if !kinds.isEmpty {
            Section(title) {
                ForEach(kinds) { k in
                    Button { store.addStudy(k) } label: {
                        HStack {
                            Text(k.rawValue).foregroundStyle(.primary)
                            Spacer()
                            let n = store.studies.filter { $0.kind == k }.count
                            if n > 0 { Text(n == 1 ? "added" : "\(n) added").font(.caption).foregroundStyle(.secondary) }
                            Image(systemName: "plus.circle").foregroundStyle(.tint)
                        }
                    }
                }
            }
        }
    }
    #else
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TextField("Search indicators", text: $query).textFieldStyle(.roundedBorder)
            ScrollView {
                VStack(alignment: .leading, spacing: 2) {
                    #if os(iOS)
                    // On the phone the legend has no gear: edit each indicator from here.
                    if query.isEmpty, !store.studies.isEmpty {
                        Text("On the Chart").font(.caption.weight(.semibold)).foregroundStyle(.secondary).padding(.top, 6)
                        ForEach(store.studies) { st in
                            NavigationLink {
                                StudySettings(id: st.id).frame(maxWidth: .infinity)
                                    .navigationTitle(st.title).navigationBarTitleDisplayMode(.inline)
                            } label: { row(st.title, detail: "Edit") }
                            .buttonStyle(.plain)
                        }
                    }
                    if query.isEmpty, store.hasBuiltin("ma") {
                        NavigationLink {
                            MovingAverageEditor(isHidden: { store.hiddenSeries.contains("ma:\($0)") }, toggleHidden: { store.toggleHidden("ma:\($0)") })
                            .navigationTitle("Moving Averages").navigationBarTitleDisplayMode(.inline)
                        } label: { row("Moving Averages…", detail: "\(store.movingAverages.count) on chart") }
                        .buttonStyle(.plain)
                    }
                    #else
                    if query.isEmpty, store.hasBuiltin("ma") {
                        Button { onEditMAs() } label: {
                            row("Moving Averages…", detail: "\(store.movingAverages.count) on chart")
                        }.buttonStyle(.plain)
                    }
                    #endif
                    // On the chart, the averages are the "Moving Averages…" row above (their editor): listed here only to add.
                    let builtins = builtinMatches.filter { !(query.isEmpty && $0.key == "ma" && store.hasBuiltin("ma")) }
                    if !builtins.isEmpty {
                        Text("Moving Averages, Volume and Events").font(.caption.weight(.semibold)).foregroundStyle(.secondary).padding(.top, 6)
                        ForEach(builtins, id: \.key) { b in
                            // One wording for all three: "on chart", and a click takes it off again (undoable).
                            Button { if store.hasBuiltin(b.key) { store.removeBuiltin(b.key) } else { store.addBuiltin(b.key) } } label: {
                                row(b.name, detail: store.hasBuiltin(b.key) ? "on chart · click to remove" : b.short)
                            }.buttonStyle(.plain)
                        }
                    }
                    section("On the price chart", matches.filter(\.overlay))
                    section("Below the chart", matches.filter { !$0.overlay })
                }
            }
            .frame(height: 380)
            if !store.studies.isEmpty {
                Divider()
                Text("On chart: " + store.studies.map(\.title).joined(separator: ", ")).font(.caption).foregroundStyle(.secondary).lineLimit(2)
            }
        }
        .frame(width: 320)
    }
    #endif

    @ViewBuilder private func section(_ title: String, _ kinds: [StudyKind]) -> some View {
        if !kinds.isEmpty {
            Text(title).font(.caption.weight(.semibold)).foregroundStyle(.secondary).padding(.top, 6)
            ForEach(kinds) { k in
                Button { store.addStudy(k) } label: {
                    row(k.rawValue, detail: store.studies.contains { $0.kind == k } ? "added" : k.short == k.rawValue ? "" : k.short)
                }.buttonStyle(.plain)
            }
        }
    }

    private func row(_ title: String, detail: String) -> some View {
        HStack {
            Text(title)
            Spacer()
            Text(detail).font(.caption).foregroundStyle(.secondary)
        }
        .padding(.vertical, 4).padding(.horizontal, 6)
        .contentShape(Rectangle())
        .modifier(HoverHighlight())
    }
}

private struct HoverHighlight: ViewModifier {
    @StateVar private var on = false
    func body(content: Content) -> some View {
        content.background(RoundedRectangle(cornerRadius: 5).fill(on ? Color.accentColor.opacity(0.12) : .clear))
            .onHover { on = $0 }
    }
}

/// A VWAP's anchor (a period, the bars in view, or a date), its ±σ bands and their fill.
struct VWAPSettings: View {
    @Environment(Store.self) private var store
    let id: UUID

    private var opts: VWAPOptions { store.studies[id: id].vwapOptions }
    private func set(_ f: (inout VWAPOptions) -> Void) { var o = opts; f(&o); store.studies[id: id].vw = o }

    var body: some View {
        let anchor = VWAPAnchor(opts.anchor, intraday: store.interval.isIntraday)
        let isDate: Bool = { if case .date = anchor { return true }; return false }()
        FormStack {
            SettingRow("Anchor") {
            Picker("", selection: Binding(get: { isDate ? "date" : (opts.anchor ?? "") }, set: { v in
                set { o in
                    if v == "date" { o.anchor = VWAPAnchor.date(store.bars.last.map { Calendar.current.startOfDay(for: $0.time) } ?? Date()).raw }
                    else { o.anchor = v.isEmpty ? nil : v }
                }
            })) {
                Text("Auto (\(store.interval.isIntraday ? "session" : "year"))").tag("")
                ForEach(VWAPAnchor.periods, id: \.0) { Text($0.1).tag($0.0.rawValue) }
                Text("Bars in view").tag("visible")
                Text("From a date…").tag("date")
            }
            .labelsHidden()
            }
            if case .date(let d) = anchor {
                SettingRow("From") {
                    DateField(date: Binding(get: { d }, set: { v in set { $0.anchor = VWAPAnchor.date(v).raw } }),
                              time: store.interval.isIntraday)
                }
            }
            let bands = ForEach(0..<3, id: \.self) { k in
                Toggle("\(Platform.isMac ? "" : "Band ")±\(String(format: "%g", store.studies[id: id].p(k)))σ", isOn: Binding(
                    get: { k < opts.bands.count && opts.bands[k] },
                    set: { v in set { o in while o.bands.count < 3 { o.bands.append(false) }; o.bands[k] = v } }))
            }
            #if os(macOS)
            SettingRow("Bands") { bands }
            #else
            bands
            #endif
            SettingRow("Band Fill") { Toggle(Platform.isMac ? "Inner Band" : "", isOn: Binding(get: { opts.fill }, set: { v in set { $0.fill = v } })) }
            if Platform.isMac { Text("Right-click the chart for a VWAP anchored at that bar.").font(.caption).foregroundStyle(.secondary) }
        }
        #if os(macOS)
        .toggleStyle(.checkbox)
        #endif
    }
}

/// Period, placement and on / off options of a volume profile. Its colors come from the chart theme.
struct ProfileSettings: View {
    @Environment(Store.self) private var store
    let id: UUID

    private func opt(_ kp: WritableKeyPath<VPOptions, Bool>) -> Binding<Bool> {
        Binding(get: { store.studies[id: id].vpOptions[keyPath: kp] },
                set: { v in var o = store.studies[id: id].vpOptions; o[keyPath: kp] = v; store.studies[id: id].vp = o })
    }

    private func flag(_ kp: WritableKeyPath<VPOptions, Bool?>) -> Binding<Bool> {
        Binding(get: { store.studies[id: id].vpOptions[keyPath: kp] ?? false },
                set: { v in var o = store.studies[id: id].vpOptions; o[keyPath: kp] = v; store.studies[id: id].vp = o })
    }

    var body: some View {
        let st = store.studies[id: id]
        FormStack {
            if st.kind == .vpFixed {
                SettingRow("Period") {
                    Picker("", selection: Binding(get: { st.period ?? "" }, set: { store.studies[id: id].period = $0.isEmpty ? nil : $0 })) {
                        Text("Auto (\(VolumeProfile.defaultPeriod(for: store.interval).longName))").tag("")
                        ForEach(VolumeProfile.periods) { Text($0.longName).tag($0.rawValue) }
                    }
                    .labelsHidden()
                }
            }
            SettingRow("Placement") {
                Picker("", selection: opt(\.left)) { Text("Left").tag(true); Text("Right").tag(false) }
                    .pickerStyle(.segmented).labelsHidden()
            }
            SettingRow("Style") {
                Picker("", selection: Binding(get: { st.vpOptions.drawStyle }, set: { v in
                    var o = store.studies[id: id].vpOptions; o.style = v; o.outline = v != .filled; store.studies[id: id].vp = o
                })) { ForEach(VPStyle.allCases) { Text($0.label).tag($0) } }
                    .labelsHidden()
            }
            if st.vpOptions.drawStyle != .filled {
                SettingRow("Outline Width") {
                    Stepper(String(format: "%g pt", st.vpOptions.lineWidth), value: Binding(get: { st.vpOptions.lineWidth }, set: { v in
                        var o = store.studies[id: id].vpOptions; o.outlineWidth = v; store.studies[id: id].vp = o
                    }), in: 0.5...4, step: 0.5)
                }
            }
            Toggle("Up / down colors", isOn: opt(\.split))
            Toggle("Point of Control", isOn: opt(\.poc))
            Toggle("Value Area Lines", isOn: opt(\.valueArea))
            if st.kind == .vpFixed {
                Toggle("Extend POC until Revisited", isOn: opt(\.extendPOC))
                Toggle("Extend Value Area until Revisited", isOn: flag(\.extendVA))
                Toggle("Previous period high / low", isOn: flag(\.priorLevels))
                Toggle("Period Open Lines", isOn: flag(\.openLines))
                Toggle("Volume and Range under Each", isOn: flag(\.stats))
            }
            Toggle("Price Labels", isOn: opt(\.labels))
            Text("Colors follow the chart theme.").font(.caption).foregroundStyle(.secondary)
        }
        #if os(macOS)
        .toggleStyle(.checkbox)
        #endif
    }
}

/// One row of an indicator's settings: the name in a fixed-width column, then its control, so every row lines up.
struct SettingRow<Content: View>: View {
    let title: String
    @ViewBuilder var content: Content
    init(_ title: String, @ViewBuilder content: () -> Content) { self.title = title; self.content = content() }
    var body: some View {
        #if os(iOS)
        LabeledContent(title) { HStack(spacing: 8) { content } }
        #else
        HStack(spacing: 8) {
            Text(title).frame(width: 100, alignment: .leading)
            content
        }
        #endif
    }
}

/// A column of settings: a VStack on the Mac, and on the phone a Group, so each control is its own Form row.
struct FormStack<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        #if os(iOS)
        Group { content }
        #else
        VStack(alignment: .leading, spacing: 6) { content }
        #endif
    }
}

extension Array where Element == Study {
    /// An indicator by id, safe when it has just been removed: reads give a stand-in, writes do nothing. Settings
    /// panels bind through this, so a field that ends editing after Remove can't index past the end of the array
    /// (or write into a different indicator that moved into its place).
    subscript(id id: UUID) -> Study {
        get { first { $0.id == id } ?? Study(.bb) }
        set { if let i = firstIndex(where: { $0.id == id }) { self[i] = newValue } }
    }
}
