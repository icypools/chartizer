import SwiftUI

// Chart themes: one palette for everything drawn in a chart (background, axes, candles, volume, moving averages,
// every indicator's lines and fills, compare lines, drawings, volume profiles).
//
// The palettes, what a theme does to a color and the previews are the core's (theme.rs, theme_preview.rs).

struct ChartTheme: Identifiable, Sendable, Codable, Equatable {
    var id: String
    var name: String
    var dark: Bool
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
    // The extended-hours price line's color is the core's (themes.json `extended`): the
    // session takes it by theme id when it mirrors this theme.

    var bg: Color { Color(hex: background) }
    var textColor: Color { Color(hex: text) }

    /// The built-in themes come from the Rust core (core/golden/themes.json).
    static let paper = builtIn[0], paperDark = builtIn[1]

    /// Built-in themes and the user's own (CustomThemes), light and dark variants.
    static var all: [ChartTheme] { builtIn + CustomThemes.shared.families.flatMap { [$0.light, $0.dark] } }
    static let builtIn: [ChartTheme] = {
        guard let t = RustCore.call("themeBuiltins", [:])?["text"] as? String,
              let r = try? JSONDecoder().decode([String: [ChartTheme]].self, from: Data(t.utf8)), let l = r["themes"] else {
            fatalError("The Rust core has no built-in themes")
        }
        return l
    }()
    static func named(_ id: String) -> ChartTheme? {
        all.first { $0.id == id.lowercased() || $0.name.lowercased() == id.lowercased() }
    }
}

// MARK: - Custom themes

/// A theme the user made: a light and a dark variant, started from a built-in or another custom theme.
struct CustomTheme: Decodable, Identifiable {
    let id: String
    let name: String
    let light: ChartTheme
    let dark: ChartTheme

    /// The theme list's and editor's words and the editor's color groups (`[{group, keys: [{key, title}], swatches}]`): the core's.
    static let ui: (words: [String: String], groups: [[String: Any]]) = {
        let r = RustCore.call("themeUi", [:]) ?? [:]
        return (r["words"] as? [String: String] ?? [:], r["groups"] as? [[String: Any]] ?? [])
    }()
    static func word(_ k: String, name: String = "") -> String {
        (ui.words[k] ?? "").replacingOccurrences(of: "{name}", with: name)
    }
}

/// The user's custom themes, in themes.json beside the watchlists (syncs like them; Reset to defaults keeps them). The
/// core has them (`themesLoad`) and every edit is its own (theme.rs CustomThemes); this keeps the file and what the views read.
@Observable final class CustomThemes: @unchecked Sendable {
    static let shared = CustomThemes()
    static var url: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("themes.json") }

    private(set) var families: [CustomTheme] = []
    /// Each theme's editor view: {id, name, light: {monospaced, colors}, dark}.
    private var views: [[String: Any]] = []
    /// themes.json's text.
    private(set) var text = "[]"

    private init() { load(Self.file()) }

    private static func file() -> String { UserFile.read(url).map { String(decoding: $0, as: UTF8.self) } ?? "[]" }
    private func load(_ t: String) { take(RustCore.call("themesLoad", ["file": t]) ?? [:]) }
    private func take(_ r: [String: Any]) {
        guard let t = r["file"] as? String, let l = try? JSONDecoder().decode([CustomTheme].self, from: Data(t.utf8)) else { return }
        text = t; families = l; views = r["themes"] as? [[String: Any]] ?? []
    }
    private func changed() {
        ThemeState.shared.revision += 1
        try? FileManager.default.createDirectory(at: Self.url.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(text.utf8), to: Self.url)
    }

    /// themes.json as another device wrote it.
    func reload() { let before = text; load(Self.file()); if text != before { ThemeState.shared.revision += 1 } }
    /// themes.json's text as AI control or an undo leaves it.
    func set(_ t: String) { load(t); changed() }

    func theme(_ id: String) -> CustomTheme? { families.first { $0.id == id } }
    /// A variant's colors by key and whether its numbers are monospaced.
    func variant(_ id: String, dark: Bool) -> [String: Any] {
        views.first { $0["id"] as? String == id }?[dark ? "dark" : "light"] as? [String: Any] ?? [:]
    }

    /// One of the core's edits (`themeCreate`, `themeSetColor`…): the theme's id and the picks that go with it
    /// (Store.editTheme applies them), or the sentence that says why not.
    func edit(_ fn: String, _ args: [String: Any]) throws -> (id: String?, prefs: [String: Any]) {
        let r = RustCore.answer(fn, args)
        if let e = r["error"] as? String { throw ThemeImportError(errorDescription: e) }
        take(r); changed()
        return ((r["theme"] as? [String: Any])?["id"] as? String, r["prefs"] as? [String: Any] ?? [:])
    }

    /// One theme as the exported file.
    func export(_ id: String) -> Data { Data((RustCore.call("themeExport", ["id": id])?["text"] as? String ?? "").utf8) }
}

struct ThemeImportError: LocalizedError { var errorDescription: String? }

/// The current chart theme, shared by every chart.
@Observable final class ThemeState: @unchecked Sendable {
    static let shared = ThemeState()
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
            guard let ops = RustCore.call("themePreview", ["id": theme.id, "w": size.width, "h": size.height])?["ops"] as? String else { return }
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
    @StateVar private var deleting: (id: String, name: String)?
    @StateVar private var exporting: (name: String, file: SettingsDocument)?
    /// Whether the last export was saved.
    @StateVar private var exported: Bool?

    var body: some View {
        if let e = editing {
            ThemeEditor(id: e) { editing = $0 } done: { editing = nil }.id(e)
        } else {
            grid
        }
    }

