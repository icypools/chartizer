import SwiftUI

/// AI control is the core's (serve.rs, agent.rs): the server, the tools, what they do and the steps to undo. What needs a
/// native window or panel comes with its news and is done here.
@MainActor enum AppCommands {
    static func run(_ ask: [String: Any]) {
        let s = Core.shared.known(ask.text("window")) ?? Core.shared.front, args = ask.object("args")
        var done: [String: Any] = ["id": ask["id"] ?? NSNull()]
        switch ask.text("command") {
        case "screenshot":
            if let png = windowPNG() { done["result"] = ["image_png_base64": png.base64EncodedString()] } else { done["error"] = W("noWindowToCapture") }
        case "open_settings":
            let win = NSApp.windows.first { $0.identifier?.rawValue == "chartizer.settings" }
            if args.on("close") { win?.performClose(nil) }
            else if let win, win.isVisible { win.makeKeyAndOrderFront(nil) }
            else { Core.shared.openSettings() }
        case "open_panel":
            switch args.text("panel") {
            case "search": s.search(args.text("query"))
            case "settings": Core.shared.openSettings()
            case let p: s.openPanel(p, ["name": args.text("query")])
            }
        default:
            if ask.on("open") { s.openPanel(ask.text("panel"), ["builder": true]) }
        }
        RustCore.answer("controlDone", done)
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
