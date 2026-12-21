import SwiftUI

// Settings sheets for the moving-average set and for any indicator, shared by the Mac and iOS apps.

/// The chart's moving averages: type, length, price source, offset, color, width, dash and visibility of each;
/// add and remove lines; save the set as your default or go back to it.
struct MovingAverageEditor: View {
    @Environment(Store.self) private var store
    var isHidden: (UUID) -> Bool = { _ in false }
    var toggleHidden: (UUID) -> Void = { _ in }
    private static let palette = ["#2962FF", "#FF9800", "#E91E63", "#00BCD4", "#9C27B0", "#4CAF50", "#FFC107", "#795548"]

    var body: some View {
        #if os(iOS)
        phoneForm.keyboardDoneButton()
        #else
        macBody
        #endif
    }

    #if os(iOS)
    // The phone: a form, one section per average.
    private var phoneForm: some View {
        Form {
            ForEach(Array(store.movingAverages.enumerated()), id: \.element.id) { k, ma in
                Section {
                    HStack {
                        Toggle("", isOn: Binding(get: { !isHidden(ma.id) }, set: { _ in toggleHidden(ma.id) })).labelsHidden()
                        Spacer()
                        ColorPicker("Color", selection: Binding(get: { Color(hex: ma.colorHex) }, set: { binding(ma.id, \.colorHex).wrappedValue = $0.hexString }))
                            .labelsHidden()
                    }
                    Picker("Type", selection: binding(ma.id, \.kind)) {
                        ForEach(MovingAverage.Kind.allCases, id: \.self) { Text($0.title).tag($0) }
                    }
                    LabeledContent("Length") {
                        TextField("Length", value: binding(ma.id, \.length), format: .number)
                            .keyboardType(.numberPad).multilineTextAlignment(.trailing)
                    }
                    Picker("Source", selection: Binding(get: { ma.source ?? .close }, set: { binding(ma.id, \.source).wrappedValue = $0 == .close ? nil : $0 })) {
                        ForEach(PriceSource.allCases) { Text($0.title).tag($0) }
                    }
                    Stepper("Offset: \(ma.offset ?? 0) bars", value: Binding(get: { ma.offset ?? 0 }, set: { binding(ma.id, \.offset).wrappedValue = $0 }), in: -500...500)
                    Stepper(String(format: "Width: %g pt", ma.width ?? 1.2), value: Binding(get: { ma.width ?? 1.2 }, set: { binding(ma.id, \.width).wrappedValue = $0 }),
                            in: 0.5...6, step: 0.5)
                    Toggle("Dashed", isOn: Binding(get: { ma.dashed == true }, set: { binding(ma.id, \.dashed).wrappedValue = $0 ? true : nil }))
                    Button("Remove", role: .destructive) { let mid = ma.id; removeAfterEditing { store.movingAverages.removeAll { $0.id == mid } } }
                } header: {
                    Text("\(k + 1). \(ma.label)").foregroundStyle(Color(hex: ma.colorHex))
                }
            }
            Section {
                Button { add() } label: { Label("Add Moving Average", systemImage: "plus") }
            }
            Section {
                DefaultButtons(hasSaved: IndicatorDefaults.averages != nil,
                               save: { IndicatorDefaults.saveAverages(store.movingAverages) },
                               reset: { store.movingAverages = IndicatorDefaults.startingAverages },
                               shipped: { store.movingAverages = Defaults.averageSet; IndicatorDefaults.clearAverages() })
            } footer: {
                Text("Your default is used on new charts and when you reset.")
            }
        }
    }
    #else
    private var macBody: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Moving Averages").font(.headline)
            if store.movingAverages.isEmpty {
                Text("No moving averages. Add one below.").font(.callout).foregroundStyle(.secondary)
            }
            ForEach(store.movingAverages) { ma in row(ma) }
            Button { add() } label: { Label("Add Moving Average", systemImage: "plus") }
            Divider()
            DefaultButtons(hasSaved: IndicatorDefaults.averages != nil,
                           save: { IndicatorDefaults.saveAverages(store.movingAverages) },
                           reset: { store.movingAverages = IndicatorDefaults.startingAverages },
                           shipped: { store.movingAverages = Defaults.averageSet; IndicatorDefaults.clearAverages() })
        }
        .padding(16)
        .frame(width: 470)
    }
    #endif

    private func binding<T>(_ id: UUID, _ kp: WritableKeyPath<MovingAverage, T>) -> Binding<T> {
        Binding(get: { store.movingAverages.first { $0.id == id }?[keyPath: kp] ?? MovingAverage(kind: .sma, length: 1, colorHex: "")[keyPath: kp] },
                set: { v in
                    guard let i = store.movingAverages.firstIndex(where: { $0.id == id }) else { return }
                    var m = store.movingAverages[i]; m[keyPath: kp] = v; store.movingAverages[i] = m.validated
                })
    }

    @ViewBuilder private func row(_ ma: MovingAverage) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Toggle("", isOn: Binding(get: { !isHidden(ma.id) }, set: { _ in toggleHidden(ma.id) })).labelsHidden().checkboxStyle()
                    .help("Show on the chart")
                Picker("", selection: binding(ma.id, \.kind)) {
                    ForEach(MovingAverage.Kind.allCases, id: \.self) { Text($0.title).tag($0) }
                }
                .labelsHidden().frame(width: Platform.isMac ? 190 : nil)
                TextField("Length", value: binding(ma.id, \.length), format: .number)
                    .frame(width: 56).multilineTextAlignment(.trailing)
                    #if os(iOS)
                    .keyboardType(.numberPad).textFieldStyle(.roundedBorder)
                    #endif
                ColorPicker("", selection: Binding(get: { Color(hex: ma.colorHex) }, set: { binding(ma.id, \.colorHex).wrappedValue = $0.hexString }))
                    .labelsHidden()
                Spacer(minLength: 0)
                Button(role: .destructive) { let mid = ma.id; removeAfterEditing { store.movingAverages.removeAll { $0.id == mid } } } label: { Image(systemName: "minus.circle") }
                    .buttonStyle(.borderless).help("Remove")
            }
            HStack(spacing: 10) {
                Picker("Source", selection: Binding(get: { ma.source ?? .close }, set: { binding(ma.id, \.source).wrappedValue = $0 == .close ? nil : $0 })) {
                    ForEach(PriceSource.allCases) { Text($0.title).tag($0) }
                }
                .fixedSize()
                Stepper("Offset \(ma.offset ?? 0)", value: Binding(get: { ma.offset ?? 0 }, set: { binding(ma.id, \.offset).wrappedValue = $0 }), in: -500...500)
                    .fixedSize().help("Bars to shift the line: positive to the right")
                Stepper(String(format: "%g pt", ma.width ?? 1.2), value: Binding(get: { ma.width ?? 1.2 }, set: { binding(ma.id, \.width).wrappedValue = $0 }),
                        in: 0.5...6, step: 0.5).fixedSize()
                Toggle("Dashed", isOn: Binding(get: { ma.dashed == true }, set: { binding(ma.id, \.dashed).wrappedValue = $0 ? true : nil }))
                    .checkboxStyle().fixedSize()
            }
            .font(.callout).padding(.leading, Platform.isMac ? 24 : 0)
        }
        .padding(.vertical, 2)
    }

    private func add() {
        let used = Set(store.movingAverages.map { $0.colorHex.uppercased() })
        let color = Self.palette.first { !used.contains($0) } ?? Self.palette[store.movingAverages.count % Self.palette.count]
        let next = (store.movingAverages.map(\.length).max() ?? 10) * 2
        store.movingAverages.append(MovingAverage(kind: .ema, length: min(next, 500), colorHex: color))
    }
}

