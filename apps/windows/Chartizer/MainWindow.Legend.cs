using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The chart's legend (ChartView's legend): the symbol and OHLC line, then a row for the moving averages with
/// each value in its color, one for each overlay indicator and one for the volume (the core's legendRows, read at the
/// bar under the crosshair), then that bar's earnings and dividends; an indicator in a
/// pane of its own has its line at the top of that pane. Under the pointer a line shows its buttons. A chevron under the rows folds them to a count
/// ("3 indicators"), one setting for every chart (prefs.json "chart.legendFolded", the Mac's; AI control's
/// set_preferences legend_folded). With it the chart zone's short name in the corner under the price axis
/// (TimeZoneCornerButton); a click opens Settings, where the zone is picked.</summary>
public sealed partial class MainWindow
{
    private bool? legendFolded;
    private string? shownLegendRows;
    private Button? zoneCorner;

    private bool LegendFolded => legendFolded ??= (bool?)FilePref("chart.legendFolded") == true;

    /// <summary>Folds or unfolds the rows and remembers it; every window's legend follows.</summary>
    private void SetLegendFolded(bool on)
    {
        SetFilePref("chart.legendFolded", on);
        ShowLegendFold();
    }

    private static void ShowLegendFold()
    {
        foreach (var w in OpenWindows)
        {
            w.legendFolded = null;
            w.shownLegendRows = null;
            w.ShowLegend();
        }
    }

    /// <summary>Puts the active chart's legend on screen (call it wherever the legend can have changed).</summary>
    private void ShowLegend()
    {
        string json;
        lock (chartLock) json = Native.Command(chart, "{\"cmd\":\"legendRows\"}");
        // The crosshair moves this many times a second: the rows are rebuilt only when they read differently.
        if (json == shownLegendRows) return;
        shownLegendRows = json;
        var v = JsonNode.Parse(json);
        Legend.Inlines.Clear();
        foreach (var r in v?["head"]?["runs"] as JsonArray ?? new JsonArray())
        {
            var run = new Run { Text = (Legend.Inlines.Count > 0 ? "  " : "") + ((string?)r?[0] ?? "") };
            if ((string?)r?[1] is { } c) run.Foreground = new SolidColorBrush(ParseColor(c));
            else if ((bool?)r?[2] == true) run.Foreground = Secondary;
            Legend.Inlines.Add(run);
        }
        var rows = v?["rows"] as JsonArray ?? new JsonArray();
        var folded = LegendFolded && rows.Count > 0;
        var lines = folded ? new List<JsonNode?>() : rows.ToList();
        FillLines(LegendRows.Children, lines);
        // The compared symbols are never folded away (they aren't indicators).
        FillLines(CompareChips.Children, (v?["compares"] as JsonArray ?? new JsonArray()).ToList());
        // The bar's earnings and dividends: lines without a key, so without buttons.
        FillLines(LegendEvents.Children, (v?["events"] as JsonArray ?? new JsonArray())
            .Select(e => (JsonNode?)new JsonObject { ["title"] = "", ["values"] = new JsonArray(new JsonObject { ["text"] = (string?)e }) }).ToList());
        // Each indicator pane's line, at the top of its pane.
        var panes = v?["panes"] as JsonArray ?? new JsonArray();
        for (; paneLines.Count > panes.Count; paneLines.RemoveAt(paneLines.Count - 1)) ChartGrid.Children.Remove(paneLines[^1]);
        while (paneLines.Count < panes.Count)
        {
            var line = new LegendLine(this) { VerticalAlignment = VerticalAlignment.Top };
            paneLines.Add(line);
            // Under the drawing tools' menus and the dialogs, over the chart.
            ChartGrid.Children.Insert(ChartGrid.Children.IndexOf(LegendPanel) + 1, line);
        }
        for (var i = 0; i < panes.Count; i++) paneLines[i].Fill(panes[i]);
        PlacePaneLines();
        LegendFold.Visibility = rows.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        var fold = v?["fold"];
        var label = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        label.Children.Add(new FontIcon { Glyph = folded ? "\uE70D" : "\uE70E", FontSize = 9 });
        if (folded) label.Children.Add(new TextBlock { Text = (string?)fold?["count"] ?? "", FontSize = 11 });
        LegendFold.Content = label;
        var tip = (string?)fold?[folded ? "show" : "hide"] ?? "";
        ToolTipService.SetToolTip(LegendFold, tip);
        AutomationProperties.SetName(LegendFold, tip);
        ShowZoneCorner(v);
    }

    /// <summary>The indicator panes' own lines, over the chart.</summary>
    private readonly List<LegendLine> paneLines = new();

