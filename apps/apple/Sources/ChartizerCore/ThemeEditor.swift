import SwiftUI
import UniformTypeIdentifiers

/// Edits a custom theme in place of the theme grid. Every change is saved and shows on the chart at once (the
/// variant being edited is the one the chart shows), with a preview of both variants on top.
struct ThemeEditor: View {
    @Environment(Store.self) private var store
    let id: String
    var done: () -> Void
    @StateVar private var variant = 0          // 0 light, 1 dark
    @StateVar private var exporting = false
    @StateVar private var exportDoc: SettingsDocument?
    @StateVar private var confirmDelete = false
    @StateVar private var confirmReset = false
    /// Appearance before editing switched it to show the variant being edited; put back when the editor closes.
    @StateVar private var savedAppearance: AppearanceMode?

    private var theme: CustomTheme? { CustomThemes.shared.theme(id) }

    var body: some View {
        if let t = theme {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Button { done() } label: { Label(CustomTheme.word("back"), systemImage: "chevron.left") }
                        .buttonStyle(.borderless)
                    Spacer()
                    Menu {
                        Button(CustomTheme.word("duplicate")) { let c = store.createCustomTheme(name: t.name, from: t.id); _ = c }
                        Button(CustomTheme.word("export")) { exportDoc = SettingsDocument(data: CustomThemes.shared.export(t)); exporting = true }
                        Button(CustomTheme.word("reset")) { confirmReset = true }
                        Divider()
                        Button(CustomTheme.word("delete"), role: .destructive) { confirmDelete = true }
                    } label: { Image(systemName: "ellipsis.circle") }
                        .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                        .tip(CustomTheme.word("actions")).accessibilityLabel(CustomTheme.word("actions"))
                }
                TextField(CustomTheme.word("name"), text: Binding(get: { t.name }, set: { n in
                    var c = t; c.name = n.isEmpty ? t.name : n; CustomThemes.shared.update(c)
                }))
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
                colorRows(t)
                Toggle(CustomTheme.word("monospaced"), isOn: Binding(get: { (variant == 0 ? t.light : t.dark).monospaced }, set: { v in
                    var c = t
                    if variant == 0 { c.light.monospaced = v } else { c.dark.monospaced = v }
                    CustomThemes.shared.update(c)
                }))
            }
            .fileExporter(isPresented: $exporting, document: exportDoc, contentType: .json, defaultFilename: t.name) { _ in }
            .confirmationDialog(CustomTheme.word("deleteTitle", name: t.name), isPresented: $confirmDelete) {
                Button(CustomTheme.word("deleteButton"), role: .destructive) { store.deleteCustomTheme(t.id); done() }
            } message: { Text(CustomTheme.word("deleteBody")) }
            .confirmationDialog(CustomTheme.word("resetTitle"), isPresented: $confirmReset) {
                Button(CustomTheme.word("resetButton"), role: .destructive) { CustomThemes.shared.update(t.resetColors()) }
            } message: { Text(CustomTheme.word("resetBody")) }
            .onAppear { variant = store.showsDark ? 1 : 0; savedAppearance = store.appearance }
            .onDisappear { if let a = savedAppearance, store.appearance != a { store.appearance = a } }
        } else {
            Text(CustomTheme.word("deleted")).foregroundStyle(.secondary).onAppear(perform: done)
        }
    }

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
    @ViewBuilder private func colorRows(_ t: CustomTheme) -> some View {
        let colors = CustomTheme.colors(of: variant == 0 ? t.light : t.dark)
        ForEach(Array(CustomTheme.ui.groups.enumerated()), id: \.offset) { _, g in
            let keys = (g["keys"] as? [[String: String]] ?? []).map { (key: $0["key"] ?? "", title: $0["title"] ?? "") }
            Text(g["group"] as? String ?? "").font(.subheadline.weight(.semibold)).padding(.top, 4)
            if keys.first?.key.hasPrefix("ma") == true || keys.first?.key.hasPrefix("series") == true {
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(34), spacing: 6), count: 8), alignment: .leading, spacing: 6) {
                    ForEach(keys, id: \.key) { e in
                        ColorPicker("", selection: binding(t, e.key, colors), supportsOpacity: false).labelsHidden().help(e.title)
                    }
                }
            } else {
                LazyVGrid(columns: [GridItem(.flexible(), alignment: .leading), GridItem(.flexible(), alignment: .leading)], spacing: 6) {
                    ForEach(keys, id: \.key) { e in
                        ColorPicker(e.title, selection: binding(t, e.key, colors), supportsOpacity: false).font(.callout)
                    }
                }
            }
        }
    }

    private func binding(_ t: CustomTheme, _ key: String, _ colors: [String: String]) -> Binding<Color> {
        Binding(get: { Color(hex: colors[key] ?? "#888888") }, set: { c in set(t, [key: c.hexString]) })
    }

    private func set(_ t: CustomTheme, _ colors: [String: String]) {
        var c = CustomThemes.shared.theme(t.id) ?? t
        if variant == 0 { _ = CustomTheme.apply(colors, to: &c.light) } else { _ = CustomTheme.apply(colors, to: &c.dark) }
        CustomThemes.shared.update(c)
    }
}
