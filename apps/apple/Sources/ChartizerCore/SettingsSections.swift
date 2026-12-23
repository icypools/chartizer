import SwiftUI

// Settings as the core has it (settings_ui.rs): tabs along the top of the Mac's Settings window, a list of pages on the
// iPhone. MCP: open_settings, get_settings, set_setting.

enum CoreSettings {
    /// Its sections in order, the one shown last, and the question Reset to Defaults asks.
    @MainActor static var now: [String: Any] {
        // (The theme rows list the person's own themes too.)
        let _ = (Core.shared.turn("themes"), Core.shared.turn("prefs"))
        return RustCore.answer("settingsUi")
    }

    /// A section's symbol and, in the iPhone's list, its tile's color, as in the system's Settings.
    static func look(_ section: String) -> (icon: String, tint: Color) {
        switch section {
        case "appearance": ("paintpalette", .indigo)
        case "chart": ("chart.xyaxis.line", .blue)
        case "data": ("server.rack", .green)
        case "sync": ("icloud", .cyan)
        case "ai": ("sparkles", .purple)
        default: ("gearshape", .gray)
        }
    }
}

/// One section's rows, as Form sections. The Mac and the iPhone each put them in a grouped Form.
struct SettingsSectionContent: View {
    let id: String

    var body: some View {
        switch id {
        case "data":
            // The brokers, the free sources, FRED's optional key, the cache.
            DataSourcesSettings()
            Section {
                Text(W("data.free")).font(.callout).foregroundStyle(.secondary)
            } header: {
                Text(W("data.freeTitle"))
            }
            FREDKeySettings()
            CacheSettings()
        case "sync":
            Section {
                SyncSettingsSection()
            } footer: {
                Text(W("sync.footer"))
            }
        default:
            let page = CoreSettings.now.list("sections").first { $0.id == id } ?? [:]
            Section {
                ForEach(page.list("rows"), id: \.key) { row($0) }
            } footer: {
                if let f = page["footer"] as? String { Text(f) }
            }
        }
    }

    /// The label, with its help under it on the iPhone (no pointer to hover) and as a tooltip on the Mac.
    @ViewBuilder private func label(_ r: [String: Any], _ text: String? = nil) -> some View {
        let t = text ?? r.label
        #if os(iOS)
        if let h = r["help"] as? String {
            VStack(alignment: .leading, spacing: 2) { Text(t); Text(h).font(.caption).foregroundStyle(.secondary) }
        } else { Text(t) }
        #else
        Text(t)
        #endif
    }

    @ViewBuilder private func row(_ r: [String: Any]) -> some View {
        let save: (Any) -> Void = { Core.shared.setPrefs([r.key: $0]) }
        Group {
            switch r.text("kind") {
            case "toggle":
                Toggle(isOn: Binding(get: { r.on("value") }, set: { save($0) })) { label(r) }
            case "choice":
                Picker(r.label, selection: Binding(get: { r.value }, set: { save($0) })) {
                    ForEach(r.pairs("choices"), id: \.0) { Text($0.1).tag($0.0) }
                }
            case "stepper":
                let low = r.int("min")
                Stepper(value: Binding(get: { r.int("value") }, set: { save($0) }), in: low...max(low, r.int("max"))) {
                    label(r, r.texts("texts")[safe: r.int("value") - low])
                }
            case "timeZone":
                TimeZoneSettingRow(row: r)
            default:
                EmptyView()
            }
        }
        .disabled(!r.on("enabled"))
        .help(r.text("help"))
    }
}
