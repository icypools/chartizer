using System.IO;
using System.Linq;
using System.Text.Json.Nodes;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;
using Windows.UI.Core;

namespace Chartizer;

/// <summary>Symbol flags: a colored marker at the left edge of a symbol's row in every watchlist, set from the row's
/// menu or with Alt+Enter (the core's flags.rs). Kept in prefs.json ("watchlist.flags", "watchlist.flagColors": the
/// Mac's keys), which AI control's flag tools write too.</summary>
public sealed partial class MainWindow
{
    /// <summary>The color used last, which Alt+Enter flags with.</summary>
    private string lastFlagColor = "red";
    private bool flagKeysHooked;

    private string FlagPrefsText()
    {
        try { return File.Exists(PrefsPath) ? ReadUser(PrefsPath) ?? "{}" : "{}"; }
        catch (IOException) { return "{}"; }
    }

    /// <summary>{"colors", "flags": {SYM: {color, hex, name}}, "count"}.</summary>
    private JsonNode? FlagsView() => Call(new JsonObject { ["fn"] = "flags", ["prefs"] = FlagPrefsText() });

    /// <summary>One edit (flags.rs `edit`), saved; the rows' markers follow. The core's message when it is refused.</summary>
    private string? FlagEdit(JsonObject op)
    {
        var r = Call(new JsonObject { ["fn"] = "flagEdit", ["prefs"] = FlagPrefsText(), ["op"] = op });
        if ((string?)r?["prefs"] is not { } text) return (string?)r?["error"] ?? "Couldn't change the flag";
        Directory.CreateDirectory(ConfigDir);
        WriteUser(PrefsPath, text);
        ApplyFlags();
        return null;
    }

