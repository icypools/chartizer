import SwiftUI

extension Store {
    /// The picker as the core lays it out (session.rs `timeframes`), the same on every platform: its "groups" of
    /// "intervals", the top bar's "chips" (the starred ones and the current one) and the "units" of a new one.
    var timeframes: [String: Any] {
        Core.shared.turn("prefs")
        return chartAnswer(["cmd": "timeframes"])
    }
    func toggleFavorite(_ interval: String) { editTimeframes("toggleFavorite", ["interval": interval]) }
    func removeTimeframe(_ interval: String) { editTimeframes("removeTimeframe", ["interval": interval]) }
    func toggleTimeframeGroup(_ title: String) { editTimeframes("toggleTimeframeGroup", ["title": title]) }
    @discardableResult fileprivate func editTimeframes(_ cmd: String, _ args: [String: Any]) -> [String: Any] {
        let r = edit(args.merging(["cmd": cmd]) { a, _ in a })
        Core.shared.changed(["prefs"])
        return r
    }
}

/// "Add Timeframe": a count and a unit, under the picker's groups.
struct AddTimeframeRow: View {
    @Environment(Store.self) private var store
    @State private var count = ""
    /// nil: the first of the core's.
    @State private var unit: String?
    @State private var error: String?

    var body: some View {
        let units = store.timeframes.list("units")
        VStack(alignment: .leading, spacing: 6) {
            Text(W("addTimeframe")).textCase(.uppercase).font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
            HStack(spacing: 6) {
                TextField(W("timeframeCount"), text: Binding(get: { count }, set: { count = $0; error = nil }))
                    .textFieldStyle(.roundedBorder).frame(width: 58)
                    #if os(iOS)
                    .keyboardType(.numberPad)
                    #endif
                    .onSubmit { add(units) }
                    .accessibilityLabel(W("timeframeCountHelp"))
                Picker(W("timeframeUnit"), selection: Binding(get: { unit ?? units.first?.text("suffix") ?? "" }, set: { unit = $0 })) {
                    ForEach(units, id: \.suffix) { u in Text(u.text("name")).tag(u.suffix) }
                }
                .labelsHidden().fixedSize()
                Button(W("add")) { add(units) }
                    .help(W("addTimeframeHelp"))
            }
            if let error {
                Text(error).font(.caption).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func add(_ units: [[String: Any]]) {
        error = store.editTimeframes("addTimeframe", ["count": count, "unit": unit ?? units.first?.suffix ?? ""])["error"] as? String
        if error == nil { count = "" }
    }
}

extension [String: Any] {
    fileprivate var suffix: String { text("suffix") }
    /// More keys ForEach goes by.
    var name: String { text("name") }
    var title: String { text("title") }
}

/// Every timeframe by group, to star, fold, add to and remove from (the iPhone's "Edit Timeframes…").
struct TimeframeEditor: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                ForEach(store.timeframes.list("groups"), id: \.title) { g in
                    Section {
                        if !g.on("collapsed") {
                            ForEach(g.list("intervals"), id: \.name) { iv in
                                let on = store.interval == iv.name, fav = iv.on("starred")
                                HStack {
                                    Button { store.interval = iv.name; dismiss() } label: {
                                        Text(iv.text("long")).fontWeight(on ? .semibold : .regular)
                                            .foregroundStyle(on ? Color.accentColor : .primary)
                                            .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                                    }
                                    if iv.on("custom") {
                                        Button { store.removeTimeframe(iv.name) } label: { Image(systemName: "trash").foregroundStyle(.secondary) }
                                            .accessibilityLabel(W("removeNamed", iv.text("long")))
                                    }
                                    Button { store.toggleFavorite(iv.name) } label: {
                                        Image(systemName: fav ? "star.fill" : "star").foregroundStyle(fav ? Color.star : Color.secondary)
                                    }
                                    .accessibilityLabel(W(fav ? "removeFromFavorites" : "addToFavorites"))
                                }
                                .buttonStyle(.borderless)
                            }
                        }
                    } header: {
                        Button { withAnimation { store.toggleTimeframeGroup(g.title) } } label: {
                            HStack(spacing: 6) {
                                Image(systemName: g.on("collapsed") ? "chevron.right" : "chevron.down").font(.caption2.weight(.bold))
                                Text(g.text("heading"))
                                Spacer()
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(g.text("tip"))
                    }
                }
                Section { AddTimeframeRow() }
            }
            .navigationTitle(W("timeframes"))
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button(W("done")) { dismiss() } } }
        }
    }
}
