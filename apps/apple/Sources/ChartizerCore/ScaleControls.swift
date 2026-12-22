import SwiftUI

/// The chart's scale switches (the core's `scale` chips: % log invert ETH auto), floating over its bottom-right corner
/// as small glass capsules that blend into each other (Liquid Glass on macOS 26 / iOS 26; a material before).
struct ScaleControls: View {
    @Environment(Store.self) private var store
    /// The phone: larger to tap, and no "invert" (its chart menu has it).
    var compact = false

    var body: some View {
        GlassGroup(spacing: 6) {
            HStack(spacing: 4) {
                ForEach(store.chartAnswer(["cmd": "scale"]).list("chips").filter { !compact || $0.text("key") != "inverted" }, id: \.key) { chip($0) }
            }
        }
    }

    private func chip(_ c: [String: Any]) -> some View {
        let on = c["on"] as? Bool == true, label = c.text("label")
        return Button { store.edit(["cmd": "setScale", c.text("key"): !on]) } label: {
            Text(label).font(.system(size: compact ? 12 : 11, weight: .semibold))
                .foregroundStyle(on ? Color.white : Color.primary)
                .padding(.horizontal, compact ? 10 : 9).padding(.vertical, compact ? 6 : 4)
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .glassCapsule(interactive: true, tint: on ? .accentColor : nil)
        .help(c.text("tip"))
        .accessibilityLabel(label == "%" ? c.text("tip") : label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

private extension [String: Any] {
    var key: String { text("key") }
}
