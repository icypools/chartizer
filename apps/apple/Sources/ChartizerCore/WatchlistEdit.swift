import SwiftUI

// Section editing for watchlists. Sections are "###NAME" rows: a section holds every
// ticker below its header until the next header. Tickers above the first header belong to no section.

extension Watchlist {
    static func isHeader(_ s: String) -> Bool { s.hasPrefix("###") }
    /// A section's header row ("###NAME"), as the iOS "New Section" prompt appends it.
    static func header(_ name: String) -> String { "###" + name.trimmingCharacters(in: .whitespaces).uppercased() }

    var sections: [String] { RustCore.call("wlSections", ["symbols": symbols])?["sections"] as? [String] ?? [] }

    func section(of symbol: String) -> String? {
        RustCore.call("wlSections", ["symbols": symbols, "of": symbol])?["of"] as? String
    }

    /// Adds a ticker at the end of a section, or at the very end of the list when section is nil.
    mutating func add(_ symbol: String, toSection name: String?) {
        apply(["op": "add", "symbol": symbol, "section": name ?? NSNull()])
    }

    mutating func move(_ symbol: String, toSection name: String?) {
        apply(["op": "move", "symbol": symbol, "section": name ?? NSNull()])
    }

    /// New section at the end, or right above `before` (a ticker row).
    mutating func addSection(_ name: String, before: String? = nil) {
        apply(["op": "addSection", "name": name, "before": before ?? NSNull()])
    }

    mutating func renameSection(_ old: String, to new: String) { apply(["op": "renameSection", "old": old, "name": new]) }

    /// Removes the header only; its tickers join the section above.
    mutating func removeSection(_ name: String) { apply(["op": "removeSection", "name": name]) }

    /// Removes the header and every ticker in the section.
    mutating func deleteSectionAndTickers(_ name: String) { apply(["op": "deleteSection", "name": name]) }
}

extension Store {
    /// One of the list edits in watchlist.rs (`Lists::apply`) on the watchlists and the selection.
    @discardableResult func applyListEdit(_ op: [String: Any]) -> String? {
        var l = watchlists, sel = selectedListID
        let shown = Watchlist.apply(op, lists: &l, selected: &sel)
        if l != watchlists { watchlists = l }
        if sel != selectedListID { selectedListID = sel }
        return shown
    }

    func editCurrentList(_ change: (inout Watchlist) -> Void) {
        guard let i = watchlists.firstIndex(where: { $0.id == currentList?.id }) else { return }
        change(&watchlists[i])
    }

    /// Adds a ticker (or formula) to the current list, in a section or at the end, and opens it.
    func add(_ raw: String, toSection section: String?) {
        // Keep spaces inside formulas ("US10Y - US02Y"); plain tickers have none.
        if let s = applyListEdit(["op": "add", "raw": raw, "section": section ?? NSNull()]) { selectedSymbol = s }
    }
}

/// Name prompt used for new / renamed sections.
struct SectionNameSheet: View {
    let title: String
    @StateVar var name: String
    var placeholder = W("sectionName")
    let onSave: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(.headline)
            TextField(placeholder, text: $name).textFieldStyle(.roundedBorder).frame(width: 260)
                .onSubmit { save() }
            HStack {
                Spacer()
                Button(W("cancel")) { dismiss() }.keyboardShortcut(.cancelAction).glassButton()
                Button(W("save")) { save() }.keyboardShortcut(.defaultAction).glassProminentButton()
                    .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(16)
        .dismissOnOutsideClick()
    }

    private func save() {
        let n = name.trimmingCharacters(in: .whitespaces)
        guard !n.isEmpty else { return }
        onSave(n); dismiss()
    }
}


// MARK: - Click outside to close

extension Store {
    /// Adds a symbol to any watchlist (not the automatic Portfolios list), in a section or at the end.
    func add(_ raw: String, toList id: UUID, section: String?) {
        let before = watchlists
        applyListEdit(["op": "addToList", "raw": raw, "list": id.uuidString, "section": section ?? NSNull()])
        if watchlists != before { Task { await refreshQuotes() } }
    }
}

/// A search result's buttons: + (add to the current watchlist, into a section, or to another list; a check when it's
/// already in the list) and compare (the toolbar's compare icon).
struct SearchHitButtons: View {
    @Environment(Store.self) private var store
    let symbol: String
    var onDone: () -> Void = {}
    /// Replaces the default compare (add it and call onDone), e.g. to show the chart afterwards on iPhone.
    var onCompare: ((String) -> Void)? = nil

    var body: some View {
        HStack(spacing: 2) {
            let list = store.currentList
            if let list, list.symbols.contains(symbol.uppercased()) {
                Image(systemName: "checkmark.circle.fill").foregroundStyle(.secondary).frame(width: 26, height: 22)
                    .contentShape(Rectangle())
                    .tip(W("alreadyIn", list.name))
                    .accessibilityLabel(W("alreadyIn", list.name))
            } else {
                Menu {
                    if let list, !list.isPortfolios {
                        Section(W("addToNamed", list.name)) {
                            ForEach(list.sections, id: \.self) { s in
                                Button(s.capitalized) { store.add(symbol, toSection: s); onDone() }
                            }
                            Button(list.sections.isEmpty ? W("add") : W("endOfList")) { store.add(symbol, toSection: nil); onDone() }
                        }
                    }
                    let others = store.watchlists.filter { $0.id != list?.id && !$0.isPortfolios }
                    if !others.isEmpty {
                        Menu(W("otherWatchlist")) {
                            ForEach(others) { w in
                                if w.sections.isEmpty {
                                    Button(w.name) { store.add(symbol, toList: w.id, section: nil); onDone() }
                                        .disabled(w.symbols.contains(symbol.uppercased()))
                                } else {
                                    Menu(w.name) {
                                        ForEach(w.sections, id: \.self) { s in Button(s.capitalized) { store.add(symbol, toList: w.id, section: s); onDone() } }
                                        Button(W("endOfList")) { store.add(symbol, toList: w.id, section: nil); onDone() }
                                    }
                                    .disabled(w.symbols.contains(symbol.uppercased()))
                                }
                            }
                        }
                    }
                } label: {
                    Image(systemName: "plus").frame(width: 26, height: 22).contentShape(Rectangle())
                }
                .borderlessMenu()
                .menuIndicator(.hidden)
                #if os(macOS)
                .fixedSize()
                #endif
                .tip("Add to watchlist (⌥Return)")
                .accessibilityLabel(W("addToWatchlist"))
            }
            Button { if let onCompare { onCompare(symbol) } else { store.addCompare(symbol); onDone() } } label: {
                Image(systemName: "plus.circle").frame(width: 26, height: 22).contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .tip("Compare with the chart (⌘Return)")
            .accessibilityLabel(W("compareWithChart"))
        }
    }
}
