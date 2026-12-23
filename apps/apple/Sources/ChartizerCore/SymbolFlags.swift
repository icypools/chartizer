import SwiftUI

/// Symbol flags: a colored marker on a symbol's row in every watchlist (flags.rs), kept with the settings, so they sync.
@MainActor enum Flags {
    private static var kept: (turn: Int, view: [String: Any])?
    /// "colors" to pick from, "flags" by symbol, "canReset", "newColor". Asked by every row drawn: kept until the settings
    /// read otherwise.
    static var view: [String: Any] {
        let turn = Core.shared.turn("prefs")
        if let k = kept, k.turn == turn { return k.view }
        let v = RustCore.answer("flags")
        kept = (turn, v)
        return v
    }
    /// One edit (flags.rs `edit`); the core's message when it is refused.
    @discardableResult static func edit(_ op: String, _ color: String? = nil, symbol: String? = nil) -> String? {
        let r = RustCore.answer("flagEdit", ["op": ["op": op, "color": color ?? NSNull() as Any, "symbol": symbol ?? NSNull() as Any]])
        Core.shared.changed(["prefs"])
        return r["refused"] as? String ?? r["error"] as? String
    }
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
    let symbol: String
    var height: CGFloat = 16

    var body: some View {
        if let f = Flags.view.object("flags")[symbol.uppercased()] as? [String: Any] {
            RoundedRectangle(cornerRadius: 1.5).fill(Color(hex: f.text("hex"))).frame(width: 3, height: height)
                .accessibilityLabel(W("flagged"))
        }
    }
}

/// The flag colors: the seven built in, the ones the person added (up to 12), and the way back to the seven.
struct FlagColorsView: View {
    @Environment(\.dismiss) private var dismiss
    @StateVar private var pick: Color = Color(hex: Flags.view.text("newColor"))
    @StateVar private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(W("flagColors")).font(.headline)
            ForEach(Flags.view.list("colors"), id: \.id) { c in
                HStack(spacing: 8) {
                    Circle().fill(Color(hex: c.text("hex"))).frame(width: 14, height: 14)
                    Text(c.name)
                    Spacer()
                    if c.on("custom") {
                        Button { error = Flags.edit("removeColor", c.id) } label: { Image(systemName: "minus.circle") }
                            .buttonStyle(.borderless).help(W("flagRemoveHelp")).accessibilityLabel(W("removeFlagNamed", c.name))
                    }
                }
            }
            Divider()
            HStack {
                ColorPicker(W("newColor"), selection: $pick, supportsOpacity: false)
                Button(W("add")) { error = Flags.edit("addColor", pick.hexString) }
            }
            if let error { Text(error).font(.caption).foregroundStyle(.red) }
            HStack {
                Button(W("resetToDefaults")) { error = Flags.edit("resetColors") }
                .disabled(!Flags.view.on("canReset"))
                .help(W("flagResetHelp"))
                Spacer()
                Button(W("done")) { dismiss() }.keyboardShortcut(.defaultAction)
            }
        }
        .padding(16)
        .frame(minWidth: 280)
    }
}
