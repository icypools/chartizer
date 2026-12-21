using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>A future's contract menu (the core's "contractChoices"): the front, next and third month, then the dated
/// contracts, the symbol's own marked. The toolbar's button beside the symbol switches the chart; a watchlist row's
/// "Contract" submenu changes that row in place (and the chart when it shows that row).</summary>
public sealed partial class MainWindow
{
    private static List<JsonNode> ContractChoices(string symbol) =>
        (Call(new JsonObject { ["fn"] = "contractChoices", ["symbol"] = symbol })?["choices"] as JsonArray)?.Where(c => c != null).Select(c => c!).ToList() ?? new();

    /// <summary>The choices as radio items, a separator between the continuous and the dated contracts.</summary>
    private static void AddContractItems(IList<MenuFlyoutItemBase> to, List<JsonNode> choices, string group, Action<string> pick)
    {
        var dated = false;
        foreach (var c in choices)
        {
            var symbol = (string?)c["symbol"] ?? "";
            if (!dated && (bool?)c["continuous"] == false)
            {
                dated = true;
                to.Add(new MenuFlyoutSeparator());
            }
            var detail = (string?)c["detail"] is { Length: > 0 } d ? $" · {d}" : "";
            var item = new RadioMenuFlyoutItem { Text = $"{(string?)c["label"]}{detail} ({symbol})", IsChecked = (bool?)c["current"] == true, GroupName = group };
            item.Click += (_, _) => pick(symbol);
            to.Add(item);
        }
    }

    /// <summary>The toolbar's contract button: there only for a future with other contracts.</summary>
    private void ShowContractButton(string symbol)
    {
        var choices = ContractChoices(symbol);
        ContractButton.Visibility = choices.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        if (choices.Count == 0) { ContractButton.Flyout = null; return; }
        var m = new MenuFlyout();
        AddContractItems(m.Items, choices, "chart-contract", s => Load(s, null));
        ContractButton.Flyout = m;
    }

    /// <summary>A row's "Contract" submenu; nothing for a row that isn't a future.</summary>
    private void AddContractMenu(MenuFlyout m, Row r)
    {
        var choices = ContractChoices(r.Symbol);
        if (choices.Count == 0) return;
        var sub = new MenuFlyoutSubItem { Text = "Contract" };
        AddContractItems(sub.Items, choices, "row-contract", to =>
        {
            if (to == r.Symbol) return;
            var charted = Native.Symbol(chart) == r.Symbol;
            Edit(Op("replace", ("symbol", r.Symbol), ("with", to)));
            RefreshQuotes();
            if (charted) Load(to, null);
        });
        m.Items.Add(sub);
    }
}
