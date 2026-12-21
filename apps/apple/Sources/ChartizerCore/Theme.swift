import SwiftUI

// Chart themes: one palette for everything drawn in a chart (background, axes, candles, volume, moving averages,
// every indicator's lines and fills, compare lines, drawings, volume profiles).
//
// Indicator and default colors are written in Paper's palette (`Palette`). A theme maps each Paper color to its
// own, so a color the user picked themselves (any color not in Paper's palette) is theirs and stays as it is under
// every theme. "Reset Colors to Theme" puts the defaults back.

/// Paper's colors, the keys every theme maps. Indicator code uses these, never literal colors.
enum Palette {
    static let blue = "#2962FF", orange = "#FF6D00", purple = "#7E57C2", teal = "#00897B", sky = "#2196F3"
    static let magenta = "#9C27B0", darkRed = "#B71C1C", green = "#43A047", coral = "#FF5252", pink = "#EC407A"
    static let violet = "#7B1FA2", cyan = "#0091EA", rose = "#C51162", aqua = "#00BFA5", brown = "#6D4C41"
    /// Up / down for bars, signals and trend lines.
    static let up = "#089981", down = "#F23645"
    /// Up / down for histograms (volume, MACD) and their faded variants.
    static let histUp = "#26A69A", histDown = "#EF5350", histUpSoft = "#B2DFDB", histDownSoft = "#FFCDD2"
    static let gray = "#787B86"

    static let series = [blue, orange, purple, teal, sky, magenta, darkRed, green, coral, pink, violet, cyan, rose, aqua, brown]
    /// Default moving average colors (EMA 20/50/100/200, SMA 20/50/100/200).
    static let movingAverages = ["#7FE85A", "#EE8E3C", "#80EFF2", "#8E8E8E", "#3A8A26", "#DD3333", "#14147F", "#111111"]
}

struct ChartTheme: Identifiable, Sendable, Codable, Equatable {
    var id: String
    var name: String
    var dark: Bool
    /// The family's id: every family has a light and a dark variant (ThemeFamily).
    var family: String { dark ? (id.hasSuffix("-dark") ? String(id.dropLast(5)) : id) : (id.hasSuffix("-light") ? String(id.dropLast(6)) : id) }
    var monospaced = false
    /// Extended-hours shading: a quiet warm gray, lighter on dark themes.
    var sessionTint: String { dark ? "#C9BBA8" : "#8A7A66" }

    // Chrome
    var background: String, text: String, axis: String, separator: String, guide: String, tag: String, hover: String
    // Price
    var upBody: String, downBody: String, upBorder: String, downBorder: String, upWick: String, downWick: String
    var line: String
    var up: String, down: String
    // Volume (and other histograms)
    var volUp: String, volDown: String, volOpacity: Double
    var histUpSoft: String, histDownSoft: String
    // Change text in legends (+1.2% / −0.8%)
    var changeUp: String, changeDown: String
    // Series colors, in Palette.series order, and the 8 moving averages
    var series: [String]
    var movingAverages: [String]
    // Volume profile
    var profileUp: String, profileDown: String, profileOutline: String, poc: String, valueArea: String
    // The extended-hours price line's color is the core's (themes.json `extended`, BuiltInThemes.extended): the
    // session takes it by theme id when it mirrors this theme.

    /// This theme's color for a Paper color; any other color (the user's own) passes through.
    func resolve(_ hex: String) -> String {
        if id == "paper" { return hex }
        let h = hex.uppercased()
        if let m = map[h] { return m }
        return hex
    }
    func color(_ hex: String) -> Color { Color(hex: resolve(hex)) }

    private var map: [String: String] {
        var m: [String: String] = [:]
        for (k, v) in zip(Palette.series, series.cycled(Palette.series.count)) { m[k] = v }
        for (k, v) in zip(Palette.movingAverages, movingAverages.cycled(8)) { m[k] = v }
        m[Palette.up] = up; m[Palette.down] = down
        m[Palette.histUp] = volUp; m[Palette.histDown] = volDown
        m[Palette.histUpSoft] = histUpSoft; m[Palette.histDownSoft] = histDownSoft
        m[Palette.gray] = guide
        return m
    }