    /// The families, which one is in use, and the line under the appearance: the core's.
    private var picker: [String: Any] {
        _ = CustomThemes.shared.text
        return RustCore.call("themePicker", ["light": store.lightTheme, "dark": store.darkTheme, "showing": store.chartTheme, "appearance": store.appearance.rawValue]) ?? [:]
    }

    private var grid: some View {
        let picker = self.picker
        let families = picker.list("families")
        return VStack(alignment: .leading, spacing: 8) {
            Picker(W("appearance"), selection: Binding(get: { store.appearance }, set: { store.appearance = $0 })) {
                ForEach(picker["appearances"] as? [[String]] ?? [], id: \.first) { Text($0[1]).tag(AppearanceMode(rawValue: $0[0]) ?? .system) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize(horizontal: false, vertical: true)
            Text(picker["note"] as? String ?? "")
                .font(.caption).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: columns), spacing: 8) {
                ForEach(families, id: \.themeID) { f in
                    // Picked: both variants are this family's (light and dark from different families: each half).
                    let lightPicked = f["lightPicked"] as? Bool == true, darkPicked = f["darkPicked"] as? Bool == true
                    let picked = lightPicked && darkPicked
                    let id = f.text("id"), name = f.text("name"), custom = f["custom"] as? Bool == true
                    let pick = { store.takeThemes(["lightTheme": f.text("light"), "darkTheme": f.text("dark")]) }
                    Button(action: pick) { 
                        VStack(alignment: .leading, spacing: 3) {
                            // Split tile: the light variant on the left, the dark one on the right.
                            HStack(spacing: 0) {
                                ThemePreview(theme: ChartTheme.named(f.text("light")) ?? .paper)
                                    .overlay(RoundedRectangle(cornerRadius: 0).strokeBorder(lightPicked && !picked ? Color.accentColor : .clear, lineWidth: 2))
                                ThemePreview(theme: ChartTheme.named(f.text("dark")) ?? .paperDark)
                                    .overlay(RoundedRectangle(cornerRadius: 0).strokeBorder(darkPicked && !picked ? Color.accentColor : .clear, lineWidth: 2))
                            }
                            .frame(height: 56)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                            .overlay(RoundedRectangle(cornerRadius: 6)
                                .strokeBorder(picked ? Color.accentColor : Color.secondary.opacity(0.25), lineWidth: picked ? 2 : 1))
                            Text(name).font(.caption).lineLimit(2, reservesSpace: false).multilineTextAlignment(.leading)
                                .minimumScaleFactor(0.85).fixedSize(horizontal: false, vertical: true)
                                .foregroundStyle(picked ? Color.accentColor : Color.primary)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .overlay(alignment: .topTrailing) {
                        // Custom themes: a pencil opens the editor.
                        if custom {
                            Button { pick(); editing = id } label: {
                                Image(systemName: "pencil.circle.fill").font(.system(size: 16)).symbolRenderingMode(.palette)
                                    .foregroundStyle(.white, Color.accentColor)
                            }
                            .buttonStyle(.plain).padding(3).help(CustomTheme.word("editHelp", name: name))
                        }
                    }
                    .contextMenu {
                        CoreMenuItems(items: f.list("menu")) { item in
                            switch item {
                            case "edit": pick(); editing = id
                            case "duplicate": editing = try? store.editTheme("themeDuplicate", ["id": id])
                            case "export": exporting = (name, SettingsDocument(data: CustomThemes.shared.export(id)))
                            case "delete": deleting = (id, name)
                            default: create(CustomTheme.word("copyName", name: name), from: id)
                            }
                        }
                    }
                    .accessibilityLabel(f.text("tile"))
                    .accessibilityAddTraits(picked ? .isSelected : [])
                }
                // New theme: a copy of the current one, opened in the editor.
                Button { create(CustomTheme.word("defaultName"), from: families.first { $0["current"] as? Bool == true }?.text("id") ?? "") } label: {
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
            if let exported {
                Text(CustomTheme.word(exported ? "exported" : "saveFailed")).font(.caption).foregroundStyle(exported ? AnyShapeStyle(.secondary) : AnyShapeStyle(.red))
            }
        }
        // (A view of its own: one takes a file importer or an exporter, not both.)
        .background(Color.clear.fileExporter(isPresented: Binding(get: { exporting != nil }, set: { if !$0 { exporting = nil } }), document: exporting?.file,
                                             contentType: .json, defaultFilename: exporting?.name) { r in
            if case .success = r { exported = true } else { exported = false }
        })
        .confirmationDialog(CustomTheme.word("deleteTitle", name: deleting?.name ?? ""), isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
                            titleVisibility: .visible, presenting: deleting) { t in
            Button(CustomTheme.word("deleteButton"), role: .destructive) { _ = try? store.editTheme("themeDelete", ["id": t.id]) }
        } message: { _ in Text(CustomTheme.word("deleteBody")) }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json]) { r in
            guard case .success(let u) = r else { return }
            let ok = u.startAccessingSecurityScopedResource(); defer { if ok { u.stopAccessingSecurityScopedResource() } }
            do {
                editing = try store.editTheme("themeImport", ["text": String(decoding: try Data(contentsOf: u), as: UTF8.self)])
                importError = nil
            } catch { importError = error.localizedDescription }
        }
    }

    /// A new theme, picked at once and opened in the editor.
    private func create(_ name: String, from base: String) { editing = try? store.editTheme("themeCreate", ["name": name, "from": base]) }
}

private extension [String: Any] { var themeID: String { text("id") } }
