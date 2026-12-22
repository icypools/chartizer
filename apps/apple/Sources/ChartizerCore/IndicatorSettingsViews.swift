import SwiftUI

// Settings sheets for the moving-average set and for any indicator, shared by the Mac and iOS apps.

/// The chart's moving averages: type, length, price source, offset, color, width, dash and visibility of each;
/// add and remove lines; save the set as your default or go back to it. The page and its edits are the core's
/// (averages_ui.rs).
struct MovingAverageEditor: View {
    @Environment(Store.self) private var store
    private var page: [String: Any] { store.chartAnswer(["cmd": "averagesPage"]) }
    private func w(_ p: [String: Any], _ k: String) -> String { (p["words"] as? [String: Any])?[k] as? String ?? "" }
    private func options(_ p: [String: Any], _ k: String) -> [(value: String, title: String)] {
        (p[k] as? [[String: Any]] ?? []).map { ($0["value"] as? String ?? "", $0["title"] as? String ?? "") }
    }
    private func range(_ p: [String: Any], _ k: String) -> [Double] {
        ((p["ranges"] as? [String: Any])?[k] as? [NSNumber] ?? []).map(\.doubleValue)
    }

    private func edit(_ id: String, _ field: String, _ value: Any) {
        store.edit(["cmd": "averagesEdit", "id": id, "field": field, "value": value])
    }
    private func shown(_ id: String, _ r: [String: Any]) -> Binding<Bool> {
        Binding(get: { r["shown"] as? Bool != false }, set: { edit(id, "shown", $0) })
    }
    private func add() { store.edit(["cmd": "averageAdd"]) }
    private func remove(_ id: String) { removeAfterEditing { store.edit(["cmd": "averageRemove", "id": id]) } }

    private func defaultButtons(_ p: [String: Any]) -> some View {
        DefaultButtons(words: p["defaults"] as? [String: Any] ?? [:], save: { store.edit(["cmd": "saveAveragesDefault"]) },
                       reset: { store.edit(["cmd": "resetAverages", "to": $0]) })
    }

