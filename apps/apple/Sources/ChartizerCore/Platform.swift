import SwiftUI
#if os(macOS)
import AppKit
typealias PlatformImage = NSImage
#else
import UIKit
typealias PlatformImage = UIImage
#endif

// The few places where macOS and iOS differ, kept in one file.

extension Color {
    var hexString: String {
        var r: CGFloat = 0.5, g: CGFloat = 0.5, b: CGFloat = 0.5
        #if os(macOS)
        if let c = NSColor(self).usingColorSpace(.sRGB) { r = c.redComponent; g = c.greenComponent; b = c.blueComponent }
        #else
        var a: CGFloat = 1
        UIColor(self).getRed(&r, green: &g, blue: &b, alpha: &a)
        #endif
        func byte(_ v: CGFloat) -> Int { Int((min(max(v, 0), 1) * 255).rounded()) }
        return String(format: "#%02X%02X%02X", byte(r), byte(g), byte(b))
    }
}

extension Color {
    /// The window's background color.
    static var windowBackground: Color {
        #if os(macOS)
        Color(nsColor: .windowBackgroundColor)
        #else
        Color(uiColor: .systemBackground)
        #endif
    }
}

extension Image {
    init(platformImage: PlatformImage) {
        #if os(macOS)
        self.init(nsImage: platformImage)
        #else
        self.init(uiImage: platformImage)
        #endif
    }
}

enum Platform {
    // Where the app writes. The installed app (bundle id local.chartizer, no debug env vars) uses
    // ~/Library/Application Support/Chartizer and ~/Library/Caches/Chartizer. A test copy started by
    // scripts/test-copy.sh gets CHARTIZER_DATA_DIR=<folder>, and everything the app itself writes goes there instead:
    // the support folder (watchlists, layouts, prefs.json, settings, portfolios, strategies, themes, sync state, the
    // control socket), the cache folder (<folder>/Caches) and its own preferences; URL loading keeps nothing on disk.

    /// CHARTIZER_DATA_DIR: a test copy's folder for everything it writes. nil in the installed app.
    static let dataDir: URL? = dataDir(env: ProcessInfo.processInfo.environment)
    static func dataDir(env: [String: String]) -> URL? {
        guard let d = env["CHARTIZER_DATA_DIR"], !d.isEmpty else { return nil }
        return URL(fileURLWithPath: d, isDirectory: true).standardizedFileURL
    }

    /// The support folder: …/Application Support/Chartizer (a copy with another bundle id: …/Application Support/<id>),
    /// or CHARTIZER_DATA_DIR itself.
    static let supportDir: URL = supportDir(env: ProcessInfo.processInfo.environment, bundleID: Bundle.main.bundleIdentifier)
    static func supportDir(env: [String: String], bundleID: String?) -> URL {
        if let d = dataDir(env: env) { return d }
        let base: URL = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let bid: String = bundleID ?? "local.chartizer"
        let folder: String = bid == "local.chartizer" ? "Chartizer" : bid
        return base.appendingPathComponent(folder, isDirectory: true)
    }

    /// The app's cache folder (…/Caches/Chartizer). Test copies get their own: CHARTIZER_CACHE_DIR, else
    /// <CHARTIZER_DATA_DIR>/Caches, else a folder in the temporary directory for hidden copies (CHARTIZER_HIDDEN=1).
    static let cacheDir: URL = cacheDir(env: ProcessInfo.processInfo.environment, bundleID: Bundle.main.bundleIdentifier)
    static func cacheDir(env: [String: String], bundleID: String?) -> URL {
        if let d = env["CHARTIZER_CACHE_DIR"], !d.isEmpty { return URL(fileURLWithPath: d, isDirectory: true) }
        if let d = dataDir(env: env) { return d.appendingPathComponent("Caches", isDirectory: true) }
        if env["CHARTIZER_HIDDEN"] == "1" {
            let id: String = bundleID ?? "test"
            return FileManager.default.temporaryDirectory.appendingPathComponent("chartizer-cache-" + id, isDirectory: true)
        }
        let caches: URL = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        return caches.appendingPathComponent("Chartizer", isDirectory: true)
    }

    /// The MCP control socket: CHARTIZER_SOCKET, else control.sock in the support folder.
    static func socketPath(env: [String: String], bundleID: String?) -> String {
        if let p = env["CHARTIZER_SOCKET"], !p.isEmpty { return p }
        return supportDir(env: env, bundleID: bundleID).appendingPathComponent("control.sock").path
    }