/// Ends any edit in a text field first (it writes back to what it edits), then runs `remove` on the next turn of
/// the run loop, so a field can't end editing on something that is gone.
@MainActor func removeAfterEditing(_ remove: @escaping @MainActor () -> Void) {
    #if os(macOS)
    NSApp.keyWindow?.makeFirstResponder(nil)
    #else
    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    #endif
    DispatchQueue.main.async { remove() }
}

/// "Save as My Default", "Reset to my default" and "Shipped defaults", the same in every indicator sheet.
struct DefaultButtons: View {
    let hasSaved: Bool
    let save: () -> Void
    let reset: () -> Void
    let shipped: () -> Void
    @StateVar private var saved = false

    var body: some View {
        HStack {
            Button(saved ? "Saved" : "Save as My Default") { save(); saved = true }
                .help("New charts and new copies of this indicator start with these settings")
            Menu("Reset") {
                if hasSaved || saved { Button("To My Default") { reset() } }
                Button("To Shipped Default") { shipped(); saved = false }
            }
            .fixedSize()
        }
        .buttonStyle(.borderless)   // in a List row on the phone, each control takes its own taps
        .font(.callout)
    }
}

/// Inputs, price source, moving-average type, offset, per-line styles, guide levels and their fill, and value
/// precision of one indicator (legend gear). Volume profiles and VWAP add their own options.
struct StudySettings: View {
    @Environment(Store.self) private var store
    let id: UUID

