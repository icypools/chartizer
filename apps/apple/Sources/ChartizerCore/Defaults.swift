import Foundation

/// Every setting's shipped default, in one place. What the user changes is saved locally in
/// ~/Library/Application Support/Chartizer/ (settings.json, prefs.json, layouts.json, watchlists.json),
/// never in the repository. "Reset to defaults" goes back to these values.
enum Defaults {
    /// The values themselves come from the Rust core (core/chartizer-core/src/prefs.rs `shipped`), the one source for
    /// every platform; PrefsModelTests checks them against the values this file held.
    private static let core: [String: Any] = RustCore.call("prefsDefaults", [:]) ?? [:]
    private static func b(_ k: String) -> Bool { core[k] as? Bool ?? false }
    private static func i(_ k: String) -> Int { core[k] as? Int ?? 0 }
    private static func n(_ k: String) -> Double { core[k] as? Double ?? 0 }
    private static func s(_ k: String) -> String { core[k] as? String ?? "" }
    private static func list(_ k: String) -> [String] { core[k] as? [String] ?? [] }
    private static func columns(_ k: String) -> [OptionColumn] { list(k).compactMap(OptionColumn.init(rawValue:)) }

    static let symbol = s("symbol")
    /// Brokerage data sources, first to last (each used only once connected).
    static let dataSources = list("dataSources")
    /// Orders shipped by earlier versions: someone still on one of these never chose an order, so they get today's.
    static let formerDataSources: [[String]] = core["formerDataSources"] as? [[String]] ?? []
    /// The Settings window opens on this section the first time (then on the last one shown).
    static let settingsSection = s("settingsSection")
    static let interval: Interval = Interval(rawValue: s("interval")) ?? .w1
    /// A new chart's moving averages (none: candles and volume only).
    static var movingAverages: [MovingAverage] { averages("movingAverages") }
    /// The set "Moving averages" adds to a chart, and the indicator settings' shipped set.
    static var averageSet: [MovingAverage] { averages("averageSet") }
    private static func averages(_ key: String) -> [MovingAverage] {
        let raw = core[key] as? [[String: Any]] ?? []
        return raw.compactMap { (m: [String: Any]) -> MovingAverage? in
            guard let k = (m["kind"] as? String).flatMap(MovingAverage.Kind.init(rawValue:)), let n = m["length"] as? Int,
                  let c = m["color"] as? String else { return nil }
            return MovingAverage(kind: k, length: n, colorHex: c)
        }
    }
    static let studies: [Study] = []
    /// The Volume indicator is on a new chart (an indicator like the others: it can be removed and added back).
    static let volume: Bool = core["volume"] as? Bool ?? true
    static let chartStyle: ChartStyle = {
        guard let o = core["chartStyle"], let d = try? JSONSerialization.data(withJSONObject: o) else { return ChartStyle() }
        return (try? JSONDecoder().decode(ChartStyle.self, from: d)) ?? ChartStyle()
    }()
    static let locked = b("locked"), logScale = b("logScale"), percentScale = b("percentScale"), inverted = b("inverted")
    static let autoScale = b("autoScale")
    static let extendedHours = b("extendedHours")
    static let flashTicks = b("flashTicks")
    /// Chart grid (Grid.swift): one chart per window. With several, all start on one shared timeframe and only the
    /// crosshair is synced; changing the timeframe of the active chart gives that chart its own timeframe
    /// (`interval: true` would change every chart instead).
    static let gridSync: (symbol: Bool, interval: Bool, crosshair: Bool, time: Bool) = {
        let g = core["gridSync"] as? [String: Bool] ?? [:]
        return (g["symbol"] ?? false, g["interval"] ?? false, g["crosshair"] ?? false, g["time"] ?? false)
    }()
    static let showWatchlist = b("showWatchlist")
    /// Plain name under futures symbols in the watchlist ("Corn · Dec 2026").
    static let showFuturesNames = b("showFuturesNames")
    /// Options (Options.swift): risk-free rate when the T-bill yield can't be loaded, strikes shown on each side
    /// of the money, and the chain's columns (each side; puts mirror calls).
    static let optionRate = n("optionRate")
    static let optionStrikes = i("optionStrikes")
    /// The chain shows every listed strike instead of ± optionStrikes around the money.
    static let optionAllStrikes = b("optionAllStrikes")
    /// Options chain: hide strikes listed on one side only (index weeklies list many calls-only / puts-only strikes).
    static let optionTwoSidedOnly = b("optionTwoSidedOnly")
    /// Options panel (Mac): width of the strategy builder beside the chain.
    static let optionStrategyWidth = n("optionStrategyWidth")
    /// Sync watchlists, layouts, strategies and settings through iCloud Drive (off until turned on in Settings).
    static let iCloudSync = b("iCloudSync")
    /// Chain columns on a phone, each side.
    static let optionColumnsPhone = columns("optionColumnsPhone")
    /// The phone's "Greeks" view of the chain, each side.
    static let optionColumnsPhoneGreeks = columns("optionColumnsPhoneGreeks")
    /// The chain opens on the expiry nearest this many days out.
    static let optionDays = n("optionDays")
    static let optionColumns = columns("optionColumns")
    /// Local AI control server for the chartizer-mcp bridge (Control.swift). Off until the user turns it on.
    static let aiControl = b("aiControl")
    /// Magnet mode for drawing (snap to high/low/open/close); ⌘ flips it while held.
    static let magnetMode = b("magnetMode")
    /// Chart theme (Theme.swift): Paper is black and white candles on white.
    static let chartTheme = s("chartTheme")
    /// Appearance: follow the system's light / dark mode, with a chart theme for each.
    static let appearance = AppearanceMode(rawValue: s("appearance")) ?? .system
    static let lightTheme = s("lightTheme")
    static let darkTheme = s("darkTheme")
    /// The drawing-tools strip shown in full (not folded to one button).
    static let toolRailCollapsed = b("toolRailCollapsed")
    /// The chart legend's indicator rows shown (not folded to a count).
    static let legendFolded = b("legendFolded")
    /// Pre/post-market and overnight shading: "" = the theme's warm gray, else a hex color; the pre/post-market
    /// opacity and the overnight one in percent.
    static let extHoursColor = s("extHoursColor")
    static let extHoursOpacity = n("extHoursOpacity")
    static let overnightOpacity = n("overnightOpacity")
    /// The extended-hours price as a dotted line with its own tag on daily and longer charts.
    static let extPriceLine = b("extPriceLine")
    static let chartEvents = b("chartEvents")
    /// Visual order on the price chart (Layers.swift): empty is the shipped order.
    static let layerOrder = list("layerOrder")
    /// Time zone of the chart's times: the symbol's exchange (crypto in UTC). See ChartTimeZone.
    static let chartTimeZone = s("chartTimeZone")
    /// Also show this device's zone under the chart's on intraday time axes.
    static let showLocalTime = b("showLocalTime")
    /// Empty bars left between the last candle and the price axis when a chart opens or goes back to the latest bar.
    static let rightMargin = i("rightMargin")
    /// A new portfolio's starting value (base currency).
    static let portfolioStartValue = n("portfolioStartValue")
    /// Net dollar volume: crypto venues left out by default (none: the outlier filter does the cleaning).
    static let excludedVenues = list("excludedVenues")
    /// Watchlist share of the window width until the user drags the divider.
    static let watchlistFraction = n("watchlistFraction")
    static var favoriteIntervals: [Interval] { list("favoriteIntervals").compactMap(Interval.init(rawValue:)) }
    static let financialsTab = s("financialsTab")
    static let curveOverlays = s("curveOverlays")
    /// Watchlist Symbol / Last / Chg% column widths.
    static let colWidths: [Double] = core["colWidths"] as? [Double] ?? []
}

