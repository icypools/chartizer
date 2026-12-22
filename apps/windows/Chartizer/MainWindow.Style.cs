using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Chartizer;

/// <summary>Chart style settings: the theme picker, then the core's rows (style_ui.rs) with WinUI's controls. The style
/// is the core session's (setChartStyle), saved with the chart's settings; the extended-hours shading is prefs.json's.</summary>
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
        var page = Cmd(new { cmd = "stylePage" });
        void Build() => content.Content = StylePanel(Build);
        Build();
        styleDialog = new ContentDialog
        {
            Title = (string?)page?["title"], Content = new ScrollViewer { Content = content, MaxHeight = 600, Padding = new Thickness(0, 0, 16, 0) },
            PrimaryButtonText = W("done"), SecondaryButtonText = (string?)page?["reset"], DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot,
        };
        styleDialog.Resources["ContentDialogMaxWidth"] = 560.0;
        // Reset keeps the dialog open, showing the defaults.
        styleDialog.SecondaryButtonClick += (_, a) =>
        {
            a.Cancel = true;
            EditStyle("reset", null);
            Build();
        };
        await styleDialog.ShowAsync();
        styleDialog = null;
    }

    /// <summary>A row's change: the core (style_ui.rs `edit`) says what goes into the chart's style and what into the prefs.</summary>
    private void EditStyle(string row, JsonNode? value)
    {
        var e = JsonNode.Parse(Native.Call(new JsonObject { ["fn"] = "styleEdit", ["row"] = row, ["value"] = value }.ToJsonString()));
        if ((bool?)e?["reset"] == true) SetChartStyle(null, reset: true);
        else if (e?["style"] is JsonObject s) SetChartStyle((JsonObject)s.DeepClone());
        if (e?["prefs"] is JsonObject p) SetPref((JsonObject)p.DeepClone());
    }

    private StackPanel StylePanel(Action rebuild)
    {
        var panel = new StackPanel { Spacing = 12, MinWidth = 440 };
        panel.Children.Add(ThemePicker(rebuild));
        // The candle parts, bars and line share one grid (their colors line up); the other rows stand on their own.
        var grid = new Grid { ColumnSpacing = 12, RowSpacing = 8 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(130) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        foreach (var r in Cmd(new { cmd = "stylePage" })?["rows"]?.AsArray() ?? new JsonArray())
            if (r != null) StyleRow(panel, grid, r, rebuild);
        return panel;
    }

    private void StyleRow(StackPanel panel, Grid grid, JsonNode r, Action rebuild)
    {
        var id = (string?)r["id"] ?? "";
        var label = (string?)r["label"] ?? "";
        void Send(string row, JsonNode? v) { EditStyle(row, v); if ((bool?)r["redraw"] == true) DispatcherQueue.TryEnqueue(() => rebuild()); }
        TextBlock Text(string? t) => new() { Text = t ?? "", VerticalAlignment = VerticalAlignment.Center };
        TextBlock Caption(string? t) => new() { Text = t ?? "", Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center };
        Button Swatch(JsonNode? c, bool enabled = true)
        {
            var b = ColorButton((string?)c?["color"], hex => Send((string?)c?["id"] ?? "", hex));
            b.IsEnabled = enabled;
            return b;
        }
        void Line(params (FrameworkElement Element, int Column, int Span)[] cells)
        {
            var row = grid.RowDefinitions.Count;
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            foreach (var (e, col, span) in cells)
            {
                Grid.SetRow(e, row); Grid.SetColumn(e, col); Grid.SetColumnSpan(e, span);
                grid.Children.Add(e);
            }
        }
        switch ((string?)r["kind"])
        {
            case "choice":
            {
                var box = ChoiceBox(label, r["options"], r["value"], v => Send(id, v));
                box.Header = label;
                box.Width = 260;
                panel.Children.Add(box);
                break;
            }
            case "columns":
                panel.Children.Add(grid);
                Line((Caption((string?)r["up"]), 1, 1), (Caption((string?)r["down"]), 2, 1));
                break;
            case "part":
            {
                var on = new CheckBox { Content = label, IsChecked = (bool?)r["shown"] == true, MinWidth = 0 };
                on.Click += (_, _) => Send(id, on.IsChecked == true);
                Line((on, 0, 1), (Swatch(r["up"]), 1, 1), (Swatch(r["down"]), 2, 1));
                break;
            }
            case "colors":
            {
                var enabled = (bool?)r["enabled"] == true;
                Line((Text(label), 0, 1), (Swatch(r["up"], enabled), 1, 1), (Swatch(r["down"], enabled), 2, 1));
                break;
            }
            case "toggle":
            {
                var on = new CheckBox { Content = label, IsChecked = (bool?)r["value"] == true, MinWidth = 0 };
                on.Click += (_, _) => Send(id, on.IsChecked == true);
                Line((on, 1, 2));
                break;
            }
            case "line":
            {
                var w = r["width"]!;
                var width = new NumberBox { Value = (double?)w["value"] ?? 1.5, Minimum = (double?)w["min"] ?? 0.5, Maximum = (double?)w["max"] ?? 5, SmallChange = (double?)w["step"] ?? 0.5, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline };
                width.ValueChanged += (_, a) => { if (!double.IsNaN(a.NewValue)) Send((string?)w["id"] ?? "", a.NewValue); };
                ToolTipService.SetToolTip(width, (string?)r["help"]);
                Line((Text(label), 0, 1), (Swatch(r), 1, 1), (width, 2, 1));
                break;
            }
            case "percent":
            {
                var g = new Grid { ColumnSpacing = 10 };
                g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(110) });
                g.ColumnDefinitions.Add(new ColumnDefinition());
                g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(44) });
                var percent = Text((string?)r["text"]);
                percent.HorizontalAlignment = HorizontalAlignment.Right;
                var s = new Slider { Minimum = (double?)r["min"] ?? 0, Maximum = (double?)r["max"] ?? 100, StepFrequency = 1, Value = (double?)r["value"] ?? 0, VerticalAlignment = VerticalAlignment.Center };
                AutomationProperties.SetName(s, label);
                s.ValueChanged += (_, a) => { percent.Text = $"{a.NewValue:0}%"; Send(id, a.NewValue); };
                Grid.SetColumn(s, 1); Grid.SetColumn(percent, 2);
                g.Children.Add(Text(label)); g.Children.Add(s); g.Children.Add(percent);
                panel.Children.Add(g);
                break;
            }
            case "tint":
            {
                var top = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
                var name = Text(label);
                name.Width = 110;
                var color = Swatch(r);
                ToolTipService.SetToolTip(color, (string?)r["help"]);
                top.Children.Add(name);
                top.Children.Add(color);
                if ((bool?)r["custom"] == true)
                {
                    var theme = new HyperlinkButton { Content = (string?)r["reset"], FontSize = 12, VerticalAlignment = VerticalAlignment.Center };
                    theme.Click += (_, _) => Send(id, "");
                    top.Children.Add(theme);
                }
                panel.Children.Add(top);
                break;
            }
            case "divider":
                panel.Children.Add(new MenuFlyoutSeparator());
                break;
        }
    }
}