    /// A test copy (CHARTIZER_DATA_DIR or CHARTIZER_HIDDEN=1): no cookies, URL cache or HSTS store on disk.
    static let isTestCopy: Bool = isTestCopy(env: ProcessInfo.processInfo.environment)
    static func isTestCopy(env: [String: String]) -> Bool { dataDir(env: env) != nil || env["CHARTIZER_HIDDEN"] == "1" }

    /// The app's own preferences: standard in the installed app; a test copy with CHARTIZER_DATA_DIR reads
    /// <dir>/Preferences/defaults.plist instead (only earlier versions' keys are read from here, for migration).
    static let defaults: UserDefaults = {
        guard let d = dataDir else { return UserDefaults.standard }
        let path: String = d.appendingPathComponent("Preferences", isDirectory: true).appendingPathComponent("defaults").path
        return UserDefaults(suiteName: path) ?? UserDefaults.standard
    }()

    /// Called first thing at launch: a test copy keeps the shared URL cache in memory (its default is
    /// ~/Library/Caches/<bundle id>).
    static func isolateTestCopyStorage() {
        guard isTestCopy else { return }
        URLCache.shared = URLCache(memoryCapacity: 8 << 20, diskCapacity: 0, directory: nil)
    }

    #if os(macOS)
    static let isMac = true
    #else
    static let isMac = false
    #endif

    /// An iPhone (compact screens get shorter layouts); read once at launch, on any thread.
    static let isPhone: Bool = {
        #if os(iOS)
        // The model identifier is enough: no UIKit main-actor call needed.
        return !(ProcessInfo.processInfo.environment["SIMULATOR_MODEL_IDENTIFIER"] ?? deviceModel()).hasPrefix("iPad")
        #else
        return false
        #endif
    }()
    #if os(iOS)
    private static func deviceModel() -> String {
        var s = utsname(); uname(&s)
        return withUnsafeBytes(of: &s.machine) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
    }
    #endif

    /// Whether the app is in front (live feeds slow down otherwise).
    @MainActor static var appActive: Bool {
        #if os(macOS)
        NSApp?.isActive ?? true
        #else
        UIApplication.shared.applicationState == .active
        #endif
    }

    /// Whether a chart can be seen: on the Mac a chart window that is on screen, not minimised and not covered by
    /// other windows, the app not hidden; on the iPhone the app not in the background. Nothing is fetched, streamed or
    /// drawn while none can (Store.startTimer). Test copies (CHARTIZER_HIDDEN) sit below the desktop picture, covered
    /// and launched hidden: only minimising counts there, and the app's hiding with CHARTIZER_WINDOW_STATE (App.swift).
    @MainActor static var chartsShowing: Bool {
        #if os(macOS)
        let env = ProcessInfo.processInfo.environment
        let test = env["CHARTIZER_HIDDEN"] == "1"
        let hidden = NSApp?.isHidden == true
        if hidden, !test || env["CHARTIZER_WINDOW_STATE"] != nil { return false }
        // A hidden app's windows aren't visible: a test copy left hidden counts its windows that aren't minimised.
        return WindowTracker.anyShowing(occlusion: !test, visibility: !hidden)
        #else
        UIApplication.shared.applicationState != .background
        #endif
    }

    static var didBecomeActive: Notification.Name {
        #if os(macOS)
        NSApplication.didBecomeActiveNotification
        #else
        UIApplication.didBecomeActiveNotification
        #endif
    }

    /// Sleeps `active` seconds while the app is in front, else until it comes to the front (at most `inactive`
    /// seconds): for checks whose result only someone looking needs soon.
    @MainActor static func pause(active: Double, inactive: Double) async {
        if appActive { try? await Task.sleep(for: .seconds(active)); return }
        let t = Task<Void, Never> { try? await Task.sleep(for: .seconds(inactive)) }
        let o = NotificationCenter.default.addObserver(forName: didBecomeActive, object: nil, queue: .main) { _ in t.cancel() }
        await t.value
        NotificationCenter.default.removeObserver(o)
    }

    /// When `appActive` or `chartsShowing` may have changed.
    static var showingChanged: [Notification.Name] {
        #if os(macOS)
        [NSWindow.didChangeOcclusionStateNotification, NSWindow.didMiniaturizeNotification, NSWindow.didDeminiaturizeNotification,
         NSWindow.willCloseNotification, NSApplication.didHideNotification, NSApplication.didUnhideNotification,
         NSApplication.didBecomeActiveNotification, NSApplication.didResignActiveNotification]
        #else
        [UIApplication.didEnterBackgroundNotification, UIApplication.willEnterForegroundNotification,
         UIApplication.didBecomeActiveNotification, UIApplication.willResignActiveNotification]
        #endif
    }

