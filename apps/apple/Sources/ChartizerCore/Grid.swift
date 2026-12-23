import SwiftUI

// The charts of a window and the windows themselves (the core's windows.rs has both): where each chart sits, the lines
// between them, their corner tags, the grid's popover, and the Mac's native windows and tabs.

private func rect(_ v: Any?) -> CGRect {
    let r = v as? [Double] ?? []
    return r.count == 4 ? CGRect(x: r[0], y: r[1], width: max(r[2], 0), height: max(r[3], 0)) : .zero
}

// MARK: - Grid view

/// The charts of one window, with draggable dividers.
struct ChartGridView: View {
    @Environment(Store.self) private var store

    var body: some View {
        GeometryReader { geo in
            let _ = store.touched
            let size: [String: Any] = ["w": geo.size.width, "h": geo.size.height, "gap": 1]
            let at = store.here("windowFrames", size), frames = (at["frames"] as? [Any] ?? []).map(rect)
            // The charts with a timeframe of their own (window.rs `marks`).
            let marks = store.charts.count > 1 ? store.reads("marks") as? [Any] ?? [] : []
            ZStack(alignment: .topLeading) {
                ForEach(Array(zip(store.charts, frames).enumerated()), id: \.element.0.cell) { i, c in
                    GridCellView(chart: c.0, index: i, mark: marks[safe: i] as? [String: Any])
                        .frame(width: c.1.width, height: c.1.height).offset(x: c.1.minX, y: c.1.minY)
                }
                ForEach(Array(at.list("dividers").enumerated()), id: \.offset) { _, d in
                    let f = rect(d["frame"]), one: [String: Any] = ["divider": d["divider"] ?? NSNull()]
                    GridDivider(vertical: d.on("vertical")) { by in
                        store.does("divider", one.merging(size) { a, _ in a }.merging(["delta": by]) { a, _ in a })
                    } onEven: { store.does("even", one) }
                    .frame(width: f.width, height: f.height).offset(x: f.minX, y: f.minY)
                }
            }
        }
    }
}

/// The line between two charts of a grid: dragged to resize them, double-clicked (or tapped twice) to make them even.
private struct GridDivider: View {
    let vertical: Bool
    let onDrag: (CGFloat) -> Void
    let onEven: () -> Void
    @StateVar private var last: CGFloat = 0
    var body: some View {
        Rectangle().fill(Color.secondary.opacity(0.3))
            .frame(width: vertical ? 1 : nil, height: vertical ? nil : 1)
            .padding(vertical ? .horizontal : .vertical, 3).contentShape(Rectangle())
            .hoverCursor(true, vertical: vertical)
            .gesture(DragGesture(minimumDistance: 1, coordinateSpace: .global)
                .onChanged { g in
                    let t = vertical ? g.translation.width : g.translation.height
                    onDrag(t - last); last = t
                }
                .onEnded { _ in last = 0 })
            .onTapGesture(count: 2, perform: onEven)
            .padding(vertical ? .horizontal : .vertical, -3)
            .zIndex(1)
    }
}

/// One chart of the grid. The active one has the top bar, the watchlist and the drawing tools.
struct GridCellView: View {
    @Environment(\.legendClearance) private var legendClearance
    @Environment(Store.self) private var store
    @StateVar private var cellFrame: CGRect = .zero
    let chart: CoreChart
    let index: Int
    /// The pin of a chart with its own timeframe: its label, tooltip and the way back.
    let mark: [String: Any]?

    /// How far right something at the cell's bottom left (`base` from its side, `bottom` above its bottom edge, `height`
    /// tall) starts, clear of the drawing tools.
    private func inset(_ base: CGFloat, bottom: CGFloat, height: CGFloat) -> CGFloat {
        base + chart.legendInset(tools: legendClearance, x: cellFrame.minX, base: base, top: cellFrame.maxY - bottom - height, height: height)
    }

