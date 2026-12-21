using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Chartizer;

/// <summary>Chart style settings (ChartTypes.swift's ChartStyleSettings): the type, candle body / border / wick colors
/// for up and down bars (each part switchable), the bars' and baseline's colors or black and white, the line's color
/// and width, bar thickness, area fill, baseline level, and the extended-hours shading's color and opacity, with Reset
/// to defaults. The style is the core session's (chartStyle / setChartStyle), saved with the chart's settings; the
/// shading is prefs.json's chart.extHoursColor / chart.extHoursOpacity / chart.overnightOpacity.</summary>
public sealed partial class MainWindow
{
    private ContentDialog? styleDialog;

    private void StyleButton_Click(object sender, RoutedEventArgs e) => _ = OpenChartStyle();

    /// <summary>Style fields go to every chart in the window (each keeps its own type, except when the type is what changed).</summary>
    private void SetChartStyle(JsonObject? fields, bool reset = false)
    {
        lock (chartLock)
            foreach (var h in cells)
            {
                var own = h == chart;
                var f = fields?.DeepClone().AsObject();
                if (!own) f?.Remove("type");
                Native.Command(h, new JsonObject { ["cmd"] = "setChartStyle", ["style"] = f, ["reset"] = reset, ["keepType"] = !own }.ToJsonString());
            }
        SaveChartSettings();
        SyncTypeBox();
        Canvas.Invalidate();
    }

    /// <summary>The type picker shows the active chart's type.</summary>
    private void SyncTypeBox()
    {
        var type = (string?)Cmd(new { cmd = "chartStyle" })?["style"]?["type"];
        var i = typeNames.IndexOf(type ?? "");
        if (i < 0 || i == TypeBox.SelectedIndex) return;
        syncingHeader = true;
        TypeBox.SelectedIndex = i;
        syncingHeader = false;
    }

