import SwiftUI

// Settings sheets for the moving-average set and for any indicator, shared by the Mac and iOS apps.

/// The chart's moving averages: type, length, price source, offset, color, width, dash and visibility of each;
/// add and remove lines; save the set as your default or go back to it. The page, its words and the rules for an edit
/// and for a new average are the core's (averages_ui.rs); the Store keeps the list.
struct MovingAverageEditor: View {
    @Environment(Store.self) private var store
    var isHidden: (UUID) -> Bool = { _ in false }
    var toggleHidden: (UUID) -> Void = { _ in }

    private static func json(_ list: [MovingAverage]) -> Any {
        (try? JSONSerialization.jsonObject(with: JSONEncoder().encode(list))) ?? []
    }
    private var page: [String: Any] {
        RustCore.call("averagesUi", ["averages": Self.json(store.movingAverages),
                                     "hidden": store.movingAverages.filter { isHidden($0.id) }.map(\.id.uuidString),
                                     "saved": IndicatorDefaults.averages != nil]) ?? [:]
    }
    private func w(_ p: [String: Any], _ k: String) -> String { (p["words"] as? [String: Any])?[k] as? String ?? "" }
    private func options(_ p: [String: Any], _ k: String) -> [(value: String, title: String)] {
        (p[k] as? [[String: Any]] ?? []).map { ($0["value"] as? String ?? "", $0["title"] as? String ?? "") }
    }
    private func range(_ p: [String: Any], _ k: String) -> [Double] {
        ((p["ranges"] as? [String: Any])?[k] as? [NSNumber] ?? []).map(\.doubleValue)
    }

    /// The core's answer to a change (`averagesUiEdit`, `averagesUiAdd`) becomes the Store's list.
    private func apply(_ fn: String, _ args: [String: Any]) {
        var a = args
        a["averages"] = Self.json(store.movingAverages)
        guard let list = RustCore.call(fn, a)?["averages"],
              let d = try? JSONSerialization.data(withJSONObject: list),
              let decoded = try? JSONDecoder().decode([MovingAverage].self, from: d) else { return }
        store.movingAverages = decoded
    }
    private func edit(_ id: UUID, _ field: String, _ value: Any) {
        apply("averagesUiEdit", ["id": id.uuidString, "field": field, "value": value])
    }
    private func add() { apply("averagesUiAdd", ["newId": UUID().uuidString]) }
    private func remove(_ id: UUID) { removeAfterEditing { store.movingAverages.removeAll { $0.id == id } } }

    private var defaultButtons: some View {
        DefaultButtons(hasSaved: IndicatorDefaults.averages != nil,
                       save: { IndicatorDefaults.saveAverages(store.movingAverages) },
                       reset: { store.movingAverages = IndicatorDefaults.startingAverages },
                       shipped: { store.movingAverages = Defaults.averageSet; IndicatorDefaults.clearAverages() })
    }

