import SwiftUI

/// The chart's time zone setting: "exchange" (the symbol's exchange; crypto, FX and macro series in UTC), "utc",
/// "local" (this device's), or any IANA zone id ("Europe/London"). Used for intraday times on the time axis and the
/// crosshair; daily and longer bars keep their session's date (exchange time). Session shading stays exchange-based.
enum ChartTimeZone {
    static let exchange = "exchange", utc = "utc", local = "local"

    /// The exchange's zone for a symbol.
    static func exchangeZone(_ symbol: String) -> TimeZone { zone(exchange, symbol: symbol) }

    private static let memoLock = NSLock()
    nonisolated(unsafe) private static var memo: [String: TimeZone] = [:]

    /// The zone a setting means for a symbol (the Rust core's rules: timezones.rs). Kept per setting and symbol: the
    /// answer depends only on them, on the index feeds picked (which symbols show a perpetual), the device's zone and
    /// the year (a futures code's decade).
    static func zone(_ setting: String, symbol: String) -> TimeZone {
        let perp = perpBacked(symbol)
        let key = [setting, symbol, perp.joined(separator: ","), TimeZone.current.identifier,
                   String(Calendar.current.component(.year, from: Date()))].joined(separator: "\u{1f}")
        memoLock.lock()
        if let z = memo[key] { memoLock.unlock(); return z }
        memoLock.unlock()
        let z = RustCore.zoneID(setting, symbol: symbol, perp: perp).flatMap { TimeZone(identifier: $0) }
            ?? TimeZone(identifier: "America/New_York")!
        memoLock.lock()
        if memo.count >= 512 { memo.removeAll(keepingCapacity: true) }
        memo[key] = z
        memoLock.unlock()
        return z
    }

    /// The symbol, or a formula's symbols, that show a crypto perpetual for an index name (IndexCFD, a user choice).
    static func perpBacked(_ symbol: String) -> [String] {
        ([symbol] + formulaSymbols(symbol)).filter(IndexCFD.perpBacked)
    }

    nonisolated(unsafe) private static var formulaMemo: [String: [String]] = [:]

    /// A formula's symbols, sorted (none for a plain symbol): kept per text, as the chart asks every frame and parsing
    /// is a core call.
    private static func formulaSymbols(_ symbol: String) -> [String] {
        memoLock.lock()
        if let s = formulaMemo[symbol] { memoLock.unlock(); return s }
        memoLock.unlock()
        let s = Expr.parse(symbol)?.symbols.sorted() ?? []
        memoLock.lock()
        if formulaMemo.count >= 512 { formulaMemo.removeAll(keepingCapacity: true) }
        formulaMemo[symbol] = s
        memoLock.unlock()
        return s
    }

    static func isValid(_ setting: String) -> Bool { RustCore.zoneValid(setting) ?? false }

    /// "UTC−5", "UTC+5:30", "UTC".
    static func offset(_ tz: TimeZone, at d: Date = Date()) -> String { RustCore.offsetLabel(seconds: tz.secondsFromGMT(for: d)) ?? "UTC" }

    /// A zone id's city: "America/New_York" -> "New York".
    static func city(_ id: String) -> String { RustCore.city(id) ?? id }

    /// Short label for the time axis corner: "UTC", "UTC−5", or the zone's abbreviation where it has a common one (EST).
    static func short(_ setting: String, symbol: String) -> String {
        let tz = zone(setting, symbol: symbol)
        if tz.identifier == "UTC" || tz.identifier == "GMT" { return "UTC" }
        if let a = tz.abbreviation(), !a.hasPrefix("GMT") { return a }
        return offset(tz)
    }

