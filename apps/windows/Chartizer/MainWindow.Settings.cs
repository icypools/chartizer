using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Indicator settings and the moving-average editor, in one dialog with a selector bar. Edits are core
/// commands (Session::command); the result is saved to chart.json in the Swift app's Study / MovingAverage shapes.</summary>
public sealed partial class MainWindow
{
    private string ChartSettingsPath => Path.Combine(ConfigDir, "chart.json");

    private JsonNode? Cmd(object o)
    {
        string answer;
        lock (chartLock) answer = Native.Command(chart, JsonSerializer.Serialize(o));
        return JsonNode.Parse(answer);
    }

    private void LoadChartSettings()
    {
        if (!File.Exists(ChartSettingsPath)) return;
        try
        {
            var saved = JsonNode.Parse(ReadUser(ChartSettingsPath) ?? "null");
            Native.Command(chart, new JsonObject { ["cmd"] = "applySettings", ["settings"] = saved?.DeepClone() }.ToJsonString());
            LoadZoomWidths(saved?["zoom"] as JsonObject);
        }
        catch (JsonException) { }
    }

    private void SaveChartSettings()
    {
        // Another window's charts are kept with its grid (chart.json is the main window's chart).
        if (!IsMainWindow) { SaveGrid(); NoteEdit(); return; }
        Directory.CreateDirectory(ConfigDir);
        // Written over the old file: keys another device synced (the Mac's settings.json) are kept.
        var file = ReadUser(ChartSettingsPath) ?? "";
        var value = Cmd(new { cmd = "settings" }) as JsonObject ?? new JsonObject();
        value["zoom"] = ZoomJson(file);
        var merged = Native.Call(new JsonObject { ["fn"] = "syncOverlay", ["file"] = file, ["value"] = value }.ToJsonString());
        WriteUser(ChartSettingsPath, (string?)JsonNode.Parse(merged)?["text"] ?? "{}");
        NoteEdit();
    }

    private readonly TextBox indicatorSearch = new() { PlaceholderText = "Search indicators" };
    private readonly StackPanel indicatorRows = new();

    /// <summary>The Indicators flyout: "Settings…", a search, then the core's rows (menus.rs `indicator_picker`), as
    /// the Mac's picker: the averages' editor while they're on, built-ins switched on or off, and every indicator in
    /// "On the Price Chart" / "Below the Chart", each click adding one more.</summary>
    private void BuildIndicatorPicker()
    {
        var settings = new Button { Content = "Settings…", HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left };
        settings.Click += (_, _) => { StudiesFlyout.Hide(); OpenChartSettings(0); };
        indicatorSearch.TextChanged += (_, _) => SyncStudiesMenu();
        var panel = new StackPanel { Spacing = 6, Width = 320 };
        panel.Children.Add(settings);
        panel.Children.Add(indicatorSearch);
        panel.Children.Add(new ScrollViewer { Content = indicatorRows, MaxHeight = 420 });
        StudiesFlyout.Content = panel;
        StudiesFlyout.Opening += (_, _) => { indicatorSearch.Text = ""; SyncStudiesMenu(); };
        SyncStudiesMenu();
    }

