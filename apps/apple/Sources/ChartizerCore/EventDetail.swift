import SwiftUI

/// The card of an E / D bubble (pages.rs `eventCard`): what is known at once, then with the financials loaded.
struct EventCard: View {
    let card: [String: Any]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text(card.text("title")).font(.headline).foregroundStyle(Color(hex: card.text("color")))
                if let side = card.textOrNil("side") { Text(side).font(.headline).foregroundStyle(.secondary) }
            }
            if let sub = card.textOrNil("subtitle") { Text(sub).font(.caption).foregroundStyle(.secondary) }
            ForEach(Array(card.list("sections").enumerated()), id: \.offset) { _, s in
                Divider()
                if let h = s.textOrNil("heading") { Text(h).font(.subheadline.weight(.semibold)) }
                ForEach(Array(s.rows("rows").enumerated()), id: \.offset) { _, r in
                    HStack {
                        Text(r.said(0)).foregroundStyle(.secondary)
                        Spacer()
                        Text(r.said(1)).monospacedDigit().foregroundStyle(r.color(2) ?? .primary)
                    }
                }
            }
            if card.on("loading") { ProgressView().controlSize(.small) }
            ForEach(card.texts("notes"), id: \.self) { Text($0).font(.caption2).foregroundStyle(.secondary) }
        }
        .font(.system(size: 12))
        .padding(12)
        .frame(width: 270, alignment: .leading)
    }
}