    /// One average's values as the core gives them, by id.
    private func rows(_ p: [String: Any]) -> [(id: UUID, r: [String: Any])] {
        (p["rows"] as? [[String: Any]] ?? []).compactMap { r in (r["id"] as? String).flatMap(UUID.init).map { ($0, r) } }
    }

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
        let p = page
        return Form {
            if let empty = p["empty"] as? String {
                Section { Text(empty).foregroundStyle(.secondary) }
            }
            ForEach(Array(rows(p).enumerated()), id: \.element.id) { k, row in
                let (id, r) = row
                Section {
                    HStack {
                        Toggle("", isOn: Binding(get: { !isHidden(id) }, set: { _ in toggleHidden(id) })).labelsHidden()
                        Spacer()
                        ColorPicker(w(p, "color"), selection: Binding(get: { Color(hex: r["color"] as? String ?? "") }, set: { edit(id, "color", $0.hexString) }))
                            .labelsHidden()
                    }
                    Picker(w(p, "type"), selection: Binding(get: { r["kind"] as? String ?? "" }, set: { edit(id, "kind", $0) })) {
                        ForEach(options(p, "kinds"), id: \.value) { Text($0.title).tag($0.value) }
                    }
                    LabeledContent(w(p, "length")) {
                        TextField(w(p, "length"), value: Binding(get: { r["length"] as? Int ?? 1 }, set: { edit(id, "length", $0) }), format: .number)
                            .keyboardType(.numberPad).multilineTextAlignment(.trailing)
                    }
                    Picker(w(p, "source"), selection: Binding(get: { r["source"] as? String ?? "" }, set: { edit(id, "source", $0) })) {
                        ForEach(options(p, "sources"), id: \.value) { Text($0.title).tag($0.value) }
                    }
                    stepper(p, r, id, "offset", text: "\(w(p, "offset")): \(r["offsetText"] as? String ?? "")")
                    stepper(p, r, id, "width", text: "\(w(p, "width")): \(r["widthText"] as? String ?? "")")
                    Toggle(w(p, "dashed"), isOn: Binding(get: { r["dashed"] as? Bool == true }, set: { edit(id, "dashed", $0) }))
                    Button(w(p, "remove"), role: .destructive) { remove(id) }
                } header: {
                    Text("\(k + 1). \(r["title"] as? String ?? "")").foregroundStyle(Color(hex: r["color"] as? String ?? ""))
                }
            }
            Section {
                Button { add() } label: { Label(p["add"] as? String ?? "", systemImage: "plus") }
            }
            Section {
                defaultButtons
            } footer: {
                Text(p["footer"] as? String ?? "")
            }
        }
    }
    #else
    private var macBody: some View {
        let p = page
        return VStack(alignment: .leading, spacing: 10) {
            Text(p["title"] as? String ?? "").font(.headline)
            if let empty = p["empty"] as? String {
                Text(empty).font(.callout).foregroundStyle(.secondary)
            }
            ForEach(rows(p), id: \.id) { row in macRow(p, row.id, row.r) }
            Button { add() } label: { Label(p["add"] as? String ?? "", systemImage: "plus") }
            Divider()
            defaultButtons
        }
        .padding(16)
        .frame(width: 470)
    }

    @ViewBuilder private func macRow(_ p: [String: Any], _ id: UUID, _ r: [String: Any]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Toggle("", isOn: Binding(get: { !isHidden(id) }, set: { _ in toggleHidden(id) })).labelsHidden().checkboxStyle()
                    .help(w(p, "show"))
                Picker("", selection: Binding(get: { r["kind"] as? String ?? "" }, set: { edit(id, "kind", $0) })) {
                    ForEach(options(p, "kinds"), id: \.value) { Text($0.title).tag($0.value) }
                }
                .labelsHidden().frame(width: 190)
                TextField(w(p, "length"), value: Binding(get: { r["length"] as? Int ?? 1 }, set: { edit(id, "length", $0) }), format: .number)
                    .frame(width: 56).multilineTextAlignment(.trailing)
                ColorPicker("", selection: Binding(get: { Color(hex: r["color"] as? String ?? "") }, set: { edit(id, "color", $0.hexString) }))
                    .labelsHidden()
                Spacer(minLength: 0)
                Button(role: .destructive) { remove(id) } label: { Image(systemName: "minus.circle") }
                    .buttonStyle(.borderless).help(w(p, "remove"))
            }
            HStack(spacing: 10) {
                Picker(w(p, "source"), selection: Binding(get: { r["source"] as? String ?? "" }, set: { edit(id, "source", $0) })) {
                    ForEach(options(p, "sources"), id: \.value) { Text($0.title).tag($0.value) }
                }
                .fixedSize()
                stepper(p, r, id, "offset", text: "\(w(p, "offset")) \(r["offsetText"] as? String ?? "")")
                    .fixedSize().help(w(p, "offsetHelp"))
                stepper(p, r, id, "width", text: r["widthText"] as? String ?? "").fixedSize()
                Toggle(w(p, "dashed"), isOn: Binding(get: { r["dashed"] as? Bool == true }, set: { edit(id, "dashed", $0) }))
                    .checkboxStyle().fixedSize()
            }
            .font(.callout).padding(.leading, 24)
        }
        .padding(.vertical, 2)
    }
    #endif

    /// Offset (bars) or width (points), within the core's range and step.
    private func stepper(_ p: [String: Any], _ r: [String: Any], _ id: UUID, _ field: String, text: String) -> some View {
        let rg = range(p, field)
        let lo = rg.first ?? 0, hi = rg.count > 1 ? rg[1] : 1, step = rg.count > 2 ? rg[2] : 1
        return Stepper(text, value: Binding(get: { (r[field] as? NSNumber)?.doubleValue ?? 0 }, set: { edit(id, field, $0) }),
                       in: lo...hi, step: step)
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
