import SwiftUI

/// The sections of Settings: tabs along the top of the Mac's Settings window, a list of pages on the iPhone.
/// MCP: open_settings, get_settings, set_setting (Control.swift).
enum SettingsSection: String, CaseIterable, Identifiable, Sendable {
    case general, appearance, chart, data, sync, ai
    var id: String { rawValue }

    /// The core's title (settings_ui.rs `sections`).
    var title: String {
        CoreSettings.ui.list("sections").first { $0.text("id") == rawValue }?.text("title") ?? rawValue
    }
    var icon: String {
        switch self {
        case .general: "gearshape"
        case .appearance: "paintpalette"
        case .chart: "chart.xyaxis.line"
        case .data: "server.rack"
        case .sync: "icloud"
        case .ai: "sparkles"
        }
    }
    /// The iPhone list's icon tile, as in the system Settings app.
    var tint: Color {
        switch self {
        case .general: .gray
        case .appearance: .indigo
        case .chart: .blue
        case .data: .green
        case .sync: .cyan
        case .ai: .purple
        }
    }
    /// The pages this app has, in the core's order (no AI Control on the iPhone).
    static let available = CoreSettings.ui.list("sections").compactMap { SettingsSection(rawValue: $0.text("id")) }
}

/// One section's rows, as Form sections. The Mac and the iPhone each put them in a grouped Form.
struct SettingsSectionContent: View {
    let section: SettingsSection
    /// The switch shows whether the AI-control server is running (as on Linux and Windows), not only what was saved.
    @StateVar private var aiControl = SettingsSectionContent.aiControlOn
    static var aiControlOn: Bool {
        #if os(macOS)
        ControlServer.shared.isRunning
        #else
        false
        #endif
    }

    /// Data Sources: the brokers, the free sources, FRED's optional key, the cache.
    @ViewBuilder private var dataSections: some View {
        DataSourcesSettings()
        Section {
            Text(CoreSettings.data("free")).font(.callout).foregroundStyle(.secondary)
        } header: {
            Text(CoreSettings.data("freeTitle"))
        }
        FREDKeySettings()
        CacheSettings()
    }

    var body: some View {
        switch section {
        case .general, .appearance, .chart:
            CoreSettingsPage(section: section)
        case .data:
            dataSections
        case .sync:
            Section {
                SyncSettingsSection()
            } footer: {
                Text(CoreSettings.sync("footer"))
            }
        case .ai:
            #if os(macOS)
            Section {
                Toggle(CoreSettings.ai("on"), isOn: $aiControl)
                    .onChange(of: aiControl) { _, v in
                        guard v != ControlServer.shared.isRunning else { return }
                        LocalPrefs.shared.set(v, forKey: "aiControl"); ControlServer.shared.setEnabled(v)
                    }
                    .onAppear { aiControl = ControlServer.shared.isRunning }
            } footer: {
                Text(CoreSettings.ai("footer"))
            }
            #else
            EmptyView()
            #endif
        }
    }
}

/// Settings' text from the core (settings_ui.rs): the sections, the General / Appearance / Chart rows, the reset question.
enum CoreSettings {
    static var platform: String { Platform.isMac ? "mac" : "ios" }
    static var ui: [String: Any] { ui(prefs: [:]) }
    static func ui(prefs: [String: Any]) -> [String: Any] {
        RustCore.call("settingsUi", ["platform": platform, "prefs": prefs]) ?? [:]
    }
    /// The words of the Data Sources, Sync and AI Control pages, which don't change while the app runs.
    private static let words: [String: [String: String]] = ["data", "sync", "ai"].reduce(into: [:]) { $0[$1] = ui[$1] as? [String: String] }
    static func data(_ key: String) -> String { words["data"]?[key] ?? key }
    static func sync(_ key: String) -> String { words["sync"]?[key] ?? key }
    static func ai(_ key: String) -> String { words["ai"]?[key] ?? key }
    static var reset: [String: Any] { ui["reset"] as? [String: Any] ?? [:] }
}

/// One of the core's pages, its rows bound to their prefs keys.
struct CoreSettingsPage: View {
    @Environment(Store.self) private var store
    let section: SettingsSection

    var body: some View {
        // The theme rows list the person's own themes too; the values change elsewhere as well.
        let _ = (CustomThemes.shared.text, store.prefsVersion, store.showLocalTime, store.rightMargin)
        let prefs = store.chartAnswer(["cmd": "prefs"])
        let page = (CoreSettings.ui(prefs: prefs)["pages"] as? [String: Any])?[section.rawValue] as? [String: Any] ?? [:]
        Section {
            ForEach(Array(page.list("rows").enumerated()), id: \.offset) { _, r in row(r, prefs[r.text("key")]) }
        } footer: {
            if let f = page["footer"] as? String { Text(f) }
        }
    }

    private func save(_ key: String, _ value: Any) { store.edit(["cmd": "applyPrefs", "prefs": [key: value]]) }

    /// The label, with its help under it on the iPhone (no pointer to hover) and as a tooltip on the Mac.
    @ViewBuilder private func label(_ r: [String: Any], _ text: String? = nil) -> some View {
        let t = text ?? r["label"] as? String ?? ""
        #if os(iOS)
        if let h = r["help"] as? String {
            VStack(alignment: .leading, spacing: 2) { Text(t); Text(h).font(.caption).foregroundStyle(.secondary) }
        } else { Text(t) }
        #else
        Text(t)
        #endif
    }

    @ViewBuilder private func row(_ r: [String: Any], _ value: Any?) -> some View {
        let key = r.text("key"), help = r.text("help")
        switch r.text("kind") {
        case "toggle":
            Toggle(isOn: Binding(get: { value as? Bool == true }, set: { save(key, $0) })) { label(r) }
                .help(help)
        case "choice":
            Picker(r.text("label"), selection: Binding(get: { value as? String ?? "" }, set: { save(key, $0) })) {
                ForEach((r["choices"] as? [[String]]) ?? [], id: \.self) { c in Text(c[1]).tag(c[0]) }
            }
            .disabled(r["enabled"] as? Bool == false)
        case "stepper":
            let n = value as? Int ?? 0
            Stepper(value: Binding(get: { n }, set: { save(key, $0) }), in: (r["min"] as? Int ?? 0)...(r["max"] as? Int ?? 0)) {
                label(r, RustCore.call("stepperText", ["row": r, "value": n])?.text("text"))
            }
            .help(help)
        case "timeZone":
            TimeZoneSettingRow(label: r.text("label"))
        default:
            EmptyView()
        }
    }
}