    var body: some View {
        let multi = store.charts.count > 1, active = store.active == index
        ChartView(chart: chart, index: index, editable: active)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { cellFrame = $0 }
        .overlay(alignment: .bottomLeading) {
            // Name of the chart in the corner (the active one has the top bar), and a mark on charts with their own
            // timeframe: click or right-click it to go back to the window's shared timeframe.
            if multi && (!active || mark != nil) {
                HStack(spacing: 4) {
                    if !active { Text(SymbolMap.display(chart.symbol)).foregroundStyle(.secondary) }
                    if let mark {
                        let back: () -> Void = { store.does("interval", ["cell": index]) }
                        Button(action: back) {
                            HStack(spacing: 2) { Image(systemName: "pin.fill").imageScale(.small); Text(mark.text("label")) }
                        }
                        .buttonStyle(.plain).foregroundStyle(Color.accentColor)
                        .help(mark.text("tooltip"))
                        .contextMenu { Button(mark.text("item"), action: back) }
                    } else {
                        Text(chart.interval).foregroundStyle(.secondary)
                    }
                }
                .font(.caption2.weight(.semibold))
                .padding(.horizontal, 7).padding(.vertical, 2).glassCapsule()
                .padding(6)
                // It moves right only when it sits beside the drawing tools.
                .padding(.leading, inset(0, bottom: 0, height: 30))
            }
        }
        .overlayPreferenceValue(SourceLabelBottomKey.self, alignment: .bottomLeading) { b in
            if multi { sourceTag(last: index == store.charts.count - 1, bottom: b ?? 0) }
        }
        .clipped()
        .overlay {
            if multi && active {
                Rectangle().strokeBorder(Color.accentColor.opacity(store.id == Core.shared.frontID ? 0.9 : 0.4), lineWidth: 1.5)
                    .allowsHitTesting(false)
            }
        }
        .simultaneousGesture(TapGesture().onEnded { if !active { store.does("activate", ["cell": index]) } })
    }

    /// Each chart of a grid has its own source label, where the single chart has it: bottom left of its price chart, above
    /// the time axis, the event bubbles and any indicator pane (SourceLabelBottomKey). The last chart (bottom right in
    /// every layout) has the window's scale switches on that row: its label stops short of them, as the single chart's does.
    private func sourceTag(last: Bool, bottom: CGFloat) -> some View {
        SourceLabel(chart: chart).foregroundStyle(.secondary)
            #if os(macOS)
            .padding(.leading, inset(10, bottom: bottom, height: 22)).padding(.trailing, last ? 240 : 10).padding(.bottom, bottom)
            #else
            .padding(.leading, 10).padding(.trailing, last ? 170 : 10).padding(.bottom, bottom)
            #endif
    }
}

// MARK: - Top-bar grid menu

struct GridMenuButton: View {
    @Environment(Store.self) private var store
    @StateVar private var show = false

    var body: some View {
        let n = store.charts.count
        Button { show.toggle() } label: {
            HStack(spacing: 3) {
                Image(systemName: n > 1 ? "square.grid.2x2.fill" : "square.grid.2x2")
                if n > 1 { Text("\(n)").font(.caption.monospacedDigit()) }
            }
        }
        .buttonStyle(.borderless).fixedSize()
        .help(W("chartsInWindow"))
        .popover(isPresented: $show, arrowEdge: .bottom) { GridPanel().environment(store) }
    }
}

/// The grid popover, as the core has it (window.rs `Window::panel`): the arrangements, rows and columns of one's own,
/// what the charts follow, the shared timeframe.
struct GridPanel: View {
    @Environment(Store.self) private var store
    @StateVar private var rows: Int?
    @StateVar private var cols: Int?

