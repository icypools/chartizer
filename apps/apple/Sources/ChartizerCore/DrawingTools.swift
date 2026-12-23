import SwiftUI

/// A tool of the drawing rail, the core's (drawings.rs), with this system's symbol for it.
@MainActor struct DrawingTool: Identifiable {
    /// The saved name ("Trend line"); `title` is the one in menus and tooltips.
    let name: String, title: String
    /// What to do next, with the tool in hand on a touch screen.
    let hint: String
    /// The Mac's rail shows it; the rest are under More.
    let favorite: Bool
    nonisolated var id: String { name }

    static let all: [DrawingTool] = (Core.shared.front.chart.command(any: ["cmd": "tools"]) as? [[String: Any]] ?? []).map {
        DrawingTool(name: $0.text("name"), title: $0.text("title"), hint: $0.text("hint"), favorite: $0.on("favorite"))
    }
    var icon: String {
        switch name {
        case "Horizontal ray": "arrow.right"
        case "Trend line": "line.diagonal"
        case "Parallel channel": "equal"
        case "Date & price range": "arrow.up.and.down.square"
        case "Long position": "arrow.up.forward.square"
        case "Short position": "arrow.down.forward.square"
        case "Fib retracement": "line.3.horizontal"
        case "Horizontal line": "minus"
        case "Vertical line": "line.3.horizontal.decrease"
        case "Ray": "arrow.up.right"
        case "Rectangle": "rectangle"
        default: "pencil"
        }
    }
}

extension Store {
    /// The drawing tools' state (session.rs `drawState`): the tool in hand, the magnet, the lock, what is selected, the strip
    /// folded or not.
    var drawState: [String: Any] {
        _ = chart.drawn
        Core.shared.turn("prefs")
        return chartAnswer(["cmd": "drawState"])
    }
    /// Puts a tool in hand, or down again (nil: none).
    func pick(tool: String?) { if let tool { edit(["cmd": "setTool", "tool": tool]) } else { run("stopDrawing") } }
}

/// The selected drawing's color and Delete, in the drawing tools.
struct SelectedDrawingButtons: View {
    @Environment(Store.self) private var store
    /// `Store.drawState`.
    let state: [String: Any]
    let size: CGSize

    var body: some View {
        if state["selected"] is String {
            ColorPicker(W("drawingColor"), selection: Binding(get: { Color(hex: state.text("color")) }, set: { store.edit(["cmd": "setDrawingColor", "color": $0.hexString]) }),
                        supportsOpacity: false)
                .labelsHidden().help(W("drawingColor"))
            Button { store.run("deleteDrawing") } label: { Image(systemName: "delete.left").frame(width: size.width, height: size.height) }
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
        let w = r.width, t = w * 0.3, rad = w / 2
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
        return p
    }
}
