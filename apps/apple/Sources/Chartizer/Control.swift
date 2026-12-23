import SwiftUI
import Darwin

// AI control: every app feature as a named command. The registry (names, descriptions, parameters, which ones change
// something) and the argument checks are the Rust core's (core/chartizer-ffi/src/control.rs, CoreControl.swift), served
// to the `chartizer-mcp` bridge (MCP over stdio) through a Unix socket that only this user can open, and only while
// Settings > "Allow AI Control (MCP)" is on (off by default). The core also runs the commands that need nothing of the
// app's own state (CoreControl); the ones here act on the live windows and panels. Each change an
// agent makes shows a toast with Undo.

// MARK: - Command registry

struct CommandArgs {
    let raw: [String: Any]
    func has(_ k: String) -> Bool { raw[k] != nil && !(raw[k] is NSNull) }
    func string(_ k: String) throws -> String {
        guard let v = optString(k) else { throw ControlError(W("badRequest")) }
        return v
    }
    func optString(_ k: String) -> String? { (raw[k] as? String) ?? (raw[k] as? NSNumber).map { $0.stringValue } }
    func double(_ k: String) -> Double? { (raw[k] as? NSNumber)?.doubleValue ?? (raw[k] as? String).flatMap(Double.init) }
    func int(_ k: String) -> Int? { double(k).map { Int($0) } }
    func bool(_ k: String) -> Bool? { (raw[k] as? Bool) ?? (raw[k] as? NSNumber)?.boolValue }
}

struct ControlError: Error, CustomStringConvertible { let description: String; init(_ s: String) { description = s } }

/// A command the app runs itself; its parameters and description are the core's (CoreControl.tools).
struct AppCommand {
    let name: String
    let run: @MainActor (Store, CommandArgs) async throws -> Any
}

@MainActor
enum AppCommands {
    static func find(_ name: String) -> AppCommand? { all.first { $0.name == name } }

    private static func window(_ s: Store, _ a: CommandArgs) -> UUID {
        // The core checked that it is open (`check`).
        a.int("window").map { s.chartWindows[$0 - 1].id } ?? s.liveWindow
    }

