import SwiftUI

// Futures curve (term structure): price of each listed contract month, today and 1W / 1M / 3M / 1Y ago.
// Data: Yahoo Finance per-contract tickers such as CLF27.NYM, GCG27.CMX, ZCH27.CBT, ESH27.CME (free, delayed).

struct CurveSpec: Sendable {
    let root: String
    let exchange: String      // Yahoo suffix: NYM, CMX, CBT, CME, NYB
    let name: String
    let months: [Int]         // listed contract months (1…12)
    let count: Int            // how many contracts to show

    static func of(_ raw: String) -> CurveSpec? { of(raw, now: Date()) }

    /// The curve a symbol charts: a root's continuous contract (CL1!), a spot / CFD alias (USOIL, XAUUSD), or whatever
    /// maps to a Yahoo front month (=F). The table is the core's (futures.rs: CURVES).
    static func of(_ raw: String, now: Date) -> CurveSpec? {
        var a = RustCore.clock(now)
        a["raw"] = raw
        guard let r = RustCore.call("curveSpec", a), let root = r["root"] as? String, let exchange = r["exchange"] as? String,
              let name = r["name"] as? String, let months = r["months"] as? [Int], let count = (r["count"] as? NSNumber)?.intValue else { return nil }
        return CurveSpec(root: root, exchange: exchange, name: name, months: months, count: count)
    }

    /// Contract months from the current month forward, e.g. CLF27.NYM.
    func contracts(from now: Date = Date()) -> [(symbol: String, month: Date)] {
        let r = RustCore.call("curveContracts", ["root": root, "t": RustCore.hex(now.timeIntervalSince1970)])
        let list = (r?["r"] as? [[Any]]) ?? []
        return list.compactMap { (e: [Any]) -> (symbol: String, month: Date)? in
            guard e.count == 2, let s = e[0] as? String, let m = RustCore.num(e[1]) else { return nil }
            return (s, Date(timeIntervalSince1970: m))
        }
    }
}

/// The curve's shape over its first 12 contracts, step by step: each adjacent spread (M1→M2, M2→M3, …) is up, down
/// or flat (within ±0.1% of price). Contango or backwardation when at least 75% of the non-flat steps agree, flat when
/// at least 75% of all steps are flat, otherwise mixed (humps, seasonal zig-zags). The core's (futures.rs).
struct CurveStructure {
    let label: String
    let up: Int, down: Int, flat: Int

    init(_ prices: [Double]) {
        let r = RustCore.curveStructure(prices)
        label = r?.label ?? "–"; up = r?.up ?? 0; down = r?.down ?? 0; flat = r?.flat ?? 0
    }
}

struct CurveContract: Identifiable, Sendable {
    var id: String { symbol }
    let symbol: String
    let month: Date
    let last: Double
    let closes: [(Date, Double)]      // daily, oldest first (about a year)

    /// "Mar '27".
    var label: String { (RustCore.call("curveLabel", ["t": RustCore.hex(month.timeIntervalSince1970)])?["r"] as? String) ?? "" }
}

/// What the curve window shows besides the drawing: the summary tiles, each contract's label and past closes, the
/// value axis, the hovered contract's numbers and the table cells. Colors are hex, "secondary", or nil for primary.
struct CurveModel {
    struct Cell { let text: String; let color: String? }
    struct Tile { let title: String; let value: String; let color: String?; let help: String }
    var tiles: [Tile] = []
    var labels: [String] = []
    /// Per overlay (FuturesCurveView.Overlay.allCases), per contract: its close that long ago.
    var past: [[Double?]] = []
    var lo = 0.0, hi = 1.0, ticks: [Double] = []
    /// Per contract: the tip's title, then its lines (Last, then each shown overlay).
    var tips: [[Cell]] = []
    /// Per contract: vs 1W / 1M / 3M / 1Y.
    var table: [[Cell]] = []

