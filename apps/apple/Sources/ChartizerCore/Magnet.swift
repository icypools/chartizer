import SwiftUI

/// Magnet mode: drawing points snap to the nearest high, low, open or close of the bar under the pointer.
/// On the Mac, holding ⌘ turns it on for as long as the key is down (or off, when magnet mode is switched on);
/// the magnet button in the drawing tools switches it on for good. Saved in prefs.json ("draw.magnet").
@Observable @MainActor final class MagnetState {
    static let shared = MagnetState()
    /// ⌘ is down (fed by the Mac app's modifier-key monitor).
    var held = false
    /// Switched on with the magnet button (or set_magnet_mode).
    var mode: Bool = LocalPrefs.shared.bool("draw.magnet") {
        didSet { if mode != oldValue { LocalPrefs.shared.set(mode, forKey: "draw.magnet") } }
    }
    /// Snapping right now: the mode, flipped while ⌘ is held.
    var active: Bool { mode != held }

    func reload() { let m = LocalPrefs.shared.bool("draw.magnet"); if m != mode { mode = m } }
}

/// A horseshoe magnet glyph (SF Symbols has none): two poles at the top, drawn in the current foreground style.
struct MagnetGlyph: View {
    var size: CGFloat = 15
    var body: some View {
        ZStack(alignment: .top) {
            MagnetShape().fill(.foreground)
            // The poles: a lighter band at each tip.
            HStack(spacing: 0) {
                Rectangle().frame(width: size * 0.3)
                Spacer(minLength: 0)
                Rectangle().frame(width: size * 0.3)
            }
            .frame(height: size * 0.2)
            .foregroundStyle(.background.opacity(0.55))
        }
        .frame(width: size * 0.8, height: size)
        .accessibilityHidden(true)
    }
}

private struct MagnetShape: Shape {
    func path(in r: CGRect) -> Path {
        let w = r.width, h = r.height, t = w * 0.3, rad = w / 2
        let c = CGPoint(x: r.minX + rad, y: r.maxY - rad)
        var p = Path()
        p.move(to: CGPoint(x: r.minX, y: r.minY))
        p.addLine(to: CGPoint(x: r.minX, y: c.y))
        p.addRelativeArc(center: c, radius: rad, startAngle: .degrees(180), delta: .degrees(-180))
        p.addLine(to: CGPoint(x: r.maxX, y: r.minY))
        p.addLine(to: CGPoint(x: r.maxX - t, y: r.minY))
        p.addLine(to: CGPoint(x: r.maxX - t, y: c.y))
        p.addRelativeArc(center: c, radius: rad - t, startAngle: .degrees(0), delta: .degrees(180))
        p.addLine(to: CGPoint(x: r.minX + t, y: r.minY))
        p.closeSubpath()
        _ = h
        return p
    }
}