    var body: some View {
        #if os(iOS)
        phoneBody.keyboardDoneButton()
        #else
        macBody
        #endif
    }

    #if os(iOS)
    /// The phone: a form with a section per group of settings.
    @ViewBuilder private var phoneBody: some View {
        if let i = store.studies.firstIndex(where: { $0.id == id }) {
            let s = store.studies[id: id]
            Form {
                if !s.kind.params.isEmpty { Section("Inputs") { inputs(i, s) } }
                if s.kind.defaultSource != nil || s.kind.defaultMA != nil || s.kind.takesOffset {
                    Section { calculation(i, s) }
                }
                if s.kind == .vpFixed || s.kind == .vpVisible { Section("Profile") { ProfileSettings(id: id) } }
                if s.kind == .vwap { Section("Anchor and Bands") { VWAPSettings(id: id) } }
                if s.kind == .netVolume { Section("Volume") { NetVolumeSettings(id: id) } }
                if s.kind != .vpFixed && s.kind != .vpVisible {
                    Section("Lines") { lines(i, s) }
                    Section { levels(i, s); decimals(i, s) }
                }
                Section {
                    DefaultButtons(hasSaved: IndicatorDefaults.template(s.kind) != nil,
                                   save: { IndicatorDefaults.save(store.studies[id: id]) },
                                   reset: { replace(i, with: store.newStudy(s.kind)) },
                                   shipped: { IndicatorDefaults.clear(s.kind); replace(i, with: store.newStudy(s.kind)) })
                    Button("Remove Indicator", role: .destructive) { removeSafely(s.id) }.foregroundStyle(.red)
                } footer: { Text("Your default is used each time you add this indicator.") }
            }
        }
    }
    #endif

    @ViewBuilder private func calculation(_ i: Int, _ s: Study) -> some View {
        if s.kind.defaultSource != nil {
            SettingRow("Source") {
                Picker("", selection: styleBinding(i, \.source, default: s.kind.defaultSource!)) {
                    ForEach(PriceSource.allCases) { Text($0.title).tag($0) }
                }.labelsHidden()
            }
        }
        if let def = s.kind.defaultMA {
            SettingRow("Average") {
                Picker("", selection: styleBinding(i, \.maType, default: def)) {
                    ForEach(MovingAverage.Kind.allCases, id: \.self) { Text($0.title).tag($0) }
                }.labelsHidden()
            }
        }
        if s.kind.takesOffset {
            SettingRow("Offset") {
                Stepper("\(s.style?.offset ?? 0) bars", value: Binding(get: { s.style?.offset ?? 0 }, set: { v in
                    setStyle(i) { $0.offset = v == 0 ? nil : v }
                }), in: -500...500)
            }
        }
    }