    /// The candle colors to draw with: a style field still at its shipped default takes the theme's color.
    func apply(_ s: ChartStyle) -> ChartStyle {
        let d = ChartStyle()
        var o = s
        func pick(_ kp: WritableKeyPath<ChartStyle, String>, _ v: String) { if s[keyPath: kp].uppercased() == d[keyPath: kp].uppercased() { o[keyPath: kp] = v } }
        pick(\.upBody, upBody); pick(\.downBody, downBody); pick(\.upBorder, upBorder); pick(\.downBorder, downBorder)
        pick(\.upWick, upWick); pick(\.downWick, downWick); pick(\.lineColor, line)
        pick(\.upColor, up); pick(\.downColor, down)
        return o
    }

    var bg: Color { Color(hex: background) }
    var textColor: Color { Color(hex: text) }

    /// The built-in themes come from the Rust core (core/golden/themes.json, exported from the Swift definitions).
    static let paper = builtIn[0], paperDark = builtIn[1]

    /// Built-in themes and the user's own (CustomThemes), light and dark variants.
    static var all: [ChartTheme] { builtIn + CustomThemes.shared.families.flatMap { [$0.light, $0.dark] } }
    static let builtIn: [ChartTheme] = BuiltInThemes.data.themes
    /// Families, each with a light and a dark variant, in the order the picker shows them.
    static var families: [ThemeFamily] { builtInFamilies + CustomThemes.shared.families.map(\.family) }
    static let builtInFamilies: [ThemeFamily] = BuiltInThemes.data.families
    static func family(_ id: String) -> ThemeFamily? {
        let k = id.lowercased()
        return families.first { $0.id == k || $0.name.lowercased() == k } ?? named(id).flatMap { t in families.first { $0.id == t.family } }
    }
    static func named(_ id: String) -> ChartTheme? {
        all.first { $0.id == id.lowercased() || $0.name.lowercased() == id.lowercased() }
    }
}

/// The Rust core's built-in themes, decoded once.
enum BuiltInThemes {
    struct Family: Decodable { let id: String, name: String, light: String, dark: String }
    struct Reply: Decodable { let themes: [ChartTheme], families: [Family] }
    struct Extended: Decodable { let id: String, extended: String? }
    struct ExtendedReply: Decodable { let themes: [Extended] }

    /// Each built-in theme's extended-hours price line color, by id (the core draws with it; GoldenExportTests
    /// writes it back into themes.json).
    static let extended: [String: String] = {
        guard let t = RustCore.call("themeBuiltins", [:])?["text"] as? String,
              let r = try? JSONDecoder().decode(ExtendedReply.self, from: Data(t.utf8)) else { return [:] }
        return Dictionary(r.themes.compactMap { e in e.extended.map { (e.id, $0) } }, uniquingKeysWith: { a, _ in a })
    }()

    static let data: (themes: [ChartTheme], families: [ThemeFamily]) = {
        guard let t = RustCore.call("themeBuiltins", [:])?["text"] as? String,
              let r = try? JSONDecoder().decode(Reply.self, from: Data(t.utf8)) else {
            fatalError("The Rust core has no built-in themes")
        }
        let byID = Dictionary(r.themes.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        var families: [ThemeFamily] = []
        for f in r.families {
            guard let l = byID[f.light], let k = byID[f.dark] else { continue }
            families.append(ThemeFamily(id: f.id, name: f.name, light: l, dark: k))
        }
        return (r.themes, families)
    }()
}

/// A theme in its light and dark variants.
struct ThemeFamily: Identifiable, Sendable {
    let id: String
    let name: String
    let light: ChartTheme
    let dark: ChartTheme
    var isCustom: Bool { id.hasPrefix(CustomThemes.prefix) }
}

// MARK: - Custom themes

/// A theme the user made: a light and a dark variant, started from a built-in or another custom theme.
struct CustomTheme: Codable, Identifiable, Equatable, Sendable {
    var id: String
    var name: String
    var light: ChartTheme
    var dark: ChartTheme
    var family: ThemeFamily { ThemeFamily(id: id, name: name, light: light, dark: dark) }

    /// Variant ids follow the family id (<id>-light, <id>-dark) so ChartTheme.family finds the family.
    mutating func normalize() {
        guard let e = RustCore.encoded(self), let t = RustCore.call("themeNormalize", ["theme": e])?["theme"] as? String,
              let n = try? JSONDecoder().decode(CustomTheme.self, from: Data(t.utf8)) else { return }
        self = n
    }

