import SwiftUI
#if os(macOS)
import AppKit

/// For sheets: a click anywhere outside the sheet (on the main window) closes it, as does Esc.
struct DismissOnOutsideClick: ViewModifier {
    @Environment(\.dismiss) private var dismiss
    @StateVar private var monitor: Any?
    @StateVar private var host = WindowBox()

    final class WindowBox { weak var window: NSWindow? }

    func body(content: Content) -> some View {
        content
            .background(WindowGrabber(box: host))
            .background(Button("") { dismiss() }.keyboardShortcut(.cancelAction).opacity(0).frame(width: 0, height: 0))
            .onAppear {
                guard monitor == nil else { return }
                let box = host
                monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { e in
                    // Clicks on other windows (the chart window behind the sheet) close it; menus and popovers don't count.
                    if let mine = box.window, let w = e.window, w !== mine, w.attachedSheet === mine || mine.sheetParent === w {
                        DispatchQueue.main.async { dismiss() }
                        return nil
                    }
                    return e
                }
            }
            .onDisappear { if let m = monitor { NSEvent.removeMonitor(m); monitor = nil } }
    }

    private struct WindowGrabber: NSViewRepresentable {
        let box: WindowBox
        func makeNSView(context: Context) -> NSView {
            let v = NSView()
            DispatchQueue.main.async { box.window = v.window }
            return v
        }
        func updateNSView(_ v: NSView, context: Context) { if box.window == nil { box.window = v.window } }
    }
}

extension View {
    func dismissOnOutsideClick() -> some View { modifier(DismissOnOutsideClick()) }
}
#else
extension View {
    /// Sheets on iOS close with a swipe or their buttons.
    func dismissOnOutsideClick() -> some View { self }
}
#endif

/// The one way to close a panel (options, financials, futures curve…): an × in a glass circle at the top left of its
/// header, where the Mac puts a window's close button. Esc and a click outside close it too (Mac), a swipe down (iOS).
struct PanelCloseButton: View {
    @Environment(\.dismiss) private var dismiss
    var action: (() -> Void)? = nil
    var body: some View {
        Button { (action ?? { dismiss() })() } label: {
            Image(systemName: "xmark").font(.system(size: 11, weight: .bold)).frame(width: 24, height: 24)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
        .glassCircle()
        .keyboardShortcut(.cancelAction)
        .help("Close (Esc)")
        .accessibilityLabel(W("close"))
    }
}
