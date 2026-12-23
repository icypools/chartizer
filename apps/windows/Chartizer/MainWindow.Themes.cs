using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Custom themes (Theme.swift CustomThemes, ThemeEditor.swift): made from a theme family, every color editable,
/// rename, duplicate, reset, delete, export to a file and import from one, all the core's (`theme…` calls). Debug hook:
/// CHARTIZER_POPUP=theme-edit.</summary>
public sealed partial class MainWindow
{
    private ContentDialog? prefsDialog;
    private string? pendingThemeEdit;

    private static JsonNode? themeWords;
    /// <summary>A word of the theme list and editor, the core's.</summary>
    private static string TW(string key) =>
        ((string?)(themeWords ??= Call(new { fn = "themesList" })?["words"])?[key] ?? "");

    /// <summary>The theme picker at the top of the chart style settings (the Mac's ThemePicker): the appearance, then
    /// a tile for each theme family with its light and dark charts side by side; the one in use is outlined.</summary>
    private StackPanel ThemePicker(Action changed)
    {
        var mode = (string?)Cmd(new { cmd = "prefs" })!["appearance"];
        var choices = Cmd(new { cmd = "choices" })!;
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(new TextBlock { Text = W("theme"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        var modes = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        foreach (var a in choices["appearances"]!.AsArray())
        {
            var (id, title) = ((string)a![0]!, (string)a[1]!);
            var b = new RadioButton { Content = title, GroupName = "theme-appearance", IsChecked = mode == id, MinWidth = 0, Margin = new Thickness(0, 0, 12, 0) };
            b.Checked += (_, _) => { SetPref("appearance", id); changed(); };
            modes.Children.Add(b);
        }
        panel.Children.Add(modes);
        panel.Children.Add(Caption((string?)choices["note"]));
        var grid = new Grid { ColumnSpacing = 6, RowSpacing = 6 };
        for (var c = 0; c < 3; c++) grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var i = 0;
        foreach (var f in choices["families"]!.AsArray())
        {
            var (light, dark, name) = ((string?)f!["light"] ?? "", (string?)f["dark"] ?? "", (string?)f["name"] ?? "");
            var picked = (bool?)f["picked"] == true;
            var accent = (Brush)Application.Current.Resources["AccentFillColorDefaultBrush"];
            // Light and dark from different families: each half in use is outlined.
            Grid Half(string theme, string key) => new()
            {
                Children = { ThemePreview(theme), new Border { BorderBrush = accent, BorderThickness = new Thickness(!picked && (bool?)f[key] == true ? 2 : 0) } },
            };
            var art = new StackPanel { Orientation = Orientation.Horizontal };
            art.Children.Add(Half(light, "lightPicked"));
            art.Children.Add(Half(dark, "darkPicked"));
            var tile = new StackPanel { Spacing = 3 };
            tile.Children.Add(new Border
            {
                Child = art, CornerRadius = new CornerRadius(6), HorizontalAlignment = HorizontalAlignment.Left,
                BorderThickness = new Thickness(picked ? 2 : 1), Padding = new Thickness(picked ? 0 : 1),
                BorderBrush = picked ? accent : (Brush)Application.Current.Resources["ControlStrokeColorDefaultBrush"],
            });
            tile.Children.Add(new TextBlock { Text = name, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], TextTrimming = TextTrimming.CharacterEllipsis });
            var b = new Button { Content = tile, Padding = new Thickness(4), HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left, Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0) };
            ToolTipService.SetToolTip(b, (string?)f["tile"]);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, (string?)f["tile"]);
            b.Click += (_, _) => { SetPrefs(new JsonObject { ["lightTheme"] = light, ["darkTheme"] = dark }); changed(); };
            MenuOn(b, () => CoreMenu(f["menu"], act => ThemeAction(act, f, b, changed)));
            if (i % 3 == 0) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow(b, i / 3);
            Grid.SetColumn(b, i % 3);
            grid.Children.Add(b);
            i++;
        }
        panel.Children.Add(grid);
        var reset = new HyperlinkButton { Content = TW("resetToTheme") };
        ToolTipService.SetToolTip(reset, TW("resetToThemeHelp"));
        reset.Click += (_, _) =>
        {
            Cmd(new { cmd = "resetColors" });
            changed();
        };
        panel.Children.Add(reset);
        return panel;
    }