    static var willTerminate: Notification.Name {
        #if os(macOS)
        NSApplication.willTerminateNotification
        #else
        UIApplication.willTerminateNotification
        #endif
    }

    /// Posted when the machine wakes from sleep (macOS) or the app comes back to the foreground (iOS).
    static var wakeCenter: NotificationCenter {
        #if os(macOS)
        NSWorkspace.shared.notificationCenter
        #else
        NotificationCenter.default
        #endif
    }
    static var didWake: Notification.Name {
        #if os(macOS)
        NSWorkspace.didWakeNotification
        #else
        UIApplication.willEnterForegroundNotification
        #endif
    }
}

extension View {
    /// What the Mac shows in a popover is a sheet on the iPhone: with a title and Done.
    @ViewBuilder func titledSheet(_ title: String, done: @escaping () -> Void) -> some View {
        #if os(iOS)
        NavigationStack { navigationTitle(title).navigationBarTitleDisplayMode(.inline).toolbar { Button(W("done"), action: done) } }
        #else
        self
        #endif
    }

    /// The glass capsule of a chart's source label.
    func sourceCapsule() -> some View {
        #if os(macOS)
        font(.caption).padding(.horizontal, 10).padding(.vertical, 4).glassCapsule()
        #else
        font(.caption2).padding(.horizontal, 8).padding(.vertical, 3).glassCapsule()
        #endif
    }

    /// "Reset to Defaults", asked first in the core's words.
    func resetConfirmation(_ shown: Binding<Bool>, run: @escaping () -> Void) -> some View {
        let r = CoreSettings.reset
        return confirmationDialog(r.text("title"), isPresented: shown, titleVisibility: .visible) {
            Button(r.text("button"), role: .destructive, action: run)
        } message: { Text(r.text("message")) }
    }

    /// Pointer cursor change on hover (macOS only).
    func hoverCursor(_ resize: Bool = false, vertical: Bool = false) -> some View {
        #if os(macOS)
        return onHover { inside in
            if inside { (resize ? (vertical ? NSCursor.resizeLeftRight : NSCursor.resizeUpDown) : NSCursor.pointingHand).push() } else { NSCursor.pop() }
        }
        #else
        return self
        #endif
    }

    /// Fixed sheet size on macOS; the whole screen on iOS.
    func sheetSize(width: CGFloat, height: CGFloat) -> some View {
        #if os(macOS)
        return frame(width: width, height: height, alignment: .top)
        #else
        return frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        #endif
    }

    /// A checkbox on macOS, a switch on iOS.
    @ViewBuilder func checkboxStyle() -> some View {
        #if os(macOS)
        toggleStyle(.checkbox)
        #else
        toggleStyle(.switch)
        #endif
    }

    /// Borderless menu button on macOS, the default menu on iOS.
    @ViewBuilder func borderlessMenu() -> some View {
        #if os(macOS)
        menuStyle(.borderlessButton)
        #else
        self
        #endif
    }
}

// MARK: - Liquid Glass (macOS 26 / iOS 26 and later; a material before)

extension View {
    /// A group of controls on a glass capsule, like the toolbars of the system apps. `interactive` controls
    /// (floating buttons) react to the pointer and touches the way system glass buttons do.
    @ViewBuilder func glassCapsule(interactive: Bool = false, tint: Color? = nil) -> some View {
        if #available(macOS 26, iOS 26, *) {
            self.glassEffect(Glass.regular.interactive(interactive).tint(tint), in: Capsule())
        } else {
            self.background(.regularMaterial, in: Capsule())
                .overlay(Capsule().fill(tint?.opacity(0.25) ?? .clear))
        }
    }

    /// A small round glass button background (close buttons).
    @ViewBuilder func glassCircle() -> some View {
        if #available(macOS 26, iOS 26, *) {
            self.glassEffect(Glass.regular.interactive(true), in: Circle())
        } else {
            self.background(.regularMaterial, in: Circle())
        }
    }

    /// A glass rounded panel (floating controls, sidebars, search).
    @ViewBuilder func glassPanel(cornerRadius: CGFloat) -> some View {
        if #available(macOS 26, iOS 26, *) {
            self.glassEffect(Glass.regular, in: RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
        } else {
            self.background(.regularMaterial, in: RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
        }
    }

    /// The system glass button (secondary actions); bordered before macOS 26 / iOS 26.
    @ViewBuilder func glassButton() -> some View {
        if #available(macOS 26, iOS 26, *) { self.buttonStyle(.glass) } else { self.buttonStyle(.bordered) }
    }

    /// The system prominent glass button (Done, Save, the main action of a panel).
    @ViewBuilder func glassProminentButton() -> some View {
        if #available(macOS 26, iOS 26, *) { self.buttonStyle(.glassProminent) } else { self.buttonStyle(.borderedProminent) }
    }

    /// Lets the chart run under a floating glass sidebar, mirrored and blurred, as in the system apps.
    @ViewBuilder func extendsUnderSidebar() -> some View {
        if #available(macOS 26, iOS 26, *) { self.backgroundExtensionEffect() } else { self }
    }
}

