import SwiftUI

/// What a quote reads as, from the core (format.rs `quote_text`): the price, the day's change ("+2.75%"), the header's
/// "+9.03 (+2.75%)", and the pre-market, after-hours or overnight price with its own move.
struct QuoteText: Equatable {
    let price: String, change: String, move: String
    /// 1 up, -1 down, 0 flat.
    let dir: Int
    let extLabel: String?, extPrice: String?, extChange: String?, extDir: Int
    var ext: String? { extLabel.flatMap { l in extPrice.map { "\(l) \($0)" } } }

    init?(_ r: [String: Any]) {
        guard let p = r["price"] as? String else { return nil }
        (price, change, move, dir) = (p, r.text("change"), r.text("move"), r["dir"] as? Int ?? 0)
        (extLabel, extPrice, extChange, extDir) = (r["extLabel"] as? String, r["extPrice"] as? String, r["extChange"] as? String, r["extDir"] as? Int ?? 0)
    }
}

/// One symbol's price as it reads now, observed by the views that show it alone.
@MainActor @Observable final class QuoteCell {
    private(set) var text: QuoteText?
    /// The name under the symbol, and the delay badge beside it.
    private(set) var name = ""
    /// The full name with the exchange, for the tooltip.
    private(set) var tip = ""
    private(set) var delay: FeedDelay?
    /// Why there will never be a price ("FRED key needed").
    private(set) var missing: String?
    /// Bumped when the core says a price is to flash.
    private(set) var flash = TickFlash()

    func show(_ row: [String: Any]) {
        let t = QuoteText(row), d = FeedDelay(row["delay"])
        if t != text { text = t }
        if name != row.text("name") { name = row.text("name") }
        if tip != row.text("tip") { tip = row.text("tip") }
        if d != delay { delay = d }
        if missing != row["missing"] as? String { missing = row["missing"] as? String }
    }
    func show(_ t: QuoteText?) { if t != text { text = t } }
    func tick(up: Bool) { flash = TickFlash(seq: flash.seq &+ 1, up: up) }
}

struct TickFlash: Equatable {
    var seq = 0
    var up = true

    /// The flash's look, the core's (stream.rs `flash`), told with the prices.
    struct Style {
        let up: Color, down: Color, strength: Double, half: Double, step: Duration
        init(_ d: [String: Any]) {
            up = Color(hex: d.text("up")); down = Color(hex: d.text("down"))
            strength = d.number("strength"); half = d.number("half"); step = .milliseconds(d.number("stepMs"))
        }
    }
    @MainActor static var style: Style?
}

/// Background flash on a price tick: full, half, gone. Three discrete steps instead of a per-frame animation: a smooth
/// fade re-rendered every display frame and cost ~10% CPU with a busy crypto list.
struct FlashBackground: ViewModifier {
    let flash: TickFlash
    /// A capsule (inside the toolbar's glass capsule), else a rounded rectangle like the selection highlight.
    var pill = false
    @StateVar private var level = 0.0
    func body(content: Content) -> some View {
        let color = TickFlash.style.map { (flash.up ? $0.up : $0.down).opacity($0.strength * level) } ?? .clear
        content
            .background {
                if pill {
                    Capsule().fill(color).padding(.horizontal, -7).padding(.vertical, -3)
                } else {
                    RoundedRectangle(cornerRadius: 6, style: .continuous).fill(color)
                        .padding(.horizontal, -4).padding(.vertical, -2)
                }
            }
            .task(id: flash.seq) {
                guard flash.seq > 0, let style = TickFlash.style else { return }
                level = 1
                try? await Task.sleep(for: style.step); if Task.isCancelled { return }
                level = style.half
                try? await Task.sleep(for: style.step); if Task.isCancelled { return }
                level = 0
            }
    }
}

extension View {
    func tickFlash(_ f: TickFlash, pill: Bool = false) -> some View { modifier(FlashBackground(flash: f, pill: pill)) }
}

