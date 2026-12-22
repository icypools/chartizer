import SwiftUI

/// What a quote shows, from the core (format.rs `quote_text`), the same text and directions on every platform: the
/// price, the day's change ("+2.75%", "0.00%" when it rounds to nothing), the top quote's "+9.03 (+2.75%)", and the
/// pre-market, after-hours or overnight price with its own move.
struct QuoteText: Equatable {
    var price = "–", change = "", move = ""
    /// 1 up, -1 down, 0 flat.
    var dir = 0
    var extLabel: String?, extPrice: String?, extChange: String?
    var extDir = 0
    var ext: String? { extLabel.flatMap { l in extPrice.map { "\(l) \($0)" } } }
}

extension QuoteCell {
    /// This quote's text (memoized: rows draw it on every tick of every row).
    var text: QuoteText? { quote.map { QuoteTextCache.shared.text($0, symbol) } }
}

final class QuoteTextCache: @unchecked Sendable {
    static let shared = QuoteTextCache()
    private let lock = NSLock()
    private var memo: [String: QuoteText] = [:]

    func text(_ q: Quote, _ symbol: String) -> QuoteText {
        let key = "\(symbol)|\(q.price)|\(q.previousClose)|\(q.ext ?? .nan)|\(q.extLabel ?? "")"
        lock.lock(); defer { lock.unlock() }
        if let t = memo[key] { return t }
        var args: [Any] = [q.price, q.previousClose]
        if let e = q.ext, let l = q.extLabel { args += [e, l] }
        let r = RustCore.call("quoteText", ["q": args, "symbol": symbol]) ?? [:]
        let t = QuoteText(price: r["price"] as? String ?? "", change: r["change"] as? String ?? "",
                          move: r["move"] as? String ?? "", dir: r["dir"] as? Int ?? 0,
                          extLabel: r["extLabel"] as? String, extPrice: r["extPrice"] as? String,
                          extChange: r["extChange"] as? String, extDir: r["extDir"] as? Int ?? 0)
        if memo.count > 4000 { memo.removeAll(keepingCapacity: true) }
        memo[key] = t
        return t
    }
}

extension Color {
    /// The core's green and red for a move, the orange of small marks and the yellow of a star (format.rs `move_colors`).
    static let up = moveColor("up"), down = moveColor("down"), mark = moveColor("mark"), star = moveColor("star")
    private static func moveColor(_ k: String) -> Color { Color(hex: RustCore.call("moveColors", [:])?[k] as? String ?? "#787B86") }

    /// A move's color: the up green, the down red, or the secondary color when flat.
    static func move(_ dir: Int) -> Color {
        dir > 0 ? Color.up : dir < 0 ? Color.down : .secondary
    }
}
