import SwiftUI

/// The settings of a legend line (its gear): the moving averages ("ma") or one indicator ("st:<id>"). The core has the page
/// (averages_ui.rs, study_ui.rs: sections, rows, words and what an edit does); this draws its rows with SwiftUI's controls.
struct StudySettings: View {
    @Environment(Store.self) private var store
    let key: String

    /// Empty when it was removed.
    private var page: [String: Any] {
        _ = store.chart.drawn // (what it waits for has loaded: the venues of a net dollar volume)
        let p = store.chartAnswer(["cmd": "studyPage", "id": key])
        return p["error"] == nil ? p : [:]
    }
    private func edit(_ row: String, _ value: Any, field: String? = nil) {
        store.edit(["cmd": "studyEdit", "id": key, "row": row, "value": value, "field": field as Any? ?? NSNull()])
    }

    #if os(iOS)
    /// The phone: a form with a section per group of settings, or per average.
    var body: some View {
        let p = page
        if !p.isEmpty {
            Form {
                if let help = p["help"] as? String { Section {} footer: { Text(help) } }
                if let empty = p["empty"] as? String { Section { Text(empty).foregroundStyle(.secondary) } }
                ForEach(p.list("items"), id: \.id) { m in
                    Section {
                        HStack { shown(m); Spacer(); color(m) }
                        ForEach(m.list("rows"), id: \.id) { row($0, steps: true) }
                        remove(m)
                    } header: { Text(m.text("title")).foregroundStyle(Color(hex: m.text("color"))) }
                }
                if let add = p["add"] as? String { Section { Button { addAverage() } label: { Label(add, systemImage: "plus") } } }
                ForEach(Array(p.list("sections").enumerated()), id: \.offset) { _, sec in
                    Section(sec.text("title")) { ForEach(sec.list("rows"), id: \.id) { row($0) } }
                }
                Section {
                    defaults(p)
                    if p["remove"] != nil { remove(p) }
                } footer: { Text(p.text("footer")) }
            }
            .keyboardDoneButton()
        }
    }
    #else
    var body: some View {
        let p = page, averages = p["items"] != nil
        if !p.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                Text(p.text("title")).font(.headline)
                if let help = p["help"] as? String { Text(help).font(.caption).foregroundStyle(.secondary) }
                if let empty = p["empty"] as? String { Text(empty).font(.callout).foregroundStyle(.secondary) }
                ForEach(p.list("items"), id: \.id, content: average)
                if let add = p["add"] as? String { Button { addAverage() } label: { Label(add, systemImage: "plus") } }
                ForEach(Array(p.list("sections").enumerated()), id: \.offset) { _, sec in
                    Text(sec.text("title")).textCase(.uppercase).font(.caption.weight(.semibold)).foregroundStyle(.secondary).padding(.top, 4)
                    ForEach(sec.list("rows"), id: \.id) { row($0) }
                }
                Divider().padding(.vertical, 4)
                HStack {
                    defaults(p)
                    Spacer()
                    if p["remove"] != nil { remove(p).font(.callout) }
                }
                Text(p.text("footer")).font(.caption).foregroundStyle(.secondary)
            }
            .padding(16)
            .frame(width: averages ? 500 : 340)
        }
    }

    /// One average on two lines: what it is, then how it is drawn.
    private func average(_ m: [String: Any]) -> some View {
        let rows = m.list("rows")
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                shown(m).checkboxStyle().help(W("averages.show"))
                ForEach(rows.prefix(2), id: \.id) { control($0).help($0.text("label")) }
                color(m)
                Spacer(minLength: 0)
                Button(role: .destructive) { store.run(m.object("remove").id) } label: { Image(systemName: "minus.circle") }
                    .buttonStyle(.borderless).help(m.object("remove").text("label"))
            }
            HStack(spacing: 10) {
                ForEach(rows.dropFirst(2), id: \.id) { r in
                    HStack(spacing: 4) {
                        if r.text("kind") != "toggle" { Text(r.text("label")) }
                        control(r, steps: true)
                    }
                    .fixedSize().help(r.text("help"))
                }
            }
            .font(.callout).padding(.leading, 24)
        }
        .padding(.vertical, 2)
    }
    #endif

    private func shown(_ m: [String: Any]) -> some View {
        Toggle("", isOn: Binding(get: { m.on("shown") }, set: { edit(m.id, $0, field: "shown") })).labelsHidden()
    }
    private func color(_ m: [String: Any], row: String? = nil) -> some View {
        ColorPicker("", selection: Binding(get: { Color(hex: m.text("color")) }, set: { edit(m.id, $0.hexString, field: "color") })).labelsHidden()
    }
    private func addAverage() { store.edit(["cmd": "averageAdd"]) }
    private func remove(_ p: [String: Any]) -> some View {
        let it = p.object("remove")
        return Button(it.text("label"), role: .destructive) { store.run(it.id) }
    }

    /// "Save as My Default" and the Reset menu (study_ui.rs `default_buttons`).
    private func defaults(_ p: [String: Any]) -> some View {
        DefaultButtons(words: p.object("defaults"), save: { store.edit(["cmd": "saveStudyDefault", "id": key]) },
                       reset: { store.edit(["cmd": "resetStudy", "id": key, "to": $0]) })
    }

    /// One row of the core's page.
    @ViewBuilder private func row(_ r: [String: Any], steps: Bool = false) -> some View {
        let label = r.text("label")
        switch r.text("kind") {
        case "line": lineRow(r)
        case "toggles":
            #if os(iOS)
            ForEach(r.list("items"), id: \.id) { small($0, title: "long") }
            #else
            SettingRow(label) { ForEach(r.list("items"), id: \.id) { small($0, title: "title") } }
            #endif
        case "toggle" where r["detail"] == nil: control(r).checkboxStyle()
        case "heading": Text(label).font(.caption).foregroundStyle(.secondary)
        case "caption":
            if Platform.isMac || !r.on("pointer") {
                Text(label).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        case "note": Text(label).font(.callout).foregroundStyle(.secondary)
        default: SettingRow(label) { control(r, steps: steps) }
        }
    }

    /// A row's control. `steps`: a stepper beside a number's field.
    @ViewBuilder private func control(_ r: [String: Any], steps: Bool = false) -> some View {
        let id = r.id, range = r.span("min", "max"), step = r["step"] == nil ? 1 : r.number("step")
        let value = Binding(get: { r.number("value") }, set: { edit(id, $0) })
        switch r.text("kind") {
        case "number", "percent":
            let percent = r.text("kind") == "percent"
            if percent { Slider(value: value, in: range, step: step).frame(maxWidth: .infinity) }
            CommitField(text: r.text("text")) { edit(id, $0) }
                .frame(width: percent ? 44 : 60).multilineTextAlignment(.trailing)
                #if os(iOS)
                .keyboardType(range.lowerBound < 0 ? .numbersAndPunctuation : .decimalPad).textFieldStyle(.roundedBorder)
                #endif
            if steps, !percent { Stepper("", value: value, in: range, step: step).labelsHidden() }
            if let h = r["hint"] as? String { Text(h).font(.caption).foregroundStyle(.secondary) }
        case "stepper": Stepper(r.text("text"), value: value, in: range, step: step)
        case "choice":
            let options = r.list("options")
            let picker = Picker("", selection: Binding(get: { r.text("value") }, set: { edit(id, $0) })) {
                ForEach(options, id: \.value) { Text($0.text("title")).tag($0.value) }
            }.labelsHidden()
            if options.count == 2 { picker.pickerStyle(.segmented) } else { picker }
        case "levels":
            Toggle("", isOn: Binding(get: { r.on("shown") }, set: { edit(id, $0) })).labelsHidden().checkboxStyle()
            CommitField(text: r.text("text")) { edit(id, $0) }.help(r.text("help"))
        case "toggle":
            let title = r["detail"] as? String
            Toggle(title.map { Platform.isMac ? $0 : "" } ?? r.text("label"), isOn: Binding(get: { r.on("value") }, set: { edit(id, $0) })).checkboxStyle()
        case "date": DateField(row: r) { edit(id, $0) }
        default: EmptyView()
        }
    }

    private func small(_ it: [String: Any], title: String) -> some View {
        Toggle(it.text(title), isOn: Binding(get: { it.on("value") }, set: { edit(it.id, $0) })).checkboxStyle()
    }

    /// One output line: shown, color, width, dashed.
    @ViewBuilder private func lineRow(_ r: [String: Any]) -> some View {
        let label = r.text("label"), sized = r["sized"] as? Bool != false
        let width = Stepper(r.text("widthText"), value: Binding(get: { r.number("width") }, set: { edit(r.id, $0, field: "width") }),
                            in: r.span("minWidth", "maxWidth"), step: r.number("widthStep"))
        let dashed = Toggle(W("dashed"), isOn: Binding(get: { r.on("dashed") }, set: { edit(r.id, $0, field: "dashed") }))
        #if os(iOS)
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(label)
                Spacer()
                shown(r)
                color(r).fixedSize()
            }
            if sized {
                HStack {
                    width
                    Spacer(minLength: 12)
                    if r.on("dashable") { dashed.fixedSize() }
                }
            }
        }
        #else
        HStack(spacing: 8) {
            shown(r).checkboxStyle()
            Text(label).frame(width: 78, alignment: .leading).lineLimit(1)
            color(r)
            if sized {
                width.fixedSize()
                if r.on("dashable") { dashed.checkboxStyle().fixedSize() }
            }
        }
        .font(.callout)
        #endif
    }
}

/// "Save as My Default" and the Reset menu. `reset`: to "mine" or "shipped".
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
                if let mine = words["mine"] as? String { Button(mine) { reset("mine") } }
                Button(words.text("shipped")) { reset("shipped"); saved = false }
            }
            .help(words.text("resetHelp"))
            .fixedSize()
        }
        .buttonStyle(.borderless)   // in a List row on the phone, each control takes its own taps
        .font(.callout)
    }
}

/// A text field that hands its text over on Return or when it loses focus, not on every key (the levels: "20," must
/// stay typed while the next number comes).
struct CommitField: View {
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