    var body: some View {
        let m = store.reads("panel") as? [String: Any] ?? [:]
        let custom = m.object("custom"), sync = m.object("sync")
        let side = Swift.max(1, Int(custom.number("side")))
        let r = rows ?? Int(custom.number("rows")), c = cols ?? Int(custom.number("cols"))
        let own = RustCore.call("gridCustom", ["rows": r, "cols": c])?["preset"] as? [String: Any]
        VStack(alignment: .leading, spacing: 10) {
            Text(m.text("title")).font(.headline)
            ForEach(Array(m.list("presets").enumerated()), id: \.offset) { _, group in
                HStack(spacing: 6) {
                    Text("\(group["count"] as? Int ?? 0)").font(.callout.monospacedDigit()).foregroundStyle(.secondary).frame(width: 20, alignment: .trailing)
                    ForEach(Array(group.list("presets").enumerated()), id: \.offset) { _, p in
                        Button { store.does("preset", ["preset": p.object("preset")]) } label: {
                            GridIcon(preset: p.object("preset"), selected: p.on("selected")).frame(width: 30, height: 22)
                        }
                        .buttonStyle(.plain).help(p.text("name"))
                    }
                }
            }
            HStack(spacing: 6) {
                Text(custom.text("label")).foregroundStyle(.secondary)
                Stepper("\(custom.text("rowsLabel")): \(r)", value: Binding(get: { r }, set: { rows = $0 }), in: 1...side).fixedSize()
                Stepper("\(custom.text("colsLabel")): \(c)", value: Binding(get: { c }, set: { cols = $0 }), in: 1...side).fixedSize()
                Button(custom.text("apply")) { store.does("preset", ["preset": own ?? NSNull()]) }
                    .disabled(own == nil)
            }
            .font(.callout)
            if own == nil { Text(custom.text("tooMany")).font(.caption).foregroundStyle(.red) }
            Divider()
            Text(sync.text("title")).font(.subheadline.weight(.semibold))
            HStack(spacing: 14) {
                ForEach(Array(sync.list("items").enumerated()), id: \.offset) { _, it in
                    Toggle(it.text("label"), isOn: Binding(get: { it.on("checked") }, set: { _ in store.does("menu", ["id": it.id]) }))
                    .help(it.text("help"))
                }
            }
            .checkboxStyle()
            if let shared = m["shared"] as? [String: Any] {
                HStack(spacing: 8) {
                    Text(shared.text("label")).foregroundStyle(.secondary)
                    Picker("", selection: Binding(get: { shared.text("value") }, set: { store.does("shared", ["interval": $0]) })) {
                        ForEach(Array(shared.list("options").enumerated()), id: \.offset) { _, o in Text(o.text("label")).tag(o.text("id")) }
                    }
                    .labelsHidden().fixedSize()
                    if let clear = shared["clear"] as? String { Button(clear) { store.does("clear") } }
                }
                .font(.callout)
            }
            Text(m.text("help")).font(.caption).foregroundStyle(.secondary).frame(width: 380, alignment: .leading)
            HStack {
                Spacer()
                Button(m.text("reset")) { store.does("reset") }
            }
        }
        .padding(14)
    }
}

/// Little picture of a grid preset.
struct GridIcon: View {
    let preset: [String: Any]
    var selected = false
    var body: some View {
        GeometryReader { g in
            Path { p in p.addRects((RustCore.answer("gridFrames", ["preset": preset, "w": g.size.width - 2, "h": g.size.height - 2, "gap": 2])["r"] as? [Any] ?? []).map(rect)) }
            .offset(x: 1, y: 1)
            .stroke(selected ? Color.accentColor : Color.secondary, lineWidth: selected ? 1.6 : 1)
        }
        .padding(.horizontal, 6).padding(.vertical, 3)
        .selectedHighlight(selected)
        // The whole tile takes the click. Without it only the drawn lines did (a clear background isn't hit), so
        // a layout with few lines, like one chart, was nearly impossible to click while a 12-chart one was easy.
        .contentShape(Rectangle())
    }
}

// MARK: - Windows and tabs
#if os(macOS)

/// Ties a native window to the core's: gives it its saved place and its tab group, tells the core where it is, whether it
/// is in front and can be seen, and closes the core's with it. `arrange` does the other way round: what the core has open
/// (an agent's or an undo's new window or tab) is what is on the screen.
struct WindowTracker: NSViewRepresentable {
    let store: Store

    func makeCoordinator() -> Coordinator { Coordinator() }
    func makeNSView(context: Context) -> NSView {
        let v = NSView(), s = store
        DispatchQueue.main.async { context.coordinator.attach(v.window, s) }
        return v
    }
    func updateNSView(_ nsView: NSView, context: Context) {}

