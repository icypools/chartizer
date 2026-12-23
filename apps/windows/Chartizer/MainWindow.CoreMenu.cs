using System;
using System.Linq;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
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

    /// <summary>Asks for a name beside <paramref name="at"/>, in an open dialog (another can't open over it).</summary>
    private static void AskNameAt(FrameworkElement at, string name, Action<string> then)
    {
        var box = new TextBox { Text = name, Width = 240 };
        var ok = new Button { Content = W("save"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var fly = new Flyout { Content = new StackPanel { Spacing = 8, Children = { box, ok } } };
        void Take() { fly.Hide(); if (box.Text.Trim().Length > 0) then(box.Text.Trim()); }
        ok.Click += (_, _) => Take();
        box.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; Take(); } };
        fly.Opened += (_, _) => { box.Focus(FocusState.Programmatic); box.SelectAll(); };
        fly.ShowAt(at);
    }

    /// <summary>The core's question before a step that loses something ({title, message, button}): <paramref name="then"/> on a yes.</summary>
    private static Flyout AskFlyout(JsonNode? q, Action then)
    {
        var go = new Button { Content = Text(q, "button"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var panel = new StackPanel { Spacing = 8, MaxWidth = 280 };
        panel.Children.Add(new TextBlock { Text = Text(q, "title"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], TextWrapping = TextWrapping.Wrap });
        if (Text(q, "message") is { Length: > 0 } message) panel.Children.Add(new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap });
        panel.Children.Add(go);
        var fly = new Flyout { Content = panel };
        go.Click += (_, _) => { fly.Hide(); then(); };
        return fly;
    }

    /// <summary>The question a desk's answer asks before a step ("ask" for a name, "confirm"), beside <paramref name="at"/>,
    /// then that step (<paramref name="act"/>: its op and arguments).</summary>
    private static void AskStep(FrameworkElement at, JsonNode r, Action<string, JsonObject?> act)
    {
        if (r["ask"] is { } q) AskNameAt(at, (string?)q["name"] ?? "", name => act((string)q["op"]!, new JsonObject { ["name"] = name }));
        else if (r["confirm"] is { } c) AskFlyout(c, () => act((string)c["op"]!, null)).ShowAt(at);
    }

    /// <summary>A row's menu, built when asked for (a right-click, a long press or the menu key).</summary>
    private static void MenuOn(FrameworkElement row, Func<MenuFlyout> menu) => row.ContextRequested += (_, e) =>
    {
        if (e.TryGetPosition(row, out var at)) menu().ShowAt(row, at); else menu().ShowAt(row);
        e.Handled = true;
    };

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
                ? new FontIcon { Glyph = "\uE91F", Foreground = HexBrush(hex) }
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
                        PrimaryButtonText = (string?)confirm["button"] ?? "", CloseButtonText = W("cancel"), Tag = LightDismiss.Asks, XamlRoot = Root.XamlRoot,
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
