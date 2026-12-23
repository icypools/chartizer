using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Themes: the picker, and the custom ones (made from a theme family, every color editable). The core keeps them
/// and says what each step leads to (look.rs `themes`, `themeEditor`, `themeDo`). Debug hook: CHARTIZER_POPUP=theme-edit.</summary>
public sealed partial class MainWindow
{
    /// <summary>A step of the core's, and what its answer asks for: a question first (beside <paramref name="at"/>), a file to
    /// save, the editor on a theme (<paramref name="edit"/>), or something to say in <paramref name="said"/>.</summary>
    private async void ThemeDo(FrameworkElement at, TextBlock said, string op, object args, Action<string> edit)
    {
        var q = (JsonObject)Body(args).DeepClone();
        (q["fn"], q["op"]) = ("themeDo", op);
        var r = Call(q);
        if (r?["ask"] is { } ask)
        {
            q["sure"] = true;
            AskFlyout(ask, () => ThemeDo(at, said, op, q, edit)).ShowAt(at);
        }
        said.Text = (string?)r?["error"] ?? Text(r, "said");
        if (r?["export"] is { } file) said.Text = await SaveTheme(file);
        said.Visibility = Shown(said.Text.Length > 0);
        if ((string?)r?["edit"] is { } id) edit(id);
    }

