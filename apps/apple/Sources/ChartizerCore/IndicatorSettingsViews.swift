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

/// "Save as My Default", "Reset to my default" and "Shipped defaults", the same in every indicator sheet; the words are
/// the core's (study_ui.rs `default_buttons`).
struct DefaultButtons: View {
    let hasSaved: Bool
    let save: () -> Void
    let reset: () -> Void
    let shipped: () -> Void
    @StateVar private var saved = false
    private static let words: [String: Any] = RustCore.call("studyDefaultButtons", [:]) ?? [:]
    private func w(_ k: String) -> String { Self.words[k] as? String ?? "" }

    var body: some View {
        HStack {
            Button(saved ? w("saved") : w("save")) { save(); saved = true }
                .help(w("saveHelp"))
            Menu(w("reset")) {
                if hasSaved || saved { Button(w("mineTitle")) { reset() } }
                Button(w("shipped")) { shipped(); saved = false }
            }
            .help(w("resetHelp"))
            .fixedSize()
        }
        .buttonStyle(.borderless)   // in a List row on the phone, each control takes its own taps
        .font(.callout)
    }
}

/// One indicator's settings (legend gear): the core's page (study_ui.rs: sections, rows, words and the edit rules),
/// drawn with SwiftUI's controls; volume profiles, VWAP and net dollar volume add their own panels.
struct StudySettings: View {
    @Environment(Store.self) private var store
    let id: UUID

    private var study: Study { store.studies[id: id] }
    private static func json(_ s: Study) -> Any {
        (try? JSONSerialization.jsonObject(with: JSONEncoder().encode(s))) ?? [:]
    }
    /// The core's page for the indicator as it is now.
    private var page: [String: Any] {
        RustCore.call("studyUi", ["study": Self.json(study), "saved": IndicatorDefaults.template(study.kind) != nil]) ?? [:]
    }
    private var sections: [[String: Any]] { page["sections"] as? [[String: Any]] ?? [] }

    /// A row's edit: the core applies it with its rules and hands the indicator back.
    private func edit(_ row: String, _ value: Any, field: String? = nil) {
        var args: [String: Any] = ["study": Self.json(study), "row": row, "value": value]
        if let field { args["field"] = field }
        guard let s = RustCore.call("studyUiEdit", args)?["study"],
              let data = try? JSONSerialization.data(withJSONObject: s),
              var st = try? JSONDecoder().decode(Study.self, from: data) else { return }
        st.id = id
        store.studies[id: id] = st
    }

    var body: some View {
        #if os(iOS)
        phoneBody.keyboardDoneButton()
        #else
        macBody
        #endif
    }

    @ViewBuilder private func panel(_ name: String?) -> some View {
        switch name {
        case "profile": ProfileSettings(id: id)
        case "vwap": VWAPSettings(id: id)
        case "netVolume": NetVolumeSettings(id: id)
        default: EmptyView()
        }
    }

    private var defaultButtons: some View {
        let kind = study.kind
        return DefaultButtons(hasSaved: IndicatorDefaults.template(kind) != nil,
                              save: { IndicatorDefaults.save(store.studies[id: id]) },
                              reset: { replace(with: store.newStudy(kind)) },
                              shipped: { IndicatorDefaults.clear(kind); replace(with: store.newStudy(kind)) })
    }

    #if os(iOS)
    /// The phone: a form with a section per group of settings.
    @ViewBuilder private var phoneBody: some View {
        if store.studies.contains(where: { $0.id == id }) {
            Form {
                ForEach(Array(sections.enumerated()), id: \.offset) { _, sec in
                    Section(sec["title"] as? String ?? "") {
                        panel(sec["panel"] as? String)
                        ForEach(Array((sec["rows"] as? [[String: Any]] ?? []).enumerated()), id: \.offset) { _, r in row(r) }
                    }
                }
                Section {
                    defaultButtons
                    Button(page["remove"] as? String ?? "", role: .destructive) { removeSafely(id) }.foregroundStyle(.red)
                } footer: { Text(page["footer"] as? String ?? "") }
            }
        }
    }
    #endif

    @ViewBuilder private var macBody: some View {
        if store.studies.contains(where: { $0.id == id }) {
            VStack(alignment: .leading, spacing: 8) {
                Text(page["title"] as? String ?? "").font(.headline)
                ForEach(Array(sections.enumerated()), id: \.offset) { _, sec in
                    Text((sec["title"] as? String ?? "").uppercased()).font(.caption.weight(.semibold)).foregroundStyle(.secondary).padding(.top, 4)
                    panel(sec["panel"] as? String)
                    ForEach(Array((sec["rows"] as? [[String: Any]] ?? []).enumerated()), id: \.offset) { _, r in row(r) }
                }
                Divider().padding(.vertical, 4)
                HStack {
                    defaultButtons
                    Spacer()
                    Button(page["remove"] as? String ?? "", role: .destructive) { removeSafely(id) }.font(.callout)
                }
                Text(page["footer"] as? String ?? "").font(.caption).foregroundStyle(.secondary)
            }
            .padding(16)
            .frame(width: 340)
        }
    }