    /// One average's values as the core gives them, by id.
    private func rows(_ p: [String: Any]) -> [(id: String, r: [String: Any])] { p.list("rows").map { ($0.text("id"), $0) } }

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
            Section {} footer: { Text(p["help"] as? String ?? "") }
            if let empty = p["empty"] as? String {
                Section { Text(empty).foregroundStyle(.secondary) }
            }
            ForEach(Array(rows(p).enumerated()), id: \.element.id) { k, row in
                let (id, r) = row
                Section {
                    HStack {
                        Toggle("", isOn: shown(id, r)).labelsHidden()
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
                defaultButtons(p)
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
            Text(p["help"] as? String ?? "").font(.caption).foregroundStyle(.secondary)
            if let empty = p["empty"] as? String {
                Text(empty).font(.callout).foregroundStyle(.secondary)
            }
            ForEach(rows(p), id: \.id) { row in macRow(p, row.id, row.r) }
            Button { add() } label: { Label(p["add"] as? String ?? "", systemImage: "plus") }
            Divider()
            defaultButtons(p)
            Text(p["footer"] as? String ?? "").font(.caption).foregroundStyle(.secondary)
        }
        .padding(16)
        .frame(width: 470)
    }

    @ViewBuilder private func macRow(_ p: [String: Any], _ id: String, _ r: [String: Any]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Toggle("", isOn: shown(id, r)).labelsHidden().checkboxStyle()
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
    private func stepper(_ p: [String: Any], _ r: [String: Any], _ id: String, _ field: String, text: String) -> some View {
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

/// "Save as My Default" and the Reset menu, the same in every indicator sheet; the words are the core's (study_ui.rs
/// `default_buttons`). `reset`: to "mine" or "shipped".
struct DefaultButtons: View {
    let words: [String: Any]
    let save: () -> Void
    let reset: (String) -> Void
    @StateVar private var saved = false

    var body: some View {
        HStack {
            Button(words.text(saved ? "saved" : "save")) { save(); saved = true }
                .help(words.text("saveHelp"))
            Menu(words.text("reset")) {
                if saved || words["mine"] is String { Button(words.text("mineTitle")) { reset("mine") } }
                Button(words.text("shipped")) { reset("shipped"); saved = false }
            }
            .help(words.text("resetHelp"))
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
    let id: String

    /// The core's page for the indicator as it is now; empty when it was removed.
    private var page: [String: Any] {
        // (Bumped when what it waits for has loaded: the venues of a net dollar volume.)
        _ = store.chartTouched
        return store.studies.contains { $0.id == id } ? store.chartAnswer(["cmd": "studyPage", "id": id]) : [:]
    }
    /// A row's edit: the core applies it with its rules.
    private func edit(_ row: String, _ value: Any, field: String? = nil) {
        store.edit(["cmd": "studyEdit", "id": id, "row": row, "value": value, "field": field as Any? ?? NSNull()])
    }

    var body: some View {
        #if os(iOS)
        phoneBody.keyboardDoneButton()
        #else
        macBody
        #endif
    }

    private func defaultButtons(_ p: [String: Any]) -> some View {
        DefaultButtons(words: p["defaults"] as? [String: Any] ?? [:], save: { store.edit(["cmd": "saveStudyDefault", "id": id]) },
                       reset: { store.edit(["cmd": "resetStudy", "id": id, "to": $0]) })
    }
    /// Ends any edit in a field first (it writes back to the indicator), then removes it on the next turn of the run loop.
    private func remove() { removeAfterEditing { store.runMenu("remove:st:\(id)") } }

    #if os(iOS)
    /// The phone: a form with a section per group of settings.
    @ViewBuilder private var phoneBody: some View {
        let p = page
        if !p.isEmpty {
            Form {
                ForEach(Array(p.list("sections").enumerated()), id: \.offset) { _, sec in
                    Section(sec.text("title")) {
                        ForEach(Array(sec.list("rows").enumerated()), id: \.offset) { _, r in row(r) }
                    }
                }
                Section {
                    defaultButtons(p)
                    Button(p.text("remove"), role: .destructive) { remove() }.foregroundStyle(.red)
                } footer: { Text(p.text("footer")) }
            }
        }
    }
    #endif

    @ViewBuilder private var macBody: some View {
        let p = page
        if !p.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                Text(p.text("title")).font(.headline)
                ForEach(Array(p.list("sections").enumerated()), id: \.offset) { _, sec in
                    Text(sec.text("title").uppercased()).font(.caption.weight(.semibold)).foregroundStyle(.secondary).padding(.top, 4)
                    ForEach(Array(sec.list("rows").enumerated()), id: \.offset) { _, r in row(r) }
                }
                Divider().padding(.vertical, 4)
                HStack {
                    defaultButtons(p)
                    Spacer()
                    Button(p.text("remove"), role: .destructive) { remove() }.font(.callout)
                }
                Text(p.text("footer")).font(.caption).foregroundStyle(.secondary)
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
                TextField("", value: Binding(get: { num("value") }, set: { edit(rid, $0 as Any) }), format: .number)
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
                TextField("", value: Binding(get: { num("value") }, set: { edit(rid, $0 as Any) }), format: .number)
                    .frame(width: 44).multilineTextAlignment(.trailing)
            }
        case "stepper":
            SettingRow(label) {
                Stepper(r["text"] as? String ?? "", value: Binding(get: { num("value") }, set: { edit(rid, $0) }),
                        in: num("min")...num("max"), step: (r["step"] as? NSNumber)?.doubleValue ?? 1)
            }
        case "choice":
            let opts = r["options"] as? [[String: Any]] ?? []
            SettingRow(label) {
                let picker = Picker("", selection: Binding(get: { "\(r["value"] ?? "")" }, set: { v in edit(rid, v) })) {
                    ForEach(Array(opts.enumerated()), id: \.offset) { _, o in Text(o["title"] as? String ?? "").tag("\(o["value"] ?? "")") }
                }.labelsHidden()
                if opts.count == 2 { picker.pickerStyle(.segmented) } else { picker }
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
            let on = Binding(get: { r["value"] as? Bool == true }, set: { edit(rid, $0) })
            if let detail = r["detail"] as? String {
                SettingRow(label) { Toggle(Platform.isMac ? detail : "", isOn: on).checkboxStyle() }
            } else {
                Toggle(label, isOn: on).checkboxStyle()
            }
        case "toggles":
            let items = r["items"] as? [[String: Any]] ?? []
            #if os(iOS)
            ForEach(Array(items.enumerated()), id: \.offset) { _, it in togglesItem(it, title: "long") }
            #else
            SettingRow(label) { ForEach(Array(items.enumerated()), id: \.offset) { _, it in togglesItem(it, title: "title") } }
            #endif
        case "date":
            SettingRow(label) {
                DateField(date: Binding(get: { Date(timeIntervalSince1970: num("value")) }, set: { edit(rid, $0.timeIntervalSince1970) }),
                          time: r["time"] as? Bool == true,
                          range: Date(timeIntervalSince1970: num("min"))...Date(timeIntervalSince1970: num("max")))
            }
        case "heading":
            Text(label).font(.caption).foregroundStyle(.secondary)
        case "caption":
            if Platform.isMac || r["pointer"] as? Bool != true {
                Text(label).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        case "note":
            Text(label).font(.callout).foregroundStyle(.secondary)
        default:
            EmptyView()
        }
    }

    private func togglesItem(_ it: [String: Any], title: String) -> some View {
        Toggle(it[title] as? String ?? "", isOn: Binding(get: { it["value"] as? Bool == true }, set: { edit(it["id"] as? String ?? "", $0) })).checkboxStyle()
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
                    if dashable { Toggle(W("dashed"), isOn: dashed).fixedSize() }
                }
            }
        }
        #else
        HStack(spacing: 8) {
            Toggle("", isOn: shown).labelsHidden().checkboxStyle()
            Text(label).frame(width: 78, alignment: .leading).lineLimit(1)
            ColorPicker("", selection: color).labelsHidden()
            if sized {
                Stepper(r["widthText"] as? String ?? "", value: width, in: range, step: step).fixedSize()
                if dashable { Toggle(W("dashed"), isOn: dashed).checkboxStyle().fixedSize() }
            }
        }
        .font(.callout)
        #endif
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
