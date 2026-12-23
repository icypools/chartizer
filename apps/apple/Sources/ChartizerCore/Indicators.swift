import SwiftUI

/// The indicators' picker (menus.rs `indicator_picker`): a search, then the core's rows, each running its item.
struct IndicatorPicker: View {
    @Environment(Store.self) private var store
    @StateVar private var query = ""

    /// "items": rows and sections of {id, key, label, detail}; "footer": what's on the chart.
    private var picker: [String: Any] { store.chartAnswer(["cmd": "indicatorPicker", "query": query]) }
    private func run(_ it: [String: Any]) { store.run(it.id, ["key": it.key]) }

    #if os(iOS)
    @Environment(\.dismiss) private var dismiss

    /// The phone: a full-height list with search, what's on the chart (tap to edit, swipe to remove), then the library.
    var body: some View {
        List {
            ForEach(picker.list("items"), id: \.section) { sec in
                Section(sec.section) { ForEach(Array(sec.list("items").enumerated()), id: \.offset) { _, it in row(it) } }
            }
        }
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: W("searchIndicators"))
        .navigationTitle(W("indicators")).navigationBarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .confirmationAction) { Button(W("done")) { dismiss() } } }
    }

    /// What's on the chart opens its settings and swipes away; the rest adds (or adds back).
    @ViewBuilder private func row(_ it: [String: Any]) -> some View {
        let label = it.text("label"), detail = it.text("detail")
        if let remove = it["remove"] as? String {
            Group {
                if it.key.isEmpty {
                    LabeledContent(label, value: detail)
                } else {
                    NavigationLink {
                        StudySettings(key: it.key).navigationTitle(label).navigationBarTitleDisplayMode(.inline)
                    } label: { LabeledContent(label, value: detail) }
                }
            }
            .swipeActions { Button(W("remove"), role: .destructive) { store.run(remove) } }
        } else {
            Button { run(it) } label: {
                HStack {
                    Text(label).foregroundStyle(Color.primary)
                    Spacer()
                    // How many are on the chart already ("Added", "2 Added"); the short names are the Mac's hover detail.
                    if it.number("added") > 0 { Text(detail).font(.caption).foregroundStyle(Color.secondary) }
                    Image(systemName: "plus.circle").foregroundStyle(.tint)
                }
            }
        }
    }

    #else
    /// The settings of what's on the chart are the legend's.
    let close: () -> Void

    var body: some View {
        let p = picker
        VStack(alignment: .leading, spacing: 8) {
            TextField(W("searchIndicators"), text: $query).textFieldStyle(.roundedBorder)
            ScrollView {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(Array(p.list("items").enumerated()), id: \.offset) { _, r in
                        if r["section"] is String {
                            Text(r.section).font(.caption.weight(.semibold)).foregroundStyle(.secondary).padding(.top, 6)
                            ForEach(Array(r.list("items").enumerated()), id: \.offset) { _, it in row(it) }
                        } else {
                            row(r)
                        }
                    }
                }
            }
            .frame(height: 380)
            if let footer = p["footer"] as? String {
                Divider()
                Text(footer).font(.caption).foregroundStyle(.secondary).lineLimit(2)
            }
        }
        .frame(width: 320)
    }

    private func row(_ it: [String: Any]) -> some View {
        Button { if !it.key.isEmpty { close() }; run(it) } label: {
            HStack {
                Text(it.text("label"))
                Spacer()
                Text(it.text("detail")).font(.caption).foregroundStyle(.secondary)
            }
            .padding(.vertical, 4).padding(.horizontal, 6)
            .contentShape(Rectangle())
            .modifier(HoverHighlight())
        }
        .buttonStyle(.plain)
    }
    #endif
}

private struct HoverHighlight: ViewModifier {
    @StateVar private var on = false
    func body(content: Content) -> some View {
        content.background(RoundedRectangle(cornerRadius: 5).fill(on ? Color.accentColor.opacity(0.12) : .clear))
            .onHover { on = $0 }
    }
}
