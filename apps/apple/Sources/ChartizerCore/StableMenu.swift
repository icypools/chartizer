import SwiftUI

extension View {
    /// A right-click (long-press on iOS) menu of the core's items, which run by their ids. On the Mac it's a plain AppKit
    /// menu, built once when it opens: live price ticks and pointer moves re-render the chart many times a second, and a
    /// SwiftUI context menu whose view re-renders gets rebuilt while open (submenus close, items jump), so nothing can be
    /// picked.
    func stableContextMenu(_ items: @escaping () -> [[String: Any]], run: @escaping (String) -> Void) -> some View {
        #if os(macOS)
        overlay(RightClickCatcher(items: items, run: run))
        #else
        contextMenu { CoreMenuItems(items: items(), run: run) }
        #endif
    }
}

#if os(macOS)
private struct RightClickCatcher: NSViewRepresentable {
    let items: () -> [[String: Any]]
    let run: (String) -> Void
    func makeNSView(context: Context) -> CatcherView { let v = CatcherView(); updateNSView(v, context: context); return v }
    func updateNSView(_ v: CatcherView, context: Context) { (v.items, v.run) = (items, run) }

    final class CatcherView: NSView {
        var items: () -> [[String: Any]] = { [] }
        var run: (String) -> Void = { _ in }
        /// Only right clicks (and control-clicks) land here; everything else goes through to the view underneath.
        override func hitTest(_ point: NSPoint) -> NSView? {
            guard let e = NSApp.currentEvent else { return nil }
            let right = e.type == .rightMouseDown || e.type == .rightMouseUp
                || (e.type == .leftMouseDown && e.modifierFlags.contains(.control))
            return right ? super.hitTest(point) : nil
        }
        override func menu(for event: NSEvent) -> NSMenu? {
            let l = items()
            return l.isEmpty ? nil : build(l)
        }
        private func build(_ items: [[String: Any]]) -> NSMenu {
            let m = NSMenu(); m.autoenablesItems = false
            for it in items {
                guard !it.on("separator") else { m.addItem(.separator()); continue }
                let i = NSMenuItem(title: it.text("label"), action: #selector(picked), keyEquivalent: "")
                i.target = self; i.representedObject = it.id; i.isEnabled = it["enabled"] as? Bool != false
                if let s = CoreMenuItems.symbol(it) { i.image = NSImage(systemSymbolName: s, accessibilityDescription: nil) }
                if it["items"] != nil { i.submenu = build(it.list("items")) }
                m.addItem(i)
            }
            return m
        }
        @objc private func picked(_ i: NSMenuItem) { run(i.representedObject as? String ?? "") }
    }
}
#endif