    private func decimals(_ i: Int, _ s: Study) -> some View {
        SettingRow("Decimals") {
            Picker("", selection: Binding(get: { s.style?.precision ?? -1 }, set: { v in setStyle(i) { $0.precision = v < 0 ? nil : v } })) {
                Text("Auto").tag(-1)
                ForEach(0...8, id: \.self) { Text("\($0)").tag($0) }
            }.labelsHidden()
        }
    }

    @ViewBuilder private var macBody: some View {
        if let i = store.studies.firstIndex(where: { $0.id == id }) {
            let s = store.studies[id: id]
            Group {
                VStack(alignment: .leading, spacing: 8) {
                    Text(s.kind.rawValue).font(.headline)
                    section("Inputs")
                    inputs(i, s)
                    calculation(i, s)
                    if s.kind == .vpFixed || s.kind == .vpVisible { ProfileSettings(id: id) }
                    if s.kind == .vwap { VWAPSettings(id: id) }
                    if s.kind == .netVolume { NetVolumeSettings(id: id) }
                    if s.kind != .vpFixed && s.kind != .vpVisible {
                        section("Style")
                        lines(i, s)
                        levels(i, s)
                        decimals(i, s)
                    }
                    Divider().padding(.vertical, 4)
                    HStack {
                        DefaultButtons(hasSaved: IndicatorDefaults.template(s.kind) != nil,
                                       save: { IndicatorDefaults.save(store.studies[id: id]) },
                                       reset: { replace(i, with: store.newStudy(s.kind)) },
                                       shipped: { IndicatorDefaults.clear(s.kind); replace(i, with: store.newStudy(s.kind)) })
                        Spacer()
                        Button("Remove", role: .destructive) { removeSafely(s.id) }.font(.callout)
                    }
                }
                .padding(16)
            }
            .frame(width: 340)
        }
    }

    /// Ends any edit in a field first (it writes back to the indicator), then removes it on the next turn of the
    /// run loop, so nothing in this panel reads an indicator that is gone.
    private func removeSafely(_ sid: UUID) { removeAfterEditing { store.removeStudy(sid) } }

    private func section(_ t: String) -> some View {
        Text(t.uppercased()).font(.caption.weight(.semibold)).foregroundStyle(.secondary).padding(.top, 4)
    }

    /// Keeps the indicator's place, pane and size; takes everything else from `fresh`.
    private func replace(_ i: Int, with fresh: Study) {
        var st = fresh; let old = store.studies[id: id]
        st.id = old.id; st.paneHeight = old.paneHeight; st.abovePrice = old.abovePrice; st.paneScale = old.paneScale
        store.studies[id: id] = st
    }

    private func setStyle(_ i: Int, _ f: (inout StudyStyle) -> Void) {
        var st = store.studies[id: id]; var s = st.style ?? StudyStyle(); f(&s)
        st.style = s.isEmpty ? nil : s
        store.studies[id: id] = st.validated
    }

    private func styleBinding<T: Equatable>(_ i: Int, _ kp: WritableKeyPath<StudyStyle, T?>, default d: T) -> Binding<T> {
        Binding(get: { store.studies[id: id].style?[keyPath: kp] ?? d }, set: { v in setStyle(i) { $0[keyPath: kp] = v == d ? nil : v } })
    }

