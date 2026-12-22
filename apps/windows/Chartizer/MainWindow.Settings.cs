using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Automation;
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

    private readonly TextBox indicatorSearch = new() { PlaceholderText = W("searchIndicators") };
    private readonly StackPanel indicatorRows = new();

    /// <summary>The Indicators flyout: "Settings…", a search, then the core's rows (menus.rs `indicator_picker`), as
    /// the Mac's picker: the averages' editor while they're on, built-ins switched on or off, and every indicator in
    /// "On the Price Chart" / "Below the Chart", each click adding one more.</summary>
    private void BuildIndicatorPicker()
    {
        var settings = new Button { Content = W("settingsMore"), HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Left };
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

    /// <summary>`only`: one legend line's settings alone ("st:&lt;id&gt;", "ma"), as the Mac's popover.</summary>
    private async void OpenChartSettings(int page, string? only = null)
    {
        if (settingsDialog != null) return;
        var study = only is { } key && key.StartsWith("st:") ? key[3..] : null;
        var bar = new SelectorBar();
        bar.Items.Add(new SelectorBarItem { Text = W("indicators"), Icon = new FontIcon { Glyph = "\uE9D9" } });
        bar.Items.Add(new SelectorBarItem { Text = W("movingAverages"), Icon = new FontIcon { Glyph = "\uE8FD" } });
        var body = new ScrollViewer { Height = 520, Padding = new Thickness(0, 0, 12, 0) };
        void Show()
        {
            body.Content = bar.SelectedItem == bar.Items[1] ? AveragesPanel(Show) : StudiesPanel(Show, study);
        }
        bar.SelectionChanged += (_, _) => Show();
        bar.SelectedItem = bar.Items[page];
        Show();
        var root = new StackPanel { Spacing = 8, Width = 600 };
        if (only == null) root.Children.Add(bar);
        root.Children.Add(body);
        var title = study != null ? (string?)Cmd(new { cmd = "studyPage", id = study })?["title"] ?? "" : only != null ? W("movingAverages") : W("chartSettings");
        settingsDialog = new ContentDialog { Title = title, Content = root, CloseButtonText = W("done"), XamlRoot = Root.XamlRoot };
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

    /// <summary>The indicators' cards; with `only` (an id) that indicator's alone, and the dialog closes once it's removed.</summary>
    private StackPanel StudiesPanel(Action rebuild, string? only = null)
    {
        var panel = new StackPanel { Spacing = 10 };
        var list = (Cmd(new { cmd = "studies" })?.AsArray() ?? new JsonArray()).Where(s => only == null || (string?)s?["id"] == only).ToList();
        if (only != null && list.Count == 0) settingsDialog?.Hide();
        // The moving averages and the volume, while on the chart: shown or hidden, and removed, like any indicator.
        var builtins = (Cmd(new { cmd = "builtins" })?.AsArray() ?? new JsonArray()).Where(b => only == null && (bool?)b?["on"] == true).ToList();
        foreach (var b in builtins)
        {
            var key = (string?)b!["key"] ?? "";
            var card = new StackPanel { Spacing = 4 };
            var head = new Grid();
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            head.Children.Add(new TextBlock { Text = (string?)b["title"], Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center });
            var remove = new Button { Content = new FontIcon { Glyph = "\uE74D", FontSize = 14 } };
            ToolTipService.SetToolTip(remove, W("removeIndicator"));
            remove.Click += (_, _) => { RemoveSeries(key); Changed(true); rebuild(); };
            Grid.SetColumn(remove, 1);
            head.Children.Add(remove);
            card.Children.Add(head);
            card.Children.Add(SettingsCaption((string?)b["detail"] ?? ""));
            var shown = new ToggleSwitch { IsOn = (bool?)b["hidden"] != true, OnContent = "", OffContent = "", MinWidth = 0 };
            shown.Toggled += (_, _) =>
            {
                if (Cmd(new { cmd = "setHidden", key, hidden = !shown.IsOn })?["prefs"] is JsonObject prefs) SetPref((JsonObject)prefs.DeepClone());
                ShowLegend();
                Canvas.Invalidate();
            };
            card.Children.Add(LabeledRow(W("shown"), shown));
            panel.Children.Add(Card(card));
        }
        if (list.Count == 0 && builtins.Count == 0)
            panel.Children.Add(new TextBlock { Text = W("noIndicators"), TextWrapping = TextWrapping.Wrap, Opacity = 0.7 });
        foreach (var st in list)
        {
            var id = (string?)st!["id"] ?? "";
            // The core's page (study_ui.rs): sections and rows in the Mac's order and words.
            var pg = Cmd(new { cmd = "studyPage", id }) ?? new JsonObject();
            var d = pg["defaults"];
            var card = new StackPanel { Spacing = 4 };
            var head = new Grid();
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            head.Children.Add(new TextBlock { Text = (string?)pg["title"], Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], VerticalAlignment = VerticalAlignment.Center });
            var actions = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            // "Save as My Default", and Reset to my default / to the shipped default (DefaultButtons on the Mac).
            var saveDefault = new Button { Content = (string?)d?["save"] };
            ToolTipService.SetToolTip(saveDefault, (string?)d?["saveHelp"]);
            var resetMenu = new MenuFlyout();
            var toMine = new MenuFlyoutItem { Text = (string?)d?["mineTitle"], Visibility = d?["mine"] is JsonValue ? Visibility.Visible : Visibility.Collapsed };
            var toShipped = new MenuFlyoutItem { Text = (string?)d?["shipped"] };
            resetMenu.Items.Add(toMine);
            resetMenu.Items.Add(toShipped);
            var reset = new DropDownButton { Content = (string?)d?["reset"], Flyout = resetMenu };
            ToolTipService.SetToolTip(reset, (string?)d?["resetHelp"]);
            saveDefault.Click += (_, _) =>
            {
                SetStudyDefaults(Cmd(new { cmd = "saveStudyDefault", id })?["defaults"]);
                saveDefault.Content = (string?)d?["saved"];
                toMine.Visibility = Visibility.Visible;
            };
            void ResetTo(string to) { SetStudyDefaults(Cmd(new { cmd = "resetStudy", id, to })?["defaults"]); Changed(); rebuild(); }
            toMine.Click += (_, _) => ResetTo("mine");
            toShipped.Click += (_, _) => ResetTo("shipped");
            var remove = new Button { Content = new FontIcon { Glyph = "\uE74D", FontSize = 14 } };
            ToolTipService.SetToolTip(remove, (string?)pg["remove"]);
            AutomationProperties.SetName(remove, (string?)pg["remove"]);
            remove.Click += (_, _) => { Cmd(new { cmd = "removeStudy", id }); Changed(true); rebuild(); };
            actions.Children.Add(saveDefault);
            actions.Children.Add(reset);
            actions.Children.Add(remove);
            Grid.SetColumn(actions, 1);
            head.Children.Add(actions);
            card.Children.Add(head);
            var firstLine = true;
            foreach (var sec in pg["sections"]?.AsArray() ?? new JsonArray())
            {
                card.Children.Add(new TextBlock { Text = ((string?)sec?["title"] ?? "").ToUpperInvariant(), FontSize = 11, FontWeight = FontWeights.SemiBold, Opacity = 0.7, Margin = new Thickness(0, 6, 0, 0) });
                foreach (var r in sec?["rows"]?.AsArray() ?? new JsonArray())
                    if (r != null) PageRow(card, id, r, rebuild, ref firstLine);
            }
            // Net volume says which venues were counted once they are in: drawn again when they come.
            if ((string?)st["kind"] == "Net Dollar Volume")
            {
                extrasLoaded += rebuild;
                card.Unloaded += (_, _) => extrasLoaded -= rebuild;
            }
            card.Children.Add(SettingsCaption((string?)pg["footer"] ?? ""));
            panel.Children.Add(Card(card));
        }
        return panel;
    }

    /// <summary>One row of the core's page with WinUI's controls; an edit goes back as the core's studyEdit. `rebuild`
    /// draws the page again, for a row others come and go with.</summary>
    private void PageRow(StackPanel card, string id, JsonNode r, Action rebuild, ref bool firstLine)
    {
        var row = (string?)r["id"] ?? "";
        var label = (string?)r["label"] ?? "";
        void Send(JsonNode? value, string? field = null, string? item = null)
        {
            Cmd(new JsonObject { ["cmd"] = "studyEdit", ["id"] = id, ["row"] = item ?? row, ["value"] = value, ["field"] = field });
            Changed();
            if ((bool?)r["loads"] == true) LoadExtras();
            if ((bool?)r["redraw"] == true) DispatcherQueue.TryEnqueue(() => rebuild());
        }
        double N(string k, double d = 0) => (double?)r[k] ?? d;
        switch ((string?)r["kind"])
        {
            case "number":
            case "percent":
            case "stepper":
            {
                var nb = new NumberBox { Value = N("value"), Minimum = N("min"), Maximum = N("max"), SmallChange = N("step", 1), SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Width = 150 };
                AutomationProperties.SetName(nb, label);
                nb.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) Send(e.NewValue); };
                if ((string?)r["hint"] is string hint)
                {
                    var sp = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                    sp.Children.Add(new TextBlock { Text = hint, FontSize = 11, Opacity = 0.7, VerticalAlignment = VerticalAlignment.Center });
                    sp.Children.Add(nb);
                    card.Children.Add(LabeledRow(label, sp));
                }
                else card.Children.Add(LabeledRow(label, nb));
                break;
            }
            case "choice":
            {
                card.Children.Add(LabeledRow(label, ChoiceBox(label, r["options"], r["value"], v => Send(v))));
                break;
            }
            case "line":
            {
                var body = new StackPanel { Spacing = 4 };
                body.Children.Add(LabeledRow(W("color"), ColorButton((string?)r["color"], c => Send(c, "color"))));
                if ((bool?)r["sized"] != false)
                {
                    var w = new NumberBox { Value = N("width", 1.2), Minimum = N("minWidth", 0.5), Maximum = N("maxWidth", 6), SmallChange = N("widthStep", 0.5), SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Width = 150 };
                    w.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) Send(e.NewValue, "width"); };
                    body.Children.Add(LabeledRow(W("width"), w));
                }
                if ((bool?)r["dashable"] == true)
                {
                    var dashed = new CheckBox { Content = W("dashed"), IsChecked = (bool?)r["dashed"] == true };
                    dashed.Click += (_, _) => Send(dashed.IsChecked == true, "dashed");
                    body.Children.Add(dashed);
                }
                var visible = new ToggleSwitch { IsOn = (bool?)r["shown"] != false, OnContent = "", OffContent = "", MinWidth = 0 };
                AutomationProperties.SetName(visible, label);
                visible.Toggled += (_, _) => Send(visible.IsOn, "shown");
                var head = new Grid();
                head.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                head.Children.Add(new TextBlock { Text = label, VerticalAlignment = VerticalAlignment.Center });
                Grid.SetColumn(visible, 1);
                head.Children.Add(visible);
                card.Children.Add(new Expander
                {
                    Header = head, Content = body, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
                    IsExpanded = firstLine && Environment.GetEnvironmentVariable("CHARTIZER_POPUP") is { Length: > 0 },
                });
                firstLine = false;
                break;
            }
            case "levels":
            {
                var sp = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                var show = new CheckBox { IsChecked = (bool?)r["shown"] != false, MinWidth = 0 };
                AutomationProperties.SetName(show, label);
                show.Click += (_, _) => Send(show.IsChecked == true);
                var text = new TextBox { Text = (string?)r["text"] ?? "", Width = 150 };
                ToolTipService.SetToolTip(text, (string?)r["help"]);
                text.LostFocus += (_, _) => Send(text.Text);
                sp.Children.Add(show);
                sp.Children.Add(text);
                card.Children.Add(LabeledRow(label, sp));
                break;
            }
            case "toggle":
            {
                FrameworkElement control;
                if ((string?)r["detail"] is { } detail)
                {
                    var t = new CheckBox { Content = detail, IsChecked = (bool?)r["value"] == true, MinWidth = 0 };
                    t.Click += (_, _) => Send(t.IsChecked == true);
                    control = t;
                }
                else
                {
                    var t = new ToggleSwitch { IsOn = (bool?)r["value"] == true, OnContent = "", OffContent = "", MinWidth = 0 };
                    t.Toggled += (_, _) => Send(t.IsOn);
                    control = t;
                }
                AutomationProperties.SetName(control, label);
                card.Children.Add(LabeledRow(label, control));
                break;
            }
            case "toggles":
            {
                var boxes = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
                foreach (var it in r["items"]?.AsArray() ?? new JsonArray())
                {
                    var item = (string?)it?["id"];
                    var cb = new CheckBox { Content = (string?)it?["title"], IsChecked = (bool?)it?["value"] == true, MinWidth = 0 };
                    AutomationProperties.SetName(cb, (string?)it?["long"]);
                    cb.Click += (_, _) => Send(cb.IsChecked == true, item: item);
                    boxes.Children.Add(cb);
                }
                card.Children.Add(LabeledRow(label, boxes));
                break;
            }
            case "date":
            {
                // The day (and time, on intraday charts) on this device's clock.
                var at = DateTimeOffset.FromUnixTimeSeconds((long)N("value")).ToLocalTime();
                var picker = new CalendarDatePicker { Date = at, Width = 150 };
                var clock = new TimePicker { Time = at.TimeOfDay, Visibility = (bool?)r["time"] == true ? Visibility.Visible : Visibility.Collapsed };
                void SendDate()
                {
                    if (picker.Date is not { } d) return;
                    var time = (bool?)r["time"] == true ? clock.Time : TimeSpan.Zero;
                    Send(new DateTimeOffset(DateTime.SpecifyKind(d.LocalDateTime.Date + time, DateTimeKind.Local)).ToUnixTimeSeconds());
                }
                picker.DateChanged += (_, _) => SendDate();
                clock.TimeChanged += (_, _) => SendDate();
                var sp = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                sp.Children.Add(WithDatePresets(picker));
                sp.Children.Add(clock);
                card.Children.Add(LabeledRow(label, sp));
                break;
            }
            case "heading":
                card.Children.Add(new TextBlock { Text = label, FontWeight = FontWeights.SemiBold, Margin = new Thickness(0, 6, 0, 0) });
                break;
            case "caption":
                card.Children.Add(SettingsCaption(label));
                break;
            case "note":
                card.Children.Add(new TextBlock { Text = label, Opacity = 0.7 });
                break;
        }
    }

    private static TextBlock SettingsCaption(string text) => new()
    {
        Text = text, TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
        Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
    };

    /// <summary>A combo box over the core's [{value, title}] options, showing the titles; changed gets the chosen value.</summary>
    private static ComboBox ChoiceBox(string? name, JsonNode? options, JsonNode? current, Action<JsonNode?> changed)
    {
        var opts = options?.AsArray() ?? new JsonArray();
        var values = opts.Select(o => o?["value"]?.ToJsonString()).ToList();
        var box = new ComboBox { ItemsSource = opts.Select(o => (string?)o?["title"] ?? "").ToList(), SelectedIndex = Math.Max(0, values.IndexOf(current?.ToJsonString())), Width = 190 };
        AutomationProperties.SetName(box, name);
        box.SelectionChanged += (_, _) => { if (box.SelectedIndex >= 0) changed(opts[box.SelectedIndex]?["value"]?.DeepClone()); };
        return box;
    }

    /// <summary>The moving averages' editor from the core (averages_ui.rs): the Mac's rows, words and rules. Each change
    /// goes back as a command; the page is drawn again when the list or a name changed.</summary>
    private StackPanel AveragesPanel(Action rebuild)
    {
        var panel = new StackPanel { Spacing = 8 };
        var pg = Cmd(new { cmd = "averagesPage" }) ?? new JsonObject();
        string Word(string k) => (string?)pg["words"]?[k] ?? "";
        void Run(JsonObject c, bool structural)
        {
            var r = Cmd(c);
            if (r?["prefs"] is JsonObject p) SetFilePrefs(p);
            Changed(structural);
            if (structural) rebuild();
        }
        var top = new Grid();
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.Children.Add(new TextBlock { Text = (string?)pg["empty"] ?? (string?)pg["help"], Opacity = 0.7, VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.Wrap });
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        var d = pg["defaults"];
        var saveDefault = new Button { Content = (string?)d?["save"] };
        ToolTipService.SetToolTip(saveDefault, (string?)d?["saveHelp"]);
        var resetMenu = new MenuFlyout();
        var toMine = new MenuFlyoutItem { Text = (string?)d?["mineTitle"], Visibility = d?["mine"] is JsonValue ? Visibility.Visible : Visibility.Collapsed };
        var toShipped = new MenuFlyoutItem { Text = (string?)d?["shipped"] };
        resetMenu.Items.Add(toMine);
        resetMenu.Items.Add(toShipped);
        var reset = new DropDownButton { Content = (string?)d?["reset"], Flyout = resetMenu };
        ToolTipService.SetToolTip(reset, (string?)d?["resetHelp"]);
        saveDefault.Click += (_, _) =>
        {
            Run(new JsonObject { ["cmd"] = "saveAveragesDefault" }, false);
            saveDefault.Content = (string?)d?["saved"];
            toMine.Visibility = Visibility.Visible;
        };
        toMine.Click += (_, _) => Run(new JsonObject { ["cmd"] = "resetAverages", ["to"] = "mine" }, true);
        toShipped.Click += (_, _) => Run(new JsonObject { ["cmd"] = "resetAverages", ["to"] = "shipped" }, true);
        var add = new Button { Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, Children = { new FontIcon { Glyph = "\uE710", FontSize = 12 }, new TextBlock { Text = (string?)pg["add"] } } }, Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        add.Click += (_, _) => Run(new JsonObject { ["cmd"] = "averageAdd" }, true);
        buttons.Children.Add(saveDefault);
        buttons.Children.Add(reset);
        buttons.Children.Add(add);
        Grid.SetColumn(buttons, 1);
        top.Children.Add(buttons);
        panel.Children.Add(top);
        var ranges = pg["ranges"];
        double R(string k, int i) => (double?)ranges?[k]?[i] ?? 0;
        var rows = pg["rows"]?.AsArray() ?? new JsonArray();
        for (var i = 0; i < rows.Count; i++)
        {
            var ma = rows[i]!;
            var id = (string?)ma["id"] ?? "";
            // A new name in the title (type, length, source, offset) needs the page again; other values don't.
            void Set(string field, JsonNode? v) => Run(new JsonObject { ["cmd"] = "averagesEdit", ["id"] = id, ["field"] = field, ["value"] = v }, field is "kind" or "length" or "source" or "offset");
            var head = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
            var shown = new CheckBox { IsChecked = (bool?)ma["shown"] != false, MinWidth = 0, Padding = new Thickness(0) };
            ToolTipService.SetToolTip(shown, Word("show"));
            AutomationProperties.SetName(shown, Word("show"));
            shown.Click += (_, _) => Set("shown", shown.IsChecked == true);
            head.Children.Add(shown);
            head.Children.Add(ColorButton((string?)ma["color"], c => Set("color", c)));
            head.Children.Add(new TextBlock { Text = (string?)ma["title"], VerticalAlignment = VerticalAlignment.Center });
            var del = new Button { Content = new FontIcon { Glyph = "\uE74D", FontSize = 14 } };
            ToolTipService.SetToolTip(del, Word("remove"));
            AutomationProperties.SetName(del, Word("remove"));
            del.Click += (_, _) => Run(new JsonObject { ["cmd"] = "averageRemove", ["id"] = id }, true);
            var header = new Grid();
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            header.Children.Add(head);
            Grid.SetColumn(del, 1);
            header.Children.Add(del);
            var body = new StackPanel { Spacing = 4 };
            body.Children.Add(LabeledRow(Word("type"), ChoiceBox(Word("type"), pg["kinds"], ma["kind"], v => Set("kind", v))));
            NumberBox Num(string name, string k, double value, double step)
            {
                var n = new NumberBox { Value = value, Minimum = R(k, 0), Maximum = R(k, 1), SmallChange = step, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline, Width = 190 };
                AutomationProperties.SetName(n, name);
                return n;
            }
            var len = Num(Word("length"), "length", (double?)ma["length"] ?? 20, 1);
            len.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) Set("length", e.NewValue); };
            body.Children.Add(LabeledRow(Word("length"), len));
            body.Children.Add(LabeledRow(Word("source"), ChoiceBox(Word("source"), pg["sources"], ma["source"], v => Set("source", v))));
            var off = Num(Word("offset"), "offset", (double?)ma["offset"] ?? 0, 1);
            ToolTipService.SetToolTip(off, Word("offsetHelp"));
            off.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) Set("offset", e.NewValue); };
            body.Children.Add(LabeledRow(Word("offset"), off));
            var width = Num(Word("width"), "width", (double?)ma["width"] ?? 1.2, R("width", 2));
            width.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) Set("width", e.NewValue); };
            body.Children.Add(LabeledRow(Word("width"), width));
            var dashed = new CheckBox { Content = Word("dashed"), IsChecked = (bool?)ma["dashed"] == true };
            dashed.Click += (_, _) => Set("dashed", dashed.IsChecked == true);
            body.Children.Add(dashed);
            panel.Children.Add(new Expander
            {
                Header = header, Content = body, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
                IsExpanded = i == 0 && Environment.GetEnvironmentVariable("CHARTIZER_POPUP") is { Length: > 0 },
            });
        }
        return panel;
    }
}
