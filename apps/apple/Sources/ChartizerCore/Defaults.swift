import Foundation

/// Every setting's shipped default, in one place. What the user changes is saved locally in
/// ~/Library/Application Support/Chartizer/ (settings.json, prefs.json, layouts.json, watchlists.json),
/// never in the repository. "Reset to Defaults" goes back to these values.
enum Defaults {
    /// The values themselves come from the Rust core (core/chartizer-core/src/prefs.rs `shipped`), the one source for
    /// every platform; PrefsModelTests checks them against the values this file held.
    private static let core: [String: Any] = RustCore.call("prefsDefaults", [:]) ?? [:]
    private static func b(_ k: String) -> Bool { core[k] as? Bool ?? false }
    private static func i(_ k: String) -> Int { core[k] as? Int ?? 0 }
    private static func n(_ k: String) -> Double { core[k] as? Double ?? 0 }
    private static func s(_ k: String) -> String { core[k] as? String ?? "" }
    private static func list(_ k: String) -> [String] { core[k] as? [String] ?? [] }

    static let symbol = s("symbol")
    /// Brokerage data sources, first to last (each used only once connected).
    static let dataSources = list("dataSources")
    /// The Settings window opens on this section the first time (then on the last one shown).
    static let settingsSection = s("settingsSection")
    static let interval: Interval = Interval(rawValue: s("interval")) ?? .w1
    /// A new chart's moving averages (none: candles and volume only).
    static var movingAverages: [MovingAverage] { averages("movingAverages") }
    /// The set "Moving Averages" adds to a chart, and the indicator settings' shipped set.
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
    /// Sync watchlists, layouts, strategies and settings through iCloud Drive (off until turned on in Settings).
    static let iCloudSync = b("iCloudSync")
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
    /// Net dollar volume: crypto venues left out by default (none: the outlier filter does the cleaning).
    static let excludedVenues = list("excludedVenues")
    /// Watchlist share of the window width until the user drags the divider.
    static let watchlistFraction = n("watchlistFraction")
    static var favoriteIntervals: [Interval] { list("favoriteIntervals").compactMap(Interval.init(rawValue:)) }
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
    /// Every known key as read (prefs.rs `resolved`), and the file's text for `dict`.
    private var resolved: [String: Any] = [:]
    private var text = "{}"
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
        if resolve(), !dict.isEmpty { write() }
    }

    /// A store on prefs.json text that is never saved (tests).
    init(text: String) {
        file = nil
        if !load(text) { _ = resolve() }
    }

    /// Takes the file's contents; false when unreadable.
    @discardableResult private func load(_ text: String) -> Bool {
        guard let r = RustCore.call("prefsLoad", ["text": text]), let m = r["map"] as? [String: Any],
              let res = r["resolved"] as? [String: Any] else { return false }
        lock.lock(); dict = m; resolved = res; self.text = text; changeCount += 1; lock.unlock()
        Feeds.push(m)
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

    /// These keys as saved (the ones never set are missing).
    func saved(_ keys: [String]) -> [String: Any] { lock.lock(); defer { lock.unlock() }; return dict.filter { keys.contains($0.key) } }

    /// Saves a key (nil removes it). What the app reads already is not written again.
    func set(_ v: Any?, forKey k: String) {
        lock.lock()
        let same = v.map { (resolved[k] as? NSObject)?.isEqual($0) == true } ?? (dict[k] == nil)
        if !same { dict[k] = v; changeCount += 1 }
        let now = dict
        lock.unlock()
        if same { return }
        if Feeds.keys.contains(k) { Feeds.push(now) }
        if resolve() { write() }
    }

    /// Takes a prefs.json text the core made (an edit's answer, AI control, a reset) and saves it; `only`: these keys of
    /// it. The Store shows it (`Store.takePrefs`).
    func take(_ t: String, only: [String]? = nil) {
        lock.lock(); let was = dict, old = text; lock.unlock()
        guard t != old else { return }
        guard load(t) else { return }
        if let only {
            lock.lock()
            let new = dict
            dict = was
            for k in only { dict[k] = new[k] }
            let now = dict
            lock.unlock()
            _ = resolve()
            Feeds.push(now)
        }
        write()
    }

    /// Re-reads prefs.json (after a sync brought in another device's changes).
    func reload() {
        guard let f = file, let d = UserFile.read(f) else { return }
        load(String(decoding: d, as: UTF8.self))
    }

    /// prefs.json's text for what is saved now.
    func fileText() -> String { lock.lock(); defer { lock.unlock() }; return text }

    /// The core's reading and text of what is saved now; false when it can't be written (a NaN or infinity, which
    /// JSONSerialization would raise on): nothing is saved then.
    private func resolve() -> Bool {
        lock.lock(); let snapshot = dict; lock.unlock()
        guard JSONSerialization.isValidJSONObject(snapshot), let r = RustCore.call("prefsSave", ["map": snapshot]), let t = r["text"] as? String,
              let res = r["resolved"] as? [String: Any] else { return false }
        lock.lock(); text = t; resolved = res; lock.unlock()
        return true
    }

    private func write() {
        guard let f = file else { return }
        try? FileManager.default.createDirectory(at: f.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(fileText().utf8), to: f)
    }
}

/// Horizontal inset of watchlist rows.
let watchInset: CGFloat = 10
