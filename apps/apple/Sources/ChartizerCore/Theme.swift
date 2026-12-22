import SwiftUI

// Chart themes: one palette for everything drawn in a chart (background, axes, candles, volume, moving averages,
// every indicator's lines and fills, compare lines, drawings, volume profiles).
//
// The palettes, what a theme does to a color and the previews are the core's (theme.rs, theme_preview.rs).

struct ChartTheme: Identifiable, Sendable, Codable, Equatable {
    var id: String
    var name: String
    var dark: Bool
    /// The family's id: every family has a light and a dark variant (ThemeFamily).
    var family: String { dark ? (id.hasSuffix("-dark") ? String(id.dropLast(5)) : id) : (id.hasSuffix("-light") ? String(id.dropLast(6)) : id) }
    var monospaced = false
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
    // Series colors, in the core's palette order, and the 8 moving averages
    var series: [String]
    var movingAverages: [String]
    // Volume profile
    var profileUp: String, profileDown: String, profileOutline: String, poc: String, valueArea: String
    // The extended-hours price line's color is the core's (themes.json `extended`, BuiltInThemes.extended): the
    // session takes it by theme id when it mirrors this theme.

    var bg: Color { Color(hex: background) }
    var textColor: Color { Color(hex: text) }

    /// The built-in themes come from the Rust core (core/golden/themes.json).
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
    /// The built-in family it was made from, for "Reset Colors…" (kept as other platforms write it).
    var base: String?
    var family: ThemeFamily { ThemeFamily(id: id, name: name, light: light, dark: dark) }

    /// Variant ids follow the family id (<id>-light, <id>-dark) so ChartTheme.family finds the family.
    mutating func normalize() {
        guard let e = RustCore.encoded(self), let t = RustCore.call("themeNormalize", ["theme": e])?["theme"] as? String,
              let n = try? JSONDecoder().decode(CustomTheme.self, from: Data(t.utf8)) else { return }
        self = n
    }

    /// The theme list's and editor's words and the editor's color groups (`[{group, keys: [{key, title}]}]`): the core's.
    static let ui: (words: [String: String], groups: [[String: Any]]) = {
        let r = RustCore.call("themeUi", [:]) ?? [:]
        return (r["words"] as? [String: String] ?? [:], r["groups"] as? [[String: Any]] ?? [])
    }()
    static func word(_ k: String, name: String = "") -> String {
        (ui.words[k] ?? "").replacingOccurrences(of: "{name}", with: name)
    }

    /// "Reset Colors…": both variants back to the family the theme was made from (`base`, Paper when unknown).
    func resetColors() -> CustomTheme {
        guard let e = RustCore.encoded(self), let t = RustCore.call("themeReset", ["theme": e])?["theme"] as? String,
              let n = try? JSONDecoder().decode(CustomTheme.self, from: Data(t.utf8)) else { return self }
        return n
    }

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

    private init() { families = Self.load(); share() }

    /// The core has them too: AI control and the charts' sessions read them there.
    private func share() { _ = RustCore.call("themesLoad", ["text": Self.text(families) ?? "[]"]) }

