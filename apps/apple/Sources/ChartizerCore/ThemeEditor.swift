import SwiftUI
import UniformTypeIdentifiers

/// Edits a custom theme in place of the theme grid. Every change is saved and shows on the chart at once (the
/// variant being edited is the one the chart shows), with a preview of both variants on top.
struct ThemeEditor: View {
    @Environment(Store.self) private var store
    let id: String
    /// Opens another theme in its place (a duplicate).
    var open: (String) -> Void
    var done: () -> Void
    @StateVar private var variant = 0          // 0 light, 1 dark
    @StateVar private var exporting = false
    @StateVar private var exportDoc: SettingsDocument?
    /// Whether the last export was saved.
    @StateVar private var exported: Bool?
    @StateVar private var confirmDelete = false
    @StateVar private var confirmReset = false
    /// Appearance before editing switched it to show the variant being edited; put back when the editor closes.
    @StateVar private var savedAppearance: AppearanceMode?
    /// The name as typed; the core takes it (unique, trimmed) on Return or when the field is left.
    @StateVar private var name = ""
    @FocusState private var naming: Bool

    private var theme: CustomTheme? { CustomThemes.shared.theme(id) }

    var body: some View {
        if let t = theme {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Button { done() } label: { Label(CustomTheme.word("back"), systemImage: "chevron.left") }
                        .buttonStyle(.borderless)
                    Spacer()
                    Menu {
                        Button(CustomTheme.word("duplicate")) {
                            guard let copy = try? store.editTheme("themeDuplicate", ["id": id]) else { return }
                            // Back to the person's appearance, which the copy's editor starts from.
                            if let a = savedAppearance { savedAppearance = nil; store.appearance = a }
                            open(copy)
                        }
                        Button(CustomTheme.word("export")) { exportDoc = SettingsDocument(data: CustomThemes.shared.export(t.id)); exporting = true }
                        Button(CustomTheme.word("reset")) { confirmReset = true }
                        Divider()
                        Button(CustomTheme.word("delete"), role: .destructive) { confirmDelete = true }
                    } label: { Image(systemName: "ellipsis.circle") }
                        .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                        .tip(CustomTheme.word("actions")).accessibilityLabel(CustomTheme.word("actions"))
                }
                TextField(CustomTheme.word("name"), text: $name)
                .focused($naming)
                .onSubmit(rename)
                .onChange(of: naming) { _, on in if !on { rename() } }
                .onChange(of: t.name, initial: true) { _, n in name = n }
                .textFieldStyle(.roundedBorder)
                .font(.headline)
                HStack(spacing: 0) {
                    preview(t.light, on: variant == 0).onTapGesture { pick(0) }
                    preview(t.dark, on: variant == 1).onTapGesture { pick(1) }
                }
                .frame(height: 64)
                .clipShape(RoundedRectangle(cornerRadius: 6))
                Picker("", selection: Binding(get: { variant }, set: { pick($0) })) {
                    Text(CustomTheme.word("light")).tag(0); Text(CustomTheme.word("dark")).tag(1)
                }
                .pickerStyle(.segmented).labelsHidden()
                Text(CustomTheme.word("note"))
                    .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                colorRows()
                Toggle(CustomTheme.word("monospaced"), isOn: Binding(get: { shown["monospaced"] as? Bool == true }, set: { edit("themeSetMonospaced", ["dark": variant == 1, "on": $0]) }))
                if let exported {
                    Text(CustomTheme.word(exported ? "exported" : "saveFailed")).font(.caption).foregroundStyle(exported ? AnyShapeStyle(.secondary) : AnyShapeStyle(.red))
                }
            }
            .fileExporter(isPresented: $exporting, document: exportDoc, contentType: .json, defaultFilename: t.name) { r in
                if case .success = r { exported = true } else { exported = false }
            }
            .confirmationDialog(CustomTheme.word("deleteTitle", name: t.name), isPresented: $confirmDelete) {
                Button(CustomTheme.word("deleteButton"), role: .destructive) { edit("themeDelete"); done() }
            } message: { Text(CustomTheme.word("deleteBody")) }
            .confirmationDialog(CustomTheme.word("resetTitle"), isPresented: $confirmReset) {
                Button(CustomTheme.word("resetButton"), role: .destructive) { edit("themeReset") }
            } message: { Text(CustomTheme.word("resetBody")) }
            .onAppear { variant = store.showsDark ? 1 : 0; savedAppearance = store.appearance }
            .onDisappear { rename(); if let a = savedAppearance, store.appearance != a { store.appearance = a } }
        } else {
            Text(CustomTheme.word("deleted")).foregroundStyle(.secondary).onAppear(perform: done)
        }
    }

    /// The variant being edited, as the core gives it: {monospaced, colors}.
    private var shown: [String: Any] { CustomThemes.shared.variant(id, dark: variant == 1) }

    private func edit(_ fn: String, _ args: [String: Any] = [:]) { _ = try? store.editTheme(fn, args.merging(["id": id]) { $1 }) }
    private func rename() { if let t = theme, name != t.name { edit("themeRename", ["name": name]); name = theme?.name ?? name } }

    private func preview(_ th: ChartTheme, on: Bool) -> some View {
        ThemePreview(theme: th)
            .overlay(Rectangle().strokeBorder(on ? Color.accentColor : .clear, lineWidth: 2))
    }

    /// Editing a variant shows it on the chart: under Match system the app switches to that mode while editing.
    private func pick(_ v: Int) {
        variant = v
        if store.showsDark != (v == 1) { store.appearance = v == 1 ? .dark : .light }
    }

    /// The core's color groups; the last two (moving averages, indicator and compare colors) as rows of swatches.
    @ViewBuilder private func colorRows() -> some View {
        let colors = shown["colors"] as? [String: String] ?? [:]
        ForEach(Array(CustomTheme.ui.groups.enumerated()), id: \.offset) { _, g in
            let keys = (g["keys"] as? [[String: String]] ?? []).map { (key: $0["key"] ?? "", title: $0["title"] ?? "") }
            Text(g["group"] as? String ?? "").font(.subheadline.weight(.semibold)).padding(.top, 4)
            if g["swatches"] as? Bool == true {
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(34), spacing: 6), count: 8), alignment: .leading, spacing: 6) {
                    ForEach(keys, id: \.key) { e in
                        ColorPicker("", selection: binding(e.key, colors), supportsOpacity: false).labelsHidden().help(e.title)
                    }
                }
            } else {
                LazyVGrid(columns: [GridItem(.flexible(), alignment: .leading), GridItem(.flexible(), alignment: .leading)], spacing: 6) {
                    ForEach(keys, id: \.key) { e in
                        ColorPicker(e.title, selection: binding(e.key, colors), supportsOpacity: false).font(.callout)
                    }
                }
            }
        }
    }

    private func binding(_ key: String, _ colors: [String: String]) -> Binding<Color> {
        Binding(get: { Color(hex: colors[key] ?? "#888888") }, set: { edit("themeSetColor", ["dark": variant == 1, "key": key, "color": $0.hexString]) })
    }
}
