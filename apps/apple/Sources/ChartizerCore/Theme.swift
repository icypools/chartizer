import SwiftUI

// Chart themes: one palette for everything drawn in a chart (background, axes, candles, volume, moving averages,
// every indicator's lines and fills, compare lines, drawings, volume profiles).
//
// The palettes, what a theme does to a color and the previews are the core's (theme.rs, theme_preview.rs).

/// The theme showing: what the app's own views take from it. The chart draws with the core's.
struct ChartTheme: Equatable {
    let id: String, dark: Bool
    let background: String, text: String, hover: String

    init(_ v: [String: Any]) { (id, dark, background, text, hover) = (v.id, v.on("dark"), v.text("background"), v.text("text"), v.text("hover")) }
    var bg: Color { Color(hex: background) }
    var textColor: Color { Color(hex: text) }
}

/// The chart theme showing now, shared by every chart: the core's pick (prefs.rs `theme`) of the person's appearance and
/// light and dark theme, for the system's own mode.
@Observable final class ThemeState: @unchecked Sendable {
    static let shared = ThemeState()
    private(set) var current: ChartTheme
    /// "system", "light" or "dark".
    private(set) var appearance: String
    /// Light or dark now: the system's under Match system.
    private(set) var showsDark: Bool
    /// Moves when a theme's colors may read otherwise although its id stays the same.
    private(set) var revision = 0
    /// The system is in dark mode (read by SystemAppearance).
    var systemDark: Bool { didSet { refresh() } }

    private init() {
        systemDark = SystemAppearance.isDark
        let r = RustCore.answer("themeNow", ["systemDark": SystemAppearance.isDark])
        (current, appearance, showsDark) = (ChartTheme(r), r.text("appearance"), r.on("showsDark"))
    }

    func refresh() {
        let r = RustCore.answer("themeNow", ["systemDark": systemDark]), t = ChartTheme(r)
        if t != current { current = t }
        if appearance != r.text("appearance") { appearance = r.text("appearance") }
        if showsDark != r.on("showsDark") { showsDark = r.on("showsDark") }
        revision += 1
    }
}

/// The person's own themes, each a light and a dark variant (theme.rs `CustomThemes`), and the words of their list and editor.
@MainActor enum Themes {
    static let ui: (words: [String: String], groups: [[String: Any]]) = {
        let r = RustCore.answer("themesList")
        return (r["words"] as? [String: String] ?? [:], r.list("colorKeys"))
    }()
    static func word(_ k: String, name: String = "") -> String { (ui.words[k] ?? "").replacingOccurrences(of: "{name}", with: name) }

    /// "name", "light" and "dark" (each "id", "monospaced", "colors"), "ask"; nil when it is gone.
    static func view(_ id: String) -> [String: Any]? {
        Core.shared.turn("themes")
        return RustCore.answer("themesList").list("themes").first { $0.id == id }
    }
    /// One of the core's edits: the "theme" it made or changed, or the "error" that says why not.
    @discardableResult static func edit(_ fn: String, _ args: [String: Any] = [:]) -> [String: Any] {
        let r = RustCore.answer(fn, args)
        Core.shared.changed(["themes", "prefs"])
        return r
    }
    static func export(_ id: String) -> SettingsDocument { SettingsDocument(RustCore.answer("themeExport", ["id": id]).text("text")) }
    /// How the last export went (nil: none yet).
    @ViewBuilder static func note(_ exported: Bool?) -> some View {
        if let ok = exported {
            Text(word(ok ? "exported" : "saveFailed")).font(.caption).foregroundStyle(ok ? AnyShapeStyle(.secondary) : AnyShapeStyle(.red))
        }
    }
}