    /// <summary>An item of a theme tile's menu; the editor opens once the dialog the tile is in has closed.</summary>
    private void ThemeAction(string act, JsonNode theme, FrameworkElement tile, Action changed)
    {
        var id = Text(theme, "id");
        void Edit(string? made)
        {
            if (made == null) return;
            pendingThemeEdit = made;
            styleDialog?.Hide();
        }
        switch (act)
        {
            case "edit": Edit(id); break;
            case "duplicate": Edit((string?)ThemeEdit(new { fn = "themeDuplicate", id })?["theme"]?["id"]); break;
            case "export": _ = ExportTheme(id); break;
            case "delete":
                AskFlyout(theme["ask"]?["delete"], () =>
                {
                    ThemeEdit(new { fn = "themeDelete", id });
                    changed();
                }).ShowAt(tile);
                break;
        }
    }

    /// <summary>A theme's small sample chart, the core's drawing.</summary>
    private static OpsChart ThemePreview(string id)
    {
        const double w = 62, h = 44;
        var chart = new OpsChart(h) { Width = w };
        chart.Show((string?)Call(new { fn = "themePreview", id, w, h })?["ops"] ?? "[]");
        return chart;
    }

    /// <summary>Runs an edit (a theme just made is picked, a deleted one in use falls back to Paper). Null on error, with
    /// the message in <paramref name="error"/>.</summary>
    private static JsonNode? ThemeEdit(object op, TextBlock? error = null)
    {
        var r = Call(op);
        var problem = (string?)r?["error"];
        if (error != null) (error.Text, error.Visibility) = (problem ?? "", problem != null ? Visibility.Visible : Visibility.Collapsed);
        return problem == null ? r : null;
    }

    private async Task<string?> PickThemeToImport()
    {
        var p = new Windows.Storage.Pickers.FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(p, WindowHandle);
        p.FileTypeFilter.Add(".json");
        var f = await p.PickSingleFileAsync();
        return f == null ? null : await Windows.Storage.FileIO.ReadTextAsync(f);
    }

