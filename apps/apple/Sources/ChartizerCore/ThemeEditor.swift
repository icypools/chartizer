import SwiftUI
import UniformTypeIdentifiers

/// Edits a custom theme in place of the theme grid. Every change is saved and shows on the chart at once (the
/// variant being edited is the one the chart shows), with a preview of both variants on top.
struct ThemeEditor: View {
    let id: String
    /// Opens another theme in its place (a duplicate).
    var open: (String) -> Void
    var done: () -> Void
    @StateVar private var variant = 0          // 0 light, 1 dark
    @StateVar private var exporting = false
    @StateVar private var exportDoc: SettingsDocument?
    /// Whether the last export was saved.
    @StateVar private var exported: Bool?
    @StateVar private var question: Question?
    /// Appearance before editing switched it to show the variant being edited; put back when the editor closes.
    @StateVar private var savedAppearance: String?
    /// The name as typed; the core takes it (unique, trimmed) on Return or when the field is left.
    @StateVar private var name = ""
    @FocusState private var naming: Bool


    var body: some View {
        if let t = Themes.view(id) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Button { done() } label: { Label(Themes.word("back"), systemImage: "chevron.left") }
                        .buttonStyle(.borderless)
                    Spacer()
                    Menu {
                        Button(Themes.word("duplicate")) {
                            let copy = Themes.edit("themeDuplicate", ["id": id]).object("theme").id
                            guard !copy.isEmpty else { return }
                            // Back to the person's appearance, which the copy's editor starts from.
                            putBack()
                            open(copy)
                        }
                        Button(Themes.word("export")) { exportDoc = Themes.export(id); exporting = true }
                        Button(Themes.word("reset")) { question = Question(t.object("ask")["reset"]) { edit("themeReset") } }
                        Divider()
                        Button(Themes.word("delete"), role: .destructive) { question = Question(t.object("ask")["delete"]) { edit("themeDelete"); done() } }
                    } label: { Image(systemName: "ellipsis.circle") }
                        .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                        .tip(Themes.word("actions")).accessibilityLabel(Themes.word("actions"))
                }
                TextField(Themes.word("name"), text: $name)
                .focused($naming)
                .onSubmit(rename)
                .onChange(of: naming) { _, on in if !on { rename() } }
                .onChange(of: t.text("name"), initial: true) { _, n in name = n }
                .textFieldStyle(.roundedBorder)
                .font(.headline)
                HStack(spacing: 0) {
                    preview(t.object("light").id, on: variant == 0).onTapGesture { pick(0) }
                    preview(t.object("dark").id, on: variant == 1).onTapGesture { pick(1) }
                }
                .frame(height: 64)
                .clipShape(RoundedRectangle(cornerRadius: 6))
                Picker("", selection: Binding(get: { variant }, set: { pick($0) })) {
                    Text(Themes.word("light")).tag(0); Text(Themes.word("dark")).tag(1)
                }
                .pickerStyle(.segmented).labelsHidden()
                Text(Themes.word("note"))
                    .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                let shown = t.object(variant == 1 ? "dark" : "light")
                colorRows(shown["colors"] as? [String: String] ?? [:])
                Toggle(Themes.word("monospaced"), isOn: Binding(get: { shown.on("monospaced") }, set: { edit("themeSetMonospaced", ["dark": variant == 1, "on": $0]) }))
                Themes.note(exported)
            }
            .fileExporter(isPresented: $exporting, document: exportDoc, contentType: .json, defaultFilename: t.text("name")) { r in
                exported = (try? r.get()) != nil
            }
            .question($question)
            .onAppear { variant = ThemeState.shared.showsDark ? 1 : 0; savedAppearance = ThemeState.shared.appearance }
            .onDisappear { rename(); putBack() }
        } else {
            Text(Themes.word("deleted")).foregroundStyle(.secondary).onAppear(perform: done)
        }
    }

    private func edit(_ fn: String, _ args: [String: Any] = [:]) { Themes.edit(fn, args.merging(["id": id]) { $1 }) }
    private func rename() {
        guard let t = Themes.view(id), name != t.text("name") else { return }
        edit("themeRename", ["name": name])
        name = Themes.view(id)?.text("name") ?? name
    }
    private func show(_ appearance: String) { if ThemeState.shared.appearance != appearance { Core.shared.setPrefs(["appearance": appearance]) } }
    private func putBack() { if let a = savedAppearance { savedAppearance = nil; show(a) } }

    private func preview(_ variant: String, on: Bool) -> some View {
        ThemePreview(id: variant)
            .overlay(Rectangle().strokeBorder(on ? Color.accentColor : .clear, lineWidth: 2))
    }

    /// Editing a variant shows it on the chart: under Match system the app switches to that mode while editing.
    private func pick(_ v: Int) {
        variant = v
        if ThemeState.shared.showsDark != (v == 1) { show(v == 1 ? "dark" : "light") }
    }

    /// The core's color groups; the last two (moving averages, indicator and compare colors) as rows of swatches.
    @ViewBuilder private func colorRows(_ colors: [String: String]) -> some View {
        ForEach(Array(Themes.ui.groups.enumerated()), id: \.offset) { _, g in
            let keys = g.list("keys")
            Text(g.text("group")).font(.subheadline.weight(.semibold)).padding(.top, 4)
            if g.on("swatches") {
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(34), spacing: 6), count: 8), alignment: .leading, spacing: 6) {
                    ForEach(keys, id: \.key) { e in
                        ColorPicker("", selection: binding(e.key, colors), supportsOpacity: false).labelsHidden().help(e.text("title"))
                    }
                }
            } else {
                LazyVGrid(columns: [GridItem(.flexible(), alignment: .leading), GridItem(.flexible(), alignment: .leading)], spacing: 6) {
                    ForEach(keys, id: \.key) { e in
                        ColorPicker(e.text("title"), selection: binding(e.key, colors), supportsOpacity: false).font(.callout)
                    }
                }
            }
        }
    }

    private func binding(_ key: String, _ colors: [String: String]) -> Binding<Color> {
        Binding(get: { Color(hex: colors[key] ?? "#888888") }, set: { edit("themeSetColor", ["dark": variant == 1, "key": key, "color": $0.hexString]) })
    }
}
