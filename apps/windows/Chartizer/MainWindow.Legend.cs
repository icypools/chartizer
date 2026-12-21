using System.Linq;
using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The chart's legend (ChartView's legend): the symbol and OHLC line, then a row for the moving averages with
/// each value in its color, one for each overlay indicator and one for the volume (the core's legendRows, read at the
/// bar under the crosshair), then that bar's earnings and dividends. A chevron under the rows folds them to a count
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
        if (LegendFolded != on) SetFilePref("chart.legendFolded", on ? true : null);
        foreach (var w in OpenWindows)
        {
            w.legendFolded = on;
            w.shownLegendRows = null;
            w.ShowLegend();
        }
    }

    /// <summary>Puts the active chart's legend on screen (call it wherever the legend can have changed).</summary>
    private void ShowLegend()
    {
        string json;
        lock (chartLock)
        {
            Legend.Text = Native.Legend(chart);
            json = Native.Command(chart, "{\"cmd\":\"legendRows\"}");
        }
        // The crosshair moves this many times a second: the rows are rebuilt only when they read differently.
        if (json == shownLegendRows) return;
        shownLegendRows = json;
        var v = JsonNode.Parse(json);
        var rows = v?["rows"] as JsonArray ?? new JsonArray();
        var folded = LegendFolded && rows.Count > 0;
        LegendRows.Children.Clear();
        if (!folded)
        {
            foreach (var r in rows)
            {
                // A click selects what the line shows (drawn stronger); a right-click opens its menu.
                var key = (string?)r?["key"] ?? "";
                var t = new TextBlock { FontSize = 12, TextTrimming = TextTrimming.CharacterEllipsis, Opacity = (bool?)r?["hidden"] == true ? 0.4 : 1, Tag = key };
                t.Tapped += (_, e) => { SelectSeries(key); e.Handled = true; };
                t.RightTapped += (_, e) => { SelectSeries(key); LegendMenu(key).ShowAt(t, e.GetPosition(t)); e.Handled = true; };
                t.Inlines.Add(new Run { Text = (string?)r?["title"] ?? "", Foreground = Secondary });
                foreach (var x in r?["values"] as JsonArray ?? new JsonArray())
                {
                    var run = new Run { Text = "  " + ((string?)x?["text"] ?? "") };
                    if ((string?)x?["color"] is { Length: > 0 } c)
                    {
                        var col = ParseColor(c);
                        if ((bool?)x?["dim"] == true) col.A = 90;
                        run.Foreground = new SolidColorBrush(col);
                    }
                    else if ((bool?)x?["dim"] == true) run.Foreground = Secondary;
                    t.Inlines.Add(run);
                }
                LegendRows.Children.Add(t);
            }
        }
        foreach (var e in v?["events"] as JsonArray ?? new JsonArray())
            LegendRows.Children.Add(new TextBlock { Text = (string?)e ?? "", FontSize = 12, IsHitTestVisible = false });
        LegendFold.Visibility = rows.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        var label = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        label.Children.Add(new FontIcon { Glyph = folded ? "\uE70D" : "\uE70E", FontSize = 9 });
        if (folded) label.Children.Add(new TextBlock { Text = rows.Count == 1 ? "1 indicator" : $"{rows.Count} indicators", FontSize = 11 });
        LegendFold.Content = label;
        var tip = folded ? "Show the indicator rows" : "Hide the indicator rows";
        ToolTipService.SetToolTip(LegendFold, tip);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(LegendFold, tip);
        ShowZoneCorner(v);
    }

    private void LegendFold_Click(object sender, RoutedEventArgs e) => SetLegendFolded(!LegendFolded);

    /// <summary>A legend line's menu (menus.rs `legend`): its own items here, the rest as the chart menu's.</summary>
    private MenuFlyout LegendMenu(string key)
    {
        var items = Cmd(new { cmd = "legendMenu", key })?["items"];
        var k = key.StartsWith("ma:") ? "ma" : key;
        return CoreMenu(items, id =>
        {
            switch (id)
            {
                case "paneUp": MenuTool("move_pane", new JsonObject { ["id"] = k[3..], ["direction"] = "up" }); break;
                case "paneDown": MenuTool("move_pane", new JsonObject { ["id"] = k[3..], ["direction"] = "down" }); break;
                case "settings": OpenChartSettings(k == "ma" ? 1 : 0); break;
                case "toggleHidden":
                    var hidden = (Cmd(new { cmd = "prefs" })?["chart.hidden"]?.AsArray() ?? new JsonArray()).Select(x => (string?)x).Where(x => x != null).ToList();
                    if (!hidden.Remove(k)) hidden.Add(k);
                    SetPref(new JsonObject { ["chart.hidden"] = new JsonArray(hidden.Select(x => (JsonNode?)JsonValue.Create(x)).ToArray()) });
                    shownLegendRows = null;
                    ShowLegend();
                    Canvas.Invalidate();
                    break;
                default: RunChartMenu(id); break;
            }
        });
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
        var tip = $"Time zone: {(string?)v?["zoneTitle"]}";
        ToolTipService.SetToolTip(zoneCorner, tip);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(zoneCorner, tip);
    }
}
