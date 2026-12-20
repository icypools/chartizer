import SwiftUI

/// Symbol flags: a colored marker on a symbol's row in every watchlist (chartizer_core::flags). Kept in prefs.json
/// ("watchlist.flags", "watchlist.flagColors"), so they sync. The logic is the core's; this keeps the Store's copy
/// and the views.
struct FlagColor: Identifiable, Equatable {
    let id: String
    let name: String
    let hex: String
    let custom: Bool
}

extension Store {
    /// The two keys as the core reads them.
    private var flagPrefsText: String {
        var m: [String: Any] = [:]
        if !flags.isEmpty { m["watchlist.flags"] = flags }
        if !flagColors.isEmpty { m["watchlist.flagColors"] = flagColors }
        return (try? JSONSerialization.data(withJSONObject: m, options: [.sortedKeys])).flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
    }

    /// The colors to pick from and each flagged symbol's color.
    private func flagView() -> (palette: [FlagColor], hex: [String: String]) {
        // Asked for every watchlist row drawn: the answer is kept for the flags it was made from (compared as they
        // are; their JSON text only when they changed).
        if let c = flagCache, c.flags == flags, c.colors == flagColors { return (c.palette, c.hex) }
        let v: [String: Any] = RustCore.call("flags", ["prefs": flagPrefsText]) ?? [:]
        let palette: [FlagColor] = ((v["colors"] as? [[String: Any]]) ?? []).compactMap { c in
            guard let id = c["id"] as? String, let hex = c["hex"] as? String else { return nil }
            return FlagColor(id: id, name: c["name"] as? String ?? id, hex: hex, custom: c["custom"] as? Bool ?? false)
        }
        var hex: [String: String] = [:]
        for (s, f) in (v["flags"] as? [String: [String: Any]]) ?? [:] { hex[s] = f["hex"] as? String }
        flagCache = (flags, flagColors, palette, hex)
        return (palette, hex)
    }

    var flagPalette: [FlagColor] { flagView().palette }

    /// The color of a symbol's flag, nil without one.
    func flagHex(_ symbol: String) -> String? { flags.isEmpty ? nil : flagView().hex[symbol.uppercased()] }
    func flagColorID(_ symbol: String) -> String? { flags[symbol.uppercased()] }

    /// One edit (flags.rs `edit`); the core's message when it is refused.
    @discardableResult func editFlags(_ op: [String: Any]) -> String? {
        let r: [String: Any] = RustCore.call("flagEdit", ["prefs": flagPrefsText, "op": op]) ?? [:]
        guard let t = r["prefs"] as? String else { return r["refused"] as? String ?? "Couldn't change the flag" }
        takeFlagPrefs(t)
        return nil
    }

    /// The two keys from a prefs.json text (an edit's answer, AI control).
    func takeFlagPrefs(_ text: String) {
        let m: [String: Any] = ((try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any]) ?? [:]
        let f: [String: String] = m["watchlist.flags"] as? [String: String] ?? [:]
        let c: [String] = m["watchlist.flagColors"] as? [String] ?? []
        if c != flagColors { flagColors = c }
        if f != flags { flags = f }
    }

    func setFlag(_ symbol: String, _ color: String) {
        lastFlagColor = color
        editFlags(["op": "set", "symbol": symbol, "color": color])
    }
    func unflag(_ symbol: String) { editFlags(["op": "clear", "symbol": symbol]) }
    /// ⌥Return: flags with the color used last, or removes the flag.
    func toggleFlag(_ symbol: String) {
        if editFlags(["op": "toggle", "symbol": symbol, "color": lastFlagColor]) != nil {
            lastFlagColor = "red"
            editFlags(["op": "toggle", "symbol": symbol])
        }
    }
    func unflagAll() { editFlags(["op": "clearAll"]) }
}