    /// Editable colors, by key (also the MCP and export keys).
    static let colorKeys: [(key: String, title: String, group: String, path: WritableKeyPath<ChartTheme, String>)] = [
        ("background", "Background", "Chart", \.background), ("text", "Text", "Chart", \.text),
        ("axis", "Grid lines", "Chart", \.axis), ("separator", "Pane dividers", "Chart", \.separator),
        ("guide", "Crosshair and guides", "Chart", \.guide), ("tag", "Price tags", "Chart", \.tag), ("hover", "Hover", "Chart", \.hover),
        ("upBody", "Up candle body", "Candles", \.upBody), ("downBody", "Down candle body", "Candles", \.downBody),
        ("upBorder", "Up candle border", "Candles", \.upBorder), ("downBorder", "Down candle border", "Candles", \.downBorder),
        ("upWick", "Up wick", "Candles", \.upWick), ("downWick", "Down wick", "Candles", \.downWick),
        ("line", "Line chart", "Candles", \.line), ("up", "Up (signals, bars)", "Candles", \.up), ("down", "Down (signals, bars)", "Candles", \.down),
        ("volUp", "Volume up", "Volume", \.volUp), ("volDown", "Volume down", "Volume", \.volDown),
        ("histUpSoft", "Histogram up, faded", "Volume", \.histUpSoft), ("histDownSoft", "Histogram down, faded", "Volume", \.histDownSoft),
        ("changeUp", "Change up (legend)", "Volume", \.changeUp), ("changeDown", "Change down (legend)", "Volume", \.changeDown),
        ("profileUp", "Profile up", "Volume profile", \.profileUp), ("profileDown", "Profile down", "Volume profile", \.profileDown),
        ("profileOutline", "Profile outline", "Volume profile", \.profileOutline), ("poc", "Point of Control", "Volume profile", \.poc),
        ("valueArea", "Value area", "Volume profile", \.valueArea),
    ]

    /// Sets colors by key ("background", "ma1"…"ma8", "series1"…"series15"); returns the keys it didn't know.
    /// The Rust core applies them in this dictionary's order (the order decides between "ma3" and "MA3").
    static func apply(_ colors: [String: String], to t: inout ChartTheme) -> [String] {
        let pairs = colors.map { [$0.key, $0.value] }
        guard let e = RustCore.encoded(t), let r = RustCore.call("themeApply", ["theme": e, "colors": pairs]),
              let text = r["theme"] as? String, let n = try? JSONDecoder().decode(ChartTheme.self, from: Data(text.utf8)) else {
            return Array(colors.keys)
        }
        t = n
        return r["unknown"] as? [String] ?? []
    }

    static func colors(of t: ChartTheme) -> [String: String] {
        guard let e = RustCore.encoded(t) else { return [:] }
        return RustCore.call("themeColors", ["theme": e])?["colors"] as? [String: String] ?? [:]
    }
}

/// The user's custom themes, in themes.json beside the watchlists (syncs like them; Reset to defaults keeps them).
@Observable final class CustomThemes: @unchecked Sendable {
    nonisolated(unsafe) static let shared = CustomThemes()
    static let prefix = "custom-"
    static var url: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("themes.json") }

    private(set) var families: [CustomTheme] = []

    private init() { families = Self.load() }

    static func load() -> [CustomTheme] {
        guard let d = UserFile.read(url) else { return [] }
        return (try? JSONDecoder().decode([CustomTheme].self, from: d)) ?? []
    }
    func reload() { let f = Self.load(); if f != families { families = f; ThemeState.shared.revision += 1 } }
    func set(_ f: [CustomTheme]) {
        families = f
        ThemeState.shared.revision += 1
        guard let t = Self.text(f) else { return }
        try? FileManager.default.createDirectory(at: Self.url.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(t.utf8), to: Self.url)
    }

    /// themes.json's text (the Rust core writes it as Swift's encoder did).
    static func text(_ f: [CustomTheme]) -> String? {
        RustCore.encoded(f).flatMap { RustCore.call("themesText", ["list": $0])?["text"] as? String }
    }

    func theme(_ id: String) -> CustomTheme? {
        let k = id.lowercased()
        return families.first { $0.id == k || $0.name.lowercased() == k || $0.light.id == k || $0.dark.id == k }
    }

    /// A unique name: "My Theme", "My theme 2"…
    func uniqueName(_ base: String) -> String { Self.uniqueName(base, among: families) }

    static func uniqueName(_ base: String, among families: [CustomTheme]) -> String {
        RustCore.call("themeUniqueName", ["names": families.map(\.name), "base": base])?["r"] as? String ?? base
    }

