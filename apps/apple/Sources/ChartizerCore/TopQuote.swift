import SwiftUI

/// Last price and change in the top bar; observes only the selected symbol's quote.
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
            .onChange(of: Self.shape(cell.text), initial: true) { copy.symbol = cell.symbol; copy.quote = cell.quote }
    }

    /// The quote's texts with every digit as 0: equal shapes have equal widths (the digits are monospaced).
    static func shape(_ q: QuoteText?) -> String {
        guard let x = q else { return "" }
        let t = [x.price, x.move, x.ext ?? "", x.extChange ?? ""].joined(separator: "|")
        return String(t.map { $0.isNumber ? "0" : $0 })
    }
}
