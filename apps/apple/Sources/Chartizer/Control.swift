import SwiftUI
import Darwin

// AI control: the core's command layer (agent.rs `control`: the tools, their checks, what they do and the steps to undo),
// served to the `chartizer-mcp` bridge (MCP over stdio) through a Unix socket that only this user can open, and only while
// Settings > "Allow AI Control (MCP)" is on (off by default). What needs a native window or panel is done here.

@MainActor enum AppCommands {
    /// What the core leaves to the app after a command, and the answer with it.
    static func run(_ app: [String: Any], _ r: [String: Any]) async -> [String: Any] {
        // A window the command made is there once the core's news has been read.
        let id = app.text("window")
        for _ in 0..<40 where !id.isEmpty && Core.shared.known(id) == nil { try? await Task.sleep(for: .milliseconds(50)) }
        let s = Core.shared.known(id) ?? Core.shared.front, args = app.object("args")
        switch app.text("command") {
        case "screenshot":
            guard let png = windowPNG() else { return ["ok": false, "error": W("noWindowToCapture")] }
            return r.merging(["result": ["image_png_base64": png.base64EncodedString()]]) { $1 }
        case "show_event_card":
            s.cardRequest = CardRequest(spot: args["spot"] as? [String: Any])
        case "open_settings":
            let win = NSApp.windows.first { $0.identifier?.rawValue == "chartizer.settings" }
            if args.on("close") { win?.performClose(nil); return r }
            if let to = args["section"] as? String { Core.shared.setPrefs(["settings.section": to]) }
            if let win, win.isVisible { win.makeKeyAndOrderFront(nil) } else { Core.shared.openSettings() }
        case "open_panel":
            switch args.text("panel") {
            case "search":
                if let q = args["query"] as? String { s.searchText = q }
                s.showSearch = true
            case "settings": Core.shared.openSettings()
            case let p:
                if let t = args["tab"] as? String { Core.shared.setPrefs(["fin.tab": t]) }
                s.openPanel(p, ["name": args.text("query")])
            }
        default:
            if app.on("open") { s.openPanel(app.text("panel"), ["builder": true]) }
        }
        return r
    }
}

/// PNG of the main window's content.
@MainActor func windowPNG() -> Data? {
    // The live chart's window; a panel can be wider than it.
    let shown = NSApp.windows.filter { ($0.isVisible || $0.level.rawValue < 0) && $0.contentView != nil && $0.sheetParent == nil }
    guard let main = WindowTracker.nsWindow(Core.shared.front.id) ?? shown.max(by: { $0.frame.width < $1.frame.width }) else { return nil }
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
        let charts = WindowTracker.id(of: main).flatMap(Core.shared.known)?.charts.map(\.cell) ?? []
        for c in ChartCaptures.shared.images(scale: scale, charts: charts) {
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

    var isRunning: Bool { lock.lock(); defer { lock.unlock() }; return listenFD >= 0 }

    func setEnabled(_ on: Bool) {
        on ? start() : stop()
        if !on { RustCore.answer("controlStopped") }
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
        let done = DispatchSemaphore(value: 0), ask = RustCore.Carried(["command": cmd, "args": req.object("args")]), answer = RustCore.Carried([:])
        Task {
            var r = await RustCore.later("control", ask.value)
            if let app = r.removeValue(forKey: "app") as? [String: Any] {
                let (a, b) = (RustCore.Carried(app), RustCore.Carried(r))
                r = await Task { @MainActor in RustCore.Carried(await AppCommands.run(a.value, b.value)) }.value.value
            }
            answer.value = r
            done.signal()
        }
        if done.wait(timeout: .now() + 60) == .timedOut { return encode(["ok": false, "error": W("timedOut")]) }
        return encode(answer.value)
    }
}