    private final class Weak { weak var w: NSWindow?; init(_ w: NSWindow) { self.w = w } }
    @MainActor private static var registry: [String: Weak] = [:]
    @MainActor static func nsWindow(_ id: String) -> NSWindow? { registry[id]?.w }
    @MainActor static func id(of w: NSWindow?) -> String? { w.flatMap { w in registry.first { $0.value.w === w }?.key } }

    /// SwiftUI's way to open a window (the first one brings it), and the ids asked for that aren't on the screen yet.
    @MainActor static var opener: ((String) -> Void)? { didSet { Core.shared.windows.forEach { show($0.id) } } }
    @MainActor private static var opening: Set<String> = []
    /// The core closed these, or the person did a moment ago.
    @MainActor private static var closing: Set<String> = []
    @MainActor private static var quitting = false

    @MainActor static func show(_ id: String) {
        guard let opener, nsWindow(id) == nil, !closing.contains(id), opening.insert(id).inserted else { return }
        opener(id)
    }

    /// The windows as the core has them: "id", "tabGroup", "tabShown".
    @MainActor static func arrange(_ open: [[String: Any]]) {
        for (id, box) in registry where !closing.contains(id) && !open.contains(where: { $0.id == id }) {
            closing.insert(id)
            box.w?.close()
        }
        for w in open { show(w.id) }
        for w in open where w["tabGroup"] is String && w.on("tabShown") { front(w.id) }
    }
    /// Brings a tab to the front of its window.
    @MainActor private static func front(_ id: String) {
        guard let w = nsWindow(id), let g = w.tabGroup, g.selectedWindow !== w else { return }
        g.selectedWindow = w
    }

    /// Joins the tabs of the window's group that are open already, in the core's order.
    @MainActor private static func join(_ w: NSWindow, _ store: Store) {
        guard let g = store.view["tabGroup"] as? String else { return }
        let group = Core.shared.windows.filter { $0.id == store.id || ($0.view["tabGroup"] as? String == g && nsWindow($0.id) != nil) }
        guard let k = group.firstIndex(where: { $0.id == store.id }), group.count > 1 else { return }
        nsWindow(group[k > 0 ? k - 1 : 1].id)?.addTabbedWindow(w, ordered: k > 0 ? .above : .below)
        if let shown = group.first(where: { $0.view.on("tabShown") }) { front(shown.id) }
    }

    /// What the core was last told of each window's tabs.
    @MainActor private static var told: [String: [String]] = [:]
    /// Tells which windows are tabs of one another, in which order and which is in front (the person drags them in and out).
    @MainActor static func tellTabs() {
        // At launch, not before every window is back: until then the saved groups are what they join by.
        guard Core.shared.windows.allSatisfy({ nsWindow($0.id) != nil }) else { return }
        for s in Core.shared.windows {
            guard let w = nsWindow(s.id) else { continue }
            let tabs = (w.tabbedWindows ?? []).compactMap { id(of: $0) }, tab = tabs.count > 1
            let shown = !tab || w.tabGroup?.selectedWindow === w, now = tabs + [shown ? "shown" : ""]
            guard told[s.id] != now else { continue }
            told[s.id] = now
            s.place(["tabGroup": tab ? tabs.min()! : NSNull(), "tabShown": shown, "tabs": tab && shown ? tabs : []])
        }
    }

    /// Tells which windows can be seen: on the screen, not minimised, not covered by others, the app not hidden. The core
    /// fetches and streams nothing for the rest. Test copies (CHARTIZER_HIDDEN) sit below the desktop picture, covered and
    /// launched hidden: only minimising counts there, and the app's hiding with CHARTIZER_WINDOW_STATE (App.swift).
    @MainActor static func tellVisible() {
        let test = Platform.debug("HIDDEN") == "1", hidden = NSApp.isHidden && (!test || Platform.debug("WINDOW_STATE") != nil)
        for s in Core.shared.windows {
            guard let w = nsWindow(s.id) else { continue }
            s.place(["visible": !hidden && !w.isMiniaturized && (test || w.occlusionState.contains(.visible))])
        }
    }