    /// <summary>One line for each row, kept between updates so the pointer stays on it; the extra ones removed.</summary>
    private void FillLines(UIElementCollection target, List<JsonNode?> rows)
    {
        while (target.Count > rows.Count) target.RemoveAt(target.Count - 1);
        while (target.Count < rows.Count) target.Add(new LegendLine(this));
        for (var i = 0; i < rows.Count; i++) ((LegendLine)target[i]).Fill(rows[i]);
    }

    /// <summary>Puts each pane's line at the top of its pane in the active chart, clear of the drawing tools.</summary>
    private void PlacePaneLines()
    {
        var f = ActiveFrame();
        foreach (var line in paneLines)
        {
            var top = f.Y + line.PaneTop + 3;
            var left = LegendLeft(f, top, 20, 8);
            line.Margin = new Thickness(f.X + left, top, 0, 0);
            line.MaxWidth = Math.Max(0, f.Width - left - AxisWidth);
        }
    }

    /// <summary>A legend line: what it shows and its values, then its buttons (menus.rs `legend_buttons`: hide, move,
    /// settings, remove) under the pointer, and while what it shows is hidden. A click selects it (drawn stronger), a
    /// right-click opens its menu.</summary>
    private sealed partial class LegendLine : Grid
    {
        private readonly MainWindow window;
        private readonly TextBlock text = new() { FontSize = 12, TextTrimming = TextTrimming.CharacterEllipsis, VerticalAlignment = VerticalAlignment.Center };
        private readonly StackPanel buttons = new() { Orientation = Orientation.Horizontal };
        private readonly Border capsule;
        private string shown = "", shownButtons = "";
        private bool over, hidden;

        public string Key { get; private set; } = "";
        public double PaneTop { get; private set; }

        public LegendLine(MainWindow window)
        {
            this.window = window;
            HorizontalAlignment = HorizontalAlignment.Left;
            Padding = new Thickness(4, 0, 4, 0);
            CornerRadius = new CornerRadius(4);
            MinHeight = 20;
            ColumnSpacing = 6;
            BorderThickness = new Thickness(1);
            ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            capsule = new Border
            {
                Child = buttons, CornerRadius = new CornerRadius(9), Padding = new Thickness(3, 0, 3, 0), BorderThickness = new Thickness(1), Height = 18,
                Background = (Brush)Application.Current.Resources["AcrylicInAppFillColorDefaultBrush"],
                BorderBrush = (Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"], Visibility = Visibility.Collapsed,
            };
            SetColumn(capsule, 1);
            Children.Add(text);
            Children.Add(capsule);
            PointerEntered += (_, _) => Hover(true);
            PointerExited += (_, _) => Hover(false);
            PointerCanceled += (_, _) => Hover(false);
            text.Tapped += (_, e) => { if (Key == "") return; window.SelectSeries(Key); e.Handled = true; };
            RightTapped += (_, e) => { if (Key == "") return; OpenMenu(e.GetPosition(this)); e.Handled = true; };
        }

        public void OpenMenu(Windows.Foundation.Point at)
        {
            window.SelectSeries(Key);
            window.LegendMenu(Key).ShowAt(this, at);
        }

        /// <summary>As under the pointer, or not.</summary>
        public void Hover(bool on)
        {
            over = on;
            Look();
        }

        private void Look()
        {
            Background = over && Key != "" ? (Brush)Application.Current.Resources["SubtleFillColorSecondaryBrush"] : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            capsule.Visibility = Key != "" && (over || hidden) && buttons.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        }

        /// <summary>Puts one of the core's rows on the line, touching only what changed.</summary>
        public void Fill(JsonNode? r)
        {
            PaneTop = (double?)r?["y"] ?? 0;
            var json = r?.ToJsonString() ?? "";
            if (json == shown) return;
            shown = json;
            Key = (string?)r?["key"] ?? "";
            hidden = (bool?)r?["hidden"] == true;
            // An event's line lets the pointer through to the chart.
            IsHitTestVisible = Key != "";
            BorderBrush = (bool?)r?["selected"] == true ? (Brush)Application.Current.Resources["AccentFillColorDefaultBrush"] : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
            text.Opacity = hidden ? 0.4 : 1;
            text.Inlines.Clear();
            var title = (string?)r?["title"] ?? "";
            if ((string?)r?["dot"] is { Length: > 0 } dot)
            {
                // A compared symbol's line starts with its color.
                text.Inlines.Add(new Run { Text = "● ", Foreground = new SolidColorBrush(ParseColor(dot)) });
                text.Inlines.Add(new Run { Text = title, FontWeight = FontWeights.SemiBold });
            }
            else if (title != "") text.Inlines.Add(new Run { Text = title, Foreground = window.Secondary });
            foreach (var x in r?["values"] as JsonArray ?? new JsonArray())
            {
                var run = new Run { Text = (text.Inlines.Count > 0 ? "  " : "") + ((string?)x?["text"] ?? "") };
                if ((string?)x?["color"] is { Length: > 0 } c)
                {
                    var col = ParseColor(c);
                    if ((bool?)x?["dim"] == true) col.A = 90;
                    run.Foreground = new SolidColorBrush(col);
                }
                else if ((bool?)x?["dim"] == true) run.Foreground = window.Secondary;
                text.Inlines.Add(run);
            }
            if ((string?)r?["note"] is { Length: > 0 } note) text.Inlines.Add(new Run { Text = "  " + note, Foreground = window.Secondary });
            ToolTipService.SetToolTip(text, (string?)r?["noteDetail"]);
            var list = r?["buttons"] as JsonArray ?? new JsonArray();
            var mark = list.ToJsonString();
            if (mark != shownButtons)
            {
                shownButtons = mark;
                buttons.Children.Clear();
                foreach (var b in list)
                {
                    var id = (string?)b?["id"] ?? "";
                    var tip = (string?)b?["tip"] ?? "";
                    var button = new Button
                    {
                        Content = new FontIcon { FontSize = 10, Glyph = Icon((string?)b?["icon"]) }, Width = 22, Height = 16, Padding = new Thickness(0), MinWidth = 0, MinHeight = 0,
                        Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0), IsTabStop = false,
                    };
                    ToolTipService.SetToolTip(button, tip);
                    AutomationProperties.SetName(button, $"{tip} {title}");
                    button.Click += (_, _) => window.RunLegendMenu(Key, id);
                    buttons.Children.Add(button);
                }
            }
            Look();
        }