    /// A new theme copying a family's two variants.
    @discardableResult func create(name: String, from base: ThemeFamily) -> CustomTheme {
        var t = CustomTheme(id: Self.prefix + UUID().uuidString.prefix(8).lowercased(), name: uniqueName(name), light: base.light, dark: base.dark)
        t.light.monospaced = base.light.monospaced; t.dark.monospaced = base.dark.monospaced
        t.normalize()
        set(families + [t])
        return t
    }

    func update(_ t: CustomTheme) {
        var t = t; t.normalize()
        guard let i = families.firstIndex(where: { $0.id == t.id }) else { return }
        var f = families; f[i] = t; set(f)
    }

    func delete(_ id: String) { set(families.filter { $0.id != id }) }

    // Export / import: one theme as JSON ({"name", "light": {colors}, "dark": {colors}, "chartizerTheme": 1}).
    func export(_ t: CustomTheme) -> Data { Self.export(t) }

    static func export(_ t: CustomTheme) -> Data {
        guard let e = RustCore.encoded(t), let s = RustCore.call("themeExport", ["theme": e])?["text"] as? String else { return Data() }
        return Data(s.utf8)
    }

    /// Reads an exported theme; missing colors come from Paper. Returns the new theme.
    func importTheme(_ data: Data) throws -> CustomTheme {
        guard let o = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              let light = o["light"] as? [String: String], let dark = o["dark"] as? [String: String] else {
            throw ThemeImportError()
        }
        var t = create(name: (o["name"] as? String) ?? "Imported theme", from: ChartTheme.builtInFamilies[0])
        _ = CustomTheme.apply(light, to: &t.light)
        _ = CustomTheme.apply(dark, to: &t.dark)
        if let m = o["monospaced"] as? Bool { t.light.monospaced = m; t.dark.monospaced = m }
        update(t)
        return t
    }
}

struct ThemeImportError: LocalizedError {
    var errorDescription: String? { "That file isn't a Chartizer theme (it needs \"light\" and \"dark\" color sets)." }
}

private extension Array {
    func cycled(_ n: Int) -> [Element] { isEmpty ? [] : (0..<n).map { self[$0 % count] } }
}

/// The current chart theme, shared by every chart.
@Observable final class ThemeState: @unchecked Sendable {
    nonisolated(unsafe) static let shared = ThemeState()
    var id: String = Defaults.chartTheme
    /// Bumped when a custom theme's colors change, so charts redraw although the theme id stays the same.
    var revision = 0
    var current: ChartTheme { _ = revision; return ChartTheme.named(id) ?? .paper }
    /// The system is in dark mode (read by SystemAppearance).
    var systemDark = SystemAppearance.isDark
    /// Match system is on: the app's windows follow the system rather than being forced light or dark.
    var followsSystem = Defaults.appearance == .system
}

/// Light / dark: follow the system, or keep one.
enum AppearanceMode: String, Codable, CaseIterable, Identifiable {
    case system, light, dark
    var id: String { rawValue }
    var title: String {
        switch self {
        case .system: "Match system"
        case .light: "Always light"
        case .dark: "Always dark"
        }
    }
}

/// The system's light / dark mode, and its changes (also those of "Auto", at sunset and sunrise).
enum SystemAppearance {
    static var isDark: Bool {
        // Debug hook for tests: a file holding "dark" or "light" stands in for the system setting.
        if let p = ProcessInfo.processInfo.environment["CHARTIZER_FAKE_APPEARANCE"] {
            return (try? String(contentsOfFile: p, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines) == "dark"
        }
        #if os(macOS)
        // The global preference, not NSApp.effectiveAppearance: the app sets its own appearance from the theme.
        CFPreferencesAppSynchronize(kCFPreferencesAnyApplication)
        return (CFPreferencesCopyAppValue("AppleInterfaceStyle" as CFString, kCFPreferencesAnyApplication) as? String) == "Dark"
        #else
        return UIScreen.main.traitCollection.userInterfaceStyle == .dark
        #endif
    }

    #if os(macOS)
    nonisolated(unsafe) private static var observers: [NSObjectProtocol] = []
    /// Calls `changed` on the main actor whenever the system switches (and when the app comes to the front).
    @MainActor static func observe(_ changed: @escaping @MainActor (Bool) -> Void) {
        guard observers.isEmpty else { return }
        let fire: @Sendable (Notification) -> Void = { _ in
            // The preference is written just before the notification; read it a moment later.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { MainActor.assumeIsolated { changed(isDark) } }
        }
        observers.append(DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name("AppleInterfaceThemeChangedNotification"), object: nil, queue: .main, using: fire))
        observers.append(NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main, using: fire))
    }
    #endif
}

