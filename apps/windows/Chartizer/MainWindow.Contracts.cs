using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>The toolbar's contract button beside the symbol: there only for a future with other contracts, the chart's
/// own marked (list_ui.rs `menu`, "contract").</summary>
public sealed partial class MainWindow
{
    private void ShowContractButton()
    {
        JsonArray? Items() => Here(new { fn = "listMenu", menu = "contract", symbol })?["items"] as JsonArray;
        ContractButton.Visibility = Items() is { Count: > 0 } ? Visibility.Visible : Visibility.Collapsed;
        if (ContractButton.Flyout != null) return;
        // (Its months come from the exchange's list, which may arrive after the symbol.)
        var menu = new MenuFlyout();
        menu.Opening += (_, _) => { menu.Items.Clear(); AddCoreItems(menu.Items, Items(), id => Does(new { op = "symbol", symbol = id })); };
        ContractButton.Flyout = menu;
    }
}