    @ViewBuilder private func inputs(_ i: Int, _ s: Study) -> some View {
        ForEach(Array(s.kind.params.enumerated()), id: \.offset) { k, p in
            let value = Binding(get: { store.studies[id: id].p(k) }, set: { (v: Double) in
                var st = store.studies[id: id]
                while st.params.count <= k { st.params.append(st.kind.params[st.params.count].1) }
                st.params[k] = p.0.hasSuffix("%") ? min(max(v, 1), 100) : v
                store.studies[id: id] = st.validated
            })
            SettingRow(p.0) {
                if p.0.hasSuffix("%") {
                    Slider(value: Binding(get: { value.wrappedValue }, set: { value.wrappedValue = $0.rounded() }), in: 1...100)
                        .frame(maxWidth: .infinity)
                    TextField("", value: value, format: .number).frame(width: 44).multilineTextAlignment(.trailing)
                } else {
                    TextField("", value: value, format: .number).frame(width: 70).multilineTextAlignment(.trailing)
                    #if os(iOS)
                        .keyboardType(.decimalPad).textFieldStyle(.roundedBorder)
                    #endif
                    if let sh = Study.shipped(s.kind).params[safe: k], sh != store.studies[id: id].p(k) {
                        Text("default \(sh == sh.rounded() ? String(Int(sh)) : String(format: "%g", sh))")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
        }
        if s.kind != .vpFixed && s.kind != .vpVisible && s.kind != .netVolume && s.kind.params.isEmpty {
            Text("No inputs.").font(.callout).foregroundStyle(.secondary)
        }
    }

    /// One row per output line: shown, color, width, dashed.
    @ViewBuilder private func lines(_ i: Int, _ s: Study) -> some View {
        let shipped = s.compute([], intraday: false)
        let shown = s.styled(shipped)
        ForEach(Array(shown.lines.enumerated()), id: \.offset) { k, l in
            let name = l.name
            #if os(iOS)
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Toggle(name, isOn: Binding(get: { !l.hidden }, set: { v in setLine(i, name) { $0.hidden = v ? nil : true } }))
                    ColorPicker("", selection: Binding(get: { Color(hex: l.colorHex) }, set: { c in
                        if k == 0 { store.studies[id: id].colorHex = c.hexString; setLine(i, name) { $0.color = nil } }
                        else { setLine(i, name) { $0.color = c.hexString } }
                    })).labelsHidden().fixedSize()
                }
                if l.style != .histogram && l.style != .dots {
                    HStack {
                        Stepper(String(format: "Width %g", Double(l.width)), value: Binding(get: { Double(l.width) }, set: { v in setLine(i, name) { $0.width = v } }),
                                in: 0.5...6, step: 0.5)
                        Spacer(minLength: 12)
                        Toggle("Dashed", isOn: Binding(get: { l.style == .dashed }, set: { v in setLine(i, name) { $0.dashed = v } })).fixedSize()
                    }
                }
            }
            #else
            HStack(spacing: 8) {
                Toggle("", isOn: Binding(get: { !l.hidden }, set: { v in setLine(i, name) { $0.hidden = v ? nil : true } }))
                    .labelsHidden().checkboxStyle()
                Text(name).frame(width: 78, alignment: .leading).lineLimit(1)
                ColorPicker("", selection: Binding(get: { Color(hex: l.colorHex) }, set: { c in
                    // The first line's color is the indicator's own color (legend, tags).
                    if k == 0 { store.studies[id: id].colorHex = c.hexString; setLine(i, name) { $0.color = nil } }
                    else { setLine(i, name) { $0.color = c.hexString } }
                })).labelsHidden()
                if l.style != .histogram && l.style != .dots {
                    Stepper(String(format: "%g", Double(l.width)), value: Binding(get: { Double(l.width) }, set: { v in setLine(i, name) { $0.width = v } }),
                            in: 0.5...6, step: 0.5).fixedSize()
                    Toggle("Dashed", isOn: Binding(get: { l.style == .dashed }, set: { v in setLine(i, name) { $0.dashed = v } }))
                        .checkboxStyle().fixedSize()
                }
            }
            .font(.callout)
            #endif
        }
    }

    private func setLine(_ i: Int, _ name: String, _ f: (inout LineStyle) -> Void) {
        setStyle(i) { st in
            var map = st.lines ?? [:]; var l = map[name] ?? LineStyle(); f(&l)
            map[name] = l == LineStyle() ? nil : l
            st.lines = map.isEmpty ? nil : map
        }
    }

    /// Guide levels (30 / 70…): on or off, their values, and the shade between the outer two.
    @ViewBuilder private func levels(_ i: Int, _ s: Study) -> some View {
        let base = s.compute([], intraday: false)
        if !base.levels.isEmpty {
            let current = s.style?.levels ?? base.levels
            SettingRow("Levels") {
                Toggle("", isOn: Binding(get: { s.style?.showLevels != false }, set: { v in setStyle(i) { $0.showLevels = v ? nil : false } }))
                    .labelsHidden().checkboxStyle()
                TextField("", text: Binding(get: { current.map { $0 == $0.rounded() ? String(Int($0)) : String(format: "%g", $0) }.joined(separator: ", ") },
                                            set: { t in
                    let vals = t.split(whereSeparator: { $0 == "," || $0 == " " }).compactMap { Double($0) }
                    setStyle(i) { $0.levels = vals.isEmpty || vals.sorted() == base.levels ? nil : vals }
                }))
                .help("Comma-separated, e.g. 20, 50, 80")
            }
            if base.levels.count >= 2 {
                SettingRow("Level fill") {
                    Toggle(Platform.isMac ? "Between the outer levels" : "", isOn: Binding(get: { s.style?.levelFill ?? (base.range != nil) }, set: { v in
                        setStyle(i) { $0.levelFill = v == (base.range != nil) ? nil : v }
                    })).checkboxStyle()
                }
            }
        }
    }
}

extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}

