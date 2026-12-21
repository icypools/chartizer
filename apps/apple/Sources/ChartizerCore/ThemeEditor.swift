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
    /// Appearance before editing switched it to show the variant being edited; put back when the editor closes.
    @StateVar private var savedAppearance: AppearanceMode?

    private var theme: CustomTheme? { CustomThemes.shared.theme(id) }

    var body: some View {
        if let t = theme {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Button { done() } label: { Label("Themes", systemImage: "chevron.left") }
                        .buttonStyle(.borderless)
                    Spacer()
                    Menu {
                        Button("Duplicate") { let c = store.createCustomTheme(name: t.name, from: t.id); _ = c }
                        Button("Export…") { exportDoc = SettingsDocument(data: CustomThemes.shared.export(t)); exporting = true }
                        Divider()
                        Button("Delete Theme", role: .destructive) { confirmDelete = true }
                    } label: { Image(systemName: "ellipsis.circle") }
                        .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                        .tip("Theme actions").accessibilityLabel("Theme actions")
                }
                TextField("Name", text: Binding(get: { t.name }, set: { n in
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
                    Text("Light").tag(0); Text("Dark").tag(1)
                }
                .pickerStyle(.segmented).labelsHidden()
                Text("The chart shows the variant you're editing. Changes save as you make them.")
                    .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                colorRows(t)
                Toggle("Monospaced Numbers and Labels", isOn: Binding(get: { (variant == 0 ? t.light : t.dark).monospaced }, set: { v in
                    var c = t
                    if variant == 0 { c.light.monospaced = v } else { c.dark.monospaced = v }
                    CustomThemes.shared.update(c)
                }))
            }
            .fileExporter(isPresented: $exporting, document: exportDoc, contentType: .json, defaultFilename: t.name) { _ in }
            .confirmationDialog("Delete \(t.name)?", isPresented: $confirmDelete) {
                Button("Delete", role: .destructive) { store.deleteCustomTheme(t.id); done() }
            } message: { Text("Charts using it go back to Paper.") }
            .onAppear { variant = store.showsDark ? 1 : 0; savedAppearance = store.appearance }
            .onDisappear { if let a = savedAppearance, store.appearance != a { store.appearance = a } }
        } else {
            Text("This theme was deleted.").foregroundStyle(.secondary).onAppear(perform: done)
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

    @ViewBuilder private func colorRows(_ t: CustomTheme) -> some View {
        let th = variant == 0 ? t.light : t.dark
        let groups = ["Chart", "Candles", "Volume", "Volume profile"]
        ForEach(groups, id: \.self) { g in
            Text(g).font(.subheadline.weight(.semibold)).padding(.top, 4)
            let keys = CustomTheme.colorKeys.filter { $0.group == g }
            LazyVGrid(columns: [GridItem(.flexible(), alignment: .leading), GridItem(.flexible(), alignment: .leading)], spacing: 6) {
                ForEach(keys, id: \.key) { e in
                    ColorPicker(e.title, selection: Binding(get: { Color(hex: th[keyPath: e.path]) }, set: { c in
                        set(t, [e.key: c.hexString])
                    }), supportsOpacity: false)
                    .font(.callout)
                }
            }
        }
        Text("Moving Averages").font(.subheadline.weight(.semibold)).padding(.top, 4)
        swatches(t, prefix: "ma", colors: th.movingAverages, count: 8)
        Text("Indicator and Compare Colors").font(.subheadline.weight(.semibold)).padding(.top, 4)
        swatches(t, prefix: "series", colors: th.series, count: 15)
    }

    private func swatches(_ t: CustomTheme, prefix: String, colors: [String], count: Int) -> some View {
        LazyVGrid(columns: Array(repeating: GridItem(.fixed(34), spacing: 6), count: 8), alignment: .leading, spacing: 6) {
            ForEach(0..<count, id: \.self) { i in
                ColorPicker("", selection: Binding(get: { Color(hex: colors.indices.contains(i) ? colors[i] : "#888888") }, set: { c in
                    set(t, ["\(prefix)\(i + 1)": c.hexString])
                }), supportsOpacity: false)
                .labelsHidden()
                .help("\(prefix == "ma" ? "Moving average" : "Color") \(i + 1)")
            }
        }
    }

    private func set(_ t: CustomTheme, _ colors: [String: String]) {
        var c = CustomThemes.shared.theme(t.id) ?? t
        if variant == 0 { _ = CustomTheme.apply(colors, to: &c.light) } else { _ = CustomTheme.apply(colors, to: &c.dark) }
        CustomThemes.shared.update(c)
    }
}