/// A filled dot in a flag's color for menus (menus draw template symbols in one color).
enum FlagSwatch {
    static func image(_ hex: String, checked: Bool = false) -> Image {
        let size = CGSize(width: 12, height: 12)
        #if os(macOS)
        let img = NSImage(size: size, flipped: false) { r in
            NSColor(Color(hex: hex)).setFill()
            NSBezierPath(ovalIn: r.insetBy(dx: 1, dy: 1)).fill()
            if checked {
                NSColor.white.setFill()
                NSBezierPath(ovalIn: r.insetBy(dx: 4, dy: 4)).fill()
            }
            return true
        }
        img.isTemplate = false
        return Image(nsImage: img)
        #else
        let img = UIGraphicsImageRenderer(size: size).image { ctx in
            UIColor(Color(hex: hex)).setFill()
            ctx.cgContext.fillEllipse(in: CGRect(origin: .zero, size: size).insetBy(dx: 1, dy: 1))
            if checked {
                UIColor.white.setFill()
                ctx.cgContext.fillEllipse(in: CGRect(origin: .zero, size: size).insetBy(dx: 4, dy: 4))
            }
        }
        return Image(uiImage: img.withRenderingMode(.alwaysOriginal))
        #endif
    }
}

/// The flag at the left edge of a watchlist row.
struct FlagMarker: View {
    @Environment(Store.self) private var store
    let symbol: String
    var height: CGFloat = 16

    var body: some View {
        if let h = store.flagHex(symbol) {
            RoundedRectangle(cornerRadius: 1.5).fill(Color(hex: h)).frame(width: 3, height: height)
                .accessibilityLabel("Flagged")
        }
    }
}

/// A row menu's flag entries: Flag (the colors), Unflag, Unflag all.
struct FlagMenuItems: View {
    @Environment(Store.self) private var store
    let symbol: String

    var body: some View {
        let cur: String? = store.flagColorID(symbol)
        Menu {
            ForEach(store.flagPalette) { c in
                Button { store.setFlag(symbol, c.id) } label: {
                    Label { Text(c.name) } icon: { FlagSwatch.image(c.hex, checked: cur == c.id) }
                }
            }
            Divider()
            Button("Flag colors…") { store.flagColorsShown = true }
        } label: { Label("Flag", systemImage: "flag") }
        if cur != nil {
            Button { store.unflag(symbol) } label: { Label("Unflag", systemImage: "flag.slash") }
        }
        if !store.flags.isEmpty {
            Button { store.unflagAll() } label: { Label("Unflag all", systemImage: "flag.slash") }
        }
    }
}

/// The flag colors: the seven built in, the ones the person added (up to 12), and the way back to the seven.
struct FlagColorsView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @StateVar private var pick: Color = Color(hex: "#FFD600")
    @StateVar private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Flag colors").font(.headline)
            ForEach(store.flagPalette) { c in
                HStack(spacing: 8) {
                    Circle().fill(Color(hex: c.hex)).frame(width: 14, height: 14)
                    Text(c.name)
                    Spacer()
                    if c.custom {
                        Button { error = store.editFlags(["op": "removeColor", "color": c.id]) } label: { Image(systemName: "minus.circle") }
                            .buttonStyle(.borderless).help("Remove this color and its flags").accessibilityLabel("Remove \(c.name)")
                    }
                }
            }
            Divider()
            HStack {
                ColorPicker("New color", selection: $pick, supportsOpacity: false)
                Button("Add") { error = store.editFlags(["op": "addColor", "color": pick.hexString]) }
            }
            if let error { Text(error).font(.caption).foregroundStyle(.red) }
            HStack {
                Button("Reset to defaults") {
                    for c in store.flagPalette where c.custom { store.editFlags(["op": "removeColor", "color": c.id]) }
                    error = nil
                }
                .disabled(store.flagColors.isEmpty)
                .help("Back to the seven built-in colors; flags in an added color are removed")
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }
        }
        .padding(16)
        .frame(minWidth: 280)
    }
}