        private static string Icon(string? name) => name switch
        {
            "eye" => "\uE7B3", "eye.slash" => "\uED1A", "up" => "\uE70E", "down" => "\uE70D", "gear" => "\uE713", _ => "\uE711",
        };
    }

    private void LegendFold_Click(object sender, RoutedEventArgs e) => SetLegendFolded(!LegendFolded);

    /// <summary>A legend line's menu (menus.rs `legend`): its own items here, the rest as the chart menu's.</summary>
    private MenuFlyout LegendMenu(string key)
    {
        var items = Cmd(new { cmd = "legendMenu", key })?["items"];
        return CoreMenu(items, id => RunLegendMenu(key, id));
    }

    /// <summary>Runs a legend menu's item, or a line's button, by its id.</summary>
    private void RunLegendMenu(string key, string id)
    {
        var k = key.StartsWith("ma:") ? "ma" : key;
        switch (id)
        {
            case "paneUp": MenuTool("move_pane", new JsonObject { ["id"] = k[3..], ["direction"] = "up" }); break;
            case "paneDown": MenuTool("move_pane", new JsonObject { ["id"] = k[3..], ["direction"] = "down" }); break;
            // The one indicator's (or the averages') settings, as the Mac's popover.
            case "settings": OpenChartSettings(k == "ma" ? 1 : 0, k); break;
            case "toggleHidden":
                if (Cmd(new { cmd = "setHidden", key = k })?["prefs"] is JsonObject prefs) SetPref((JsonObject)prefs.DeepClone());
                ShowLegend();
                Canvas.Invalidate();
                break;
            default: RunChartMenu(id); break;
        }
    }

    /// <summary>The zone's short name under the price axis ("ET"; your own zone under it when the axis shows both).</summary>
    private void ShowZoneCorner(JsonNode? v)
    {
        if (zoneCorner == null)
        {
            zoneCorner = new Button
            {
                Width = 72, Height = 22, Padding = new Thickness(0), MinWidth = 0, MinHeight = 0, FontSize = 10, FontWeight = FontWeights.Medium,
                HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0, 0, 2, 1),
                Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0),
            };
            zoneCorner.Click += (_, _) => _ = OpenPrefs();
            ChartGrid.Children.Add(zoneCorner);
        }
        var zone = (string?)v?["zone"] ?? "";
        if ((string?)v?["zone2"] is { Length: > 0 } second) zone += " · " + second;
        zoneCorner.Content = zone;
        var tip = (string?)v?["zoneTip"] ?? "";
        ToolTipService.SetToolTip(zoneCorner, tip);
        AutomationProperties.SetName(zoneCorner, tip);
    }
}
