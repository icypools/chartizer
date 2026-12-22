import SwiftUI

/// Magnet mode: drawing points snap to the nearest high, low, open or close of the bar under the pointer. The magnet
/// button switches it on for good (`Store.setMagnet`, prefs.json "draw.magnet"); on the Mac, holding ⌘ turns it the
/// other way for as long as the key is down.
@Observable @MainActor final class MagnetState {
    static let shared = MagnetState()
    /// ⌘ is down (fed by the Mac app's modifier-key monitor).
    var held = false
    private(set) var mode = LocalPrefs.shared.bool("draw.magnet")
    /// Snapping right now.
    var active: Bool { mode != held }

    func reload() { let m = LocalPrefs.shared.bool("draw.magnet"); if m != mode { mode = m } }
}

extension Store {
    func setMagnet(_ on: Bool) {
        edit(["cmd": "magnet", "on": on], undo: false)
        MagnetState.shared.reload()
    }

    /// A drawing tool picked (nil: none); the one already in hand is put down (session.rs `setTool`).
    func pickTool(_ tool: DrawingTool?) {
        let r = edit(["cmd": "setTool", "tool": tool?.name ?? NSNull()], undo: false)
        activeTool = DrawingTool.all.first { $0.name == r.text("tool") }
        chartTouched += 1
    }

    /// Escape: the tool in hand and its points go, and what is selected.
    func stopDrawing() {
        edit(["cmd": "escape"], undo: false)
        activeTool = nil
        chartTouched += 1
    }
}

/// The selected drawing's color and Delete, in the drawing tools. `state`: the session's "drawState".
struct SelectedDrawingButtons: View {
    @Environment(Store.self) private var store
    let state: [String: Any]
    let size: CGSize

    var body: some View {
        if state["selected"] is String {
            ColorPicker(W("drawingColor"), selection: Binding(get: { Color(hex: state.text("color")) }, set: { store.edit(["cmd": "setDrawingColor", "color": $0.hexString]) }),
                        supportsOpacity: false)
                .labelsHidden().help(W("drawingColor"))
            Button { store.runMenu("deleteDrawing") } label: { Image(systemName: "delete.left").frame(width: size.width, height: size.height) }
                .help(W("deleteDrawingHelp")).accessibilityLabel(W("deleteDrawing"))
        }
    }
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
