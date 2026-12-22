import SwiftUI

/// The futures curve window: price of each listed contract month, today and 1W / 1M / 3M / 1Y ago. The core loads the
/// contracts and answers with everything shown (curve_view.rs `view`); this draws it.
struct FuturesCurveView: View {
    let symbol: String
    @StateVar private var loaded = false
    @StateVar private var overlays = ProcessInfo.processInfo.environment["CHARTIZER_CURVE_OVERLAYS"] ?? LocalPrefs.shared.string("curve.overlays")
    @StateVar private var hoverX: CGFloat?
    @StateVar private var size = CGSize(width: 860, height: 300)
    @Environment(\.colorScheme) private var scheme

    /// The window's content: the titles alone until the contracts are here, then a redraw of what is loaded.
    private var page: FinPage {
        var a: [String: Any] = ["symbol": symbol, "overlays": overlays, "w": size.width, "h": size.height, "dark": scheme == .dark, "again": true, "head": !loaded]
        if let hoverX { a["hover"] = hoverX }
        return FinPage(RustCore.call("curveView", a) ?? [:])
    }

    var body: some View {
        let page = page
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                PanelCloseButton()
                PanelSymbolSwitcher(symbol: symbol) {
                    Text(page.string("title") ?? SymbolMap.display(symbol)).font(.title3.weight(.semibold))
                        .lineLimit(1).minimumScaleFactor(0.7)
                }
                Text(page.string("subtitle") ?? "").foregroundStyle(.secondary).lineLimit(1)
                Spacer()
            }
            if !loaded {
                ProgressView(W("curveLoading")).frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let empty = page.string("empty") {
                Text(empty).foregroundStyle(.secondary).frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                summary(page.rows("summary"))
                overlayPicker(page).font(.callout)
                chart(page).frame(height: 300)
                table(FinPage(page.v["table"] as? [String: Any] ?? [:]))
                Text(page.string("source") ?? "").font(.caption).foregroundStyle(.secondary)
            }
        }
        .padding(16)
        .sheetSize(width: 900, height: 760)
        .task(id: symbol) {
            loaded = false
            _ = await RustData.reply("curveView", ["symbol": symbol])
            if !Task.isCancelled { loaded = true }
        }
    }

    /// A cell's text ([text, color hex or null]); one without a color is `plain`.
    private func cell(_ c: [Any], plain: Color = .primary) -> some View {
        Text(c.first as? String ?? "").foregroundStyle((c.last as? String).flatMap { c.count > 1 ? Color(hex: $0) : nil } ?? plain)
    }

    private func summary(_ tiles: [[Any]]) -> some View {
        let grid = !Platform.isMac ? [GridItem(.adaptive(minimum: 150), alignment: .topLeading)]
                                    : Array(repeating: GridItem(.fixed(190), spacing: 28, alignment: .topLeading), count: tiles.count)
        return LazyVGrid(columns: grid, alignment: .leading, spacing: 10) {
            ForEach(tiles.indices, id: \.self) { i in
                VStack(alignment: .leading, spacing: 2) {
                    Text(tiles[i][0] as? String ?? "").font(.caption).foregroundStyle(.secondary)
                    cell(Array(tiles[i][1...2])).font(.system(size: 15, weight: .semibold)).monospacedDigit()
                }
                .help(tiles[i][3] as? String ?? "")
            }
        }
    }

    private func chart(_ page: FinPage) -> some View {
        ZStack(alignment: .topLeading) {
            Canvas { ctx, _ in DrawListPainter.paint(ctx, ops: page.string("ops") ?? "[]") }
            if let hoverX, let t = page.v["tip"] as? [String: Any] {
                let tip = FinPage(t), lines = tip.rows("lines")
                VStack(alignment: .leading, spacing: 2) {
                    Text(tip.string("title") ?? "").font(.caption.weight(.semibold))
                    ForEach(lines.indices, id: \.self) { cell(lines[$0]) }
                }
                .font(.caption.monospacedDigit())
                .padding(6)
                .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 6))
                .fixedSize()
                .offset(x: min(max(0, hoverX + 10), size.width - (page.double("axisWidth") ?? 0) - 170), y: 14)
                .allowsHitTesting(false)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .onGeometryChange(for: CGSize.self, of: \.size) { size = $0 }
        .contentShape(Rectangle())
        .onContinuousHover { phase in
            if case .active(let p) = phase { hoverX = p.x } else { hoverX = nil }
        }
        #if os(iOS)
        // A tap or a drag shows a contract's numbers; they stay when the finger lifts.
        .gesture(DragGesture(minimumDistance: 0).onChanged { hoverX = $0.location.x })
        #endif
    }

    /// Checkboxes on the Mac; on iOS, chips that scroll sideways, tap to show or hide.
    @ViewBuilder private func overlayPicker(_ page: FinPage) -> some View {
        let today = dot(FinPage(page.v["today"] as? [String: Any] ?? [:]))
        let choices = page.list("overlays")
        #if os(macOS)
        HStack(spacing: 14) {
            today
            ForEach(choices.indices, id: \.self) { i in
                Toggle(isOn: Binding(get: { choices[i].bool("on") }, set: { _ in toggle(choices[i]) })) { dot(choices[i]) }.checkboxStyle()
            }
            Spacer()
        }
        #else
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                today.padding(.trailing, 4)
                ForEach(choices.indices, id: \.self) { i in
                    let color = Color(hex: choices[i].string("color") ?? ""), on = choices[i].bool("on")
                    Button { toggle(choices[i]) } label: {
                        dot(choices[i])
                            .padding(.horizontal, 10).padding(.vertical, 5)
                            .background(Capsule().fill(on ? color.opacity(0.18) : Color.secondary.opacity(0.08)))
                            .overlay(Capsule().stroke(on ? color : .clear))
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        #endif
    }

    private func dot(_ o: FinPage) -> some View {
        HStack(spacing: 4) { Circle().fill(Color(hex: o.string("color") ?? "")).frame(width: 8, height: 8); Text(o.string("title") ?? "") }
    }

    private func toggle(_ o: FinPage) {
        guard let next = RustCore.call("curveToggle", ["overlays": overlays, "id": o.string("id") ?? ""])?["overlays"] as? String else { return }
        overlays = next
        LocalPrefs.shared.set(next, forKey: "curve.overlays")
    }

    private func table(_ t: FinPage) -> some View {
        let columns = t.strings("columns"), rows = t.list("rows")
        return ScrollView(!Platform.isMac ? [.vertical, .horizontal] : .vertical) {
            Grid(alignment: .trailing, horizontalSpacing: 18, verticalSpacing: 3) {
                GridRow {
                    // Contract and symbol from the left, the numbers from the right.
                    ForEach(columns.indices, id: \.self) { i in Text(columns[i]).gridColumnAlignment(i < 2 ? .leading : .trailing) }
                }
                .font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                ForEach(rows.indices, id: \.self) { i in
                    GridRow {
                        Text(rows[i].string("label") ?? "").fontWeight(.medium).lineLimit(1)
                        Text(rows[i].string("symbol") ?? "").foregroundStyle(.secondary).lineLimit(1)
                        Text(rows[i].string("last") ?? "")
                        let vs = rows[i].rows("vs")
                        ForEach(vs.indices, id: \.self) { cell(vs[$0], plain: .secondary) }
                    }
                }
            }
            .font(.system(size: 11).monospacedDigit())
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