#if os(iOS)
/// Reads the system's light / dark mode on the phone: the root view's color scheme while Match system leaves it unforced.
struct SystemAppearanceReader: ViewModifier {
    @Environment(\.colorScheme) private var scheme
    let store: Store
    func body(content: Content) -> some View {
        content.onChange(of: scheme, initial: true) { _, s in
            if store.appearance == .system { store.systemAppearanceChanged(s == .dark) }
        }
    }
}
#endif

// MARK: - Picker

/// A small chart in a theme's colors: candles, volume, two moving averages.
struct ThemePreview: View {
    let theme: ChartTheme
    private static let closes: [Double] = [10, 11, 10.5, 12, 13, 12.4, 14, 13.2, 12.5, 13.6, 15, 14.2, 15.6, 16.4]
    var body: some View {
        Canvas { ctx, size in
            ctx.fill(Path(CGRect(origin: .zero, size: size)), with: .color(theme.bg))
            let c = Self.closes, n = c.count
            let lo = 8.5, hi = 17.5
            func y(_ v: Double) -> CGFloat { size.height * 0.78 * CGFloat(1 - (v - lo) / (hi - lo)) + 2 }
            let w = size.width / CGFloat(n + 1)
            let st = theme.apply(ChartStyle())
            var ma1 = Path(), ma2 = Path()
            for i in 0..<n {
                let o = i > 0 ? c[i - 1] : c[0] - 0.5, cl = c[i]
                let up = cl >= o, x = w * CGFloat(i + 1)
                let top = y(max(o, cl)), bot = y(min(o, cl))
                var wick = Path(); wick.move(to: CGPoint(x: x, y: top - 3)); wick.addLine(to: CGPoint(x: x, y: bot + 3))
                ctx.stroke(wick, with: .color(Color(hex: up ? st.upWick : st.downWick)), lineWidth: 1)
                let body = CGRect(x: x - w * 0.3, y: top, width: w * 0.6, height: max(bot - top, 1))
                ctx.fill(Path(body), with: .color(Color(hex: up ? st.upBody : st.downBody)))
                ctx.stroke(Path(body), with: .color(Color(hex: up ? st.upBorder : st.downBorder)), lineWidth: 0.8)
                let vh = size.height * 0.16 * CGFloat(0.4 + Double((i * 37) % 10) / 16)
                ctx.fill(Path(CGRect(x: x - w * 0.3, y: size.height - vh, width: w * 0.6, height: vh)),
                         with: .color(Color(hex: up ? theme.volUp : theme.volDown).opacity(theme.volOpacity)))
                let m1 = CGPoint(x: x, y: y(c[max(0, i - 2)...i].reduce(0, +) / Double(min(i, 2) + 1)))
                let m2 = CGPoint(x: x, y: y(c[max(0, i - 5)...i].reduce(0, +) / Double(min(i, 5) + 1)))
                if i == 0 { ma1.move(to: m1); ma2.move(to: m2) } else { ma1.addLine(to: m1); ma2.addLine(to: m2) }
            }
            ctx.stroke(ma1, with: .color(theme.color(Palette.movingAverages[0])), lineWidth: 1.2)
            ctx.stroke(ma2, with: .color(theme.color(Palette.movingAverages[5])), lineWidth: 1.2)
        }
    }
}

/// Grid of themes with previews; the chosen one is outlined.
struct ThemePicker: View {
    @Environment(Store.self) private var store
    var columns = 2
    @StateVar private var editing: String? = ProcessInfo.processInfo.environment["CHARTIZER_THEME_EDIT"]
    @StateVar private var importing = false
    @StateVar private var importError: String?

    var body: some View {
        if let e = editing {
            ThemeEditor(id: e) { editing = nil }
        } else {
            grid
        }
    }

