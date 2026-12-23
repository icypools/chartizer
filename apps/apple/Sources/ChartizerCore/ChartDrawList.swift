import Foundation
import SwiftUI
import ChartizerFFI

// A chart of the core's (charts.rs) by its number: its commands, its crosshair, and its draw list painted with this
// platform's text and paths, as Linux, Windows and Android do.
extension CoreChart {
    /// A session command (session.rs `command`) and its answer.
    @discardableResult func command(_ args: [String: Any]) -> [String: Any] { command(any: args) as? [String: Any] ?? [:] }

    /// `command` for an answer that may be a list.
    func command(any args: [String: Any]) -> Any? {
        RustCore.text(args).flatMap { t in RustCore.value(t.withCString { cz_chart_command(number, $0) }) }
    }

    /// The crosshair (nil: none).
    func hover(_ p: CGPoint?) { cz_chart_hover(number, Double(p?.x ?? -1), Double(p?.y ?? -1)) }

    /// How much further than `base` something at `top..<top + height` of a chart at `x` starts, to clear the drawing tools
    /// (the core's legend.rs `inset`).
    func legendInset(tools r: CGRect, x: CGFloat, base: CGFloat, top: CGFloat, height: CGFloat) -> CGFloat {
        guard r != .zero else { return 0 }
        let a = command(["cmd": "legendInset", "tools": ["x": r.minX, "y": r.minY, "w": r.width, "h": r.height],
                         "x": x, "base": base, "top": top, "height": height])
        return (a["left"] as? Double).map { CGFloat($0) - base } ?? 0
    }

    func paint(_ ctx: GraphicsContext, _ size: CGSize) {
        DrawListPainter.measuring = ctx
        defer { DrawListPainter.measuring = nil }
        cz_chart_set_dark(number, ThemeState.shared.systemDark ? 1 : 0)
        guard let d = cz_chart_draw(number, size.width, size.height) else { return }
        DrawListPainter.paint(ctx, d)
    }
}

/// Paints a core draw list (swift_chart.rs `encode`) with SwiftUI's canvas.
enum DrawListPainter {
    /// The context being painted, which measures the core's labels while it renders.
    nonisolated(unsafe) static var measuring: GraphicsContext?

    /// The core measures text through `measure` from now on.
    static func install() { cz_set_text_measure(measureCallback) }

    static func font(size: Double, weight: Int, face: Int) -> Font {
        let w: Font.Weight
        switch weight {
        case 1: w = .medium
        case 2: w = .semibold
        case 3: w = .bold
        default: w = .regular
        }
        switch face {
        case 2: return .system(size: size, weight: w, design: .monospaced)
        case 1: return .system(size: size, weight: w).monospacedDigit()
        default: return .system(size: size, weight: w)
        }
    }

    /// A text's size, resolved in the context being painted.
    static func measure(_ s: String, size: Double, weight: Int, face: Int) -> CGSize {
        let f = font(size: size, weight: weight, face: face)
        // (The core measures on threads of its own too.)
        if Thread.isMainThread, let ctx = measuring {
            return ctx.resolve(Text(s).font(f)).measure(in: CGSize(width: 1000, height: 40))
        }
        // Only rendered while painting; the core's estimate otherwise.
        return CGSize(width: Double(s.count) * size * 0.6, height: (size * 1.2).rounded(.up))
    }

    /// Paints a draw list and frees it.
    static func paint(_ ctx: GraphicsContext, _ d: OpaquePointer) {
        defer { cz_drawlist_free(d) }
        var nn = 0, nt = 0
        guard let nums = cz_drawlist_nums(d, &nn) else { return }
        let text = cz_drawlist_text(d, &nt)
        paint(ctx, UnsafeBufferPointer(start: nums, count: nn), UnsafeBufferPointer(start: text, count: nt))
    }

    /// Paints the chart a window's core call answered ("ops").
    static func paint(_ ctx: GraphicsContext, ops: String) {
        guard let d = ops.withCString({ cz_drawlist_from_ops($0) }) else { return }
        paint(ctx, d)
    }

    static func paint(_ base: GraphicsContext, _ n: UnsafeBufferPointer<Double>, _ text: UnsafeBufferPointer<UInt8>) {
        var stack: [GraphicsContext] = [base]
        var i = 0
        func next() -> Double { let v = n[i]; i += 1; return v }
        func color() -> Color {
            let r = next(), g = next(), b = next(), a = next()
            return Color(red: r, green: g, blue: b).opacity(a)
        }
        func path() -> Path {
            var p = Path()
            let count = Int(next())
            for _ in 0..<count {
                switch Int(next()) {
                case 1: p.move(to: CGPoint(x: next(), y: next()))
                case 2: p.addLine(to: CGPoint(x: next(), y: next()))
                case 3: p.addRect(CGRect(x: next(), y: next(), width: next(), height: next()))
                case 4: p.addEllipse(in: CGRect(x: next(), y: next(), width: next(), height: next()))
                case 6:
                    let r = CGRect(x: next(), y: next(), width: next(), height: next()), k = next()
                    p.addRoundedRect(in: r, cornerSize: CGSize(width: k, height: k))
                default: p.closeSubpath()
                }
            }
            return p
        }
        while i < n.count {
            let ctx = stack[stack.count - 1]
            switch Int(next()) {
            case 1:
                let c = color()
                ctx.fill(path(), with: .color(c))
            case 2:
                let c = color(), w = next(), nd = Int(next())
                var dash: [CGFloat] = []
                for _ in 0..<nd { dash.append(CGFloat(next())) }
                ctx.stroke(path(), with: .color(c), style: StrokeStyle(lineWidth: w, dash: dash))
            case 3:
                let top = color(), bottom = color(), y0 = next(), y1 = next()
                ctx.fill(path(), with: .linearGradient(Gradient(colors: [top, bottom]), startPoint: CGPoint(x: 0, y: y0), endPoint: CGPoint(x: 0, y: y1)))
            case 4:
                let c = color(), x = next(), y = next(), ax = next(), ay = next(), size = next()
                let weight = Int(next()), face = Int(next())
                let start = Int(next()), len = Int(next())
                let s = String(decoding: UnsafeBufferPointer(rebasing: text[start..<start + len]), as: UTF8.self)
                let f = font(size: size, weight: weight, face: face)
                ctx.draw(Text(s).font(f).foregroundColor(c), at: CGPoint(x: x, y: y), anchor: UnitPoint(x: ax, y: ay))
            case 5:
                var c = ctx
                c.clip(to: Path(CGRect(x: next(), y: next(), width: next(), height: next())))
                stack.append(c)
            case 6:
                if stack.count > 1 { stack.removeLast() }
            default:
                return
            }
        }
    }
}

/// The measure the core calls (cz_set_text_measure): writes width and height.
private let measureCallback: @convention(c) (UnsafePointer<UInt8>?, Int, Double, Int32, Int32, UnsafeMutablePointer<Double>?) -> Void = { p, n, size, weight, face, out in
    guard let p, let out else { return }
    let s = String(decoding: UnsafeBufferPointer(start: p, count: n), as: UTF8.self)
    let sz = DrawListPainter.measure(s, size: size, weight: Int(weight), face: Int(face))
    out[0] = Double(sz.width)
    out[1] = Double(sz.height)
}
