import SwiftUI

/// The sections of Settings: tabs along the top of the Mac's Settings window, a list of pages on the iPhone.
/// MCP: open_settings, get_settings, set_setting (Control.swift).
enum SettingsSection: String, CaseIterable, Identifiable, Sendable {
    case general, appearance, chart, data, sync, ai
    var id: String { rawValue }

    /// The core's title (settings_ui.rs `sections`).
    var title: String {
        (CoreSettings.ui["sections"] as? [[String: Any]])?.first { $0["id"] as? String == rawValue }?["title"] as? String ?? rawValue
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
    /// The iPhone has no MCP server, so no AI Control page.
    static var available: [SettingsSection] {
        #if os(iOS)
        allCases.filter { $0 != .ai }
        #else
        allCases
        #endif
    }
}

/// One section's rows, as Form sections. The Mac and the iPhone each put them in a grouped Form.
struct SettingsSectionContent: View {
    @Environment(Store.self) private var store
    let section: SettingsSection
    @StateVar private var flashTicks = LocalPrefs.shared.bool("flashTicks")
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
            Text("Stocks: your connected brokers first (above), then Yahoo, which is free and usually within a few seconds of live. Crypto streams live from the first exchange that lists the pair: Coinbase, Kraken, Binance (public data), then OKX; USD markets before USDT. An exchange prefix such as KRAKEN:BTCUSD picks one. Earnings dates come from Nasdaq and SEC filings. Economic series come from FRED, DVOL from Deribit.").font(.callout).foregroundStyle(.secondary)
        } header: {
            Text("Free sources")
        }
        FREDKeySettings()
        CacheSettings()
    }

    var body: some View {
        @Bindable var store = store
        switch section {
        case .general, .appearance, .chart:
            CoreSettingsPage(section: section, flashTicks: $flashTicks)
        case .data:
            dataSections
        case .sync:
            Section {
                SyncSettingsSection()
            } footer: {
                Text("Turn it on on the Mac and the iPhone. Watchlists, layouts, option strategies and settings then stay the same on both; what each screen shows (symbol, timeframe, window sizes) stays per device.")
            }
        case .ai:
            #if os(macOS)
            Section {
                Toggle("Allow AI Control (MCP)", isOn: $aiControl)
                    .onChange(of: aiControl) { _, v in
                        guard v != ControlServer.shared.isRunning else { return }
                        LocalPrefs.shared.set(v, forKey: "aiControl"); ControlServer.shared.setEnabled(v)
                    }
                    .onAppear { aiControl = ControlServer.shared.isRunning }
            } footer: {
                Text("Lets an AI agent on this Mac (Claude Code, Claude Desktop…) use every Chartizer feature through the chartizer-mcp tool. Local only: a socket in Application Support/Chartizer that only your user can open.")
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
    static var ui: [String: Any] { ui(appearance: "system") }
    static func ui(appearance: String) -> [String: Any] {
        RustCore.call("settingsUi", ["platform": platform, "prefs": ["appearance": appearance]]) ?? [:]
    }
    static var reset: [String: Any] { ui["reset"] as? [String: Any] ?? [:] }
}

/// One of the core's pages, its rows bound to the Store's settings (the prefs key names which).
struct CoreSettingsPage: View {
    @Environment(Store.self) private var store
    let section: SettingsSection
    @Binding var flashTicks: Bool

    var body: some View {
        let page = (CoreSettings.ui(appearance: store.appearance.rawValue)["pages"] as? [String: Any])?[section.rawValue] as? [String: Any] ?? [:]
        let rows = page["rows"] as? [[String: Any]] ?? []
        Section {
            ForEach(Array(rows.enumerated()), id: \.offset) { _, r in row(r) }
        } footer: {
            if let f = page["footer"] as? String { Text(f) }
        }
        .onChange(of: flashTicks) { _, v in LocalPrefs.shared.set(v, forKey: "flashTicks") }
    }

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

    @ViewBuilder private func row(_ r: [String: Any]) -> some View {
        @Bindable var store = store
        let key = r["key"] as? String ?? ""
        let help = r["help"] as? String ?? ""
        switch r["kind"] as? String {
        case "toggle":
            Toggle(isOn: toggle(key)) { label(r) }
                .help(help)
        case "choice":
            Picker(r["label"] as? String ?? "", selection: Binding(get: { store.appearance }, set: { store.appearance = $0 })) {
                ForEach((r["choices"] as? [[String]]) ?? [], id: \.self) { c in
                    if let m = AppearanceMode(rawValue: c[0]) { Text(c[1]).tag(m) }
                }
            }
        case "theme":
            let dark = r["dark"] as? Bool == true
            Picker(r["label"] as? String ?? "", selection: dark ? $store.darkTheme : $store.lightTheme) {
                ForEach(ChartTheme.all.filter { $0.dark == dark }) { Text($0.name).tag($0.id) }
            }
            .disabled(r["enabled"] as? Bool == false)
        case "stepper":
            Stepper(value: $store.rightMargin, in: (r["min"] as? Int ?? 0)...(r["max"] as? Int ?? 50)) {
                label(r, "\(r["label"] as? String ?? ""): \(store.rightMargin) \(r["unit"] as? String ?? "")")
            }
            .help(help)
        case "timeZone":
            TimeZoneSettingRow(label: r["label"] as? String ?? "")
        default:
            EmptyView()
        }
    }

    private func toggle(_ key: String) -> Binding<Bool> {
        @Bindable var store = store
        switch key {
        case "flashTicks": return $flashTicks
        case "watchlist.futuresNames": return $store.showFuturesNames
        case "chart.showLocalTime": return $store.showLocalTime
        case "chart.events": return $store.showEvents
        case "chart.extPriceLine": return $store.extPriceLine
        default: return .constant(false)
        }
    }
}
