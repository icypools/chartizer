using System;
using System.Linq;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Menus the core defines (menus.rs): the items, their order, labels, checks and when they show are the same
/// on every platform; this draws them as a WinUI flyout and runs an item by its id.</summary>
public sealed partial class MainWindow
{
    private MenuFlyout CoreMenu(JsonNode? items, Action<string> run)
    {
        var m = new MenuFlyout();
        AddCoreItems(m.Items, items, run);
        return m;
    }

    private void AddCoreItems(System.Collections.Generic.IList<MenuFlyoutItemBase> to, JsonNode? items, Action<string> run)
    {
        foreach (var it in items as JsonArray ?? new JsonArray())
        {
            if ((bool?)it?["separator"] == true) { to.Add(new MenuFlyoutSeparator()); continue; }
            // A titled group: a dividing line, the title as a header line, then its items.
            if ((string?)it?["section"] is { } title)
            {
                if (to.Count > 0) to.Add(new MenuFlyoutSeparator());
                to.Add(new MenuFlyoutItem { Text = title, IsEnabled = false });
                AddCoreItems(to, it!["items"], run);
                continue;
            }
            var id = (string?)it?["id"] ?? "";
            var label = (string?)it?["label"] ?? "";
            var enabled = (bool?)it?["enabled"] != false;
            if (it?["items"] is JsonArray subItems)
            {
                var sub = new MenuFlyoutSubItem { Text = label, IsEnabled = enabled, Icon = CoreIcon((string?)it["icon"]) };
                AddCoreItems(sub.Items, subItems, run);
                to.Add(sub);
                continue;
            }
            MenuFlyoutItem item = it?["checked"] is JsonNode c
                ? new ToggleMenuFlyoutItem { IsChecked = (bool?)c == true }
                : new MenuFlyoutItem();
            item.Text = label;
            item.IsEnabled = enabled;
            item.Icon = (string?)it?["swatch"] is { } hex
                ? new FontIcon { Glyph = "\uE91F", Foreground = new SolidColorBrush(Hex(hex)) }
                : CoreIcon((string?)it?["icon"]);
            if ((string?)it?["keys"] is { } keys) item.KeyboardAcceleratorTextOverride = keys;
            var confirm = it?["confirm"];
            item.Click += async (_, _) =>
            {
                // An item the core marks "confirm" asks first.
                if (confirm is not null)
                {
                    var d = new ContentDialog
                    {
                        Title = (string?)confirm["title"], Content = (string?)confirm["message"],
                        PrimaryButtonText = (string?)confirm["button"] ?? "OK", CloseButtonText = W("cancel"), XamlRoot = Root.XamlRoot,
                    };
                    if (await d.ShowAsync() != ContentDialogResult.Primary) return;
                }
                run(id);
            };
            to.Add(item);
        }
    }

    /// <summary>The core's icon names as Segoe Fluent glyphs; the ones a Windows menu shows no icon for are left out.</summary>
    private static IconElement? CoreIcon(string? name) => name switch
    {
        "flag" => new FontIcon { Glyph = "\uE7C1" },
        "trash" => new FontIcon { Glyph = "\uE74D" },
        "undo" => new SymbolIcon(Symbol.Undo),
        "redo" => new SymbolIcon(Symbol.Redo),
        _ => null,
    };
}