    /// The core's (curve_view.rs: model).
    static func make(_ cs: [CurveContract], shown: [FuturesCurveView.Overlay], now: Date) -> CurveModel {
        let list = cs.map { (c: CurveContract) -> [String: Any] in
            ["s": c.symbol, "m": RustCore.hex(c.month.timeIntervalSince1970), "l": RustCore.hex(c.last),
             "t": RustCore.enc(c.closes.map { $0.0.timeIntervalSince1970 }), "c": RustCore.enc(c.closes.map(\.1))]
        }
        let args: [String: Any] = ["contracts": list, "shown": shown.map(\.rawValue), "now": RustCore.hex(now.timeIntervalSince1970)]
        var m = CurveModel()
        // Shaped like an answer, so the view's lookups hold even without one.
        m.labels = cs.map { _ in "" }
        m.past = FuturesCurveView.Overlay.allCases.map { _ in cs.map { _ in nil } }
        m.tips = cs.map { (c: CurveContract) -> [Cell] in [Cell(text: c.symbol, color: nil)] }
        m.table = cs.map { _ in [] }
        guard let r = RustCore.call("curveModel", args) else { return m }
        func cells(_ v: Any?) -> [[Cell]] {
            let rows = (v as? [[[Any]]]) ?? []
            return rows.map { (row: [[Any]]) -> [Cell] in
                row.map { (c: [Any]) -> Cell in Cell(text: (c.first as? String) ?? "", color: c.count > 1 ? c[1] as? String : nil) }
            }
        }
        let tiles = (r["tiles"] as? [[Any]]) ?? []
        m.tiles = tiles.map { (t: [Any]) -> Tile in
            let text = { (k: Int) -> String in k < t.count ? (t[k] as? String) ?? "" : "" }
            return Tile(title: text(0), value: text(1), color: t.count > 2 ? t[2] as? String : nil, help: text(3))
        }
        m.labels = (r["labels"] as? [String]) ?? []
        let past = (r["past"] as? [[Any]]) ?? []
        m.past = past.map { (p: [Any]) -> [Double?] in p.map { RustCore.num($0) } }
        m.lo = RustCore.num(r["lo"]) ?? 0
        m.hi = RustCore.num(r["hi"]) ?? 1
        m.ticks = RustCore.dec(r["ticks"]) ?? []
        m.tips = cells(r["tips"])
        m.table = cells(r["table"])
        return m
    }
}

actor CurveProvider {
    static let shared = CurveProvider()
    private var cache: [String: (Date, [CurveContract])] = [:]

    func load(_ spec: CurveSpec) async -> [CurveContract] {
        if let (t, c) = cache[spec.root], Date().timeIntervalSince(t) < 300 { return c }
        let list = spec.contracts()
        var out: [CurveContract] = []
        // At most 6 requests in flight.
        for batch in stride(from: 0, to: list.count, by: 6) {
            let part = list[batch..<min(batch + 6, list.count)]
            await withTaskGroup(of: CurveContract?.self) { g in
                for c in part { g.addTask { await Self.fetch(c.symbol, month: c.month) } }
                for await r in g { if let r { out.append(r) } }
            }
        }
        out.sort { $0.month < $1.month }
        out = Array(out.prefix(spec.count))
        cache[spec.root] = (Date(), out)
        return out
    }

    private static func fetch(_ symbol: String, month: Date) async -> CurveContract? {
        // Fetched and read by chartizer-data (curve_contract): the daily closes and the settlement, nil for an
        // expired contract.
        let r = try? await RustData.call("curveContract", ["symbol": symbol, "month": RustCore.hex(month.timeIntervalSince1970)])
        guard let o = r?["c"] as? [String: Any], let last = RustCore.num(o["last"]) else { return nil }
        let closes: [(Date, Double)] = ((o["closes"] as? [[Any]]) ?? []).compactMap { p in
            guard p.count == 2, let t = RustCore.num(p[0]), let v = RustCore.num(p[1]) else { return nil }
            return (Date(timeIntervalSince1970: t), v)
        }
        return CurveContract(symbol: symbol, month: month, last: last, closes: closes)
    }
}