    /// One row of the core's page.
    @ViewBuilder private func row(_ r: [String: Any]) -> some View {
        let rid = r["id"] as? String ?? ""
        let label = r["label"] as? String ?? ""
        let num = { (k: String) in (r[k] as? NSNumber)?.doubleValue ?? 0 }
        switch r["kind"] as? String {
        case "number":
            SettingRow(label) {
                TextField("", value: Binding(get: { num("value") }, set: { edit(rid, $0) }), format: .number)
                    .frame(width: 70).multilineTextAlignment(.trailing)
                #if os(iOS)
                    .keyboardType(.decimalPad).textFieldStyle(.roundedBorder)
                #endif
                if let h = r["hint"] as? String { Text(h).font(.caption).foregroundStyle(.secondary) }
            }
        case "percent":
            SettingRow(label) {
                Slider(value: Binding(get: { num("value") }, set: { edit(rid, $0.rounded()) }), in: num("min")...num("max"))
                    .frame(maxWidth: .infinity)
                TextField("", value: Binding(get: { num("value") }, set: { edit(rid, $0) }), format: .number)
                    .frame(width: 44).multilineTextAlignment(.trailing)
            }
        case "stepper":
            SettingRow(label) {
                Stepper(r["text"] as? String ?? "", value: Binding(get: { Int(num("value")) }, set: { edit(rid, $0) }),
                        in: Int(num("min"))...Int(num("max")))
            }
        case "choice":
            let opts = r["options"] as? [[String: Any]] ?? []
            SettingRow(label) {
                Picker("", selection: Binding(get: { "\(r["value"] ?? "")" }, set: { v in edit(rid, v) })) {
                    ForEach(Array(opts.enumerated()), id: \.offset) { _, o in Text(o["title"] as? String ?? "").tag("\(o["value"] ?? "")") }
                }.labelsHidden()
            }
        case "line":
            lineRow(r, rid: rid, label: label)
        case "levels":
            SettingRow(label) {
                Toggle("", isOn: Binding(get: { r["shown"] as? Bool != false }, set: { edit(rid, $0) })).labelsHidden().checkboxStyle()
                CommitField(text: r["text"] as? String ?? "") { edit(rid, $0) }
                    .help(r["help"] as? String ?? "")
            }
        case "toggle":
            SettingRow(label) {
                Toggle(Platform.isMac ? (r["detail"] as? String ?? "") : "", isOn: Binding(get: { r["value"] as? Bool == true }, set: { edit(rid, $0) }))
                    .checkboxStyle()
            }
        case "note":
            Text(label).font(.callout).foregroundStyle(.secondary)
        default:
            EmptyView()
        }
    }

    /// One output line: shown, color, width, dashed.
    @ViewBuilder private func lineRow(_ r: [String: Any], rid: String, label: String) -> some View {
        let shown = Binding(get: { r["shown"] as? Bool != false }, set: { edit(rid, $0, field: "shown") })
        let color = Binding(get: { Color(hex: r["color"] as? String ?? "#2962FF") }, set: { edit(rid, $0.hexString, field: "color") })
        let width = Binding(get: { (r["width"] as? NSNumber)?.doubleValue ?? 1 }, set: { edit(rid, $0, field: "width") })
        let dashed = Binding(get: { r["dashed"] as? Bool == true }, set: { edit(rid, $0, field: "dashed") })
        let range = ((r["minWidth"] as? NSNumber)?.doubleValue ?? 0.5)...((r["maxWidth"] as? NSNumber)?.doubleValue ?? 6)
        let step = (r["widthStep"] as? NSNumber)?.doubleValue ?? 0.5
        let sized = r["sized"] as? Bool != false, dashable = r["dashable"] as? Bool == true
        #if os(iOS)
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Toggle(label, isOn: shown)
                ColorPicker("", selection: color).labelsHidden().fixedSize()
            }
            if sized {
                HStack {
                    Stepper(r["widthText"] as? String ?? "", value: width, in: range, step: step)
                    Spacer(minLength: 12)
                    if dashable { Toggle("Dashed", isOn: dashed).fixedSize() }
                }
            }
        }
        #else
        HStack(spacing: 8) {
            Toggle("", isOn: shown).labelsHidden().checkboxStyle()
            Text(label).frame(width: 78, alignment: .leading).lineLimit(1)
            ColorPicker("", selection: color).labelsHidden()
            if sized {
                Stepper(String(format: "%g", width.wrappedValue), value: width, in: range, step: step).fixedSize()
                if dashable { Toggle("Dashed", isOn: dashed).checkboxStyle().fixedSize() }
            }
        }
        .font(.callout)
        #endif
    }

    /// Ends any edit in a field first (it writes back to the indicator), then removes it on the next turn of the
    /// run loop, so nothing in this panel reads an indicator that is gone.
    private func removeSafely(_ sid: UUID) { removeAfterEditing { store.removeStudy(sid) } }

    /// Keeps the indicator's place, pane and size; takes everything else from `fresh`.
    private func replace(with fresh: Study) {
        var st = fresh; let old = store.studies[id: id]
        st.id = old.id; st.paneHeight = old.paneHeight; st.abovePrice = old.abovePrice; st.paneScale = old.paneScale
        store.studies[id: id] = st
    }
}

/// A text field that hands its text over on Return or when it loses focus, not on every key (the levels: "20," must
/// stay typed while the next number comes).
private struct CommitField: View {
    let text: String
    let commit: (String) -> Void
    @StateVar private var draft: String?
    @FocusState private var focused: Bool

    var body: some View {
        TextField("", text: Binding(get: { draft ?? text }, set: { draft = $0 }))
            .focused($focused)
            .onSubmit { send() }
            .onChange(of: focused) { _, f in if !f { send() } }
    }

    private func send() {
        if let d = draft, d != text { commit(d) }
        draft = nil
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