/// Net Dollar Volume: what's added up, crypto venues and the wash-trade filter, and which venues were counted.
struct NetVolumeSettings: View {
    @Environment(Store.self) private var store
    let id: UUID
    private var o: NetVolumeOptions { store.studies[id: id].netVolumeOptions }
    private func set(_ f: (inout NetVolumeOptions) -> Void) {
        var st = store.studies[id: id]; var v = st.netVolumeOptions; f(&v); st.nv = v; store.studies[id: id] = st
    }

    var body: some View {
        SettingRow("Show") {
            Picker("", selection: Binding(get: { o.mode }, set: { m in set { $0.mode = m } })) {
                ForEach(NetVolumeOptions.Mode.allCases) { Text($0.title).tag($0) }
            }.labelsHidden()
        }
        Toggle("Crypto: Add Up Every Venue", isOn: Binding(get: { o.allVenues }, set: { v in set { $0.allVenues = v } }))
        if o.allVenues {
            Toggle("Include Perpetuals", isOn: Binding(get: { o.perps }, set: { v in set { $0.perps = v } }))
            Toggle("Filter Wash Trading (Outlier Venues)", isOn: Binding(get: { o.dropOutliers }, set: { v in set { $0.dropOutliers = v } }))
            Text("Venues").font(.caption).foregroundStyle(.secondary)
            ForEach(CryptoVenue.allCases, id: \.self) { v in
                Toggle(v.title, isOn: Binding(get: { !o.excluded.contains(v.rawValue) }, set: { on in
                    set { $0.excluded.removeAll { $0 == v.rawValue }; if !on { $0.excluded.append(v.rawValue) } }
                }))
            }
        }
        if let sym = store.barsSymbol,
           let s = NetVolumeService.shared.series(.init(symbol: sym, interval: store.interval, options: o)), !s.venues.isEmpty {
            let detail = NetVolumeService.output(store.studies[id: id], symbol: sym, interval: store.interval, bars: []).noteDetail ?? ""
            Text(detail).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
        Text("Dollar volume = volume × typical price. A venue's bar is filtered when its volume per unit of price range is far above the other venues' (3 robust standard deviations).")
            .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
    }
}
