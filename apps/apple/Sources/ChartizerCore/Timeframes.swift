import SwiftUI

extension Store {
    /// The picker as the core lays it out (session.rs `timeframes`), the same on every platform: its "groups" of
    /// "intervals", the top bar's "chips" (the starred ones and the current one), a new one's "count" and "units".
    var timeframes: [String: Any] {
        Core.shared.turn("prefs")
        return chartAnswer(["cmd": "timeframes"])
    }
    func toggleFavorite(_ interval: String) { editTimeframes("toggleFavorite", ["interval": interval]) }
    func removeTimeframe(_ interval: String) { editTimeframes("removeTimeframe", ["interval": interval]) }
    func toggleTimeframeGroup(_ title: String) { editTimeframes("toggleTimeframeGroup", ["title": title]) }
    @discardableResult fileprivate func editTimeframes(_ cmd: String, _ args: [String: Any]) -> [String: Any] {
        edit(args.merging(["cmd": cmd]) { a, _ in a })
    }
}

/// "Add Timeframe": a count and a unit, under the picker's groups.
struct AddTimeframeRow: View {
    @Environment(Store.self) private var store
    /// nil: the core's.
    @State private var count: String?
    @State private var unit: String?
    @State private var error: String?

    var body: some View {
        let tf = store.timeframes, units = tf.list("units"), n = count ?? tf.text("count")
        VStack(alignment: .leading, spacing: 6) {
            Text(W("addTimeframe")).textCase(.uppercase).font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
            HStack(spacing: 6) {
                TextField(W("timeframeCount"), text: Binding(get: { n }, set: { count = $0; error = nil }))
                    .textFieldStyle(.roundedBorder).frame(width: 58)
                    #if os(iOS)
                    .keyboardType(.numberPad)
                    #endif
                    .onSubmit { add(n, units) }
                    .accessibilityLabel(W("timeframeCountHelp"))
                Picker(W("timeframeUnit"), selection: Binding(get: { unit ?? units.first?.text("suffix") ?? "" }, set: { unit = $0 })) {
                    ForEach(units, id: \.suffix) { u in Text(u.text("name")).tag(u.suffix) }
                }
                .labelsHidden().fixedSize()
                Button(W("add")) { add(n, units) }
                    .help(W("addTimeframeHelp"))
            }
            if let error {
                Text(error).font(.caption).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func add(_ n: String, _ units: [[String: Any]]) {
        error = store.editTimeframes("addTimeframe", ["count": n, "unit": unit ?? units.first?.suffix ?? ""])["error"] as? String
        if error == nil { count = nil }
    }
}

private extension [String: Any] {
    var suffix: String { text("suffix") }
}

struct TimeframeStar: View {
    let on: Bool
    var body: some View { Image(systemName: on ? "star.fill" : "star").foregroundStyle(on ? Color.star : Color.secondary) }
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
                                let on = iv.on("current")
                                HStack {
                                    Button { store.interval = iv.name; dismiss() } label: {
                                        Text(iv.text("long")).fontWeight(on ? .semibold : .regular)
                                            .foregroundStyle(on ? Color.accentColor : .primary)
                                            .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                                    }
                                    if let remove = iv["removeTip"] as? String {
                                        Button { store.removeTimeframe(iv.name) } label: { Image(systemName: "trash").foregroundStyle(.secondary) }
                                            .accessibilityLabel(remove)
                                    }
                                    Button { store.toggleFavorite(iv.name) } label: {
                                        TimeframeStar(on: iv.on("starred"))
                                    }
                                    .accessibilityLabel(iv.text("starTip"))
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