    private async Task OpenChartStyle()
    {
        if (styleDialog != null) return;
        var content = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch };
        void Build() => content.Content = StylePanel(Build);
        Build();
        styleDialog = new ContentDialog
        {
            Title = "Chart Style", Content = new ScrollViewer { Content = content, MaxHeight = 600, Padding = new Thickness(0, 0, 16, 0) },
            PrimaryButtonText = "Done", SecondaryButtonText = "Reset to Defaults", DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot,
        };
        styleDialog.Resources["ContentDialogMaxWidth"] = 560.0;
        // Reset keeps the dialog open, showing the defaults.
        styleDialog.SecondaryButtonClick += (_, a) =>
        {
            a.Cancel = true;
            SetChartStyle(null, reset: true);
            // The shading's shipped values (prefs.rs `shipped`, as Defaults.swift reads them).
            var shipped = JsonNode.Parse(Native.Call("""{"fn":"swift.prefsDefaults"}"""));
            SetPref(new JsonObject { ["chart.extHoursColor"] = shipped?["extHoursColor"]?.DeepClone() ?? "", ["chart.extHoursOpacity"] = shipped?["extHoursOpacity"]?.DeepClone() ?? 0,
                ["chart.overnightOpacity"] = shipped?["overnightOpacity"]?.DeepClone() ?? 12 });
            Build();
        };
        await styleDialog.ShowAsync();
        styleDialog = null;
    }

    private StackPanel StylePanel(Action rebuild)
    {
        var r = Cmd(new { cmd = "chartStyle" })!;
        var style = r["style"]!.AsObject();
        var shown = r["applied"]!.AsObject();
        var panel = new StackPanel { Spacing = 12, MinWidth = 440 };
        panel.Children.Add(ThemePicker(rebuild));

        var type = new ComboBox { Header = "Type", Width = 260 };
        foreach (var t in TypeBox.Items) type.Items.Add(t);
        type.SelectedIndex = typeNames.IndexOf((string?)style["type"] ?? "");
        type.SelectionChanged += (_, _) => { if (type.SelectedIndex >= 0) SetChartStyle(new JsonObject { ["type"] = typeNames[type.SelectedIndex] }); };
        panel.Children.Add(type);

        // Up / Down columns: Body, Border, Wick (each with its switch), the bars' and baseline's colors, the line.
        var grid = new Grid { ColumnSpacing = 12, RowSpacing = 8 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(130) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var row = 0;
        void Put(UIElement e, int col, int span = 1)
        {
            if (grid.RowDefinitions.Count <= row) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow((FrameworkElement)e, row);
            Grid.SetColumn((FrameworkElement)e, col);
            Grid.SetColumnSpan((FrameworkElement)e, span);
            grid.Children.Add(e);
        }
        TextBlock Caption(string t) => new() { Text = t, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center };
        Button Color(string key, bool enabled = true)
        {
            var b = ColorButton((string?)shown[key], hex => SetChartStyle(new JsonObject { [key] = hex }));
            b.IsEnabled = enabled;
            return b;
        }
        Put(Caption("Up"), 1); Put(Caption("Down"), 2); row++;
        foreach (var (title, show, up, down) in new[] { ("Body", "showBody", "upBody", "downBody"), ("Border", "showBorder", "upBorder", "downBorder"), ("Wick", "showWick", "upWick", "downWick") })
        {
            var on = new CheckBox { Content = title, IsChecked = (bool?)style[show] ?? true, MinWidth = 0 };
            on.Click += (_, _) => SetChartStyle(new JsonObject { [show] = on.IsChecked == true });
            Put(on, 0); Put(Color(up), 1); Put(Color(down), 2); row++;
        }
        var mono = (bool?)style["monoBars"] ?? true;
        Put(new TextBlock { Text = "Bars, Baseline", VerticalAlignment = VerticalAlignment.Center }, 0); Put(Color("upColor", !mono), 1); Put(Color("downColor", !mono), 2); row++;
        var bw = new CheckBox { Content = "Black and White", IsChecked = mono, MinWidth = 0 };
        bw.Click += (_, _) => { SetChartStyle(new JsonObject { ["monoBars"] = bw.IsChecked == true }); rebuild(); };
        Put(bw, 1, 2); row++;
        Put(new TextBlock { Text = "Line", VerticalAlignment = VerticalAlignment.Center }, 0); Put(Color("lineColor"), 1);
        var width = new NumberBox { Value = (double?)style["lineWidth"] ?? 1.5, Minimum = 0.5, Maximum = 5, SmallChange = 0.5, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline };
        width.ValueChanged += (_, a) => { if (!double.IsNaN(a.NewValue)) SetChartStyle(new JsonObject { ["lineWidth"] = Math.Clamp(a.NewValue, 0.5, 5) }); };
        ToolTipService.SetToolTip(width, "Line width (pt)");
        Put(width, 2);
        panel.Children.Add(grid);

        // Bar thickness, area fill and baseline level as percentages.
        UIElement Percent(string title, string key, double max)
        {
            var g = new Grid { ColumnSpacing = 10 };
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(110) });
            g.ColumnDefinitions.Add(new ColumnDefinition());
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(44) });
            var v = (double?)style[key] ?? 0;
            var label = new TextBlock { Text = $"{v * 100:0}%", VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Right };
            var s = new Slider { Minimum = key == "thickness" ? 10 : 0, Maximum = max * 100, Value = v * 100, StepFrequency = 1, VerticalAlignment = VerticalAlignment.Center };
            s.ValueChanged += (_, a) => { label.Text = $"{a.NewValue:0}%"; SetChartStyle(new JsonObject { [key] = a.NewValue / 100 }); };
            var t = new TextBlock { Text = title, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(s, 1); Grid.SetColumn(label, 2);
            g.Children.Add(t); g.Children.Add(s); g.Children.Add(label);
            return g;
        }
        panel.Children.Add(Percent("Bar Thickness", "thickness", 1));
        panel.Children.Add(Percent("Area Fill", "areaOpacity", 0.6));
        panel.Children.Add(Percent("Baseline Level", "baselineLevel", 1));

        panel.Children.Add(new MenuFlyoutSeparator());
        panel.Children.Add(ExtendedHoursSettings(rebuild));
        return panel;
    }

    /// <summary>Color of the pre- / post-market and overnight shading, the pre / post-market opacity and the overnight one ("Theme Color" goes back to the
    /// theme's warm gray).</summary>
    private StackPanel ExtendedHoursSettings(Action rebuild)
    {
        var prefs = Cmd(new { cmd = "prefs" })!;
        var color = (string?)prefs["chart.extHoursColor"] ?? "";
        var opacity = (double?)prefs["chart.extHoursOpacity"] ?? 0;
        var night = (double?)prefs["chart.overnightOpacity"] ?? 12;
        var p = new StackPanel { Spacing = 8 };
        var top = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
        top.Children.Add(new TextBlock { Text = "Extended Hours", VerticalAlignment = VerticalAlignment.Center, Width = 110 });
        var tint = color.Length > 0 ? color : IsDark ? "#C9BBA8" : "#8A7A66";
        top.Children.Add(ColorButton(tint, hex => SetPref(new JsonObject { ["chart.extHoursColor"] = hex })));
        if (color.Length > 0)
        {
            var theme = new HyperlinkButton { Content = "Theme Color", FontSize = 12, VerticalAlignment = VerticalAlignment.Center };
            theme.Click += (_, _) => { SetPref(new JsonObject { ["chart.extHoursColor"] = "" }); rebuild(); };
            top.Children.Add(theme);
        }
        p.Children.Add(top);
        p.Children.Add(OpacityRow("Opacity", opacity, "chart.extHoursOpacity"));
        p.Children.Add(OpacityRow("Overnight", night, "chart.overnightOpacity"));
        return p;
    }

    /// <summary>A 0–40 % slider for one of the shading's opacities (prefs.json <paramref name="key"/>).</summary>
    private Grid OpacityRow(string title, double value, string key)
    {
        var g = new Grid { ColumnSpacing = 10 };
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(110) });
        g.ColumnDefinitions.Add(new ColumnDefinition());
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(44) });
        var label = new TextBlock { Text = $"{value:0}%", VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Right };
        var s = new Slider { Minimum = 0, Maximum = 40, StepFrequency = 1, Value = value, VerticalAlignment = VerticalAlignment.Center };
        s.ValueChanged += (_, a) => { label.Text = $"{a.NewValue:0}%"; SetPref(new JsonObject { [key] = Math.Round(a.NewValue) }); };
        var t = new TextBlock { Text = title, VerticalAlignment = VerticalAlignment.Center };
        Grid.SetColumn(s, 1); Grid.SetColumn(label, 2);
        g.Children.Add(t); g.Children.Add(s); g.Children.Add(label);
        return g;
    }
}