    private async Task<bool> ExportTheme(string id)
    {
        var r = Call(new { fn = "themeExport", id });
        if ((string?)r?["text"] is not { } text) return false;
        var p = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = (string?)r["name"] ?? TW("theme") };
        WinRT.Interop.InitializeWithWindow.Initialize(p, WindowHandle);
        p.FileTypeChoices.Add(TW("fileType"), new List<string> { ".json" });
        var f = await p.PickSaveFileAsync();
        if (f == null) return false;
        await Windows.Storage.FileIO.WriteTextAsync(f, text);
        return true;
    }

    private static Microsoft.UI.Xaml.Shapes.Rectangle Swatch(string? bg, string? up) => new()
    {
        Width = 28, Height = 18, RadiusX = 3, RadiusY = 3,
        Fill = new LinearGradientBrush
        {
            StartPoint = new Windows.Foundation.Point(0, 0), EndPoint = new Windows.Foundation.Point(1, 0),
            GradientStops = { new GradientStop { Color = ParseColor(bg), Offset = 0.6 }, new GradientStop { Color = ParseColor(up), Offset = 0.6 } },
        },
        Stroke = (Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"],
    };

    /// <summary>The Settings dialog's "Custom Themes" section: each theme (Edit opens the editor), a new one from a family,
    /// and import.</summary>
    private void AddThemesSection(StackPanel panel, JsonObject choices)
    {
        panel.Children.Add(new TextBlock { Text = TW("customThemes"), Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) });
        panel.Children.Add(Caption(TW("customHelp")));
        var error = new TextBlock { Foreground = Of("down"), TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
        var list = Call(new { fn = "themesList" });
        foreach (var t in list?["themes"]?.AsArray() ?? new JsonArray())
        {
            if (t == null) continue;
            var id = (string?)t["id"] ?? "";
            var row = new Grid { ColumnSpacing = 8 };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var l = Swatch((string?)t["light"]?["background"], (string?)t["light"]?["up"]);
            var d = Swatch((string?)t["dark"]?["background"], (string?)t["dark"]?["up"]);
            var name = new TextBlock { Text = (string?)t["name"] ?? "", VerticalAlignment = VerticalAlignment.Center };
            var edit = new Button { Content = TW("editItem") };
            edit.Click += (_, _) => { pendingThemeEdit = id; prefsDialog?.Hide(); };
            Grid.SetColumn(d, 1); Grid.SetColumn(name, 2); Grid.SetColumn(edit, 3);
            row.Children.Add(l); row.Children.Add(d); row.Children.Add(name); row.Children.Add(edit);
            panel.Children.Add(row);
        }
        var fams = choices["families"]?.AsArray().Select(f => ((string)f!["id"]!, (string)f["name"]!)).ToList() ?? new();
        var from = new ComboBox { Header = TW("newFrom"), HorizontalAlignment = HorizontalAlignment.Stretch };
        foreach (var (_, n) in fams) from.Items.Add(n);
        from.SelectedIndex = Math.Max(0, choices["families"]!.AsArray().ToList().FindIndex(f => (bool?)f!["current"] == true));
        var create = new Button { Content = W("create"), Style = (Style)Application.Current.Resources["AccentButtonStyle"], VerticalAlignment = VerticalAlignment.Bottom };
        create.Click += (_, _) =>
        {
            var baseId = fams.ElementAtOrDefault(from.SelectedIndex).Item1;
            if (ThemeEdit(new { fn = "themeCreate", from = baseId }, error)?["theme"] is not { } nt) return;
            pendingThemeEdit = (string?)nt["id"];
            prefsDialog?.Hide();
        };
        var import = new Button { Content = TW("import"), VerticalAlignment = VerticalAlignment.Bottom };
        import.Click += async (_, _) =>
        {
            var text = await PickThemeToImport();
            if (text == null) return;
            if (ThemeEdit(new { fn = "themeImport", text }, error)?["theme"] is not { } nt) return;
            pendingThemeEdit = (string?)nt["id"];
            prefsDialog?.Hide();
        };
        var bar = new Grid { ColumnSpacing = 8 };
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(create, 1); Grid.SetColumn(import, 2);
        bar.Children.Add(from); bar.Children.Add(create); bar.Children.Add(import);
        panel.Children.Add(bar);
        panel.Children.Add(error);
    }

    /// <summary>After a dialog closes: the editor it asked for, if any (one ContentDialog at a time), then <paramref name="back"/>.</summary>
    private async Task<bool> RunPendingThemeEdit(Func<Task> back)
    {
        if (pendingThemeEdit is not { } id) return false;
        pendingThemeEdit = null;
        await OpenThemeEditor(id, back);
        return true;
    }

    /// <summary>Debug hook (CHARTIZER_POPUP=theme-edit): the editor on the theme in use if custom, else the first custom
    /// theme, else the sample theme.</summary>
    private Task OpenThemeEditorHook()
    {
        var ids = Call(new { fn = "themesList" })?["themes"]?.AsArray().Select(t => (string?)t?["id"] ?? "").ToList() ?? new();
        var current = (string?)Cmd(new { cmd = "choices" })!["families"]!.AsArray().FirstOrDefault(f => (bool?)f!["current"] == true)?["id"];
        var id = ids.FirstOrDefault(i => i == current) ?? ids.FirstOrDefault()
            ?? (string?)Call(new { fn = "themeDemo" })?["theme"]?["id"] ?? "";
        return OpenThemeEditor(id, () => OpenPrefs());
    }

    /// <summary>The editor. Changes save as they're made; editing a variant shows it on the chart (the appearance switches
    /// while editing and goes back when the editor closes). Done goes <paramref name="back"/> to the dialog it came from.</summary>
    private async Task OpenThemeEditor(string id, Func<Task> back)
    {
        var savedAppearance = (string?)Cmd(new { cmd = "prefs" })?["appearance"];
        var dark = IsDark;
        string? next = null;
        var panel = new StackPanel { Spacing = 10, MinWidth = 460 };
        var dlg = new ContentDialog
        {
            Title = TW("edit"),
            Content = new ScrollViewer { Content = panel, MaxHeight = 600, Padding = new Thickness(0, 0, 16, 0) },
            PrimaryButtonText = TW("done"),
            DefaultButton = ContentDialogButton.Primary,
            XamlRoot = Root.XamlRoot,
        };
        dlg.Resources["ContentDialogMaxWidth"] = 620.0;
        var error = new TextBlock { Foreground = Of("down"), TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
        var done = Caption(TW("exported"));
        done.Visibility = Visibility.Collapsed;

        void Fill()
        {
            panel.Children.Clear();
            var all = Call(new { fn = "themesList" });
            var t = Arr(all?["themes"]).FirstOrDefault(x => (string?)x?["id"] == id);
            var keys = Arr(all?["colorKeys"]);
            if (t == null) { dlg.Hide(); return; }
            var v = t[dark ? "dark" : "light"]!;
            dlg.Title = (string?)t["name"] ?? TW("edit");

            var name = new TextBox { Header = TW("name"), Text = (string?)t["name"] ?? "" };
            name.LostFocus += (_, _) =>
            {
                if (ThemeEdit(new { fn = "themeRename", id, name = name.Text }, error)?["theme"] is { } r)
                {
                    name.Text = (string?)r["name"] ?? name.Text;
                    dlg.Title = name.Text;
                }
            };
            panel.Children.Add(name);
            var which = new ComboBox { Header = TW("editing"), Items = { TW("light"), TW("dark") }, SelectedIndex = dark ? 1 : 0, HorizontalAlignment = HorizontalAlignment.Stretch };
            which.SelectionChanged += (_, _) =>
            {
                var want = which.SelectedIndex == 1;
                if (want == dark) return;
                dark = want;
                if (IsDark != want) SetPref("appearance", want ? "dark" : "light");
                DispatcherQueue.TryEnqueue(Fill);
            };
            panel.Children.Add(which);
            panel.Children.Add(Caption(TW("note")));

            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            string lightId = (string?)t["light"]?["id"] ?? "", darkId = (string?)t["dark"]?["id"] ?? "";
            var inUse = (bool?)Cmd(new { cmd = "choices" })?["families"]?.AsArray().FirstOrDefault(f => (string?)f!["id"] == id)?["picked"] == true;
            var use = new Button { Content = inUse ? TW("inUse") : TW("use"), IsEnabled = !inUse };
            use.Click += (_, _) => { SetPrefs(new JsonObject { ["lightTheme"] = lightId, ["darkTheme"] = darkId }); use.Content = TW("inUse"); use.IsEnabled = false; };
            var dup = new Button { Content = TW("duplicate") };
            dup.Click += (_, _) =>
            {
                if (ThemeEdit(new { fn = "themeDuplicate", id }, error)?["theme"] is { } r) { next = (string?)r["id"]; dlg.Hide(); }
            };
            var export = new Button { Content = TW("export") };
            export.Click += async (_, _) => { if (await ExportTheme(id)) done.Visibility = Visibility.Visible; };
            actions.Children.Add(use);
            actions.Children.Add(dup);
            actions.Children.Add(export);
            actions.Children.Add(new Button { Content = TW("reset"), Flyout = AskFlyout(t["ask"]?["reset"], () =>
            {
                if (ThemeEdit(new { fn = "themeReset", id }, error) != null) DispatcherQueue.TryEnqueue(Fill);
            }) });
            actions.Children.Add(new Button { Content = TW("delete"), Flyout = AskFlyout(t["ask"]?["delete"], () =>
            {
                if (ThemeEdit(new { fn = "themeDelete", id }, error) == null) return;
                dlg.Hide();
            }) });
            panel.Children.Add(new ScrollViewer { Content = actions, HorizontalScrollBarVisibility = ScrollBarVisibility.Auto, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled });
            panel.Children.Add(error);
            panel.Children.Add(done);
            var mono = new ToggleSwitch { Header = TW("monospaced"), IsOn = (bool?)v["monospaced"] ?? false };
            mono.Toggled += (_, _) => ThemeEdit(new { fn = "themeSetMonospaced", id, dark, on = mono.IsOn }, error);
            panel.Children.Add(mono);

            foreach (var g in keys)
            {
                if (g == null) continue;
                panel.Children.Add(new TextBlock { Text = (string?)g["group"] ?? "", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], Margin = new Thickness(0, 8, 0, 0) });
                var ks = g["keys"]?.AsArray().Select(k => ((string)k!["key"]!, (string)k["title"]!)).ToList() ?? new();
                var swatches = (bool?)g["swatches"] == true;
                var grid = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = swatches ? 44 : 230, ItemHeight = 40 };
                foreach (var (key, title) in ks)
                {
                    var k = key;
                    var b = ColorButton((string?)v["colors"]?[k] ?? "#888888",
                        c => ThemeEdit(new { fn = "themeSetColor", id, dark, key = k, color = c }, error));
                    if (swatches)
                    {
                        ToolTipService.SetToolTip(b, title);
                        grid.Children.Add(b);
                    }
                    else
                    {
                        grid.Children.Add(new StackPanel
                        {
                            Orientation = Orientation.Horizontal, Spacing = 8,
                            Children = { b, new TextBlock { Text = title, VerticalAlignment = VerticalAlignment.Center } },
                        });
                    }
                }
                panel.Children.Add(grid);
            }
        }

        Fill();
        await dlg.ShowAsync();
        if ((string?)Cmd(new { cmd = "prefs" })?["appearance"] != savedAppearance) SetPref("appearance", savedAppearance);
        // Another panel takes its place.
        if ((string?)dlg.Tag == "replaced") return;
        if (next != null) await OpenThemeEditor(next, back);
        else await back();
    }
}
