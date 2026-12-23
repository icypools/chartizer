import SwiftUI

// Chart themes: one palette for everything drawn in a chart (background, axes, candles, volume, moving averages,
// every indicator's lines and fills, compare lines, drawings, volume profiles).
//
// The palettes, what a theme does to a color, the previews and what is picked, edited and saved are the core's (theme.rs,
// look.rs).

/// The theme showing: what the app's own views take from it. The chart draws with the core's.
struct ChartTheme: Equatable {
    let id: String, dark: Bool
    let background: String, text: String, hover: String

    init(_ v: [String: Any]) { (id, dark, background, text, hover) = (v.id, v.on("dark"), v.text("background"), v.text("text"), v.text("hover")) }
    var bg: Color { Color(hex: background) }
    var textColor: Color { Color(hex: text) }
}

/// The chart theme showing now and whether the app shows dark, as the core has them (look.rs `themeNow`), and what it is
/// told: the system's own mode.
@Observable final class ThemeState: @unchecked Sendable {
    static let shared = ThemeState()
    private(set) var current: ChartTheme
    /// "system", "light" or "dark".
    private(set) var appearance: String
    /// The system is in dark mode (read by SystemAppearance).
    var systemDark: Bool { didSet { if systemDark != oldValue { tell() } } }

    private init() {
        (current, appearance, systemDark) = (ChartTheme([:]), "", SystemAppearance.isDark)
        tell()
    }
    private func tell() {
        RustCore.answer("systemDark", ["on": systemDark])
        refresh()
    }

    func refresh() {
        let r = RustCore.answer("themeNow"), t = ChartTheme(r)
        if t != current { current = t }
        if appearance != r.text("appearance") { appearance = r.text("appearance") }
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
    /// Outlined: this variant is picked, or being edited.
    let on: Bool
    var body: some View {
        let turn = Core.shared.turn("themes")
        Canvas { ctx, size in
            // (A canvas is drawn again only when its closure holds another value.)
            guard turn >= 0 else { return }
            DrawListPainter.paint(ctx, ops: RustCore.answer("themePreview", ["id": id, "w": size.width, "h": size.height]).text("ops"))
        }
        .overlay(Rectangle().strokeBorder(on ? Color.accentColor : .clear, lineWidth: 2))
    }
}

/// The themes with previews, the chosen one outlined; in their place the editor of one's own.
struct ThemePicker: View {
    @Environment(Store.self) private var store
    @StateVar private var editing: String?
    @StateVar private var importing = false
    @StateVar private var question: Question?
    @StateVar private var exporting: (name: String, file: SettingsDocument)?
    /// How the last step went.
    @StateVar private var said: (text: String, bad: Bool)?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let id = editing { ThemeEditor(id: id, act: act) { editing = nil }.id(id) } else { grid }
            if let said { Text(said.text).font(.caption).foregroundStyle(said.bad ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary)) }
        }
        .onAppear { if let id = Platform.debug("THEME_EDIT") { act("edit", ["id": id]) } }
        // (A view of its own: one takes a file importer or an exporter, not both.)
        .background(Color.clear.fileExporter(isPresented: Binding(get: { exporting != nil }, set: { if !$0 { exporting = nil } }), document: exporting?.file,
                                             contentType: .json, defaultFilename: exporting?.name) { r in
            let ok = (try? r.get()) != nil
            said = (W(ok ? "themes.exported" : "themes.saveFailed"), !ok)
        })
        .question($question)
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json]) { r in
            guard case .success(let u) = r else { return }
            let ok = u.startAccessingSecurityScopedResource(); defer { if ok { u.stopAccessingSecurityScopedResource() } }
            do { act("import", ["text": String(decoding: try Data(contentsOf: u), as: UTF8.self)]) } catch { said = (error.localizedDescription, true) }
        }
    }

    /// A step (look.rs `themeDo`), and what it leaves to the view.
    private func act(_ op: String, _ args: [String: Any] = [:]) {
        let r = RustCore.answer("themeDo", args.merging(["op": op]) { a, _ in a })
        if let id = r["edit"] as? String { editing = id }
        if let q = Question(r["ask"], run: { act(op, args.merging(["sure": true]) { a, _ in a }) }) { question = q }
        if let f = r["export"] as? [String: Any] { exporting = (f.text("name"), SettingsDocument(f.text("text"))) }
        said = (r["error"] as? String).map { ($0, true) } ?? (r["said"] as? String).map { ($0, false) }
    }

    @ViewBuilder private var grid: some View {
        let _ = (Core.shared.turn("themes"), Core.shared.turn("prefs"), Core.shared.turn("theme"))
        let picker = RustCore.answer("themes")
        Picker(W("appearance"), selection: Binding(get: { picker.text("appearance") }, set: { act("appearance", ["value": $0]) })) {
            ForEach(picker.pairs("appearances"), id: \.0) { Text($0.1).tag($0.0) }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize(horizontal: false, vertical: true)
        Text(picker.text("note"))
            .font(.caption).foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 3), spacing: 8) {
            ForEach(picker.list("families"), id: \.id, content: tile)
            // New theme: a copy of the current one, opened in the editor.
            Button { act("new") } label: {
                VStack(alignment: .leading, spacing: 3) {
                    RoundedRectangle(cornerRadius: 6).strokeBorder(Color.secondary.opacity(0.4), style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                        .frame(height: 56)
                        .overlay(Image(systemName: "plus").font(.title3).foregroundStyle(.secondary))
                    Text(W("themes.newTheme")).font(.caption).foregroundStyle(.secondary)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(W("themes.newHelp"))
        }
        HStack {
            Button(W("themes.resetToTheme")) { store.edit(["cmd": "resetColors"]) }
                .help(W("themes.resetToThemeHelp"))
            Spacer()
            Button(W("themes.import")) { importing = true }
        }
        .font(.caption)
    }

    private func tile(_ f: [String: Any]) -> some View {
        let picked = f.on("picked"), about = ["id": f.id]
        return Button { act("use", about) } label: {
            VStack(alignment: .leading, spacing: 3) {
                // Split tile: the light variant on the left, the dark one on the right.
                HStack(spacing: 0) {
                    ThemePreview(id: f.text("light"), on: f.on("lightPicked"))
                    ThemePreview(id: f.text("dark"), on: f.on("darkPicked"))
                }
                .frame(height: 56)
                .clipShape(RoundedRectangle(cornerRadius: 6))
                .overlay(RoundedRectangle(cornerRadius: 6)
                    .strokeBorder(picked ? Color.accentColor : Color.secondary.opacity(0.25), lineWidth: picked ? 2 : 1))
                Text(f.text("name")).font(.caption).lineLimit(2, reservesSpace: false).multilineTextAlignment(.leading)
                    .minimumScaleFactor(0.85).fixedSize(horizontal: false, vertical: true)
                    .foregroundStyle(picked ? Color.accentColor : Color.primary)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .overlay(alignment: .topTrailing) {
            // One's own: a pencil opens the editor.
            if f.on("custom") {
                Button { act("edit", about) } label: {
                    Image(systemName: "pencil.circle.fill").font(.system(size: 16)).symbolRenderingMode(.palette)
                        .foregroundStyle(.white, Color.accentColor)
                }
                .buttonStyle(.plain).padding(3).help(W("editNamed", f.text("name")))
            }
        }
        .contextMenu { CoreMenuItems(items: f.list("menu")) { act($0, about) } }
        .accessibilityLabel(f.text("tile"))
        .accessibilityAddTraits(picked ? .isSelected : [])
    }
}