    private var grid: some View {
        VStack(alignment: .leading, spacing: 8) {
            Picker("Appearance", selection: Binding(get: { store.appearance }, set: { store.appearance = $0 })) {
                ForEach(AppearanceMode.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize(horizontal: false, vertical: true)
            Text(store.appearance == .system
                 ? "Each theme has a light and a dark version; the chart switches with the system's light and dark mode."
                 : "The app stays \(store.appearance == .dark ? "dark" : "light"), whatever the system's mode.")
                .font(.caption).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: columns), spacing: 8) {
                ForEach(ChartTheme.families) { f in
                    // Picked: both variants are this family's (light and dark from different families: each half).
                    let lightPicked = store.lightTheme == f.light.id, darkPicked = store.darkTheme == f.dark.id
                    let picked = lightPicked && darkPicked
                    Button { store.pickFamily(f.id) } label: {
                        VStack(alignment: .leading, spacing: 3) {
                            // Split tile: the light variant on the left, the dark one on the right.
                            HStack(spacing: 0) {
                                ThemePreview(theme: f.light)
                                    .overlay(RoundedRectangle(cornerRadius: 0).strokeBorder(lightPicked && !picked ? Color.accentColor : .clear, lineWidth: 2))
                                ThemePreview(theme: f.dark)
                                    .overlay(RoundedRectangle(cornerRadius: 0).strokeBorder(darkPicked && !picked ? Color.accentColor : .clear, lineWidth: 2))
                            }
                            .frame(height: 56)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                            .overlay(RoundedRectangle(cornerRadius: 6)
                                .strokeBorder(picked ? Color.accentColor : Color.secondary.opacity(0.25), lineWidth: picked ? 2 : 1))
                            Text(f.name).font(.caption).lineLimit(2, reservesSpace: false).multilineTextAlignment(.leading)
                                .minimumScaleFactor(0.85).fixedSize(horizontal: false, vertical: true)
                                .foregroundStyle(picked ? Color.accentColor : Color.primary)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .overlay(alignment: .topTrailing) {
                        // Custom themes: a pencil opens the editor.
                        if f.isCustom {
                            Button { store.pickFamily(f.id); editing = f.id } label: {
                                Image(systemName: "pencil.circle.fill").font(.system(size: 16)).symbolRenderingMode(.palette)
                                    .foregroundStyle(.white, Color.accentColor)
                            }
                            .buttonStyle(.plain).padding(3).help("Edit \(f.name)")
                        }
                    }
                    .contextMenu {
                        if f.isCustom {
                            Button("Edit…") { store.pickFamily(f.id); editing = f.id }
                            Button("Duplicate") { editing = store.createCustomTheme(name: f.name, from: f.id).id }
                            Button("Delete", role: .destructive) { store.deleteCustomTheme(f.id) }
                        } else {
                            Button("Customize a Copy…") { editing = store.createCustomTheme(name: f.name + " custom", from: f.id).id }
                        }
                    }
                    .accessibilityLabel("\(f.name) theme")
                    .accessibilityAddTraits(picked ? .isSelected : [])
                }
                // New theme: a copy of the current one, opened in the editor.
                Button { editing = store.createCustomTheme().id } label: {
                    VStack(alignment: .leading, spacing: 3) {
                        RoundedRectangle(cornerRadius: 6).strokeBorder(Color.secondary.opacity(0.4), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                            .frame(height: 56)
                            .overlay(Image(systemName: "plus").font(.title3).foregroundStyle(.secondary))
                        Text("New Theme").font(.caption).foregroundStyle(.secondary)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("Start a theme of your own from the current one")
            }
            HStack {
                Button("Reset Colors to Theme") { store.resetColorsToTheme() }
                    .help("Candle, moving average and indicator colors you picked go back to the theme's")
                Spacer()
                Button("Import Theme…") { importing = true }
            }
            .font(.caption)
            if let importError { Text(importError).font(.caption).foregroundStyle(.red) }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json]) { r in
            guard case .success(let u) = r else { return }
            let ok = u.startAccessingSecurityScopedResource(); defer { if ok { u.stopAccessingSecurityScopedResource() } }
            do {
                let t = try CustomThemes.shared.importTheme(try Data(contentsOf: u))
                importError = nil
                store.pickFamily(t.id)
            } catch { importError = error.localizedDescription }
        }
    }
}

/// Settings rows: appearance, and the theme for light and for dark mode.
struct AppearanceSettings: View {
    @Environment(Store.self) private var store
    var body: some View {
        Picker("Appearance", selection: Binding(get: { store.appearance }, set: { store.appearance = $0 })) {
            ForEach(AppearanceMode.allCases) { Text($0.title).tag($0) }
        }
        Picker("Light Theme", selection: Binding(get: { store.lightTheme }, set: { store.lightTheme = $0 })) {
            ForEach(ChartTheme.all.filter { !$0.dark }) { Text($0.name).tag($0.id) }
        }
        .disabled(store.appearance == .dark)
        Picker("Dark Theme", selection: Binding(get: { store.darkTheme }, set: { store.darkTheme = $0 })) {
            ForEach(ChartTheme.all.filter(\.dark)) { Text($0.name).tag($0.id) }
        }
        .disabled(store.appearance == .light)
    }
}
