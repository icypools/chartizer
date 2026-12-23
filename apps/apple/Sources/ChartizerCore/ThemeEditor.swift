import SwiftUI

/// Edits a theme of one's own in place of the theme grid (look.rs `themeEditor`): every change is saved and shows on the
/// chart at once, which shows the variant being edited as long as this is open.
struct ThemeEditor: View {
    let id: String
    /// A step of the picker's.
    let act: (_ op: String, _ args: [String: Any]) -> Void
    let done: () -> Void
    /// The name as typed; the core takes it on Return or when the field is left.
    @StateVar private var name = ""
    @FocusState private var naming: Bool

    var body: some View {
        let _ = (Core.shared.turn("themes"), Core.shared.turn("prefs"), Core.shared.turn("theme"))
        let t = RustCore.answer("themeEditor", ["id": id])
        if let gone = t["gone"] as? String {
            Text(gone).foregroundStyle(.secondary).onAppear(perform: done)
        } else {
            editor(t).onDisappear { rename(t); RustCore.answer("themeClose", ["id": id]) }
        }
    }

    private func edit(_ op: String, _ args: [String: Any] = [:]) { act(op, args.merging(["id": id]) { a, _ in a }) }
    private func rename(_ t: [String: Any]) { if name != t.text("name") { edit("rename", ["name": name]) } }

    private func editor(_ t: [String: Any]) -> some View {
        let shown = t.text("variant")
        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Button(action: done) { Label(W("themes.back"), systemImage: "chevron.left") }
                    .buttonStyle(.borderless)
                Spacer()
                Menu { CoreMenuItems(items: t.list("menu")) { edit($0) } } label: { Image(systemName: "ellipsis.circle") }
                    .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                    .tip(W("themes.actions")).accessibilityLabel(W("themes.actions"))
            }
            TextField(W("name"), text: $name)
                .focused($naming)
                .onSubmit { rename(t) }
                .onChange(of: naming) { _, on in if !on { rename(t) } }
                .onChange(of: t.text("name"), initial: true) { _, n in name = n }
                .textFieldStyle(.roundedBorder)
                .font(.headline)
            HStack(spacing: 0) {
                ForEach(t.pairs("variants"), id: \.0) { v in
                    ThemePreview(id: t.text(v.0), on: v.0 == shown).onTapGesture { edit("variant", ["value": v.0]) }
                }
            }
            .frame(height: 64)
            .clipShape(RoundedRectangle(cornerRadius: 6))
            Picker("", selection: Binding(get: { shown }, set: { edit("variant", ["value": $0]) })) {
                ForEach(t.pairs("variants"), id: \.0) { Text($0.1).tag($0.0) }
            }
            .pickerStyle(.segmented).labelsHidden()
            Text(W("themes.note"))
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            ForEach(t.list("groups"), id: \.group, content: colors)
            Toggle(W("themes.monospaced"), isOn: Binding(get: { t.on("monospaced") }, set: { edit("monospaced", ["on": $0]) }))
        }
    }

    /// One group's colors: a line each, or a row of swatches.
    @ViewBuilder private func colors(_ g: [String: Any]) -> some View {
        let swatches = g.on("swatches")
        let cell = GridItem(swatches ? .fixed(34) : .flexible(), spacing: swatches ? 6 : nil, alignment: swatches ? .center : .leading)
        Text(g.group).font(.subheadline.weight(.semibold)).padding(.top, 4)
        LazyVGrid(columns: Array(repeating: cell, count: swatches ? 8 : 2), alignment: .leading, spacing: 6) {
            ForEach(g.list("keys"), id: \.key) { k in
                let color = Binding(get: { Color(hex: k.text("color")) }, set: { edit("color", ["key": k.key, "color": $0.hexString]) })
                if swatches {
                    ColorPicker("", selection: color, supportsOpacity: false).labelsHidden().help(k.text("title"))
                } else {
                    ColorPicker(k.text("title"), selection: color, supportsOpacity: false).font(.callout)
                }
            }
        }
    }
}

extension [String: Any] { fileprivate var group: String { text("group") } }
