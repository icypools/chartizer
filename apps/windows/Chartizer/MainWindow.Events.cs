using Microsoft.UI.Xaml.Documents;
using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Earnings and dividend markers: the core draws the E / D bubbles (and loads a new symbol's events with its
/// bars); a click on one opens its card (ChartView eventCard).</summary>
public sealed partial class MainWindow
{
    /// <summary>The event's card over its bubble: the core's words and numbers (fin_view.rs event_card), what is known
    /// at once, then with the company's financials loaded.</summary>
    private Flyout EventCard(JsonObject spot)
    {
        var off = cells.Count > 1 && active < frames.Count ? frames[active] : new Windows.Foundation.Rect();
        double x = (double)spot["x"]! + off.X, y = (double)spot["y"]! + off.Y;
        string sym;
        lock (chartLock) sym = Native.Symbol(chart);
        JsonObject Ask(bool load) => new() { ["fn"] = "eventDetail", ["symbol"] = sym, ["spot"] = spot.DeepClone(), ["demo"] = demo, ["load"] = load };
        var fly = new Flyout { Content = EventCardBody(Call(Ask(false)) as JsonObject ?? new()) };
        fly.ShowAt(Canvas, new FlyoutShowOptions { Position = new Windows.Foundation.Point(x, y - 10), Placement = FlyoutPlacementMode.Top });
        _ = Load();
        return fly;

        async Task Load()
        {
            var ask = Ask(true);
            if (await Ci.Run(() => Call(ask)) is JsonObject v) fly.Content = EventCardBody(v);
        }
    }

    private static StackPanel EventCardBody(JsonObject v)
    {
        var res = Application.Current.Resources;
        var secondary = (Brush)res["TextFillColorSecondaryBrush"];
        var panel = new StackPanel { Spacing = 6, Width = 260 };
        var title = new TextBlock { Style = (Style)res["SubtitleTextBlockStyle"] };
        title.Inlines.Add(new Run { Text = (string?)v["title"] ?? "", Foreground = HexBrush((string?)v["color"]) });
        if ((string?)v["side"] is { } side) title.Inlines.Add(new Run { Text = "  " + side, Foreground = secondary });
        panel.Children.Add(title);
        if ((string?)v["subtitle"] is { } sub) panel.Children.Add(Caption(sub));
        foreach (var s in v["sections"] as JsonArray ?? new JsonArray())
        {
            panel.Children.Add(new MenuFlyoutSeparator());
            if ((string?)s?["heading"] is { } h) panel.Children.Add(new TextBlock { Text = h, Style = (Style)res["BodyStrongTextBlockStyle"] });
            var rows = new Grid { ColumnSpacing = 16, RowSpacing = 4 };
            rows.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            rows.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            foreach (var r in s?["rows"] as JsonArray ?? new JsonArray())
            {
                rows.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                var name = new TextBlock { Text = (string?)r?[0] ?? "", Foreground = secondary };
                var value = new TextBlock { Text = (string?)r?[1] ?? "", HorizontalAlignment = HorizontalAlignment.Right };
                if ((string?)r?[2] is { } c) value.Foreground = HexBrush(c);
                Grid.SetRow(name, rows.RowDefinitions.Count - 1);
                Grid.SetRow(value, rows.RowDefinitions.Count - 1);
                Grid.SetColumn(value, 1);
                rows.Children.Add(name);
                rows.Children.Add(value);
            }
            panel.Children.Add(rows);
        }
        if ((bool?)v["loading"] == true) panel.Children.Add(new ProgressRing { IsActive = true, Width = 18, Height = 18, HorizontalAlignment = HorizontalAlignment.Left });
        foreach (var n in Arr(v["notes"])) panel.Children.Add(Caption((string?)n));
        return panel;
    }

    /// <summary>Debug hooks: CHARTIZER_EVENTS=demo generated events; CHARTIZER_EVENTS=card the latest
    /// earnings card.</summary>
    private void EventsDebug()
    {
        // CHARTIZER_EXT_LINE=1: an after-hours quote on the chart (the extended-hours price line).
        if (!string.IsNullOrEmpty(Environment.GetEnvironmentVariable("CHARTIZER_EXT_LINE")))
        {
            Cmd(new { cmd = "demoExtended" });
            Canvas.Invalidate();
        }
        var hook = Environment.GetEnvironmentVariable("CHARTIZER_EVENTS");
        if (string.IsNullOrEmpty(hook)) return;
        lock (chartLock) Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
        Cmd(new { cmd = "demoEvents" });
        Canvas.Invalidate();
        if (hook != "card") return;
        if (Cmd(new { cmd = "eventSpots", last = "earnings" }) is JsonObject s) EventCard(s);
    }
}