    /// <summary>Each shown row's marker from prefs.json (after the list is built, an edit, a sync or AI control).</summary>
    private void ApplyFlags()
    {
        if (!flagKeysHooked)
        {
            flagKeysHooked = true;
            // Alt+Enter on the watchlist: flag the selected symbol (the color used last), or remove its flag.
            Watchlist.KeyDown += (_, e) =>
            {
                var alt = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Menu).HasFlag(CoreVirtualKeyStates.Down);
                if (e.Key != VirtualKey.Enter || !alt || Watchlist.SelectedItem is not Row r || r.IsSection) return;
                if (FlagEdit(new JsonObject { ["op"] = "toggle", ["symbol"] = r.Symbol, ["color"] = lastFlagColor }) is not null)
                {
                    lastFlagColor = "red";
                    FlagEdit(new JsonObject { ["op"] = "toggle", ["symbol"] = r.Symbol });
                }
                e.Handled = true;
            };
        }
        var flags = FlagsView()?["flags"] as JsonObject;
        foreach (var r in rows.Where(r => !r.IsSection))
        {
            var hex = (string?)flags?[r.Symbol.ToUpperInvariant()]?["hex"];
            r.FlagBrush = hex is null ? null : new SolidColorBrush(Hex(hex));
        }
    }

    /// <summary>The row menu's entries: Flag (the colors, the current one ticked, Flag colors…), Unflag, Unflag all.</summary>
    private void AddFlagItems(MenuFlyout m, Row r)
    {
        var v = FlagsView();
        var cur = (string?)v?["flags"]?[r.Symbol.ToUpperInvariant()]?["color"];
        var sub = new MenuFlyoutSubItem { Text = "Flag", Icon = new FontIcon { Glyph = "\uE7C1" } };
        foreach (var c in v?["colors"] as JsonArray ?? new JsonArray())
        {
            var id = (string?)c?["id"] ?? "";
            var item = new ToggleMenuFlyoutItem
            {
                Text = (string?)c?["name"] ?? id, IsChecked = id == cur,
                Icon = new FontIcon { Glyph = "\uE91F", Foreground = new SolidColorBrush(Hex((string?)c?["hex"])) },
            };
            item.Click += (_, _) => { lastFlagColor = id; FlagEdit(new JsonObject { ["op"] = "set", ["symbol"] = r.Symbol, ["color"] = id }); };
            sub.Items.Add(item);
        }
        sub.Items.Add(new MenuFlyoutSeparator());
        var colors = new MenuFlyoutItem { Text = "Flag colors…" };
        colors.Click += (_, _) => FlagColorsDialog();
        sub.Items.Add(colors);
        m.Items.Add(sub);
        if (cur is not null)
        {
            var un = new MenuFlyoutItem { Text = "Unflag" };
            un.Click += (_, _) => FlagEdit(new JsonObject { ["op"] = "clear", ["symbol"] = r.Symbol });
            m.Items.Add(un);
        }
        if (((int?)v?["count"] ?? 0) > 0)
        {
            var all = new MenuFlyoutItem { Text = "Unflag all" };
            all.Click += (_, _) => FlagEdit(new JsonObject { ["op"] = "clearAll" });
            m.Items.Add(all);
        }
    }

    /// <summary>The flag colors: the seven built in, the ones added (with Remove), a new one, and Reset to defaults.</summary>
    private async void FlagColorsDialog()
    {
        var panel = new StackPanel { Spacing = 8, Width = 320 };
        var list = new StackPanel { Spacing = 4 };
        var error = new TextBlock { Foreground = new SolidColorBrush(Hex("#F23645")), TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
        var reset = new Button { Content = "Reset to defaults" };
        ToolTipService.SetToolTip(reset, "Back to the seven built-in colors; flags in an added color are removed");
        void Fill()
        {
            list.Children.Clear();
            var added = 0;
            foreach (var c in FlagsView()?["colors"] as JsonArray ?? new JsonArray())
            {
                var id = (string?)c?["id"] ?? "";
                var row = new Grid { ColumnSpacing = 8 };
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                row.Children.Add(new Border { Width = 14, Height = 14, CornerRadius = new CornerRadius(7), Background = new SolidColorBrush(Hex((string?)c?["hex"])), VerticalAlignment = VerticalAlignment.Center });
                var name = new TextBlock { Text = (string?)c?["name"] ?? id, VerticalAlignment = VerticalAlignment.Center };
                Grid.SetColumn(name, 1);
                row.Children.Add(name);
                if ((bool?)c?["custom"] == true)
                {
                    added++;
                    var rm = new Button { Content = new FontIcon { Glyph = "\uE738", FontSize = 12 }, Padding = new Thickness(6, 2, 6, 2) };
                    ToolTipService.SetToolTip(rm, "Remove this color and its flags");
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(rm, $"Remove {id}");
                    rm.Click += (_, _) => { FlagEdit(new JsonObject { ["op"] = "removeColor", ["color"] = id }); Fill(); };
                    Grid.SetColumn(rm, 2);
                    row.Children.Add(rm);
                }
                list.Children.Add(row);
            }
            reset.IsEnabled = added > 0;
        }
        Fill();
        var picker = new ColorPicker { IsAlphaEnabled = false, IsColorSpectrumVisible = true, IsColorPreviewVisible = false, IsColorChannelTextInputVisible = false, IsHexInputVisible = true, Color = Hex("#FFD600") };
        var add = new Button { Content = "Add color" };
        add.Click += (_, _) =>
        {
            var e = FlagEdit(new JsonObject { ["op"] = "addColor", ["color"] = Hex(picker.Color) });
            error.Text = e ?? "";
            error.Visibility = e is null ? Visibility.Collapsed : Visibility.Visible;
            Fill();
        };
        reset.Click += (_, _) =>
        {
            foreach (var c in (FlagsView()?["colors"] as JsonArray ?? new JsonArray()).Where(c => (bool?)c?["custom"] == true).ToList())
                FlagEdit(new JsonObject { ["op"] = "removeColor", ["color"] = (string?)c?["id"] });
            Fill();
        };
        panel.Children.Add(list);
        panel.Children.Add(picker);
        panel.Children.Add(add);
        panel.Children.Add(error);
        panel.Children.Add(reset);
        var d = new ContentDialog { Title = "Flag colors", Content = new ScrollViewer { Content = panel }, CloseButtonText = "Done", XamlRoot = Root.XamlRoot };
        await d.ShowAsync();
    }
}