    @MainActor static func follow() {
        let nc = NotificationCenter.default
        for n in [NSWindow.didChangeOcclusionStateNotification, NSWindow.didMiniaturizeNotification, NSWindow.didDeminiaturizeNotification,
                  NSApplication.didHideNotification, NSApplication.didUnhideNotification] {
            nc.addObserver(forName: n, object: nil, queue: .main) { n in
                MainActor.assumeIsolated {
                    if let w = n.object as? NSWindow, id(of: w) == nil { return }
                    tellVisible(); tellTabs()
                }
            }
        }
        nc.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { Core.shared.windows.forEach { $0.place(["front": false]) } }
        }
        nc.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { if !Core.shared.windows.isEmpty { Core.shared.came(front: Core.shared.front) } }
        }
        nc.addObserver(forName: Platform.willTerminate, object: nil, queue: .main) { _ in MainActor.assumeIsolated { quitting = true } }
    }

    @MainActor final class Coordinator {
        private var tokens: [NSObjectProtocol] = []
        func attach(_ w: NSWindow?, _ store: Store) {
            guard let w, tokens.isEmpty else { return }
            let id = store.id
            // The system can bring up a second window for an id that is already open: close the copy.
            if let other = WindowTracker.nsWindow(id), other !== w {
                DispatchQueue.main.async { w.close() }
                return
            }
            WindowTracker.registry[id] = Weak(w)
            WindowTracker.opening.remove(id); WindowTracker.closing.remove(id)
            // The app opens its windows and tabs itself; AppKit's own restoration would double them.
            w.isRestorable = false
            w.tabbingIdentifier = "ChartizerChart"
            if case let f = rect(store.view["frame"]), f != .zero {
                w.setFrame(f, display: true)
            } else if Core.shared.windows.count == 1 {
                w.setFrameUsingName("ChartizerMain")     // where earlier versions kept the main window
            }
            WindowTracker.join(w, store)
            DispatchQueue.main.async { WindowTracker.tellTabs(); WindowTracker.tellVisible() }
            let nc = NotificationCenter.default
            func on(_ name: Notification.Name, _ f: @escaping @MainActor () -> Void) {
                tokens.append(nc.addObserver(forName: name, object: w, queue: .main) { _ in MainActor.assumeIsolated { f() } })
            }
            let place = { [weak w] in if let f = w?.frame { store.place(["frame": [f.minX, f.minY, f.width, f.height]]) } }
            on(NSWindow.didMoveNotification, place)
            on(NSWindow.didEndLiveResizeNotification, place)
            on(NSWindow.didBecomeKeyNotification) { Core.shared.came(front: store); WindowTracker.tellTabs() }
            on(NSWindow.willCloseNotification) { [weak self] in
                self?.tokens.forEach(nc.removeObserver)
                self?.tokens = []
                let core = !WindowTracker.closing.insert(id).inserted
                // Quitting closes windows too; the app gets a moment, so those stay open in the core and come back.
                DispatchQueue.main.asyncAfter(deadline: .now() + (core ? 0 : 0.4)) {
                    guard !WindowTracker.quitting else { return }
                    if !core, let next = Core.shared.close(store) { WindowTracker.front(next) }
                    WindowTracker.registry[id] = nil; WindowTracker.told[id] = nil; WindowTracker.closing.remove(id)
                    WindowTracker.tellTabs()
                }
            }
            if w.isKeyWindow { Core.shared.came(front: store) }
        }
    }
}

struct NewWindowButton: View {
    var body: some View {
        Button(W("newWindow")) { open(tab: false) }.keyboardShortcut(Shortcut.key("newWindow"))
        Button(W("newTab")) { open(tab: true) }.keyboardShortcut(Shortcut.key("newTab"))
    }
    private func open(tab: Bool) { WindowTracker.show(Core.shared.open(from: Core.shared.front, tab: tab)) }
}
#endif
