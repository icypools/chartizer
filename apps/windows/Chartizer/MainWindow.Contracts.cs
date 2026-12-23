using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;

namespace Chartizer;

/// <summary>The toolbar's contract button beside the symbol: there only for a future with other contracts, the chart's
/// own marked (list_ui.rs `menu`, "contract").</summary>
public sealed partial class MainWindow
{
    private void ShowContractButton()
    {
        var items = Here(new { fn = "listMenu", menu = "contract", symbol })?["items"] as JsonArray;
        var any = items is { Count: > 0 };
        ContractButton.Visibility = any ? Visibility.Visible : Visibility.Collapsed;
        ContractButton.Flyout = any ? CoreMenu(items, id => Does(new { op = "symbol", symbol = id })) : null;
    }
}
