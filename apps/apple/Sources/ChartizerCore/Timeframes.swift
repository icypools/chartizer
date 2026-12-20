import SwiftUI

/// The timeframe picker's model (chartizer_core::timeframes): the built-in timeframes by group, the ones the person
/// added ("tf.custom"), the stars ("tf.favorites") and the groups folded shut ("tf.collapsed"), all in prefs.json so
/// they sync. What a timeframe is, where it sorts and what is refused are the core's; this keeps the Store's copy.
struct TimeframeGroup: Identifiable {
    let title: String
    let collapsed: Bool
    let intervals: [Interval]
    var id: String { title }
}

struct TimeframeUnit: Identifiable, Hashable {
    let suffix: String
    let name: String
    let max: Int
    var id: String { suffix }

    static let all: [TimeframeUnit] = [
        TimeframeUnit(suffix: "m", name: "minutes", max: 1439), TimeframeUnit(suffix: "h", name: "hours", max: 23),
        TimeframeUnit(suffix: "D", name: "days", max: 365), TimeframeUnit(suffix: "W", name: "weeks", max: 52),
        TimeframeUnit(suffix: "M", name: "months", max: 12),
    ]
}

extension Store {
    /// The three keys as the core reads them.
    var timeframePrefsText: String {
        let m: [String: Any] = ["tf.favorites": favoriteIntervals.map(\.rawValue), "tf.custom": customIntervals.map(\.rawValue),
                                "tf.collapsed": Array(collapsedTimeframeGroups).sorted()]
        return (try? JSONSerialization.data(withJSONObject: m, options: [.sortedKeys])).flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
    }

    /// The picker's groups: the built-in timeframes with the person's own among them, in order.
    var timeframeGroups: [TimeframeGroup] {
        Interval.groups.map { title, items in
            let own: [Interval] = customIntervals.filter { $0.pickerGroup == title }
            return TimeframeGroup(title: title, collapsed: collapsedTimeframeGroups.contains(title), intervals: Interval.ordered(items + own))
        }
    }

    /// The top bar's chips: the starred timeframes and the current one, in the picker's order.
    var shownIntervals: [Interval] { Interval.ordered(favoriteIntervals + [interval]) }

    /// One edit (timeframes.rs `edit`); the core's message when it is refused.
    @discardableResult func editTimeframes(_ op: [String: Any]) -> String? {
        let r: [String: Any] = RustCore.call("tfEdit", ["prefs": timeframePrefsText, "op": op]) ?? [:]
        guard let t = r["prefs"] as? String else { return r["refused"] as? String ?? "Couldn't change the timeframes" }
        takeTimeframePrefs(t)
        return nil
    }

    /// The three keys from a prefs.json text (an edit's answer, AI control, a sync).
    func takeTimeframePrefs(_ text: String) {
        let m: [String: Any] = ((try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any]) ?? [:]
        guard m["tf.favorites"] != nil || m["tf.custom"] != nil || m["tf.collapsed"] != nil else { return }
        let list: (String) -> [Interval] = { k in Interval.ordered((m[k] as? [String] ?? []).compactMap(Interval.init(rawValue:))) }
        if m["tf.favorites"] != nil {
            let f: [Interval] = list("tf.favorites")
            if f != favoriteIntervals {
                favoriteIntervals = f
                LocalPrefs.shared.set(f.map(\.rawValue), forKey: "tf.favorites")
            }
        }
        let c: [Interval] = list("tf.custom").filter(\.isCustom)
        if c != customIntervals { customIntervals = c }
        let g: Set<String> = Set(m["tf.collapsed"] as? [String] ?? [])
        if g != collapsedTimeframeGroups { collapsedTimeframeGroups = g }
    }

    /// Adds "<count><unit>" to the picker; the core's message when it is refused.
    func addTimeframe(count: Int, unit: TimeframeUnit) -> String? { editTimeframes(["op": "add", "interval": "\(count)\(unit.suffix)"]) }
    func removeTimeframe(_ iv: Interval) { editTimeframes(["op": "remove", "interval": iv.rawValue]) }
    func toggleTimeframeGroup(_ title: String) { editTimeframes(["op": "fold", "group": title]) }
}

extension Interval {
    /// The picker group a timeframe belongs to (model.rs `Interval::group`): whole hours under Hours, other sub-day
    /// ones (90 minutes too) under Minutes.
    var pickerGroup: String {
        if let m = minutes { return m >= 60 && m % 60 == 0 ? "Hours" : "Minutes" }
        if days != nil { return "Days" }
        return weeks != nil ? "Weeks" : "Months"
    }
}

/// "Add timeframe": a count and a unit, under the picker's groups.
struct AddTimeframeRow: View {
    @Environment(Store.self) private var store
    @State private var count = ""
    @State private var unit: TimeframeUnit = TimeframeUnit.all[0]
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("ADD TIMEFRAME").font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
            HStack(spacing: 6) {
                TextField("Count", text: Binding(get: { count }, set: { count = String($0.filter(\.isNumber).prefix(4)); error = nil }))
                    .textFieldStyle(.roundedBorder).frame(width: 58)
                    #if os(iOS)
                    .keyboardType(.numberPad)
                    #endif
                    .onSubmit(add)
                    .accessibilityLabel("How many of the unit one bar spans")
                Picker("Unit", selection: $unit) {
                    ForEach(TimeframeUnit.all) { u in Text(u.name).tag(u) }
                }
                .labelsHidden().fixedSize()
                Button("Add", action: add).disabled(Int(count) == nil)
                    .help("Add this timeframe to the list")
            }
            if let error {
                Text(error).font(.caption).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func add() {
        guard let n = Int(count) else { return }
        error = store.addTimeframe(count: n, unit: unit)
        if error == nil { count = "" }
    }
}

/// Every timeframe by group, to star, fold, add to and remove from (the iPhone's "Edit timeframes…").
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
                                            .accessibilityLabel("Remove \(iv.longName)")
                                    }
                                    Button { store.toggleFavorite(iv) } label: {
                                        Image(systemName: fav ? "star.fill" : "star").foregroundStyle(fav ? Color(hex: "#F7C600") : Color.secondary)
                                    }
                                    .accessibilityLabel(fav ? "Remove \(iv.longName) from favorites" : "Add \(iv.longName) to favorites")
                                }
                                .buttonStyle(.borderless)
                            }
                        }
                    } header: {
                        Button { withAnimation { store.toggleTimeframeGroup(g.title) } } label: {
                            HStack(spacing: 6) {
                                Image(systemName: g.collapsed ? "chevron.right" : "chevron.down").font(.caption2.weight(.bold))
                                Text(g.title + (g.collapsed && g.intervals.contains(store.interval) ? " · \(store.interval.rawValue)" : ""))
                                Spacer()
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(g.collapsed ? "Show \(g.title.lowercased())" : "Hide \(g.title.lowercased())")
                    }
                }
                Section { AddTimeframeRow() }
            }
            .navigationTitle("Timeframes")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
    }
}
