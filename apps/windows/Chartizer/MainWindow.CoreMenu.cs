using System;
using System.Linq;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Menus the core defines (menus.rs): the items, their order, labels, checks and when they show are the same
/// on every platform; this draws them as a WinUI flyout. What an item, a button or a shortcut of the window does is the
/// core's too (windows/menu.rs `run`); what is left to show is shown here.</summary>
public sealed partial class MainWindow
{
    /// <summary>One of the window's menus ("chart", "legend", "layouts").</summary>
    private MenuFlyout WindowMenu(object ask, string? key = null)
    {
        var q = Body(ask);
        q["fn"] = "windowMenu";
        return CoreMenu(Here(q)?["items"], id => Run(id, key));
    }

    /// <summary>The menu of the chart under a point; that chart is the active one from then on.</summary>
    private MenuFlyout ChartMenu(Windows.Foundation.Point at)
    {
        var menu = WindowMenu(new { menu = "chart", x = at.X, y = at.Y });
        ShowNow();
        return menu;
    }

    /// <summary>Runs an item, a button or a shortcut by the core's id and shows what is left to show. <paramref name="key"/>:
    /// the legend line it is of; <paramref name="name"/>: the name it asked for.</summary>
    private async void Run(string id, string? key = null, string? name = null)
    {
        var r = Here(new { fn = "windowRun", id, key, name });
        ShowNow();
        if (r?["ask"] is { } ask)
        {
            if (await AskName(ask) is { } n) Run(id, key, n);
            return;
        }
        if ((string?)r?["open"] is { } page) _ = Open(page);
        // A step undone in another window: that one comes forward.
        if (OpenWindows.FirstOrDefault(w => w.windowId == Text(r, "window")) is { } of && of != this) of.Activate();
    }

    /// <summary>Shows a page by the core's name for it. <paramref name="name"/>: the screen to run, or what to search for;
    /// <paramref name="builder"/>: the strategy an agent built.</summary>
    private async Task Open(string page, string? name = null, bool builder = false)
    {
        // (One dialog at a time.)
        await CloseDialogs();
        switch (page)
        {
            case "search": SearchFor(name ?? ""); break;
            case "settings": await OpenPrefs(); break;
            case "data": await OpenDataSources(); break;
            case "shortcuts": await OpenShortcuts(); break;
            case "closeTab": Close(); break;
            case "compare": CompareButton.Flyout.ShowAt(CompareButton); break;
            case "indicators": StudiesFlyout.ShowAt(StudiesButton); break;
            case "style": await OpenChartStyle(); break;
            case "financials": await OpenFinancials(); break;
            case "curve": await OpenCurve(); break;
            case "options": await OpenOptions(builder); break;
            case "portfolio": await OpenPortfolios(); break;
            case "screener": await OpenScreener(name); break;
            default: await OpenChartSettings(page == "studies" ? null : page); break;
        }
    }

    private MenuFlyout CoreMenu(JsonNode? items, Action<string> run)
    {
        var m = new MenuFlyout();
        AddCoreItems(m.Items, items, run);
        return m;
    }

    /// <summary>The name the core asks for ({title, message, name, placeholder}); null when the person cancels.</summary>
    private async Task<string?> AskName(JsonNode ask)
    {
        var box = NameBox(ask);
        box.Width = 280;
        box.SelectAll();
        var body = new StackPanel { Spacing = 8, Children = { box } };
        if (Text(ask, "message") is { Length: > 0 } message) body.Children.Add(Caption(message));
        var d = new ContentDialog
        {
            Title = Text(ask, "title"), Content = body, PrimaryButtonText = W("save"), CloseButtonText = W("cancel"), Tag = LightDismiss.Asks,
            DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot,
        };
        return await d.ShowAsync() == ContentDialogResult.Primary ? box.Text : null;
    }