    static let all: [AppCommand] = {
        var c: [AppCommand] = []
        // Grid and windows
        for name in ["set_grid", "select_chart", "set_chart_sync", "set_pane_symbol", "set_pane_interval", "clear_pane_interval", "set_shared_timeframe", "show_watchlist"] {
            c.append(AppCommand(name: name) { (s: Store, a: CommandArgs) async throws -> Any in
                let id = window(s, a)
                let r = s.editWindow(["op": "command", "name": name, "args": a.raw], in: id)
                if let e = r["refused"] as? String { throw ControlError(e) }
                // A chart selected in another window: that window is the live one.
                if name == "select_chart", let i = s.windowIndex(id) { s.activate(window: id, cell: s.chartWindows[i].active) }
                return r["result"] ?? NSNull()
            })
        }
        c.append(AppCommand(name: "list_windows") { (s: Store, _: CommandArgs) async throws -> Any in
            s.chartWindows.map { s.readWindow("info", in: $0.id) ?? NSNull() }
        })
        c.append(AppCommand(name: "new_window") { (s: Store, _: CommandArgs) async throws -> Any in
            guard let open = s.openWindowAction else { throw ControlError(W("noWindowToOpenFrom")) }
            let id = s.newWindowState(); open(id)
            return ["window": s.chartWindows.count]
        })
        c.append(AppCommand(name: "sync_status") { (_: Store, _: CommandArgs) async throws -> Any in
            CloudSync.shared.status
        })
        c.append(AppCommand(name: "sync_now") { (_: Store, _: CommandArgs) async throws -> Any in
            guard CloudSync.shared.enabled else { throw ControlError(W("syncIsOff")) }
            let c = await CloudSync.shared.syncNow()
            if CloudSync.shared.state == .error, let e = CloudSync.shared.lastError { throw ControlError(e) }
            return CloudSync.shared.status.merging(["changes": c]) { $1 }
        })
        c.append(AppCommand(name: "set_sync_enabled") { (_: Store, a: CommandArgs) async throws -> Any in
            CloudSync.shared.setEnabled(a.bool("enabled") ?? false)
            return CloudSync.shared.status
        })
        c.append(AppCommand(name: "export_settings") { (_: Store, a: CommandArgs) async throws -> Any in
            let u = URL(fileURLWithPath: (try a.string("path") as NSString).expandingTildeInPath)
            try CloudSync.shared.exportBundle().write(to: u, options: .atomic)
            return ["path": u.path]
        })
        c.append(AppCommand(name: "import_settings") { (_: Store, a: CommandArgs) async throws -> Any in
            let u = URL(fileURLWithPath: (try a.string("path") as NSString).expandingTildeInPath)
            return ["changed": try CloudSync.shared.importBundle(Data(contentsOf: u)).changed]
        })
        c.append(AppCommand(name: "list_tabs") { (s: Store, _: CommandArgs) async throws -> Any in
            WindowTracker.syncTabGroups(s)
            var groups: [[String: Any]] = [], seen = Set<UUID>()
            for (n, w) in s.chartWindows.enumerated() where !seen.contains(w.id) {
                let mates = s.chartWindows.enumerated().filter { $0.element.id == w.id || (w.tabGroup != nil && $0.element.tabGroup == w.tabGroup) }
                mates.forEach { seen.insert($0.element.id) }
                let shown = mates.first { WindowTracker.nsWindow($0.element.id)?.tabGroup?.selectedWindow === WindowTracker.nsWindow($0.element.id) }
                groups.append(["tabs": mates.map { m -> [String: Any] in
                    let ns = WindowTracker.nsWindow(m.element.id)
                    return ["window": m.offset + 1, "title": ns?.title ?? "", "key": ns?.isKeyWindow ?? false] },
                               "showing": (shown ?? mates.first).map { $0.offset + 1 } ?? n + 1])
            }
            return groups
        })
        c.append(AppCommand(name: "new_tab") { (s: Store, a: CommandArgs) async throws -> Any in
            guard let open = s.openWindowAction else { throw ControlError(W("noWindowToOpenFrom")) }
            let parent = window(s, a)
            let id = s.newTabState(parent: parent)
            if let sym = a.optString("symbol"), let i = s.windowIndex(id) {
                for k in s.chartWindows[i].cells.indices { s.chartWindows[i].cells[k].symbol = sym }
            }
            open(id)
            try? await Task.sleep(for: .milliseconds(400))
            if let i = s.windowIndex(id) { s.activate(window: id, cell: s.chartWindows[i].active) }
            return ["window": (s.windowIndex(id) ?? 0) + 1]
        })
        c.append(AppCommand(name: "select_tab") { (s: Store, a: CommandArgs) async throws -> Any in
            let id = window(s, a)
            guard let ns = WindowTracker.nsWindow(id) else { throw ControlError(W("windowNotOpen")) }
            ns.tabGroup?.selectedWindow = ns
            ns.makeKeyAndOrderFront(nil)
            if let i = s.windowIndex(id) { s.activate(window: id, cell: s.chartWindows[i].active) }
            return ["window": a.int("window") ?? 0]
        })
        c.append(AppCommand(name: "close_tab") { (s: Store, a: CommandArgs) async throws -> Any in
            guard s.chartWindows.count > 1 else { throw ControlError(W("lastWindow")) }
            let id = window(s, a)
            WindowTracker.nsWindow(id)?.close()
            s.windowClosed(id)
            return ["windows": s.chartWindows.count]
        })
        c.append(AppCommand(name: "close_window") { (s: Store, a: CommandArgs) async throws -> Any in
            guard s.chartWindows.count > 1 else { throw ControlError(W("lastWindow")) }
            let id = window(s, a)
            (WindowTracker.nsWindow(id) ?? NSApp.windows.first { $0.isVisible && $0.identifier?.rawValue.contains(id.uuidString) == true })?.close()
            s.windowClosed(id)
            return ["windows": s.chartWindows.count]
        })
        // State and data
        c.append(AppCommand(name: "screenshot") { (_: Store, _: CommandArgs) async throws -> Any in
            guard let png = windowPNG() else { throw ControlError(W("noWindowToCapture")) }
            return ["image_png_base64": png.base64EncodedString()]
        })

        // Panels and settings
        c.append(AppCommand(name: "open_panel") { (s: Store, a: CommandArgs) async throws -> Any in
            let p = try a.string("panel")
            if let sym = a.optString("symbol"), s.selectedSymbol != sym { s.selectedSymbol = sym }
            if p == "search", let q = a.optString("query") { s.searchText = q }
            if let t = a.optString("tab") { LocalPrefs.shared.set(t, forKey: "fin.tab") }
            if p == "search" { s.showSearch = true } else if p == "settings" { s.settingsOpenRequest += 1 }
            if p == "screener" { s.screenerRequest = a.optString("query") }
            // Options without a symbol: on the builder's strategy (an agent's build_strategy for another symbol with
            // open false), as the Linux and Windows windows open on it.
            if p == "options", a.optString("symbol") == nil { showOptions(s); return p }
            s.openPanel(p)
            return p
        })
        c.append(AppCommand(name: "show_event_card") { (s: Store, a: CommandArgs) async throws -> Any in
            if a.bool("hide") == true { s.eventCardRequest = EventCardRequest(hide: true); return "closed" }
            var args: [String: String] = [:]
            for k in ["date", "type"] { args[k] = a.optString(k) }
            s.eventCardReply = nil
            s.eventCardRequest = EventCardRequest(args: args)
            // The live chart answers on its next update: what it opened, or why nothing (the bubbles in view).
            for _ in 0..<40 where s.eventCardReply == nil { try await Task.sleep(for: .milliseconds(50)) }
            if let shown = s.eventCardReply?["shown"] { return shown }
            throw ControlError(s.eventCardReply?["missing"] ?? W("noChartForCard"))
        })
        c.append(AppCommand(name: "open_settings") { (s: Store, a: CommandArgs) async throws -> Any in
            let win = NSApp.windows.first { $0.identifier?.rawValue == "chartizer.settings" }
            if a.bool("close") == true { win?.performClose(nil); return "closed" }
            if let r = a.optString("section").flatMap(SettingsSection.init(rawValue:)) { s.settingsSection = r }
            if let win, win.isVisible { win.makeKeyAndOrderFront(nil) } else { s.settingsOpenRequest += 1 }
            return ["section": s.settingsSection.rawValue]
        })
        return c
    }()