/// The system's light / dark mode, and its changes (also those of "Auto", at sunset and sunrise).
enum SystemAppearance {
    static var isDark: Bool {
        // Debug hook for tests: a file holding "dark" or "light" stands in for the system setting.
        if let p = Platform.debug("FAKE_APPEARANCE") {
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
    /// Follows the system's switches (and looks again when the app comes to the front).
    @MainActor static func observe() {
        guard observers.isEmpty else { return }
        let fire: @Sendable (Notification) -> Void = { _ in
            // The preference is written just before the notification; read it a moment later.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { if ThemeState.shared.systemDark != isDark { ThemeState.shared.systemDark = isDark } }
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
    func body(content: Content) -> some View {
        content.onChange(of: scheme, initial: true) { _, s in
            if ThemeState.shared.appearance == "system", ThemeState.shared.systemDark != (s == .dark) { ThemeState.shared.systemDark = s == .dark }
        }
    }
}
#endif

// MARK: - Picker

/// A theme's small sample chart, the core's drawing (theme_preview.rs).
struct ThemePreview: View {
    let id: String
    var body: some View {
        let _ = ThemeState.shared.revision
        Canvas { ctx, size in
            DrawListPainter.paint(ctx, ops: RustCore.answer("themePreview", ["id": id, "w": size.width, "h": size.height]).text("ops"))
        }
    }
}

/// Grid of themes with previews; the chosen one is outlined.
struct ThemePicker: View {
    @Environment(Store.self) private var store
    @StateVar private var editing: String? = Platform.debug("THEME_EDIT")
    @StateVar private var importing = false
    @StateVar private var failed: String?
    @StateVar private var question: Question?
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

    /// An edit whose theme is opened in the editor; what went wrong is said under the tiles.
    private func open(_ fn: String, _ args: [String: Any]) {
        let r = Themes.edit(fn, args)
        failed = r["error"] as? String
        if failed == nil { editing = r.object("theme").id }
    }

    private var grid: some View {
        // The families, which one is in use, and the line under the appearance: the core's.
        let picker = store.chartAnswer(["cmd": "choices"])
        let families = picker.list("families")
        return VStack(alignment: .leading, spacing: 8) {
            Picker(W("appearance"), selection: Binding(get: { ThemeState.shared.appearance }, set: { Core.shared.setPrefs(["appearance": $0]) })) {
                ForEach(picker["appearances"] as? [[String]] ?? [], id: \.first) { Text($0[1]).tag($0[0]) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize(horizontal: false, vertical: true)
            Text(picker.text("note"))
                .font(.caption).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 3), spacing: 8) {
                ForEach(families, id: \.id) { f in
                    // Picked: both variants are this family's (light and dark from different families: each half).
                    let lightPicked = f.on("lightPicked"), darkPicked = f.on("darkPicked"), picked = f.on("picked")
                    let id = f.id, name = f.text("name")
                    let pick = { Core.shared.setPrefs(["lightTheme": f.text("light"), "darkTheme": f.text("dark")]) }
                    Button(action: pick) {
                        VStack(alignment: .leading, spacing: 3) {
                            // Split tile: the light variant on the left, the dark one on the right.
                            HStack(spacing: 0) {
                                ThemePreview(id: f.text("light"))
                                    .overlay(RoundedRectangle(cornerRadius: 0).strokeBorder(lightPicked && !picked ? Color.accentColor : .clear, lineWidth: 2))
                                ThemePreview(id: f.text("dark"))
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
                        if f.on("custom") {
                            Button { pick(); editing = id } label: {
                                Image(systemName: "pencil.circle.fill").font(.system(size: 16)).symbolRenderingMode(.palette)
                                    .foregroundStyle(.white, Color.accentColor)
                            }
                            .buttonStyle(.plain).padding(3).help(Themes.word("editHelp", name: name))
                        }
                    }
                    .contextMenu {
                        CoreMenuItems(items: f.list("menu")) { item in
                            switch item {
                            case "edit": pick(); editing = id
                            case "duplicate": open("themeDuplicate", ["id": id])
                            case "export": exporting = (name, Themes.export(id))
                            case "delete": question = Question(f.object("ask")["delete"]) { Themes.edit("themeDelete", ["id": id]) }
                            default: break
                            }
                        }
                    }
                    .accessibilityLabel(f.text("tile"))
                    .accessibilityAddTraits(picked ? .isSelected : [])
                }
                // New theme: a copy of the current one, opened in the editor.
                Button { open("themeCreate", ["from": families.first { $0.on("current") }?.id ?? ""]) } label: {
                    VStack(alignment: .leading, spacing: 3) {
                        RoundedRectangle(cornerRadius: 6).strokeBorder(Color.secondary.opacity(0.4), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                            .frame(height: 56)
                            .overlay(Image(systemName: "plus").font(.title3).foregroundStyle(.secondary))
                        Text(Themes.word("newTheme")).font(.caption).foregroundStyle(.secondary)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(Themes.word("newHelp"))
            }
            HStack {
                Button(Themes.word("resetToTheme")) { store.edit(["cmd": "resetColors"]) }
                    .help(Themes.word("resetToThemeHelp"))
                Spacer()
                Button(Themes.word("import")) { importing = true }
            }
            .font(.caption)
            if let failed { Text(failed).font(.caption).foregroundStyle(.red) }
            Themes.note(exported)
        }
        // (A view of its own: one takes a file importer or an exporter, not both.)
        .background(Color.clear.fileExporter(isPresented: Binding(get: { exporting != nil }, set: { if !$0 { exporting = nil } }), document: exporting?.file,
                                             contentType: .json, defaultFilename: exporting?.name) { r in
            exported = (try? r.get()) != nil
        })
        .question($question)
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json]) { r in
            guard case .success(let u) = r else { return }
            let ok = u.startAccessingSecurityScopedResource(); defer { if ok { u.stopAccessingSecurityScopedResource() } }
            do { open("themeImport", ["text": String(decoding: try Data(contentsOf: u), as: UTF8.self)]) } catch { failed = error.localizedDescription }
        }
    }
}

