import SwiftUI

// The indicators' picker, and the rows their settings are made of. The library, its search and what a row does are the
// core's (menus.rs, menu_run.rs).

/// Searchable indicator list (⌘/ or the Indicators button). Click to add.
struct IndicatorPicker: View {
    @Environment(Store.self) private var store
    var onEditMAs: () -> Void = {}
    @StateVar private var query = ""

    /// The core's answer (menus.rs `indicator_picker`) for the search: items (rows and sections of {id, label, detail})
    /// and footer (what's on the chart).
    private var picker: [String: Any] {
        store.chartAnswer(["cmd": "indicatorPicker", "query": query, "phone": Platform.isPhone, "touch": !Platform.isMac])
    }
    private var rows: [[String: Any]] { picker.list("items") }

    /// A row's action: a built-in switched on or off, one more of an indicator, or the averages' editor.
    private func run(_ id: String) { if store.runMenu(id)["open"] != nil { onEditMAs() } }

    #if os(iOS)
    @Environment(\.dismiss) private var dismiss

    /// The phone: a full-height list with search, what's on the chart (tap to edit, swipe to remove), then the library.
    var body: some View {
        List {
            ForEach(Array(rows.enumerated()), id: \.offset) { _, sec in
                Section(sec["section"] as? String ?? "") {
                    ForEach(Array((sec["items"] as? [[String: Any]] ?? []).enumerated()), id: \.offset) { _, it in phoneRow(it) }
                }
            }
        }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: W("searchIndicators"))
        .navigationTitle(W("indicators")).navigationBarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .confirmationAction) { Button(W("done")) { dismiss() } } }
    }

    /// A row on the phone: what's on the chart opens its settings and swipes away; the rest adds (or adds back).
    @ViewBuilder private func phoneRow(_ it: [String: Any]) -> some View {
        let id = it["id"] as? String ?? ""
        let label = it["label"] as? String ?? ""
        let detail = it["detail"] as? String ?? ""
        let arg = String(id.drop { $0 != ":" }.dropFirst())
        if id.hasPrefix("edit:") {
            NavigationLink {
                Group { if arg == "ma" { MovingAverageEditor() } else { StudySettings(id: arg).frame(maxWidth: .infinity) } }
                    .navigationTitle(label).navigationBarTitleDisplayMode(.inline)
            } label: { LabeledContent(label, value: detail) }
            .swipeActions { Button(W("remove"), role: .destructive) { removeAfterEditing { store.runMenu(arg == "ma" ? "remove:ma" : "remove:st:\(arg)") } } }
        } else if id.hasPrefix("remove:") {
            LabeledContent(label, value: detail)
                .swipeActions { Button(W("remove"), role: .destructive) { store.runMenu(id) } }
        } else {
            Button { run(id) } label: {
                HStack {
                    Text(label).foregroundStyle(Color.primary)
                    Spacer()
                    // How many are on the chart already ("Added", "2 Added"); the short names are the Mac's hover detail.
                    if id.hasPrefix("study:"), detail.hasSuffix("Added") { Text(detail).font(.caption).foregroundStyle(Color.secondary) }
                    Image(systemName: "plus.circle").foregroundStyle(.tint)
                }
            }
        }
    }

    #else
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TextField(W("searchIndicators"), text: $query).textFieldStyle(.roundedBorder)
            ScrollView {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, r in
                        if let title = r["section"] as? String {
                            Text(title).font(.caption.weight(.semibold)).foregroundStyle(.secondary).padding(.top, 6)
                            ForEach(Array((r["items"] as? [[String: Any]] ?? []).enumerated()), id: \.offset) { _, it in item(it) }
                        } else {
                            item(r)
                        }
                    }
                }
            }
            .frame(height: 380)
            if let footer = picker["footer"] as? String {
                Divider()
                Text(footer).font(.caption).foregroundStyle(.secondary).lineLimit(2)
            }
        }
        .frame(width: 320)
    }
    #endif

    private func item(_ it: [String: Any]) -> some View {
        Button { run(it["id"] as? String ?? "") } label: {
            row(it["label"] as? String ?? "", detail: it["detail"] as? String ?? "")
        }.buttonStyle(.plain)
    }

    private func row(_ title: String, detail: String) -> some View {
        HStack {
            Text(title)
            Spacer()
            Text(detail).font(.caption).foregroundStyle(.secondary)
        }
        .padding(.vertical, 4).padding(.horizontal, 6)
        .contentShape(Rectangle())
        .modifier(HoverHighlight())
    }
}

private struct HoverHighlight: ViewModifier {
    @StateVar private var on = false
    func body(content: Content) -> some View {
        content.background(RoundedRectangle(cornerRadius: 5).fill(on ? Color.accentColor.opacity(0.12) : .clear))
            .onHover { on = $0 }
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

/// A column of settings: a VStack on the Mac, and on the phone a Group, so each control is its own Form row.
struct FormStack<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        #if os(iOS)
        Group { content }
        #else
        VStack(alignment: .leading, spacing: 6) { content }
        #endif
    }
}