/// Small app preferences (flash, favourites, column widths, popover tabs…) in prefs.json. The Rust core knows every key
/// (prefs.rs `KEYS`): it reads the file, gives each key's value as the app reads it (the saved value when it has the
/// key's type, else the shipped default) and writes the file's text. This keeps the file I/O and the saved dictionary.
final class LocalPrefs: @unchecked Sendable {
    static let shared = LocalPrefs()
    static var url: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("prefs.json") }
    private let lock = NSLock()
    /// What is saved (unknown keys included, so another device's keys survive a sync).
    private var dict: [String: Any] = [:]
    /// Every known key as read (prefs.rs `resolved`).
    private var resolved: [String: Any] = [:]
    /// nil: a store that never touches the disk (tests).
    private let file: URL?
    /// Bumped on every change, so readers can tell the saved text changed without building it.
    private var changeCount = 0
    var changes: Int { lock.lock(); defer { lock.unlock() }; return changeCount }

    private init() {
        file = Self.url
        if let d = UserFile.read(Self.url), load(String(decoding: d, as: UTF8.self)) { return }
        // First run with this file: bring over what earlier versions kept in the app's preferences.
        for k in ["chart.eth", "tf.favorites", "chart.hidden", "watchlist.collapsed", "watchlist.colWidths",
                  "flashTicks", "aiControl", "fin.tab", "curve.overlays"] {
            if let v = Platform.defaults.object(forKey: k) { dict[k] = v }
        }
        if dict.isEmpty { resolve() } else { write() }
    }

    /// A store on prefs.json text that is never saved (tests).
    init(text: String) {
        file = nil
        if !load(text) { resolve() }
    }

    /// Takes the file's contents; false when unreadable.
    @discardableResult private func load(_ text: String) -> Bool {
        guard let r = RustCore.call("prefsLoad", ["text": text]), let m = r["map"] as? [String: Any],
              let res = r["resolved"] as? [String: Any] else { return false }
        lock.lock(); dict = m; resolved = res; changeCount += 1; lock.unlock()
        return true
    }

    private func value(_ k: String) -> Any? { lock.lock(); defer { lock.unlock() }; return resolved[k] }

    // Each known key as the app reads it (prefs.rs `KEYS` gives the key's type and default).
    func bool(_ k: String) -> Bool { value(k) as? Bool ?? false }
    func int(_ k: String) -> Int { value(k) as? Int ?? 0 }
    func double(_ k: String) -> Double { value(k) as? Double ?? 0 }
    func string(_ k: String) -> String { value(k) as? String ?? "" }
    /// A string key with no default (nil when not saved).
    func optionalString(_ k: String) -> String? { value(k) as? String }
    func strings(_ k: String) -> [String] { value(k) as? [String] ?? [] }
    func stringMap(_ k: String) -> [String: String] { value(k) as? [String: String] ?? [:] }
    func doubles(_ k: String) -> [Double] { value(k) as? [Double] ?? [] }

    func set(_ v: Any?, forKey k: String) {
        lock.lock(); dict[k] = v; changeCount += 1; lock.unlock()
        write()
    }

    /// Re-reads prefs.json (after a sync brought in another device's changes).
    func reload() {
        guard let f = file, let d = UserFile.read(f) else { return }
        load(String(decoding: d, as: UTF8.self))
    }

    /// Forget every preference (back to Defaults).
    func reset() {
        lock.lock(); dict = [:]; changeCount += 1; lock.unlock()
        resolve()
        if let f = file { try? FileManager.default.removeItem(at: f) }
    }

    /// prefs.json's text for what is saved now (nil when it can't be written, e.g. a NaN).
    func fileText() -> String? { save()?.text }

    private func save() -> (text: String, resolved: [String: Any])? {
        lock.lock(); let snapshot = dict; lock.unlock()
        // A NaN or infinity can't be written (JSONSerialization would raise): nothing is saved, as before.
        guard JSONSerialization.isValidJSONObject(snapshot), let r = RustCore.call("prefsSave", ["map": snapshot]), let t = r["text"] as? String,
              let res = r["resolved"] as? [String: Any] else { return nil }
        return (t, res)
    }

    private func resolve() {
        guard let s = save() else { return }
        lock.lock(); resolved = s.resolved; lock.unlock()
    }

    private func write() {
        guard let s = save() else { return }
        lock.lock(); resolved = s.resolved; lock.unlock()
        guard let f = file else { return }
        try? FileManager.default.createDirectory(at: f.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(s.text.utf8), to: f)
    }
}

/// Horizontal inset of watchlist rows.
let watchInset: CGFloat = 10
