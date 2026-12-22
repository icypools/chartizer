import SwiftUI

/// The chart's scale switches (% log invert ETH auto), floating over its bottom-right corner as small glass capsules
/// that blend into each other (Liquid Glass on macOS 26 / iOS 26; a material before). Shared by the Mac and iPhone.
struct ScaleControls: View {
    @Environment(Store.self) private var store
    var compact = false

    var body: some View {
        GlassGroup(spacing: 6) {
            HStack(spacing: 4) {
                button("%", on: store.percentScale, help: W("scalePercent")) { store.percentScale.toggle() }
                button("log", on: store.logScale, help: W("scaleLog")) { store.logScale.toggle() }
                if !compact {
                    button("invert", on: store.inverted, help: W("scaleInvert")) { store.inverted.toggle() }
                }
                if let s = store.selectedSymbol, SymbolMap.hasExtendedSession(s) {
                    button("ETH", on: store.extendedHours, help: W("scaleExtended")) { store.extendedHours.toggle() }
                }
                button("auto", on: store.autoScale, help: W("scaleAuto")) { store.autoScale.toggle() }
            }
        }
    }

    private func button(_ title: String, on: Bool, help: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title).font(.system(size: compact ? 12 : 11, weight: .semibold))
                .foregroundStyle(on ? Color.white : Color.primary)
                .padding(.horizontal, compact ? 10 : 9).padding(.vertical, compact ? 6 : 4)
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .glassCapsule(interactive: true, tint: on ? .accentColor : nil)
        .help(help)
        .accessibilityLabel(title == "%" ? W("scalePercent") : title)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}
