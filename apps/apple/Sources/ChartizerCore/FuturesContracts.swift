import SwiftUI

/// A future's other contracts (list_ui.rs `menu`, "contract"): the front, next and third month, then the dated ones, the
/// chart's own checked. A plain view of `label` for anything else.
struct ContractMenu<Label: View>: View {
    @Environment(Store.self) private var store
    let symbol: String
    @ViewBuilder let label: (_ hasMenu: Bool) -> Label

    var body: some View {
        let items = RustCore.call("listMenu", ["menu": "contract", "symbol": symbol])?.list("items") ?? []
        if items.isEmpty {
            label(false)
        } else {
            Menu {
                CoreMenuItems(items: items) { id in store.selectedSymbol = items.first { $0.text("id") == id }?.text("symbol") }
            } label: { label(true) }
                .accessibilityLabel(W("switchContract")).accessibilityIdentifier("contractMenu")
        }
    }
}