/// A list row's price, with the extended hours' under it ("post 814.25") or why there is no price.
struct RowPrice: View {
    let cell: QuoteCell, small: Font
    var gap: CGFloat = 0
    var body: some View {
        VStack(alignment: .trailing, spacing: gap) {
            let t = cell.text
            Text(t?.price ?? "—").tickFlash(cell.flash)
            if let under = t == nil ? cell.missing : t?.ext { Text(under).foregroundStyle(.secondary).font(small).fixedSize() }
        }
        .monospacedDigit().lineLimit(1)
    }
}

/// Its day's change, with the extended hours' move against the day's close under it.
struct RowChange: View {
    let cell: QuoteCell, small: Font
    var gap: CGFloat = 0
    var body: some View {
        VStack(alignment: .trailing, spacing: gap) {
            let t = cell.text
            Text(t?.change ?? "").foregroundStyle(Color.move(t?.dir ?? 0))
            if let t, let x = t.extChange { Text(x).font(small).foregroundStyle(Color.move(t.extDir)) }
        }
        .monospacedDigit().lineLimit(1)
    }
}

/// Last price and change in the top bar.
struct TopQuote: View {
    let cell: QuoteCell
    /// 0 everything, 1 without extended hours, 2 the price only; nil picks what fits.
    var detail: Int? = nil
    var body: some View {
        if let d = detail { content(showChange: d < 2, showExt: d < 1) } else { fitting }
    }

    private var fitting: some View {
        // Drop the extended-hours part, then the change, rather than squeezing the rest of the bar.
        ViewThatFits(in: .horizontal) {
            content(showChange: true, showExt: true)
            content(showChange: true, showExt: false)
            content(showChange: false, showExt: false)
        }
    }

    private func content(showChange: Bool, showExt: Bool) -> some View {
        HStack(spacing: 8) {
            if let t = cell.text {
                Text(t.price).monospacedDigit().fontWeight(.semibold).tickFlash(cell.flash, pill: true)
                if showChange {
                    Text(t.move).monospacedDigit().foregroundStyle(Color.move(t.dir))
                }
                if showExt, let l = t.extLabel, let e = t.extPrice, let x = t.extChange {
                    Text(l).font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
                        .padding(.horizontal, 4).background(Capsule().fill(Color.secondary.opacity(0.15)))
                    Text(e).monospacedDigit()
                    Text(x).monospacedDigit().foregroundStyle(Color.move(t.extDir))
                }
            }
        }
        .lineLimit(1).fixedSize()
    }
}

/// A TopQuote for measuring its width off screen: it is given the price only when the text's shape changes (digits
/// count, signs, the extended-hours part), not with every tick, so the copies don't lay out again with each price.
struct TopQuoteMeasure: View {
    let cell: QuoteCell
    let detail: Int
    @StateVar private var copy = QuoteCell()

    var body: some View {
        TopQuote(cell: copy, detail: detail)
            .onChange(of: Self.shape(cell.text), initial: true) { copy.show(cell.text) }
    }

    /// The quote's texts with every digit as 0: equal shapes have equal widths (the digits are monospaced).
    static func shape(_ q: QuoteText?) -> String {
        guard let x = q else { return "" }
        let t = [x.price, x.move, x.ext ?? "", x.extChange ?? ""].joined(separator: "|")
        return String(t.map { $0.isNumber ? "0" : $0 })
    }
}

extension Color {
    private static let moves = RustCore.answer("moveColors")
    /// The core's green and red for a move, the orange of small marks and of what needs a look, and the yellow of a star
    /// (format.rs `move_colors`).
    static let up = Color(hex: moves.text("up")), down = Color(hex: moves.text("down")), mark = Color(hex: moves.text("mark"))
    static let warn = Color(hex: moves.text("warn")), star = Color(hex: moves.text("star"))
    private static let flat = (moves["flat"] as? [String: String] ?? [:]).mapValues { Color(hex: $0) }

    /// A move's color: the up green, the down red, or the theme's grey when flat.
    static func move(_ dir: Int) -> Color {
        dir > 0 ? up : dir < 0 ? down : flat[ThemeState.shared.current.dark ? "dark" : "light"] ?? .secondary
    }
}