// MARK: - View

struct FuturesCurveView: View {
    let symbol: String
    @Environment(\.dismiss) private var dismiss
    @StateVar private var contracts: [CurveContract]?
    @StateVar private var overlays: Set<Overlay> = Set((ProcessInfo.processInfo.environment["CHARTIZER_CURVE_OVERLAYS"] ?? LocalPrefs.shared.string("curve.overlays"))
        .split(separator: ",").compactMap { Overlay(rawValue: String($0)) })
    @StateVar private var hover: Int?

    enum Overlay: String, CaseIterable, Hashable {
        case w1 = "1W", m1 = "1M", m3 = "3M", y1 = "1Y"
        var color: Color {
            switch self {
            case .w1: Color(hex: "#9598A1"); case .m1: Color(hex: "#9C27B0"); case .m3: Color(hex: "#00897B"); case .y1: Color(hex: "#FF9800")
            }
        }
        var title: String { switch self { case .w1: "1 week ago"; case .m1: "1 month ago"; case .m3: "3 months ago"; case .y1: "1 year ago" } }
    }

    private var spec: CurveSpec? { CurveSpec.of(symbol) }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                PanelCloseButton()
                PanelSymbolSwitcher(symbol: symbol) {
                    Text("\(spec?.name ?? SymbolMap.display(symbol)) Futures Curve").font(.title3.weight(.semibold))
                        .lineLimit(1).minimumScaleFactor(0.7)
                }
                Text(spec.map { "\($0.root) · \($0.exchange)" } ?? "").foregroundStyle(.secondary).lineLimit(1)
                Spacer()
            }
            if let contracts {
                if contracts.count < 2 {
                    Text("No contract prices available for this curve right now.").foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    let model = Self.model(contracts, shownOverlays)
                    summary(model)
                    overlayPicker.font(.callout)
                    chart(contracts, model).frame(height: 300)
                    table(contracts, model)
                    Text("Source: Yahoo Finance contract prices (delayed). Past curves use each contract's own close on that date; contracts that have expired since aren't available, so older curves start at today's front month.")
                        .font(.caption).foregroundStyle(.secondary)
                }
            } else {
                ProgressView("Loading contracts…").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding(16)
        .sheetSize(width: 900, height: 760)
        .task(id: symbol) {
            guard let spec else { contracts = []; return }
            contracts = await CurveProvider.shared.load(spec)
        }
    }

    private var shownOverlays: [Overlay] { Overlay.allCases.filter { overlays.contains($0) } }

    nonisolated(unsafe) private static var lastModel: (key: Int, model: CurveModel)?

    /// The model for these contracts and overlays, kept while they and the minute stay the same (hover redraws).
    private static func model(_ cs: [CurveContract], _ shown: [Overlay]) -> CurveModel {
        let now = Date()
        var h = Hasher()
        for c in cs { h.combine(c.symbol); h.combine(c.last); h.combine(c.closes.count); h.combine(c.closes.last?.0) }
        h.combine(shown)
        h.combine(Int(now.timeIntervalSince1970 / 60))
        let key = h.finalize()
        if let l = lastModel, l.key == key { return l.model }
        let m = CurveModel.make(cs, shown: shown, now: now)
        lastModel = (key, m)
        return m
    }

    private static func color(_ c: String?) -> Color {
        guard let c else { return .primary }
        return c == "secondary" ? .secondary : Color(hex: c)
    }

    private func summary(_ model: CurveModel) -> some View {
        let items = model.tiles
        let grid = Platform.isPhone ? [GridItem(.flexible(), alignment: .topLeading), GridItem(.flexible(), alignment: .topLeading)]
                                    : Array(repeating: GridItem(.fixed(190), spacing: 28, alignment: .topLeading), count: items.count)
        return LazyVGrid(columns: grid, alignment: .leading, spacing: 10) {
            ForEach(items, id: \.title) { (i: CurveModel.Tile) in
                VStack(alignment: .leading, spacing: 2) {
                    Text(i.title).font(.caption).foregroundStyle(.secondary)
                    Text(i.value).font(.system(size: 15, weight: .semibold)).monospacedDigit().foregroundStyle(Self.color(i.color))
                }
                .help(i.help)
            }
        }
    }

    private func chart(_ cs: [CurveContract], _ model: CurveModel) -> some View {
        GeometryReader { geo in
            let axisW: CGFloat = 64, top: CGFloat = 10, bottom: CGFloat = 20
            let plot = CGRect(x: 24, y: top, width: max(10, geo.size.width - axisW - 24), height: max(10, geo.size.height - top - bottom))
            let shown = shownOverlays
            let scale = (lo: model.lo, hi: model.hi, ticks: model.ticks)
            let n = cs.count
            let step = n > 1 ? plot.width / CGFloat(n - 1) : plot.width
            ZStack(alignment: .topLeading) {
                Canvas { ctx, _ in
                    func y(_ v: Double) -> CGFloat { plot.maxY - CGFloat((v - scale.lo) / (scale.hi - scale.lo)) * plot.height }
                    func x(_ i: Int) -> CGFloat { plot.minX + step * CGFloat(i) }
                    for t in scale.ticks where t >= scale.lo && t <= scale.hi {
                        var p = Path(); p.move(to: CGPoint(x: plot.minX, y: y(t))); p.addLine(to: CGPoint(x: plot.maxX, y: y(t)))
                        ctx.stroke(p, with: .color(Color.secondary.opacity(0.12)), lineWidth: 1)
                        ctx.draw(Text(fmt(t)).font(.system(size: 10).monospacedDigit()).foregroundColor(.secondary),
                                 at: CGPoint(x: plot.maxX + 8, y: y(t)), anchor: .leading)
                    }
                    func line(_ pts: [CGPoint], _ color: Color, width: CGFloat, dots: Bool) {
                        guard pts.count > 1 else { return }
                        var p = Path(); p.addLines(pts)
                        ctx.stroke(p, with: .color(color), lineWidth: width)
                        if dots { for pt in pts { ctx.fill(Path(ellipseIn: CGRect(x: pt.x - 3, y: pt.y - 3, width: 6, height: 6)), with: .color(color)) } }
                    }
                    for o in shown.reversed() {
                        let past = model.past[Overlay.allCases.firstIndex(of: o)!]
                        let pts = cs.indices.compactMap { (i: Int) -> CGPoint? in past[i].map { CGPoint(x: x(i), y: y($0)) } }
                        line(pts, o.color.opacity(0.85), width: 1.5, dots: true)
                    }
                    line(cs.indices.map { CGPoint(x: x($0), y: y(cs[$0].last)) }, Color(hex: "#2962FF"), width: 2.2, dots: true)
                    let every = max(1, Int(ceil(CGFloat(n) * 44 / plot.width)))
                    for i in cs.indices where i % every == 0 {
                        ctx.draw(Text(model.labels[i]).font(.system(size: 10)).foregroundColor(.secondary), at: CGPoint(x: x(i), y: plot.maxY + 11))
                    }
                    if let h = hover, h < n {
                        var p = Path(); p.move(to: CGPoint(x: x(h), y: top)); p.addLine(to: CGPoint(x: x(h), y: plot.maxY))
                        ctx.stroke(p, with: .color(Color.secondary.opacity(0.4)), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
                        ctx.fill(Path(ellipseIn: CGRect(x: x(h) - 5, y: y(cs[h].last) - 5, width: 10, height: 10)), with: .color(Color(hex: "#2962FF")))
                    }
                }
                if let h = hover, h < n {
                    let tip = model.tips[h]
                    VStack(alignment: .leading, spacing: 2) {
                        Text(tip[0].text).font(.caption.weight(.semibold))
                        ForEach(1..<tip.count, id: \.self) { (k: Int) in
                            Text(tip[k].text).foregroundStyle(Self.color(tip[k].color))
                        }
                    }
                    .font(.caption.monospacedDigit())
                    .padding(6)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 6))
                    .fixedSize()
                    .offset(x: min(max(0, plot.minX + step * CGFloat(h) + 10), plot.maxX - 170), y: top + 4)
                    .allowsHitTesting(false)
                }
            }
            .contentShape(Rectangle())
            .onContinuousHover { phase in
                switch phase {
                case .active(let p):
                    let i = Int(((p.x - plot.minX) / step).rounded())
                    hover = (0..<n).contains(i) ? i : nil
                case .ended: hover = nil
                }
            }
        }
    }

    private func setOverlay(_ o: Overlay, _ on: Bool) {
        if on { overlays.insert(o) } else { overlays.remove(o) }
        LocalPrefs.shared.set(Overlay.allCases.filter(overlays.contains).map(\.rawValue).joined(separator: ","), forKey: "curve.overlays")
    }

    /// Checkboxes on the Mac; on iOS, chips that scroll sideways ("1W" "1M" …), tap to show or hide.
    @ViewBuilder private var overlayPicker: some View {
        #if os(macOS)
        HStack(spacing: 14) {
            HStack(spacing: 4) { Circle().fill(Color(hex: "#2962FF")).frame(width: 8, height: 8); Text("Today") }
            ForEach(Overlay.allCases, id: \.self) { o in
                Toggle(isOn: Binding(get: { overlays.contains(o) }, set: { setOverlay(o, $0) })) {
                    HStack(spacing: 4) { Circle().fill(o.color).frame(width: 8, height: 8); Text(o.title) }
                }
                .checkboxStyle()
            }
            Spacer()
        }
        #else
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                HStack(spacing: 4) { Circle().fill(Color(hex: "#2962FF")).frame(width: 8, height: 8); Text("Today") }.padding(.trailing, 4)
                ForEach(Overlay.allCases, id: \.self) { o in
                    let on = overlays.contains(o)
                    Button { setOverlay(o, !on) } label: {
                        HStack(spacing: 4) { Circle().fill(o.color).frame(width: 8, height: 8); Text(o.title) }
                            .padding(.horizontal, 10).padding(.vertical, 5)
                            .background(Capsule().fill(on ? o.color.opacity(0.18) : Color.secondary.opacity(0.08)))
                            .overlay(Capsule().stroke(on ? o.color : .clear))
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        #endif
    }

    private func table(_ cs: [CurveContract], _ model: CurveModel) -> some View {
        ScrollView(Platform.isPhone ? [.vertical, .horizontal] : .vertical) {
            Grid(alignment: .trailing, horizontalSpacing: 18, verticalSpacing: 3) {
                GridRow {
                    Text("Contract").gridColumnAlignment(.leading)
                    Text("Symbol").gridColumnAlignment(.leading)
                    Text("Last")
                    ForEach(Overlay.allCases, id: \.self) { o in Text("vs \(o.rawValue)") }
                }
                .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                ForEach(cs.indices, id: \.self) { (i: Int) in
                    GridRow {
                        Text(model.labels[i]).fontWeight(.medium).lineLimit(1)
                        Text(cs[i].symbol).foregroundStyle(.secondary).lineLimit(1)
                        Text(fmt(cs[i].last))
                        ForEach(0..<model.table[i].count, id: \.self) { (k: Int) in
                            Text(model.table[i][k].text).foregroundStyle(Self.color(model.table[i][k].color))
                        }
                    }
                }
            }
            .font(.system(size: 11).monospacedDigit())
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