    /// A legible abbreviation for axis labels: ET, CT, PT, GMT/BST, CET/CEST, JST, …; else "UTC+9".
    static func abbr(_ tz: TimeZone, at d: Date = Date()) -> String {
        if tz.secondsFromGMT(for: d) == 0, ["UTC", "GMT"].contains(tz.identifier) { return "UTC" }
        let dst = tz.isDaylightSavingTime(for: d)
        let central = ["Europe/Berlin", "Europe/Paris", "Europe/Amsterdam", "Europe/Brussels", "Europe/Rome", "Europe/Madrid",
                       "Europe/Zurich", "Europe/Stockholm", "Europe/Oslo", "Europe/Copenhagen", "Europe/Vienna", "Europe/Prague",
                       "Europe/Warsaw", "Europe/Budapest", "Europe/Luxembourg"]
        if central.contains(tz.identifier) { return dst ? "CEST" : "CET" }
        let fixed = ["Europe/London": dst ? "BST" : "GMT", "Europe/Dublin": dst ? "IST" : "GMT", "Europe/Lisbon": dst ? "WEST" : "WET",
                     "Europe/Helsinki": dst ? "EEST" : "EET", "Europe/Athens": dst ? "EEST" : "EET", "Asia/Tokyo": "JST",
                     "Asia/Seoul": "KST", "Asia/Hong_Kong": "HKT", "Asia/Singapore": "SGT", "Asia/Kolkata": "IST",
                     "Asia/Shanghai": "CST", "Asia/Taipei": "CST", "Australia/Sydney": dst ? "AEDT" : "AEST",
                     "Pacific/Auckland": dst ? "NZDT" : "NZST", "Asia/Dubai": "GST"]
        if let f = fixed[tz.identifier] { return f }
        if let g = tz.localizedName(for: .shortGeneric, locale: Locale(identifier: "en_US")), g.count <= 4, !g.contains(" "),
           !g.hasPrefix("GMT") { return g }
        return offset(tz, at: d)
    }

    /// The second zone shown under the chart's own: this device's, when "Also Show My Time Zone" is on and it
    /// differs from the chart's zone (intraday only). Nil when there's nothing extra to show.
    static func second(_ setting: String, symbol: String, showLocal: Bool, intraday: Bool) -> TimeZone? {
        guard showLocal, intraday else { return nil }
        let primary = zone(setting, symbol: symbol), mine = TimeZone.current
        return primary.secondsFromGMT() == mine.secondsFromGMT() && primary.nextDaylightSavingTimeTransition == mine.nextDaylightSavingTimeTransition
            ? nil : mine
    }

    /// The setting's name in menus: "Exchange (New York, UTC−5)", "UTC", "Local (Berlin, UTC+1)", "Tokyo (UTC+9)".
    static func title(_ setting: String, symbol: String) -> String {
        let tz = zone(setting, symbol: symbol)
        return RustCore.zoneTitle(setting, zone: tz.identifier, seconds: tz.secondsFromGMT()) ?? tz.identifier
    }

    /// Zones picked from the list lately, newest first (prefs "chart.timeZoneRecents").
    static var recents: [String] { LocalPrefs.shared.strings("chart.timeZoneRecents") }
    static func noteRecent(_ id: String) {
        guard let r = RustCore.noteRecent(recents, id), r != recents else { return }
        LocalPrefs.shared.set(r, forKey: "chart.timeZoneRecents")
    }
}

/// Exchange, UTC, Local, recent zones, and every zone with a search field.
struct TimeZonePicker: View {
    @Environment(Store.self) private var store
    var symbol: String
    var onDone: () -> Void = {}
    @StateVar private var query = ""