    static func load() -> [CustomTheme] {
        guard let d = UserFile.read(url) else { return [] }
        return (try? JSONDecoder().decode([CustomTheme].self, from: d)) ?? []
    }
    func reload() { let f = Self.load(); if f != families { families = f; share(); ThemeState.shared.revision += 1 } }
    func set(_ f: [CustomTheme]) {
        families = f
        share()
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

    /// One edit of the list by the core's rules (theme.rs CustomThemes): the theme it made, if any.
    private func edit(_ op: String, _ args: [String: Any]) throws -> CustomTheme? {
        var a = args
        a["op"] = op; a["file"] = Self.text(families) ?? "[]"
        let r = RustCore.call("themeEdit", a)
        if let p = r?["problem"] as? String { throw ThemeImportError(errorDescription: p) }
        guard let t = r?["file"] as? String, let list = try? JSONDecoder().decode([CustomTheme].self, from: Data(t.utf8)) else { return nil }
        set(list)
        return (r?["id"] as? String).flatMap { id in list.first { $0.id == id } }
    }

    /// A new theme copying a family's two variants (Paper's when unknown).
    @discardableResult func create(name: String, from base: String) -> CustomTheme? { try? edit("create", ["name": name, "from": base]) }
    func duplicate(_ id: String) -> CustomTheme? { try? edit("duplicate", ["id": id]) }

    func update(_ t: CustomTheme) {
        var t = t; t.normalize()
        guard let i = families.firstIndex(where: { $0.id == t.id }) else { return }
        var f = families; f[i] = t; set(f)
    }

    func delete(_ id: String) { _ = try? edit("delete", ["id": id]) }

    // Export / import: one theme as JSON ({"name", "light": {colors}, "dark": {colors}, "chartizerTheme": 1}).
    func export(_ t: CustomTheme) -> Data { Self.export(t) }

    static func export(_ t: CustomTheme) -> Data {
        guard let e = RustCore.encoded(t), let s = RustCore.call("themeExport", ["theme": e])?["text"] as? String else { return Data() }
        return Data(s.utf8)
    }

    /// Reads an exported theme; missing colors come from Paper. Returns the new theme.
    func importTheme(_ data: Data) throws -> CustomTheme? { try edit("import", ["text": String(decoding: data, as: UTF8.self)]) }
}

struct ThemeImportError: LocalizedError { var errorDescription: String? }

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
    /// The core's label (settings_ui.rs): Match System, Always Light, Always Dark.
    var title: String {
        let rows = ((CoreSettings.ui["pages"] as? [String: Any])?["appearance"] as? [String: Any])?["rows"] as? [[String: Any]]
        return (rows?.first?["choices"] as? [[String]])?.first { $0.first == rawValue }?.last ?? rawValue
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

/// A theme's small sample chart, the core's drawing (theme_preview.rs).
struct ThemePreview: View {
    let theme: ChartTheme
    var body: some View {
        Canvas { ctx, size in
            guard let t = RustCore.encoded(theme), let ops = RustCore.call("themePreview", ["theme": t, "w": size.width, "h": size.height])?["ops"] as? String else { return }
            DrawListPainter.paint(ctx, ops: ops)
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
            Picker(W("appearance"), selection: Binding(get: { store.appearance }, set: { store.appearance = $0 })) {
                ForEach(AppearanceMode.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize(horizontal: false, vertical: true)
            Text(CustomTheme.word(store.appearance == .system ? "system" : store.appearance == .dark ? "alwaysDark" : "alwaysLight"))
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
                            .buttonStyle(.plain).padding(3).help(CustomTheme.word("editHelp", name: f.name))
                        }
                    }
                    .contextMenu {
                        if f.isCustom {
                            Button(CustomTheme.word("editItem")) { store.pickFamily(f.id); editing = f.id }
                            Button(CustomTheme.word("duplicate")) { editing = store.duplicateCustomTheme(f.id) }
                            Button(CustomTheme.word("deleteButton"), role: .destructive) { store.deleteCustomTheme(f.id) }
                        } else {
                            Button(CustomTheme.word("customizeCopy")) { editing = store.createCustomTheme(name: CustomTheme.word("copyName", name: f.name), from: f.id) }
                        }
                    }
                    .accessibilityLabel(CustomTheme.word("tile", name: f.name))
                    .accessibilityAddTraits(picked ? .isSelected : [])
                }
                // New theme: a copy of the current one, opened in the editor.
                Button { editing = store.createCustomTheme() } label: {
                    VStack(alignment: .leading, spacing: 3) {
                        RoundedRectangle(cornerRadius: 6).strokeBorder(Color.secondary.opacity(0.4), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                            .frame(height: 56)
                            .overlay(Image(systemName: "plus").font(.title3).foregroundStyle(.secondary))
                        Text(CustomTheme.word("newTheme")).font(.caption).foregroundStyle(.secondary)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(CustomTheme.word("newHelp"))
            }
            HStack {
                Button(CustomTheme.word("resetToTheme")) { store.edit(["cmd": "resetColors"]) }
                    .help(CustomTheme.word("resetToThemeHelp"))
                Spacer()
                Button(CustomTheme.word("import")) { importing = true }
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
                if let t { store.pickFamily(t.id) }
            } catch { importError = error.localizedDescription }
        }
    }
}