    /// Opens the Options window on the builder's strategy. The window shows the chart's symbol, so a strategy built for
    /// another one (build_strategy with symbol) puts that on the chart first, as load_strategy does.
    static func showOptions(_ s: Store) {
        let strategy = RustCore.call("optionsState", ["desk": s.options.id])?["strategy"] as? [String: Any]
        if let sym = strategy?["symbol"] as? String, !(strategy?["legs"] as? [Any] ?? []).isEmpty, s.selectedSymbol != sym { s.selectedSymbol = sym }
        s.openPanel("options")
    }

    /// Runs a command for an agent: the core checks the arguments and says who runs it; a change leaves an undo
    /// snapshot and shows a toast.
    static func run(_ name: String, _ args: [String: Any], store: Store) async throws -> Any {
        let c = try CoreControl.check(name, args, windows: store.chartWindows.count)
        if c.kind == "history" { return try CoreControl.runHistory(name, c.args, store: store) }
        let before: [String: Any]? = c.mutates ? store.snapshotForAgent() : nil
        let r: Any
        do {
            if let own = find(name) {
                r = try await own.run(store, CommandArgs(raw: c.args))
            } else if c.kind == "data" {
                r = try await CoreControl.runData(name, c.args, store: store)
            } else {
                r = try CoreControl.runOnChart(name, c.args, changing: c.mutates, store: store)
            }
        } catch {
            // A refused call (a value out of range, an unknown name) leaves no undo step.
            if let before { store.dropAgentSnapshot(ifUnchangedSince: before) }
            throw error
        }
        if c.mutates { store.agentToast = AgentToast(note: RustCore.call("agentNote", ["command": name]) ?? [:]) }
        return r
    }
}

/// PNG of the main window's content.
@MainActor func windowPNG() -> Data? {
    // The live chart's window; a panel can be wider than it.
    let shown = NSApp.windows.filter { ($0.isVisible || $0.level.rawValue < 0) && $0.contentView != nil && $0.sheetParent == nil }
    guard let main = ControlServer.shared.store.flatMap({ WindowTracker.nsWindow($0.liveWindow) }) ?? shown.max(by: { $0.frame.width < $1.frame.width }) else { return nil }
    // An open panel (Financials, Options, curve) is what's on screen: capture it instead.
    // Otherwise the window's layer tree, which also holds the chart's canvas (cacheDisplay leaves it blank).
    // A sheet attached to the window, else another window of the app in front of it (the portfolio panel).
    let w = main.attachedSheet
        ?? NSApp.orderedWindows.first { $0 !== main && WindowTracker.id(of: $0) == nil && $0.contentView != nil && ($0.isSheet || ($0.frame.width > 600 && $0.frame.height > 400)) }
        ?? main
    // A sheet: render its layer tree (content and title bar), which keeps materials and layer-drawn text
    // that cacheDisplay drops; works while the screen is locked, unlike a window-server capture.
    guard let v = w.contentView?.superview ?? w.contentView, let layer = v.layer else { return nil }
    let scale = w.backingScaleFactor, size = v.bounds.size
    guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(size.width * scale), pixelsHigh: Int(size.height * scale),
                                     bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                     bytesPerRow: 0, bitsPerPixel: 0),
          let ctx = NSGraphicsContext(bitmapImageRep: rep)?.cgContext else { return nil }
    ctx.setFillColor(NSColor.windowBackgroundColor.cgColor); ctx.fill(CGRect(origin: .zero, size: CGSize(width: size.width * scale, height: size.height * scale)))
    ctx.scaleBy(x: scale, y: scale)
    layer.render(in: ctx)
    // The chart canvases don't show in the layer tree: drawn offscreen and painted where they sit (main window only).
    if w === main {
        let id = WindowTracker.id(of: main), charts = ControlServer.shared.store?.chartWindows.first { $0.id == id }?.cellIDs ?? []
        for c in ChartCaptures.shared.images(scale: scale, charts: charts.map(\.uuidString)) {
            ctx.draw(c.image, in: CGRect(x: c.frame.minX, y: size.height - c.frame.maxY, width: c.frame.width, height: c.frame.height))
        }
    }
    return rep.representation(using: .png, properties: [:])
}