    private static TextBox NameBox(JsonNode ask) => new() { Text = Text(ask, "name"), PlaceholderText = Text(ask, "placeholder") };

    /// <summary>The same beside <paramref name="at"/>, in an open dialog (another can't open over it).</summary>
    private static void AskNameAt(FrameworkElement at, JsonNode ask, Action<string> then)
    {
        var box = NameBox(ask);
        box.Width = 240;
        var ok = new Button { Content = W("save"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        var panel = new StackPanel { Spacing = 8, MaxWidth = 280 };
        if (Text(ask, "title") is { Length: > 0 } title) panel.Children.Add(new TextBlock { Text = title, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], TextWrapping = TextWrapping.Wrap });
        if (Text(ask, "message") is { Length: > 0 } message) panel.Children.Add(Caption(message));
        panel.Children.Add(box);
        panel.Children.Add(ok);
        var fly = new Flyout { Content = panel };
        void Take() { fly.Hide(); then(box.Text); }
        ok.Click += (_, _) => Take();
        box.KeyDown += (_, e) => { if (e.Key == Windows.System.VirtualKey.Enter) { e.Handled = true; Take(); } };
        fly.Opened += (_, _) => { box.Focus(FocusState.Programmatic); box.SelectAll(); };
        fly.ShowAt(at);
    }

    /// <summary>The core's question before a step that loses something ({title, message, button}): whether the person said yes.</summary>
    private async Task<bool> Confirmed(JsonNode? q)
    {
        var d = new ContentDialog
        {
            Title = Text(q, "title"), Content = new TextBlock { Text = Text(q, "message"), TextWrapping = TextWrapping.Wrap }, PrimaryButtonText = Text(q, "button"),
            CloseButtonText = W("cancel"), Tag = LightDismiss.Asks, DefaultButton = ContentDialogButton.Close, XamlRoot = Root.XamlRoot,
        };
        return await d.ShowAsync() == ContentDialogResult.Primary;
    }

    /// <summary>The same beside a control of an open dialog (another can't open over it): <paramref name="then"/> on a yes.</summary>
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
        if (r["ask"] is { } q) AskNameAt(at, q, name => act((string)q["op"]!, new JsonObject { ["name"] = name }));
        else if (r["confirm"] is { } c) AskFlyout(c, () => act((string)c["op"]!, null)).ShowAt(at);
    }

    /// <summary>What can be done with a desk's open screen or portfolio (menus.rs `open_item`): <paramref name="save"/> is the
    /// first of them, the rest are in <paramref name="others"/>'s menu.</summary>
    private void ShowActions(JsonNode? items, Button save, DropDownButton others, Action<string> run)
    {
        var first = Arr(items).FirstOrDefault();
        (save.Content, save.IsEnabled) = (Text(first, "label"), On(first, "enabled"));
        if (save.Tag == null) save.Click += (_, _) => run((string)save.Tag!);
        save.Tag = Text(first, "id");
        others.Flyout = CoreMenu(new JsonArray(Arr(items).Skip(1).Select(i => i?.DeepClone()).ToArray()), run);
    }

    /// <summary>A row's menu, built when asked for (a right-click, a long press or the menu key).</summary>
    private static void MenuOn(FrameworkElement row, Func<MenuFlyout> menu) => row.ContextRequested += (_, e) =>
    {
        if (e.TryGetPosition(row, out var at)) menu().ShowAt(row, at); else menu().ShowAt(row);
        e.Handled = true;
    };

    private static int choices;

    private void AddCoreItems(System.Collections.Generic.IList<MenuFlyoutItemBase> to, JsonNode? items, Action<string> run)
    {
        var group = "choice " + ++choices;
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
                ? On(it, "choice")
                    ? new RadioMenuFlyoutItem { IsChecked = (bool)c, GroupName = group }
                    : new ToggleMenuFlyoutItem { IsChecked = (bool)c }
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
                if (confirm is null || await Confirmed(confirm)) run(id);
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