    /// <summary>Fills the Indicators flyout's rows from the core for the chart and the search.</summary>
    private void SyncStudiesMenu()
    {
        indicatorRows.Children.Clear();
        Button Row(JsonNode it)
        {
            var g = new Grid();
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            g.Children.Add(new TextBlock { Text = (string?)it["label"] });
            var d = new TextBlock { Text = (string?)it["detail"] ?? "", Opacity = 0.6, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(d, 1);
            g.Children.Add(d);
            var b = new Button { Content = g, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch, Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0) };
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, (string?)it["label"]);
            var id = (string?)it["id"] ?? "";
            b.Click += (_, _) => RunIndicatorRow(id);
            return b;
        }
        var answer = Cmd(new { cmd = "indicatorPicker", query = indicatorSearch.Text });
        foreach (var r in answer?["items"]?.AsArray() ?? new JsonArray())
        {
            if ((string?)r?["section"] is { } title)
            {
                indicatorRows.Children.Add(new TextBlock { Text = title, Opacity = 0.7, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Margin = new Thickness(12, 8, 0, 2) });
                foreach (var it in r["items"]!.AsArray()) indicatorRows.Children.Add(Row(it!));
            }
            else if (r != null) indicatorRows.Children.Add(Row(r));
        }
        // What's on the chart, as the line under the Mac's picker.
        if ((string?)answer?["footer"] is { } footer)
            indicatorRows.Children.Add(new TextBlock { Text = footer, Opacity = 0.7, TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Margin = new Thickness(12, 8, 12, 0) });
    }

    private void RunIndicatorRow(string id)
    {
        var arg = id.Contains(':') ? id[(id.IndexOf(':') + 1)..] : "";
        if (id == "editMAs") { StudiesFlyout.Hide(); OpenChartSettings(1); return; }
        if (id == "builtin:events") SetPref(new JsonObject { ["chart.events"] = !((bool?)Cmd(new { cmd = "prefs" })?["chart.events"] ?? true) });
        else if (id.StartsWith("builtin:"))
        {
            var on = (Cmd(new { cmd = "builtins" })?.AsArray() ?? new JsonArray()).Any(b => (string?)b?["id"] == arg && (bool?)b?["on"] == true);
            lock (chartLock)
                Native.Command(chart, (on ? new JsonObject { ["cmd"] = "removeStudy", ["id"] = arg } : new JsonObject { ["cmd"] = "addStudy", ["kind"] = arg }).ToJsonString());
            // The moving averages and the volume (built in): removing one forgets that it was hidden.
            SaveHiddenFromChart();
        }
        else if (id.StartsWith("study:"))
            lock (chartLock) Native.Command(chart, new JsonObject { ["cmd"] = "addStudy", ["kind"] = arg }.ToJsonString());
        else return;
        SaveChartSettings(); Canvas.Invalidate(); LoadExtras();
        SyncStudiesMenu();
    }

    private void Changed(bool redrawMenu = false)
    {
        SaveChartSettings();
        if (redrawMenu) SyncStudiesMenu();
        Canvas.Invalidate();
    }

    /// <summary>Called after each fetch of study data, to refresh what shows it (the net volume caption).</summary>
    private Action? extrasLoaded;

    /// <summary>Fetches what volume profiles and net dollar volume need beside the bars (finer bars, venue sums), off
    /// the UI thread, when the active chart misses some (after adding such a study or changing its options), then redraws.</summary>
    private void LoadExtras()
    {
        if ((bool?)Cmd(new { cmd = "needsExtras" })?["needs"] != true) return;
        var h = chart;
        var req = new JsonObject { ["cmd"] = "loadExtras", ["demo"] = demo }.ToJsonString();
        _ = Ci.Run(() => { lock (chartLock) Native.Command(h, req); })
            .ContinueWith(_ => DispatcherQueue.TryEnqueue(() => { Canvas.Invalidate(); extrasLoaded?.Invoke(); }));
    }

    private static Windows.UI.Color ParseColor(string? hex)
    {
        hex = (hex ?? "#000000").TrimStart('#');
        if (hex.Length < 6) hex = "000000";
        return Windows.UI.Color.FromArgb(255, Convert.ToByte(hex[..2], 16), Convert.ToByte(hex[2..4], 16), Convert.ToByte(hex[4..6], 16));
    }

    private static string Hex(Windows.UI.Color c) => $"#{c.R:X2}{c.G:X2}{c.B:X2}";

    /// <summary>A swatch that opens a color picker flyout.</summary>
    private static Button ColorButton(string? hex, Action<string> changed)
    {
        var swatch = new Microsoft.UI.Xaml.Shapes.Rectangle { Width = 22, Height = 22, RadiusX = 4, RadiusY = 4, Fill = new SolidColorBrush(ParseColor(hex)) };
        var picker = new ColorPicker { Color = ParseColor(hex), IsAlphaEnabled = false, IsMoreButtonVisible = false, IsColorChannelTextInputVisible = false };
        picker.ColorChanged += (_, e) => { swatch.Fill = new SolidColorBrush(e.NewColor); changed(Hex(e.NewColor)); };
        return new Button { Content = swatch, Padding = new Thickness(5), Flyout = new Flyout { Content = picker }, VerticalAlignment = VerticalAlignment.Center };
    }

    private void ChartSettings_Click(object sender, RoutedEventArgs e) => OpenChartSettings(0);

    private ContentDialog? settingsDialog;

    private async void OpenChartSettings(int page)
    {
        if (settingsDialog != null) return;
        var bar = new SelectorBar();
        bar.Items.Add(new SelectorBarItem { Text = "Indicators", Icon = new FontIcon { Glyph = "" } });
        bar.Items.Add(new SelectorBarItem { Text = "Moving Averages", Icon = new FontIcon { Glyph = "" } });
        var body = new ScrollViewer { Height = 520, Padding = new Thickness(0, 0, 12, 0) };
        void Show()
        {
            body.Content = bar.SelectedItem == bar.Items[1] ? AveragesPanel(Show) : StudiesPanel(Show);
        }
        bar.SelectionChanged += (_, _) => Show();
        bar.SelectedItem = bar.Items[page];
        Show();
        var root = new StackPanel { Spacing = 8, Width = 600 };
        root.Children.Add(bar);
        root.Children.Add(body);
        settingsDialog = new ContentDialog { Title = "Chart Settings", Content = root, CloseButtonText = "Done", XamlRoot = Root.XamlRoot };
        settingsDialog.Resources["ContentDialogMaxWidth"] = 720.0;
        await settingsDialog.ShowAsync();
        settingsDialog = null;
    }

    private static Border Card(UIElement child) => new()
    {
        Child = child, Padding = new Thickness(14, 10, 14, 12), CornerRadius = new CornerRadius(8),
        Background = (Brush)Application.Current.Resources["CardBackgroundFillColorDefaultBrush"],
        BorderBrush = (Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"], BorderThickness = new Thickness(1),
    };

    private static Grid LabeledRow(string label, FrameworkElement control)
    {
        var g = new Grid { ColumnSpacing = 12, MinHeight = 36 };
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        g.Children.Add(new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center });
        Grid.SetColumn(control, 1);
        control.VerticalAlignment = VerticalAlignment.Center;
        g.Children.Add(control);
        return g;
    }

    /// <summary>prefs.json "chart.hidden" from the chart's (after a built-in indicator was removed or shown).</summary>
    private void SaveHiddenFromChart()
    {
        if (Cmd(new { cmd = "prefs" })?["chart.hidden"] is JsonNode hidden) SetPref(new JsonObject { ["chart.hidden"] = hidden.DeepClone() });
    }

    private StackPanel StudiesPanel(Action rebuild)
    {
        var panel = new StackPanel { Spacing = 10 };
        var list = Cmd(new { cmd = "studies" })?.AsArray() ?? new JsonArray();
        // The moving averages and the volume, while on the chart: shown or hidden, and removed, like any indicator.
        var builtins = (Cmd(new { cmd = "builtins" })?.AsArray() ?? new JsonArray()).Where(b => (bool?)b?["on"] == true).ToList();
        foreach (var b in builtins)
        {
            var key = (string?)b!["key"] ?? "";
            var card = new StackPanel { Spacing = 4 };
            var head = new Grid();
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            head.Children.Add(new TextBlock { Text = (string?)b["title"], Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center });
            var remove = new Button { Content = new FontIcon { Glyph = "\uE74D", FontSize = 14 } };
            ToolTipService.SetToolTip(remove, "Remove Indicator");
            remove.Click += (_, _) => { RemoveSeries(key); Changed(true); rebuild(); };
            Grid.SetColumn(remove, 1);
            head.Children.Add(remove);
            card.Children.Add(head);
            card.Children.Add(SettingsCaption(key == "ma" ? "Each average is set on the Moving averages page." : "Volume bars at the bottom of the price chart (removed, the price uses the space)."));
            var shown = new ToggleSwitch { IsOn = (bool?)b["hidden"] != true, OnContent = "", OffContent = "", MinWidth = 0 };
            shown.Toggled += (_, _) =>
            {
                var hidden = (Cmd(new { cmd = "prefs" })?["chart.hidden"]?.AsArray() ?? new JsonArray()).Select(x => (string?)x).Where(x => x != null && x != key).ToList();
                if (!shown.IsOn) hidden.Add(key);
                SetPref(new JsonObject { ["chart.hidden"] = new JsonArray(hidden.Select(x => (JsonNode?)JsonValue.Create(x)).ToArray()) });
                Canvas.Invalidate();
            };
            card.Children.Add(LabeledRow("Shown", shown));
            panel.Children.Add(Card(card));
        }
        if (list.Count == 0 && builtins.Count == 0)
            panel.Children.Add(new TextBlock { Text = "No indicators on the chart. Add them from the Indicators menu; their inputs, colors and sources are set here.", TextWrapping = TextWrapping.Wrap, Opacity = 0.7 });
        foreach (var st in list)
        {
            var id = (string?)st!["id"] ?? "";
            var card = new StackPanel { Spacing = 4 };
            var head = new Grid();
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            head.Children.Add(new TextBlock { Text = (string?)st["kind"], Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center });
            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            // "Save as My Default", and Reset to my default / to the shipped default (DefaultButtons on the Mac).
            var hasSaved = (bool?)Cmd(new { cmd = "studyDefault", id })?["saved"] == true;
            var saveDefault = new Button { Content = "Save as My Default" };
            ToolTipService.SetToolTip(saveDefault, "New indicators of this kind start with these settings");
            var resetMenu = new MenuFlyout();
            var toMine = new MenuFlyoutItem { Text = "To My Default", Visibility = hasSaved ? Visibility.Visible : Visibility.Collapsed };
            var toShipped = new MenuFlyoutItem { Text = "To Shipped Default" };
            resetMenu.Items.Add(toMine);
            resetMenu.Items.Add(toShipped);
            var reset = new DropDownButton { Content = "Reset", Flyout = resetMenu };
            saveDefault.Click += (_, _) =>
            {
                SetStudyDefaults(Cmd(new { cmd = "saveStudyDefault", id })?["defaults"]);
                saveDefault.Content = "Saved";
                toMine.Visibility = Visibility.Visible;
            };
            void ResetTo(string to) { SetStudyDefaults(Cmd(new { cmd = "resetStudy", id, to })?["defaults"]); Changed(); rebuild(); }
            toMine.Click += (_, _) => ResetTo("mine");
            toShipped.Click += (_, _) => ResetTo("shipped");
            var remove = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 } };
            ToolTipService.SetToolTip(remove, "Remove Indicator");
            remove.Click += (_, _) => { Cmd(new { cmd = "removeStudy", id }); Changed(true); rebuild(); };
            actions.Children.Add(saveDefault);
            actions.Children.Add(reset);
            actions.Children.Add(remove);
            Grid.SetColumn(actions, 1);
            head.Children.Add(actions);
            card.Children.Add(head);
            var ps = st["params"]?.AsArray() ?? new JsonArray();
            var values = ps.Select(p => (double)p!["value"]!).ToArray();
            for (var i = 0; i < ps.Count; i++)
            {
                var idx = i;
                var isInt = values[i] % 1 == 0 && (double)ps[i]!["default"]! % 1 == 0;
                var nb = new NumberBox { Value = values[i], Minimum = isInt ? 1 : 0.01, Maximum = 5000, SmallChange = isInt ? 1 : 0.1, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Width = 150 };
                nb.ValueChanged += (_, e) =>
                {
                    if (double.IsNaN(e.NewValue)) return;
                    values[idx] = isInt ? Math.Round(e.NewValue) : e.NewValue;
                    Cmd(new { cmd = "updateStudy", id, @params = values });
                    Changed();
                };
                card.Children.Add(LabeledRow((string?)ps[i]!["name"] ?? "", nb));
            }
            card.Children.Add(LabeledRow("Color", ColorButton((string?)st["color"], c => { Cmd(new { cmd = "updateStudy", id, color = c }); Changed(); })));
            if (st["sources"] is JsonArray sources)
            {
                var names = sources.Select(x => (string?)x ?? "").ToList();
                var box = new ComboBox { ItemsSource = names, SelectedItem = (string?)st["source"], Width = 150 };
                box.SelectionChanged += (_, _) => { if (box.SelectedItem is string src) { Cmd(new { cmd = "updateStudy", id, source = src }); Changed(); } };
                card.Children.Add(LabeledRow("Source", box));
            }
            // VWAP's anchor and bands come first (VWAPSettings on the Mac), before the lines' looks.
            VwapRows(card, st, id, rebuild);
            StyleRows(card, st, id);
            ProfileRows(card, st, id);
            NetVolumeRows(card, st, id);
            panel.Children.Add(Card(card));
        }
        return panel;
    }

    /// MA type, offset, precision, each output line (visible, color, width, dashed) and the guide levels.
    private void StyleRows(StackPanel card, JsonNode st, string id)
    {
        void Send(JsonObject v) { v["cmd"] = "updateStudy"; v["id"] = id; Cmd(v); Changed(); }
        if (st["maTypes"] is JsonArray mas)
        {
            var box = new ComboBox { ItemsSource = mas.Select(x => (string?)x ?? "").ToList(), SelectedItem = (string?)st["maType"], Width = 150 };
            box.SelectionChanged += (_, _) => { if (box.SelectedItem is string m) Send(new JsonObject { ["maType"] = m }); };
            card.Children.Add(LabeledRow("Moving average", box));
        }
        if (st["offset"] is JsonValue ov && ov.TryGetValue<int>(out var off))
        {
            var nb = new NumberBox { Value = off, Minimum = -500, Maximum = 500, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Width = 150 };
            nb.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) Send(new JsonObject { ["offset"] = (int)Math.Round(e.NewValue) }); };
            card.Children.Add(LabeledRow("Offset", nb));
        }
        if ((bool?)st["overlay"] == false)
        {
            var names = new List<string> { "Automatic" };
            names.AddRange(Enumerable.Range(0, 9).Select(p => $"{p} decimals"));
            var cur = st["precision"] is JsonValue pv && pv.TryGetValue<int>(out var p0) ? $"{p0} decimals" : "Automatic";
            var box = new ComboBox { ItemsSource = names, SelectedItem = cur, Width = 150 };
            box.SelectionChanged += (_, _) =>
            {
                var sel = box.SelectedItem as string ?? "Automatic";
                Send(new JsonObject { ["precision"] = sel == "Automatic" ? null : JsonValue.Create(int.Parse(sel.Split(' ')[0])) });
            };
            card.Children.Add(LabeledRow("Precision", box));
        }
        var first = true;
        foreach (var l in st["lines"]?.AsArray() ?? new JsonArray())
        {
            var name = (string?)l!["name"] ?? "";
            JsonObject Line(string k, JsonNode? v) => new() { ["lines"] = new JsonObject { [name] = new JsonObject { [k] = v } } };
            var body = new StackPanel { Spacing = 4 };
            body.Children.Add(LabeledRow("Color", ColorButton((string?)l["color"], c => Send(Line("color", c)))));
            var w = new NumberBox { Value = (double?)l["width"] ?? 1.2, Minimum = 0.5, Maximum = 6, SmallChange = 0.5, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Width = 150 };
            w.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) Send(Line("width", e.NewValue)); };
            body.Children.Add(LabeledRow("Width", w));
            if ((bool?)l["dashable"] == true)
            {
                var d = new ToggleSwitch { IsOn = (bool?)l["dashed"] == true, OnContent = "Dashed", OffContent = "Solid", MinWidth = 0 };
                d.Toggled += (_, _) => Send(Line("dashed", d.IsOn));
                body.Children.Add(LabeledRow("Style", d));
            }
            var visible = new ToggleSwitch { IsOn = (bool?)l["hidden"] != true, OnContent = "", OffContent = "", MinWidth = 0 };
            visible.Toggled += (_, _) => Send(Line("hidden", !visible.IsOn));
            var head = new Grid();
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            head.Children.Add(new TextBlock { Text = name, VerticalAlignment = VerticalAlignment.Center });
            Grid.SetColumn(visible, 1);
            head.Children.Add(visible);
            card.Children.Add(new Expander
            {
                Header = head, Content = body, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
                IsExpanded = first && Environment.GetEnvironmentVariable("CHARTIZER_POPUP") is { Length: > 0 },
            });
            first = false;
        }
        if (st["levels"] is JsonArray levels)
        {
            var text = new TextBox { Text = string.Join(", ", levels.Select(x => ((double?)x ?? 0).ToString(System.Globalization.CultureInfo.InvariantCulture))), Width = 150 };
            text.LostFocus += (_, _) =>
            {
                var lv = new JsonArray();
                foreach (var part in text.Text.Split(','))
                    if (double.TryParse(part.Trim(), System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var v)) lv.Add(v);
                Send(new JsonObject { ["levels"] = lv });
            };
            card.Children.Add(LabeledRow("Levels", text));
            var show = new ToggleSwitch { IsOn = (bool?)st["showLevels"] != false, MinWidth = 0 };
            show.Toggled += (_, _) => Send(new JsonObject { ["showLevels"] = show.IsOn });
            card.Children.Add(LabeledRow("Show Levels", show));
            var fill = new ToggleSwitch { IsOn = (bool?)st["levelFill"] == true, MinWidth = 0 };
            fill.Toggled += (_, _) => Send(new JsonObject { ["levelFill"] = fill.IsOn });
            card.Children.Add(LabeledRow("Shade Between Levels", fill));
        }
    }

    /// <summary>VWAP's anchor (auto, a period, the bars in view or a date) and its ±σ bands with the inner band's fill
    /// (VWAPSettings on the Mac); the core keeps them as the study's "vw".</summary>
    private void VwapRows(StackPanel card, JsonNode st, string id, Action rebuild)
    {
        if (st["vwap"] is not JsonObject vw) return;
        void Send(JsonObject o, bool again = false) { Cmd(new JsonObject { ["cmd"] = "updateStudy", ["id"] = id, ["vwap"] = o }); Changed(); if (again) rebuild(); }
        var anchors = vw["anchors"]?.AsArray().Select(a => ((string?)a![0] ?? "", (string?)a[1] ?? "")).ToList() ?? new();
        var anchor = (string?)vw["anchor"] ?? "";
        var isDate = anchor.StartsWith("t:");
        var box = new ComboBox { ItemsSource = anchors.Select(a => a.Item2).ToList(), Width = 150 };
        box.SelectedIndex = Math.Max(0, anchors.FindIndex(a => a.Item1 == (isDate ? "date" : anchor)));
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedIndex < 0) return;
            var v = anchors[box.SelectedIndex].Item1;
            if (v == (isDate ? "date" : anchor)) return;
            Send(new JsonObject { ["anchor"] = v.Length == 0 ? null : v }, again: true);
        };
        card.Children.Add(LabeledRow("Anchor", box));
        if (isDate && (double?)vw["date"] is double t)
        {
            // The day it starts, in this device's calendar (as the Mac's DateField).
            var picker = new CalendarDatePicker { Date = DateTimeOffset.FromUnixTimeSeconds((long)t).ToLocalTime(), Width = 150 };
            picker.DateChanged += (_, e) =>
            {
                if (e.NewDate is not { } d) return;
                var start = new DateTimeOffset(new DateTime(d.Year, d.Month, d.Day, 0, 0, 0, DateTimeKind.Local));
                Send(new JsonObject { ["anchor"] = $"t:{start.ToUnixTimeSeconds()}" });
            };
            picker.Width = 150;
            card.Children.Add(LabeledRow("From", WithDatePresets(picker)));
        }
        var bands = vw["bands"]?.AsArray().Select(b => (bool?)b == true).ToList() ?? new() { false, false, false };
        var mult = vw["multiples"]?.AsArray().Select(m => (double?)m ?? 0).ToList() ?? new();
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        for (var k = 0; k < 3; k++)
        {
            var idx = k;
            var cb = new CheckBox { Content = $"±{(k < mult.Count ? mult[k] : k + 1):0.##}σ", IsChecked = k < bands.Count && bands[k], MinWidth = 0 };
            cb.Click += (_, _) =>
            {
                while (bands.Count < 3) bands.Add(false);
                bands[idx] = cb.IsChecked == true;
                Send(new JsonObject { ["bands"] = new JsonArray(bands.Select(b => (JsonNode?)b).ToArray()) });
            };
            row.Children.Add(cb);
        }
        card.Children.Add(LabeledRow("Bands", row));
        var fill = new CheckBox { Content = "Inner Band", IsChecked = (bool?)vw["fill"] == true, MinWidth = 0 };
        fill.Click += (_, _) => Send(new JsonObject { ["fill"] = fill.IsChecked == true });
        card.Children.Add(LabeledRow("Band Fill", fill));
    }

    private static TextBlock SettingsCaption(string text) => new()
    {
        Text = text, TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
        Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
    };

    /// <summary>A volume profile's options (ProfileSettings): period (fixed range), placement, style, outline width and
    /// the on / off parts. Colors follow the chart theme.</summary>
    private void ProfileRows(StackPanel card, JsonNode st, string id)
    {
        if (st["vp"] is not JsonObject vp) return;
        void Send(JsonObject v) { v["cmd"] = "updateStudy"; v["id"] = id; Cmd(v); Changed(); LoadExtras(); }
        void SendVp(string key, JsonNode? value) => Send(new JsonObject { ["vp"] = new JsonObject { [key] = value } });
        var isFixed = st["periods"] is JsonArray;
        if (st["periods"] is JsonArray periods)
        {
            var items = new List<(string Name, string Title)> { ("", "Automatic") };
            items.AddRange(periods.Select(p => ((string?)p?["name"] ?? "", (string?)p?["title"] ?? "")).Where(p => p.Item1.Length > 0));
            var box = new ComboBox { ItemsSource = items.Select(i => i.Title).ToList(), Width = 150 };
            box.SelectedIndex = Math.Max(0, items.FindIndex(i => i.Name == ((string?)st["period"] ?? "")));
            box.SelectionChanged += (_, _) => { if (box.SelectedIndex >= 0) Send(new JsonObject { ["period"] = items[box.SelectedIndex].Name }); };
            card.Children.Add(LabeledRow("Period", box));
        }
        var place = new ComboBox { ItemsSource = new List<string> { "Left", "Right" }, SelectedIndex = (bool?)vp["left"] == true ? 0 : 1, Width = 150 };
        place.SelectionChanged += (_, _) => { if (place.SelectedIndex >= 0) SendVp("left", place.SelectedIndex == 0); };
        card.Children.Add(LabeledRow("Placement", place));
        var styles = new List<(string Name, string Title)> { ("filled", "Filled"), ("outline", "Outline only"), ("both", "Outline and fill") };
        var curStyle = (string?)vp["style"] ?? ((bool?)vp["outline"] == true ? "both" : "filled");
        var style = new ComboBox { ItemsSource = styles.Select(x => x.Title).ToList(), SelectedIndex = Math.Max(0, styles.FindIndex(x => x.Name == curStyle)), Width = 150 };
        var width = new NumberBox
        {
            Value = (double?)vp["outlineWidth"] ?? 1, Minimum = 0.5, Maximum = 4, SmallChange = 0.5,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Width = 150,
        };
        var widthRow = LabeledRow("Outline Width", width);
        widthRow.Visibility = curStyle == "filled" ? Visibility.Collapsed : Visibility.Visible;
        style.SelectionChanged += (_, _) =>
        {
            if (style.SelectedIndex < 0) return;
            var s = styles[style.SelectedIndex].Name;
            widthRow.Visibility = s == "filled" ? Visibility.Collapsed : Visibility.Visible;
            Send(new JsonObject { ["vp"] = new JsonObject { ["style"] = s, ["outline"] = s != "filled" } });
        };
        width.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) SendVp("outlineWidth", e.NewValue); };
        card.Children.Add(LabeledRow("Style", style));
        card.Children.Add(widthRow);
        var flags = new List<(string Key, string Title)> { ("split", "Up / down colors"), ("poc", "Point of Control"), ("valueArea", "Value Area Lines") };
        if (isFixed)
            flags.AddRange(new[]
            {
                ("extendPOC", "Extend POC until Revisited"), ("extendVA", "Extend Value Area until Revisited"),
                ("priorLevels", "Previous period high / low"), ("openLines", "Period Open Lines"), ("stats", "Volume and Range under Each"),
            });
        flags.Add(("labels", "Price Labels"));
        foreach (var (key, title) in flags)
        {
            var t = new ToggleSwitch { IsOn = (bool?)vp[key] == true, OnContent = "", OffContent = "", MinWidth = 0 };
            t.Toggled += (_, _) => SendVp(key, t.IsOn);
            card.Children.Add(LabeledRow(title, t));
        }
        card.Children.Add(SettingsCaption("Colors follow the chart theme."));
    }

    /// <summary>Net dollar volume's options (NetVolumeSettings): what to show, every venue added up (crypto), perpetuals,
    /// the wash-trading filter and the venues, with what was counted and filtered.</summary>
    private void NetVolumeRows(StackPanel card, JsonNode st, string id)
    {
        if (st["nv"] is not JsonObject nv) return;
        var note = SettingsCaption("");
        void ShowNote()
        {
            var r = Cmd(new { cmd = "netVolume", id });
            var parts = new[] { (string?)r?["note"], (string?)r?["detail"] }.Where(x => !string.IsNullOrEmpty(x)).ToList();
            note.Text = string.Join(" · ", parts);
            note.Visibility = parts.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        }
        void Send(JsonObject v) { Cmd(new JsonObject { ["cmd"] = "updateStudy", ["id"] = id, ["nv"] = v }); Changed(); LoadExtras(); ShowNote(); }
        static (string Name, string Title) Pair(JsonNode? n) =>
            n is JsonArray a ? ((string?)a[0] ?? "", (string?)a[1] ?? "") : ((string?)n?["name"] ?? "", (string?)n?["title"] ?? "");
        var modes = (st["nvModes"] as JsonArray ?? new JsonArray()).Select(Pair).Where(m => m.Name.Length > 0).ToList();
        if (modes.Count > 0)
        {
            var box = new ComboBox { ItemsSource = modes.Select(m => m.Title).ToList(), Width = 150 };
            box.SelectedIndex = Math.Max(0, modes.FindIndex(m => m.Name == (string?)nv["mode"]));
            box.SelectionChanged += (_, _) => { if (box.SelectedIndex >= 0) Send(new JsonObject { ["mode"] = modes[box.SelectedIndex].Name }); };
            card.Children.Add(LabeledRow("Show", box));
        }
        var venuesPanel = new StackPanel { Spacing = 4, Visibility = (bool?)nv["allVenues"] != false ? Visibility.Visible : Visibility.Collapsed };
        var all = new ToggleSwitch { IsOn = (bool?)nv["allVenues"] != false, OnContent = "", OffContent = "", MinWidth = 0 };
        all.Toggled += (_, _) => { venuesPanel.Visibility = all.IsOn ? Visibility.Visible : Visibility.Collapsed; Send(new JsonObject { ["allVenues"] = all.IsOn }); };
        card.Children.Add(LabeledRow("Crypto: Add Up Every Venue", all));
        var perps = new ToggleSwitch { IsOn = (bool?)nv["perps"] == true, OnContent = "", OffContent = "", MinWidth = 0 };
        perps.Toggled += (_, _) => Send(new JsonObject { ["perps"] = perps.IsOn });
        venuesPanel.Children.Add(LabeledRow("Include Perpetuals", perps));
        var outliers = new ToggleSwitch { IsOn = (bool?)nv["dropOutliers"] != false, OnContent = "", OffContent = "", MinWidth = 0 };
        outliers.Toggled += (_, _) => Send(new JsonObject { ["dropOutliers"] = outliers.IsOn });
        venuesPanel.Children.Add(LabeledRow("Filter Wash Trading (Outlier Venues)", outliers));
        venuesPanel.Children.Add(SettingsCaption("Venues"));
        var excluded = (nv["excluded"] as JsonArray ?? new JsonArray()).Select(x => (string?)x ?? "").ToHashSet();
        foreach (var (venue, title) in new[] { ("COINBASE", "Coinbase"), ("KRAKEN", "Kraken"), ("BINANCE", "Binance"), ("OKX", "OKX"), ("HYPERLIQUID", "Hyperliquid") })
        {
            var t = new ToggleSwitch { IsOn = !excluded.Contains(venue), OnContent = "", OffContent = "", MinWidth = 0 };
            t.Toggled += (_, _) =>
            {
                if (t.IsOn) excluded.Remove(venue); else excluded.Add(venue);
                Send(new JsonObject { ["excluded"] = new JsonArray(excluded.Select(x => (JsonNode?)JsonValue.Create(x)).ToArray()) });
            };
            venuesPanel.Children.Add(LabeledRow(title, t));
        }
        card.Children.Add(venuesPanel);
        card.Children.Add(note);
        card.Children.Add(SettingsCaption("Dollar volume = volume × typical price. A venue's bar is filtered when its volume per unit of price range is far above the other venues' (3 robust standard deviations)."));
        ShowNote();
        // The venue sums may still be loading: the caption follows when they come.
        Action refresh = ShowNote;
        extrasLoaded += refresh;
        note.Unloaded += (_, _) => extrasLoaded -= refresh;
    }

    private StackPanel AveragesPanel(Action rebuild)
    {
        var panel = new StackPanel { Spacing = 8 };
        var kinds = (Cmd(new { cmd = "maKinds" })?.AsArray() ?? new JsonArray()).Select(k => (string?)k ?? "").ToList();
        var list = Cmd(new { cmd = "averages" })?.AsArray() ?? new JsonArray();
        void Push(bool structural)
        {
            Cmd(new JsonObject { ["cmd"] = "setAverages", ["averages"] = JsonNode.Parse(list.ToJsonString()) });
            Changed();
            if (structural) rebuild();
        }
        var top = new Grid();
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.Children.Add(new TextBlock { Text = "Drawn on the price chart, in this order.", Opacity = 0.7, VerticalAlignment = VerticalAlignment.Center });
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        var reset = new Button { Content = "Reset to Defaults" };
        reset.Click += (_, _) => { Cmd(new { cmd = "resetAverages" }); Changed(); rebuild(); };
        var add = new Button { Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, Children = { new FontIcon { Glyph = "", FontSize = 12 }, new TextBlock { Text = "Add" } } }, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        add.Click += (_, _) => { list.Add(new JsonObject { ["kind"] = "SMA", ["length"] = 20, ["colorHex"] = "#2962FF" }); Push(true); };
        buttons.Children.Add(reset);
        buttons.Children.Add(add);
        Grid.SetColumn(buttons, 1);
        top.Children.Add(buttons);
        panel.Children.Add(top);
        var sources = new List<string> { "close", "open", "high", "low", "hl2", "hlc3", "ohlc4" };
        for (var i = 0; i < list.Count; i++)
        {
            var ma = list[i]!.AsObject();
            var title = new TextBlock { Text = $"{ma["kind"]} {ma["length"]}", VerticalAlignment = VerticalAlignment.Center };
            void Set(string k, JsonNode? v) { ma[k] = v; title.Text = $"{ma["kind"]} {ma["length"]}"; Push(false); }
            var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
            head.Children.Add(ColorButton((string?)ma["colorHex"], c => Set("colorHex", c)));
            head.Children.Add(title);
            var del = new Button { Content = new FontIcon { Glyph = "\uE74D", FontSize = 14 } };
            ToolTipService.SetToolTip(del, "Remove");
            var index = i;
            del.Click += (_, _) => { list.RemoveAt(index); Push(true); };
            var header = new Grid();
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            header.Children.Add(head);
            Grid.SetColumn(del, 1);
            header.Children.Add(del);
            var body = new StackPanel { Spacing = 4 };
            var kind = new ComboBox { ItemsSource = kinds, SelectedItem = (string?)ma["kind"], Width = 150 };
            kind.SelectionChanged += (_, _) => { if (kind.SelectedItem is string k) Set("kind", k); };
            body.Children.Add(LabeledRow("Type", kind));
            var len = new NumberBox { Value = (double?)ma["length"] ?? 20, Minimum = 1, Maximum = 2000, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Width = 150 };
            len.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) Set("length", (int)Math.Round(e.NewValue)); };
            body.Children.Add(LabeledRow("Length", len));
            var src = new ComboBox { ItemsSource = sources, SelectedItem = (string?)ma["source"] ?? "close", Width = 150 };
            src.SelectionChanged += (_, _) => { if (src.SelectedItem is string x) Set("source", x); };
            body.Children.Add(LabeledRow("Source", src));
            var off = new NumberBox { Value = (double?)ma["offset"] ?? 0, Minimum = -500, Maximum = 500, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Width = 150 };
            off.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) Set("offset", (int)Math.Round(e.NewValue)); };
            body.Children.Add(LabeledRow("Offset", off));
            var width = new NumberBox { Value = (double?)ma["width"] ?? 1.2, Minimum = 0.5, Maximum = 6, SmallChange = 0.5, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Width = 150 };
            width.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) Set("width", e.NewValue); };
            body.Children.Add(LabeledRow("Width", width));
            var dashed = new ToggleSwitch { IsOn = (bool?)ma["dashed"] == true, OnContent = "Dashed", OffContent = "Solid", MinWidth = 0 };
            dashed.Toggled += (_, _) => Set("dashed", dashed.IsOn);
            body.Children.Add(LabeledRow("Style", dashed));
            panel.Children.Add(new Expander
            {
                Header = header, Content = body, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
                IsExpanded = i == 0 && Environment.GetEnvironmentVariable("CHARTIZER_POPUP") is { Length: > 0 },
            });
        }
        return panel;
    }
}
