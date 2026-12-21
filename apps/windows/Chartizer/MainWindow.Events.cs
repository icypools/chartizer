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
    /// <summary>Opens the card of the bubble under a press of the active chart, if any; true when it did.</summary>
    private bool EventClick(double x, double y, bool touch)
    {
        if (Cmd(new { cmd = "eventAt", x, y, touch }) is not JsonObject spot) return false;
        var off = cells.Count > 1 && active < frames.Count ? frames[active] : new Windows.Foundation.Rect();
        EventCard(spot, (double)spot["x"]! + off.X, (double)spot["y"]! + off.Y);
        return true;
    }

    private static Windows.UI.Color Hex(string? h)
    {
        h = (h ?? "#787B86").TrimStart('#');
        return Windows.UI.Color.FromArgb(255, Convert.ToByte(h[..2], 16), Convert.ToByte(h[2..4], 16), Convert.ToByte(h[4..6], 16));
    }

    private Flyout EventCard(JsonObject spot, double x, double y)
    {
        var kind = (string?)spot["kind"] ?? "";
        var date = (string?)spot["date"] ?? "";
        var panel = new StackPanel { Spacing = 6, Width = 240 };
        panel.Children.Add(new TextBlock
        {
            Text = kind switch { "dividend" when (bool?)spot["ahead"] == true => "Upcoming dividend", "dividend" => "Dividend", "upcoming" => "Next earnings", _ => "Earnings" },
            Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"],
            Foreground = new SolidColorBrush(Hex((string?)spot["color"])),
        });
        panel.Children.Add(new TextBlock
        {
            Text = kind switch { "dividend" => $"Ex-dividend {date}", "upcoming" => $"Expected {date}", _ => $"Reported {date}" },
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
        });
        var rows = new Grid { ColumnSpacing = 16, RowSpacing = 4 };
        rows.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        rows.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        void Row(string name, string value, Windows.UI.Color? color = null)
        {
            rows.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var n = new TextBlock { Text = name, Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"] };
            var v = new TextBlock { Text = value, HorizontalAlignment = HorizontalAlignment.Right, FontFamily = new FontFamily("Segoe UI Variable Text") };
            if (color is { } c) v.Foreground = new SolidColorBrush(c);
            Grid.SetRow(n, rows.RowDefinitions.Count - 1);
            Grid.SetRow(v, rows.RowDefinitions.Count - 1);
            Grid.SetColumn(v, 1);
            rows.Children.Add(n);
            rows.Children.Add(v);
        }
        var value = (double?)spot["value"];
        var est = (double?)spot["estimate"];
        static string Money(double? v) => v is { } d ? d.ToString("0.00") : "n/a";
        switch (kind)
        {
            case "dividend": Row("Amount per Share", value is { } a ? a.ToString("0.####") : "n/a"); break;
            case "upcoming": break;
            default:
                Row("EPS Reported", Money(value));
                Row("EPS Estimate", Money(est));
                if (value is { } r && est is { } e && e != 0)
                {
                    var d = r - e;
                    Row("Surprise", $"{d:+0.00;-0.00} ({d / Math.Abs(e) * 100:+0.0;-0.0}%)", d >= 0 ? Hex("#089981") : Hex("#F23645"));
                }
                break;
        }
        if (rows.Children.Count > 0)
        {
            panel.Children.Add(new MenuFlyoutSeparator());
            panel.Children.Add(rows);
        }
        var fly = new Flyout { Content = panel };
        fly.ShowAt(Canvas, new FlyoutShowOptions { Position = new Windows.Foundation.Point(x, y - 10), Placement = FlyoutPlacementMode.Top });
        return fly;
    }

    /// <summary>Debug hooks: CHARTIZER_DEMO / CHARTIZER_EVENTS=demo generated events; CHARTIZER_EVENTS=card the latest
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
        if (!demo && string.IsNullOrEmpty(hook)) return;
        lock (chartLock) Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
        Cmd(new { cmd = "demoEvents" });
        Canvas.Invalidate();
        if (hook != "card") return;
        if (Cmd(new { cmd = "eventSpots" }) is JsonArray spots && spots.LastOrDefault(s => (string?)s!["kind"] == "earnings") is JsonObject s)
            EventCard(s, (double)s["x"]!, (double)s["y"]!);
    }
}
