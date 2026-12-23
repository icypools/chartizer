import ScreenCaptureKit
import SwiftUI

/// AI control is the core's (serve.rs, agent.rs): the server, the tools, what they do and the steps to undo. What needs a
/// native window or panel comes with its news and is done here.
@MainActor enum AppCommands {
    static func run(_ ask: [String: Any]) {
        let s = Core.shared.known(ask.text("window")) ?? Core.shared.front, page = ask.text("page")
        let id = ask["id"] ?? NSNull()
        let settings = NSApp.windows.first { $0.identifier?.rawValue == "chartizer.settings" }
        switch ask.text("do") {
        case "screenshot":
            // Settings when it is open, unless the person is at the chart: a window of its own here, over the chart elsewhere.
            Task {
                let main = WindowTracker.nsWindow(s.id)
                let png = await picture(of: settings?.isVisible == true && main?.isKeyWindow != true ? settings : main)
                RustCore.answer("controlDone", png.map { ["id": id, "result": ["image_png_base64": $0.base64EncodedString()]] } ?? ["id": id, "error": W("noWindowToCapture")])
            }
            return
        case "close":
            if page.isEmpty { s.closePanels() }
            settings?.performClose(nil)
        case _ where page == "settings" && settings?.isVisible == true: settings?.makeKeyAndOrderFront(nil)
        default: s.open(page, ask)
        }
        RustCore.answer("controlDone", ["id": id])
    }
}

/// A window as the system shows it, with the panel open over it. Its own windows an app may capture without a permission;
/// while the display sleeps the system shows none, and the window draws itself.
@MainActor private func picture(of w: NSWindow?) async -> Data? {
    guard let w else { return nil }
    if #available(macOS 14.4, *), let shown = try? await SCShareableContent.currentProcess.windows.first(where: { $0.windowID == CGWindowID(w.windowNumber) }) {
        let filter = SCContentFilter(desktopIndependentWindow: shown), config = SCStreamConfiguration()
        config.width = Int(filter.contentRect.width * CGFloat(filter.pointPixelScale))
        config.height = Int(filter.contentRect.height * CGFloat(filter.pointPixelScale))
        config.showsCursor = false
        config.ignoreShadowsSingleWindow = true
        if let image = try? await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config) {
            return NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
        }
    }
    // Its parts, then the whole over them, which leaves the chart's place empty.
    func drawn(_ v: NSView) -> NSBitmapImageRep? {
        let rep = v.bitmapImageRepForCachingDisplay(in: v.bounds)
        if let rep { v.cacheDisplay(in: v.bounds, to: rep) }
        return rep
    }
    guard let content = (w.attachedSheet ?? w).contentView, let frame = content.superview, let all = frame.bitmapImageRepForCachingDisplay(in: frame.bounds) else { return nil }
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: all)
    w.effectiveAppearance.performAsCurrentDrawingAppearance { NSColor.windowBackgroundColor.setFill(); frame.bounds.fill() }
    for v in content.subviews + [frame] { drawn(v)?.draw(in: v.convert(v.bounds, to: frame), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil) }
    NSGraphicsContext.restoreGraphicsState()
    return all.representation(using: .png, properties: [:])
}