    /// <summary>The theme picker at the top of the chart style settings (the Mac's ThemePicker): the appearance, then a tile
    /// for each theme family with its light and dark charts side by side; the one in use is outlined.
    /// <paramref name="back"/> opens the dialog it is in again once a theme was edited.</summary>
    private StackPanel ThemePicker(Action changed, Func<Task> back)
    {
        var all = Call(new { fn = "themes" });
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(Strong(W("theme")));
        var modes = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        foreach (var a in Arr(all?["appearances"]))
        {
            var value = (string)a![0]!;
            var b = new RadioButton { Content = (string?)a[1], GroupName = "theme-appearance", IsChecked = Text(all, "appearance") == value, MinWidth = 0, Margin = new Thickness(0, 0, 12, 0) };
            b.Checked += (_, _) => { Call(new { fn = "themeDo", op = "appearance", value }); changed(); };
            modes.Children.Add(b);
        }
        panel.Children.Add(modes);
        panel.Children.Add(Caption(Text(all, "note")));
        var said = Caption();
        said.Visibility = Visibility.Collapsed;
        var grid = new Grid { ColumnSpacing = 6, RowSpacing = 6 };
        for (var c = 0; c < 3; c++) grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var i = 0;
        foreach (var f in Arr(all?["families"]))
        {
            var picked = On(f, "picked");
            var accent = Res("AccentFillColorDefaultBrush");
            // Light and dark from different families: each half in use is outlined.
            Grid Half(string theme, string key) => new()
            {
                Children = { ThemePreview(Text(f, theme)), new Border { BorderBrush = accent, BorderThickness = new Thickness(!picked && On(f, key) ? 2 : 0) } },
            };
            var art = new StackPanel { Orientation = Orientation.Horizontal };
            art.Children.Add(Half("light", "lightPicked"));
            art.Children.Add(Half("dark", "darkPicked"));
            var tile = new StackPanel { Spacing = 3 };
            tile.Children.Add(new Border
            {
                Child = art, CornerRadius = new CornerRadius(6), HorizontalAlignment = HorizontalAlignment.Left,
                BorderThickness = new Thickness(picked ? 2 : 1), Padding = new Thickness(picked ? 0 : 1),
                BorderBrush = picked ? accent : Res("ControlStrokeColorDefaultBrush"),
            });
            tile.Children.Add(new TextBlock { Text = Text(f, "name"), Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], TextTrimming = TextTrimming.CharacterEllipsis });
            var b = new Button { Content = tile, Padding = new Thickness(4), HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left, Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0) };
            ToolTipService.SetToolTip(b, Text(f, "tile"));
            AutomationNameOf(b, Text(f, "tile"));
            var id = Text(f, "id");
            b.Click += (_, _) => { Call(new { fn = "themeDo", op = "use", id }); changed(); };
            MenuOn(b, () => CoreMenu(f!["menu"], op => ThemeDo(b, said, op, new { id }, made => EditTheme(made, back))));
            if (i % 3 == 0) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow(b, i / 3);
            Grid.SetColumn(b, i % 3);
            grid.Children.Add(b);
            i++;
        }
        panel.Children.Add(grid);
        var reset = new HyperlinkButton { Content = W("themes.resetToTheme") };
        ToolTipService.SetToolTip(reset, W("themes.resetToThemeHelp"));
        reset.Click += (_, _) =>
        {
            Cmd(new { cmd = "resetColors" });
            changed();
        };
        panel.Children.Add(reset);
        panel.Children.Add(said);
        return panel;
    }

    /// <summary>A theme's small sample chart, the core's drawing.</summary>
    private static OpsChart ThemePreview(string id)
    {
        const double w = 62, h = 44;
        var chart = new OpsChart(h) { Width = w };
        chart.Show((string?)Call(new { fn = "themePreview", id, w, h })?["ops"] ?? "[]");
        return chart;
    }

    private async Task<string> SaveTheme(JsonNode file)
    {
        var p = new Windows.Storage.Pickers.FileSavePicker { SuggestedFileName = Text(file, "name") };
        WinRT.Interop.InitializeWithWindow.Initialize(p, WindowHandle);
        p.FileTypeChoices.Add(W("themes.fileType"), new List<string> { ".json" });
        if (await p.PickSaveFileAsync() is not { } to) return "";
        try { await Windows.Storage.FileIO.WriteTextAsync(to, Text(file, "text")); }
        catch (Exception) { return W("themes.saveFailed"); }
        return W("themes.exported");
    }

    private static Microsoft.UI.Xaml.Shapes.Rectangle Swatch(JsonNode? colors) => new()
    {
        Width = 28, Height = 18, RadiusX = 3, RadiusY = 3,
        Fill = new LinearGradientBrush
        {
            StartPoint = new Windows.Foundation.Point(0, 0), EndPoint = new Windows.Foundation.Point(1, 0),
            GradientStops = { new GradientStop { Color = ParseColor((string?)colors?[0]), Offset = 0.6 }, new GradientStop { Color = ParseColor((string?)colors?[1]), Offset = 0.6 } },
        },
        Stroke = Res("CardStrokeColorDefaultBrush"),
    };

    /// <summary>The Settings dialog's "Custom Themes": each theme (Edit opens the editor), a new one from a family, and import.</summary>
    private void AddThemesSection(StackPanel panel)
    {
        var group = new StackPanel { Spacing = 14 };
        panel.Children.Add(group);
        void Fill()
        {
            group.Children.Clear();
            group.Children.Add(Strong(W("themes.customThemes")));
            group.Children.Add(Caption(W("themes.customHelp")));
            var said = Caption();
            said.Visibility = Visibility.Collapsed;
            void Do(FrameworkElement at, string op, object args) => ThemeDo(at, said, op, args, made => EditTheme(made, OpenPrefs));
            var families = Arr(Call(new { fn = "themes" })?["families"]);
            foreach (var f in families.Where(f => On(f, "custom")))
            {
                var edit = new Button { Content = W("themes.editItem") };
                var id = Text(f, "id");
                edit.Click += (_, _) => Do(edit, "edit", new { id });
                var name = new TextBlock { Text = Text(f, "name"), VerticalAlignment = VerticalAlignment.Center };
                group.Children.Add(Ends(new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { Swatch(f!["swatches"]?[0]), Swatch(f["swatches"]?[1]), name } }, edit));
            }
            var from = new ComboBox { Header = W("themes.newFrom"), HorizontalAlignment = HorizontalAlignment.Stretch, ItemsSource = families.Select(f => Text(f, "name")).ToList() };
            from.SelectedIndex = Math.Max(0, families.ToList().FindIndex(f => On(f, "current")));
            var create = new Button { Content = W("create"), Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
            create.Click += (_, _) => Do(create, "new", new { from = Text(families[from.SelectedIndex], "id") });
            var import = new Button { Content = W("themes.import") };
            import.Click += async (_, _) =>
            {
                var p = new Windows.Storage.Pickers.FileOpenPicker();
                WinRT.Interop.InitializeWithWindow.Initialize(p, WindowHandle);
                p.FileTypeFilter.Add(".json");
                if (await p.PickSingleFileAsync() is not { } file) return;
                string text;
                try { text = await Windows.Storage.FileIO.ReadTextAsync(file); }
                catch (Exception) { (said.Text, said.Visibility) = (W("themes.readFailed"), Visibility.Visible); return; }
                Do(import, "import", new { text });
            };
            var bar = Ends(from, new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, VerticalAlignment = VerticalAlignment.Bottom, Children = { create, import } });
            ((FrameworkElement)bar.Children[1]).VerticalAlignment = VerticalAlignment.Bottom;
            group.Children.Add(bar);
            group.Children.Add(said);
        }
        Fill();
        Follow(group, "themes", Fill);
    }

    /// <summary>The editor in place of the open dialog, then <paramref name="back"/> to that.</summary>
    private async void EditTheme(string id, Func<Task> back)
    {
        await CloseDialogs();
        if (await OpenThemeEditor(id)) await back();
    }

    /// <summary>The editor. Changes save as they're made, and the charts show the variant it is on until it closes. False
    /// when another dialog took its place.</summary>
    private async Task<bool> OpenThemeEditor(string id)
    {
        var panel = new StackPanel { Spacing = 10, MinWidth = 460 };
        var dlg = new ContentDialog
        {
            Content = new ScrollViewer { Content = panel, MaxHeight = 600, Padding = new Thickness(0, 0, 16, 0) },
            PrimaryButtonText = W("done"), DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot,
        };
        dlg.Resources["ContentDialogMaxWidth"] = 620.0;
        var said = Caption();
        said.Visibility = Visibility.Collapsed;
        // The core's page as it is drawn, and the name field's change, for when the editor closes.
        var shown = "";
        Action rename = () => { };
        JsonNode Read() => Call(new { fn = "themeEditor", id })!;
        void Do(FrameworkElement at, string op, object args)
        {
            var q = (JsonObject)Body(args).DeepClone();
            q["id"] = id;
            // A copy made here is the one edited next.
            ThemeDo(at, said, op, q, made => { Call(new { fn = "themeClose", id }); id = made; Show(); });
        }
        // The same for a control that shows its change itself: the page isn't drawn again for it.
        void Set(FrameworkElement at, string op, object args)
        {
            Do(at, op, args);
            shown = Read().ToJsonString();
        }
        void Show()
        {
            var t = Read();
            if (t["gone"] != null) { dlg.Hide(); return; }
            var text = t.ToJsonString();
            if (text == shown) return;
            shown = text;
            Fill(t);
        }
        void Fill(JsonNode t)
        {
            panel.Children.Clear();
            dlg.Title = Text(t, "name");
            var name = new TextBox { Header = W("name"), Text = Text(t, "name"), MinWidth = 280 };
            rename = () =>
            {
                if (name.Text == (string?)dlg.Title) return;
                Set(name, "rename", new { name = name.Text });
                dlg.Title = name.Text = Text(Read(), "name");
            };
            name.LostFocus += (_, _) => rename();
            var more = new DropDownButton { Content = new FontIcon { Glyph = "\uE712", FontSize = 14 } };
            ToolTipService.SetToolTip(more, W("themes.actions"));
            AutomationNameOf(more, W("themes.actions"));
            more.Flyout = CoreMenu(t["menu"], op => Do(more, op, new { }));
            panel.Children.Add(Ends(name, more));
            more.VerticalAlignment = VerticalAlignment.Bottom;
            var variants = Arr(t["variants"]);
            var which = new ComboBox
            {
                Header = W("themes.editing"), ItemsSource = variants.Select(v => (string?)v![1]).ToList(), HorizontalAlignment = HorizontalAlignment.Stretch,
                SelectedIndex = Math.Max(0, variants.ToList().FindIndex(v => (string?)v![0] == Text(t, "variant"))),
            };
            which.SelectionChanged += (_, _) => { Do(which, "variant", new { value = (string?)variants[which.SelectedIndex]![0] }); DispatcherQueue.TryEnqueue(Show); };
            panel.Children.Add(which);
            panel.Children.Add(Caption(W("themes.note")));
            panel.Children.Add(said);
            var mono = new ToggleSwitch { Header = W("themes.monospaced"), IsOn = On(t, "monospaced") };
            mono.Toggled += (_, _) => Set(mono, "monospaced", new { on = mono.IsOn });
            panel.Children.Add(mono);
            foreach (var g in Arr(t["groups"]))
            {
                var head = Strong(Text(g, "group"));
                head.Margin = new Thickness(0, 8, 0, 0);
                panel.Children.Add(head);
                // Moving averages and series: a row of swatches; the named colors with their names.
                var swatches = On(g, "swatches");
                var grid = new VariableSizedWrapGrid { Orientation = Orientation.Horizontal, ItemWidth = swatches ? 44 : 230, ItemHeight = 40 };
                foreach (var k in Arr(g?["keys"]))
                {
                    var (key, title) = (Text(k, "key"), Text(k, "title"));
                    Button b = null!;
                    b = ColorButton((string?)k?["color"], color => Set(b, "color", new { key, color }));
                    if (swatches) ToolTipService.SetToolTip(b, title);
                    grid.Children.Add(swatches ? b : new StackPanel
                    {
                        Orientation = Orientation.Horizontal, Spacing = 8, Children = { b, new TextBlock { Text = title, VerticalAlignment = VerticalAlignment.Center } },
                    });
                }
                panel.Children.Add(grid);
            }
        }

        Show();
        Follow(panel, "theme", Show);
        Follow(panel, "themes", Show);
        await dlg.ShowAsync();
        if (Read()["gone"] == null) rename();
        Call(new { fn = "themeClose", id });
        return (string?)dlg.Tag != "replaced";
    }
}