// MARK: - Local socket server

/// Newline-delimited JSON over a Unix socket in the app's settings folder (owner-only permissions):
/// {"command": "list"} -> {"ok": true, "result": [tools]}, {"command": "<name>", "args": {...}} -> {"ok": …, "result"|"error"}.
final class ControlServer: @unchecked Sendable {
    static let shared = ControlServer()
    static let socketPath: String = Platform.socketPath(env: ProcessInfo.processInfo.environment, bundleID: Bundle.main.bundleIdentifier)
    private var listenFD: Int32 = -1
    private let lock = NSLock()
    weak var store: Store?

    var isRunning: Bool { lock.lock(); defer { lock.unlock() }; return listenFD >= 0 }

    func setEnabled(_ on: Bool) {
        on ? start() : stop()
        if !on { _ = RustCore.call("controlStopped", [:]) }
    }

    func start() {
        lock.lock(); defer { lock.unlock() }
        guard listenFD < 0 else { return }
        let path = Self.socketPath
        try? FileManager.default.createDirectory(atPath: (path as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
        unlink(path)
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return }
        var addr = sockaddr_un(); addr.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8)
        guard bytes.count < MemoryLayout.size(ofValue: addr.sun_path) else { close(fd); return }
        withUnsafeMutableBytes(of: &addr.sun_path) { p in for (i, b) in bytes.enumerated() { p[i] = b }; p[bytes.count] = 0 }
        let ok = withUnsafePointer(to: &addr) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } }
        guard ok == 0 else { close(fd); return }
        chmod(path, 0o600)
        guard listen(fd, 4) == 0 else { close(fd); unlink(path); return }
        listenFD = fd
        Thread.detachNewThread { [weak self] in self?.acceptLoop(fd) }
    }

    func stop() {
        lock.lock(); defer { lock.unlock() }
        guard listenFD >= 0 else { return }
        close(listenFD); listenFD = -1
        unlink(Self.socketPath)
    }

    private func acceptLoop(_ fd: Int32) {
        while true {
            let c = accept(fd, nil, nil)
            if c < 0 { if isRunning { continue } else { return } }
            Thread.detachNewThread { [weak self] in self?.serve(c) }
        }
    }

    private func serve(_ c: Int32) {
        defer { close(c) }
        var buf = Data()
        var chunk = [UInt8](repeating: 0, count: 65536)
        while isRunning {
            let n = read(c, &chunk, chunk.count)
            if n <= 0 { return }
            buf.append(contentsOf: chunk[0..<n])
            while let nl = buf.firstIndex(of: 10) {
                let line = buf[buf.startIndex..<nl]
                buf.removeSubrange(buf.startIndex...nl)
                var out = respond(Data(line))
                out.append(10)
                out.withUnsafeBytes { p in
                    var off = 0
                    while off < out.count { let w = write(c, p.baseAddress! + off, out.count - off); if w <= 0 { return }; off += w }
                }
            }
        }
    }

    private func respond(_ line: Data) -> Data {
        func encode(_ o: [String: Any]) -> Data { (try? JSONSerialization.data(withJSONObject: o)) ?? Data("{\"ok\":false}".utf8) }
        guard let req = try? JSONSerialization.jsonObject(with: line) as? [String: Any], let cmd = req["command"] as? String else {
            return encode(["ok": false, "error": W("badRequest")])
        }
        let args = req["args"] as? [String: Any] ?? [:]
        let sem = DispatchSemaphore(value: 0)
        nonisolated(unsafe) var result: [String: Any] = [:]
        Task { @MainActor in
            if cmd == "list" {
                result = ["ok": true, "result": CoreControl.tools]
            } else if let store = ControlServer.shared.store {
                do {
                    let r = try await AppCommands.run(cmd, args, store: store)
                    result = JSONSerialization.isValidJSONObject(["r": r]) ? ["ok": true, "result": r] : ["ok": true, "result": String(describing: r)]
                } catch { result = ["ok": false, "error": String(describing: error)] }
            } else { result = ["ok": false, "error": W("appNotReady")] }
            sem.signal()
        }
        if sem.wait(timeout: .now() + 60) == .timedOut { return encode(["ok": false, "error": W("timedOut")]) }
        return encode(result)
    }
}