/// Glass shapes close together blend and morph into each other (floating chart controls, the tool capsule).
struct GlassGroup<Content: View>: View {
    var spacing: CGFloat = 8
    @ViewBuilder var content: Content
    var body: some View {
        if #available(macOS 26, iOS 26, *) {
            GlassEffectContainer(spacing: spacing) { content }
        } else {
            content
        }
    }
}

extension View {

    /// The selected item of any row of choices (drawing tools, timeframes, expiries, grid presets, the magnet): a
    /// soft accent fill, fully rounded, no outline. One look everywhere.
    func selectedHighlight(_ on: Bool) -> some View {
        self.background(Capsule().fill(on ? Color.accentColor.opacity(0.22) : .clear))
    }

    /// A text choice (timeframe) with room around it for the highlight.
    func selectedChip(_ on: Bool) -> some View {
        self.padding(.horizontal, 7).padding(.vertical, 2).selectedHighlight(on)
    }
}

extension EnvironmentValues {
    /// Window frame of the floating controls over the charts' left edge (the Mac's drawing tools); .zero = none.
    /// Legends that would sit beside them move right; the others stay where they are.
    @Entry var legendClearance: CGRect = .zero
}

// MARK: - Tooltips

extension View {
    /// A tooltip that works everywhere, toolbar included: in a Mac toolbar item SwiftUI's `.help` shows the first
    /// tooltip of the whole item on every control in it, so this also puts an AppKit tooltip on the control's own area.
    func tip(_ text: String) -> some View {
        #if os(macOS)
        self.help(text).overlay(TooltipArea(text: text).allowsHitTesting(false))
        #else
        self.help(text)
        #endif
    }
}

#if os(macOS)
private struct TooltipArea: NSViewRepresentable {
    let text: String
    final class V: NSView { override func hitTest(_ point: NSPoint) -> NSView? { nil } }
    func makeNSView(context: Context) -> V { let v = V(); v.toolTip = text; return v }
    func updateNSView(_ v: V, context: Context) { if v.toolTip != text { v.toolTip = text } }
}
#endif

/// A menu item for one of several choices. It is a Toggle, so the system draws its own checkmark beside the current
/// choice on the Mac and iOS alike (a Label with a "checkmark" icon doesn't show in Mac menus).
struct MenuChoice: View {
    let title: String
    var icon: String?
    let selected: Bool
    let action: () -> Void
    init(_ title: String, icon: String? = nil, selected: Bool, action: @escaping () -> Void) {
        self.title = title; self.icon = icon; self.selected = selected; self.action = action
    }
    var body: some View {
        Toggle(isOn: Binding(get: { selected }, set: { _ in action() })) {
            if let icon { Label(title, systemImage: icon) } else { Text(title) }
        }
    }
}

extension View {
    /// iPhone number pads have no return key: a Done button above the keyboard ends the edit, and scrolling dismisses it.
    func keyboardDoneButton() -> some View {
        #if os(iOS)
        self.scrollDismissesKeyboard(.interactively)
            .toolbar {
                ToolbarItemGroup(placement: .keyboard) {
                    Spacer()
                    Button(W("done")) { UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) }
                }
            }
        #else
        self
        #endif
    }
}

/// A mask that fades the left and right edges of a horizontally scrolling strip.
struct EdgeFade: View {
    var width: CGFloat = 10
    var body: some View {
        HStack(spacing: 0) {
            LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing).frame(width: width)
            Color.black
            LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: width)
        }
    }
}
