import SwiftUI

/// The card of an E / D bubble.
struct EventDetailView: View {
    /// The bubble (events.rs Spot::to_json).
    let spot: [String: Any]
    let symbol: String
    /// The card's words and numbers (fin_view.rs event_card): what is known at once, then with the financials loaded.
    @StateVar private var card: [String: Any] = [:]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text(card["title"] as? String ?? "").font(.headline).foregroundStyle(Color(hex: spot["color"] as? String ?? "#787B86"))
                if let side = card["side"] as? String { Text(side).font(.headline).foregroundStyle(.secondary) }
            }
            if let sub = card["subtitle"] as? String { Text(sub).font(.caption).foregroundStyle(.secondary) }
            ForEach(Array(ChartView.rows(card["sections"]).enumerated()), id: \.offset) { _, s in
                Divider()
                if let h = s["heading"] as? String { Text(h).font(.subheadline.weight(.semibold)) }
                ForEach(Array((s["rows"] as? [[Any]] ?? []).enumerated()), id: \.offset) { _, r in
                    HStack {
                        Text(r.first as? String ?? "").foregroundStyle(.secondary)
                        Spacer()
                        Text(r.count > 1 ? r[1] as? String ?? "" : "").monospacedDigit()
                            .foregroundStyle((r.last as? String).flatMap { r.count > 2 ? Color(hex: $0) : nil } ?? .primary)
                    }
                }
            }
            if card["loading"] as? Bool == true { ProgressView().controlSize(.small) }
            ForEach(card["notes"] as? [String] ?? [], id: \.self) { Text($0).font(.caption2).foregroundStyle(.secondary) }
        }
        .font(.system(size: 12))
        .padding(12)
        .frame(width: 270, alignment: .leading)
        .onAppear { card = RustCore.call("eventDetail", ["spot": spot, "symbol": symbol]) ?? [:] }
        .task {
            if let c = await RustData.reply("eventDetail", ["spot": spot, "symbol": symbol, "load": true]) { card = c }
        }
    }
}
