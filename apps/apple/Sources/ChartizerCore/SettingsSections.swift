import SwiftUI

/// The sections of Settings: tabs along the top of the Mac's Settings window, a list of pages on the iPhone.
/// MCP: open_settings, get_settings, set_setting (Control.swift).
enum SettingsSection: String, CaseIterable, Identifiable, Sendable {
    case general, appearance, chart, data, sync, ai
    var id: String { rawValue }

    var title: String {
        switch self {
        case .general: "General"
        case .appearance: "Appearance"
        case .chart: "Chart"
        case .data: "Data Sources"
        case .sync: "Sync"
        case .ai: "AI Control"
        }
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
        case .general:
            Section {
                Toggle("Flash Price Changes", isOn: $flashTicks)
                    .help("Briefly flash prices green or red when they tick up or down")
                    .onChange(of: flashTicks) { _, v in LocalPrefs.shared.set(v, forKey: "flashTicks") }
                Toggle("Show Futures Names in the Watchlist", isOn: $store.showFuturesNames)
                    .help("A line under futures symbols with what the contract is, e.g. Corn · Dec 2026")
            } footer: {
                Text(Platform.isMac ? "Settings are saved on this Mac in Application Support/Chartizer." : "Settings, watchlists and layouts are saved on this device.")
            }
        case .appearance:
            Section {
                AppearanceSettings()
            } footer: {
                Text("Each light theme has a matching dark one. Automatic follows the system's appearance.")
            }
        case .chart:
            Section {
                TimeZoneSettingRow()
                Stepper("Right margin: \(store.rightMargin) bars", value: $store.rightMargin, in: 0...50)
                    .help("Empty space between the last candle and the price axis when a chart opens or goes back to the latest bar")
                Toggle("Earnings and Dividend Bubbles", isOn: $store.showEvents)
                    .help("The E and D bubbles along the bottom of the chart; also in the indicator picker as Earnings & dividends")
                Toggle("Extended-Hours Price Line", isOn: $store.extPriceLine)
                    .help("On daily and longer charts, the pre-market, after-hours or overnight price as a dotted line with its own tag")
            } footer: {
                Text("Extended-hours price line: on daily and longer charts, the latest pre-market, after-hours or overnight price as a dotted line with its own tag. The candle keeps the regular close.")
            }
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
