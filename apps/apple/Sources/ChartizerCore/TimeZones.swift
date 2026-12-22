import SwiftUI

/// The chart's time zone setting (timezones.rs): "exchange", "utc", "local" or any IANA zone id ("Europe/London").
enum ChartTimeZone {
    /// The setting's name in menus: "Exchange (New York, UTC−5)", "UTC", "Local (Berlin, UTC+1)", "Tokyo (UTC+9)".
    static func title(_ setting: String, symbol: String) -> String { RustCore.string("tzTitle", ["setting": setting, "symbol": symbol]) ?? setting }

    /// Zones picked from the list lately, newest first (prefs "chart.timeZoneRecents").
    static var recents: [String] { LocalPrefs.shared.strings("chart.timeZoneRecents") }
    static func noteRecent(_ id: String) {
        guard let r = RustCore.r("tzRecent", ["recents": recents, "id": id]) as? [String], r != recents else { return }
        LocalPrefs.shared.set(r, forKey: "chart.timeZoneRecents")
    }
}

/// Exchange, UTC, Local, recent zones, and every zone with a search field.
struct TimeZonePicker: View {
    @Environment(Store.self) private var store
    var symbol: String
    var onDone: () -> Void = {}
    @StateVar private var query = ""

    private func row(_ setting: String, _ title: String) -> some View {
        Button {
            store.chartTimeZone = setting
            ChartTimeZone.noteRecent(setting)
            onDone()
        } label: {
            HStack {
                Text(title).foregroundStyle(Color.primary)
                Spacer()
                if store.chartTimeZone == setting { Image(systemName: "checkmark").foregroundStyle(Color.accentColor) }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TextField(W("searchZones"), text: $query)
                .textFieldStyle(.roundedBorder)
                #if os(iOS)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
                #endif
            let p = RustCore.call("tzPicker", ["query": query, "recents": ChartTimeZone.recents, "symbol": symbol]) ?? [:]
            List {
                ForEach(Array(p.list("sections").enumerated()), id: \.offset) { _, part in
                    Section {
                        ForEach(part.list("rows"), id: \.panelID) { row($0.panelID, $0.text("title")) }
                    } header: { if part["title"] is String { Text(part.text("title")) } }
                }
            }
            #if os(macOS)
            .listStyle(.inset)
            #endif
            Toggle(p.text("also"), isOn: Binding(get: { store.showLocalTime }, set: { store.showLocalTime = $0 }))
            Text(W("zonesNote"))
                .font(.caption).foregroundStyle(.secondary)
        }
        .padding(Platform.isMac ? 12 : 0)
    }
}

/// The chart's time zone in the time axis corner; a click (tap) opens the picker.
struct TimeZoneCornerButton: View {
    @Environment(Store.self) private var store
    var symbol: String
    var color: Color
    /// Its texts (legend_rows.rs `zone_corner`).
    let texts: [String: Any]
    @StateVar private var show = false
    var body: some View {
        Button { show = true } label: {
            VStack(spacing: 1) {
                Text(texts.text("zone"))
                    .font(.system(size: 10, weight: .medium)).foregroundStyle(color)
                if let second = texts["zone2"] as? String {
                    Text(second).font(.system(size: 9)).foregroundStyle(color.opacity(0.6))
                }
            }
            .lineLimit(1).minimumScaleFactor(0.7)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(texts.text("zoneTip"))
        .accessibilityLabel(texts.text("zoneTip"))
        .popover(isPresented: $show) {
            #if os(iOS)
            NavigationStack {
                TimeZonePicker(symbol: symbol, onDone: { show = false }).padding(.horizontal)
                    .navigationTitle(W("timeZone")).navigationBarTitleDisplayMode(.inline)
                    .toolbar { Button(W("done")) { show = false } }
            }
            .environment(store)
            #else
            TimeZonePicker(symbol: symbol, onDone: { show = false }).frame(width: 340, height: 440).environment(store)
            #endif
        }
    }
}

/// Settings row: the time zone, opening the picker.
struct TimeZoneSettingRow: View {
    @Environment(Store.self) private var store
    /// The core's label (settings_ui.rs); the "Also Show My Time Zone" switch is a row of its own there.
    var label = W("timeZone")
    @StateVar private var show = false
    var body: some View {
        let sym = store.selectedSymbol ?? ""
        #if os(iOS)
        NavigationLink {
            TimeZonePicker(symbol: sym).padding(.horizontal).navigationTitle(label)
        } label: {
            LabeledContent(label, value: ChartTimeZone.title(store.chartTimeZone, symbol: sym))
        }
        #else
        LabeledContent(label) {
            Button(ChartTimeZone.title(store.chartTimeZone, symbol: sym)) { show = true }
                .popover(isPresented: $show) {
                    TimeZonePicker(symbol: sym, onDone: { show = false }).frame(width: 340, height: 440).environment(store)
                }
        }
        #endif
    }
}
