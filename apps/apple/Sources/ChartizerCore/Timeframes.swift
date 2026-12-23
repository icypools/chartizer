import SwiftUI

/// A group of the timeframe picker: the built-in timeframes and the ones the person added ("tf.custom"). The stars
/// ("tf.favorites") and the groups folded shut ("tf.collapsed") are in prefs.json too, so they sync.
struct TimeframeGroup: Identifiable {
    let title: String
    let collapsed: Bool
    /// The heading's text and what clicking it does.
    let heading, tip: String
    let intervals: [Interval]
    var id: String { title }
}

extension Store {
    /// The picker as the core lays it out (session.rs `timeframes`), the same on every platform.
    var timeframes: [String: Any] {
        _ = (favoriteIntervals, customIntervals, collapsedTimeframeGroups)  // what a view showing it follows
        return chartAnswer(["cmd": "timeframes"])
    }

    /// The picker's groups: the built-in timeframes with the person's own among them, in order.
    var timeframeGroups: [TimeframeGroup] {
        timeframes.list("groups").map { g in
            TimeframeGroup(title: g.text("title"), collapsed: g["collapsed"] as? Bool ?? false, heading: g.text("heading"), tip: g.text("tip"),
                           intervals: g.list("intervals").compactMap { Interval(rawValue: $0.text("name")) })
        }
    }

    /// The top bar's chips: the starred timeframes and the current one, in the picker's order.
    var shownIntervals: [Interval] { timeframes.list("chips").compactMap { Interval(rawValue: $0.text("name")) } }

    func toggleFavorite(_ iv: Interval) { edit(["cmd": "toggleFavorite", "interval": iv.rawValue], undo: false) }
    func removeTimeframe(_ iv: Interval) { edit(["cmd": "removeTimeframe", "interval": iv.rawValue], undo: false) }
    func toggleTimeframeGroup(_ title: String) { edit(["cmd": "toggleTimeframeGroup", "title": title], undo: false) }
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
        error = store.edit(["cmd": "addTimeframe", "count": count, "unit": unit ?? units.first?.suffix ?? ""], undo: false)["error"] as? String
        if error == nil { count = "" }
    }
}

private extension [String: Any] {
    var suffix: String { text("suffix") }
}

/// Every timeframe by group, to star, fold, add to and remove from (the iPhone's "Edit Timeframes…").
struct TimeframeEditor: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                ForEach(store.timeframeGroups) { g in
                    Section {
                        if !g.collapsed {
                            ForEach(g.intervals) { iv in
                                let fav = store.favoriteIntervals.contains(iv)
                                HStack {
                                    Button { store.interval = iv; dismiss() } label: {
                                        Text(iv.longName).fontWeight(store.interval == iv ? .semibold : .regular)
                                            .foregroundStyle(store.interval == iv ? Color.accentColor : .primary)
                                            .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                                    }
                                    if iv.isCustom {
                                        Button { store.removeTimeframe(iv) } label: { Image(systemName: "trash").foregroundStyle(.secondary) }
                                            .accessibilityLabel(W("removeNamed", iv.longName))
                                    }
                                    Button { store.toggleFavorite(iv) } label: {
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
                                Image(systemName: g.collapsed ? "chevron.right" : "chevron.down").font(.caption2.weight(.bold))
                                Text(g.heading)
                                Spacer()
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(g.tip)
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