    private var matches: [String] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        let all = TimeZone.knownTimeZoneIdentifiers
        guard !q.isEmpty else { return all }
        return all.filter { id in
            id.lowercased().replacingOccurrences(of: "_", with: " ").contains(q)
                || (TimeZone(identifier: id)?.abbreviation()?.lowercased() == q)
                || ChartTimeZone.offset(TimeZone(identifier: id)!).lowercased().replacingOccurrences(of: "−", with: "-").contains(q)
        }
    }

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
            TextField("Search time zones", text: $query)
                .textFieldStyle(.roundedBorder)
                #if os(iOS)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
                #endif
            List {
                if query.isEmpty {
                    Section {
                        row(ChartTimeZone.exchange, ChartTimeZone.title(ChartTimeZone.exchange, symbol: symbol))
                        row(ChartTimeZone.utc, "UTC")
                        row(ChartTimeZone.local, ChartTimeZone.title(ChartTimeZone.local, symbol: symbol))
                    }
                    let rec = ChartTimeZone.recents.filter { TimeZone(identifier: $0) != nil }
                    if !rec.isEmpty {
                        Section("Recent") { ForEach(rec, id: \.self) { row($0, ChartTimeZone.title($0, symbol: symbol)) } }
                    }
                }
                Section(query.isEmpty ? "All time zones" : "Matches") {
                    ForEach(matches, id: \.self) { id in row(id, "\(id.replacingOccurrences(of: "_", with: " ")) (\(ChartTimeZone.offset(TimeZone(identifier: id)!)))") }
                }
            }
            #if os(macOS)
            .listStyle(.inset)
            #endif
            Toggle("Also Show My Time Zone (\(ChartTimeZone.abbr(.current)))", isOn: Binding(get: { store.showLocalTime }, set: { store.showLocalTime = $0 }))
            Text("Times on the axis and crosshair, for intraday charts. With your own zone on, a second row shows the same times where you are. Daily and longer bars keep their session's date; extended-hours shading follows the exchange.")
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
    var second: TimeZone? = nil
    @StateVar private var show = false
    var body: some View {
        Button { show = true } label: {
            VStack(spacing: 1) {
                Text(second == nil ? ChartTimeZone.short(store.chartTimeZone, symbol: symbol)
                     : ChartTimeZone.abbr(ChartTimeZone.zone(store.chartTimeZone, symbol: symbol)))
                    .font(.system(size: 10, weight: .medium)).foregroundStyle(color)
                if let second {
                    Text(ChartTimeZone.abbr(second)).font(.system(size: 9)).foregroundStyle(color.opacity(0.6))
                }
            }
            .lineLimit(1).minimumScaleFactor(0.7)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("Time zone: \(ChartTimeZone.title(store.chartTimeZone, symbol: symbol))")
        .accessibilityLabel("Time zone, \(ChartTimeZone.title(store.chartTimeZone, symbol: symbol))")
        .popover(isPresented: $show) {
            #if os(iOS)
            NavigationStack {
                TimeZonePicker(symbol: symbol, onDone: { show = false }).padding(.horizontal)
                    .navigationTitle("Time Zone").navigationBarTitleDisplayMode(.inline)
                    .toolbar { Button("Done") { show = false } }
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
    @StateVar private var show = false
    var body: some View {
        let sym = store.selectedSymbol ?? ""
        #if os(iOS)
        NavigationLink {
            TimeZonePicker(symbol: sym).padding(.horizontal).navigationTitle("Time Zone")
        } label: {
            LabeledContent("Time Zone", value: ChartTimeZone.title(store.chartTimeZone, symbol: sym))
        }
        Toggle("Also Show My Time Zone", isOn: Binding(get: { store.showLocalTime }, set: { store.showLocalTime = $0 }))
        #else
        LabeledContent("Time Zone") {
            Button(ChartTimeZone.title(store.chartTimeZone, symbol: sym)) { show = true }
                .popover(isPresented: $show) {
                    TimeZonePicker(symbol: sym, onDone: { show = false }).frame(width: 340, height: 440).environment(store)
                }
        }
        Toggle("Also Show My Time Zone", isOn: Binding(get: { store.showLocalTime }, set: { store.showLocalTime = $0 }))
            .help("A second row on the time axis and crosshair with the same times in this device's zone (intraday)")
        #endif
    }
}
