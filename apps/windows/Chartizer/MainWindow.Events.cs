using Microsoft.UI.Xaml.Documents;
using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Earnings and dividend markers: the core draws the E / D bubbles and says which one's card is open (the window's
/// "card"); this is the card, over its bubble on the active chart.</summary>
public sealed partial class MainWindow
{
    private (JsonNode Of, Flyout Fly)? card;

    /// <summary>The card the core has open, or none.</summary>
    private void ShowCard()
    {
        var of = view["card"];
        if (JsonNode.DeepEquals(card?.Of, of)) return;
        var old = card?.Fly;
        card = null;
        old?.Hide();
        if (of == null) return;
        var body = new ContentControl();
        var fly = new Flyout { Content = body };
        card = (of, fly);
        // Its words and numbers, and where its bubble is (none: it scrolled away).
        Windows.Foundation.Point? Fill()
        {
            var v = Here(new { fn = "eventCard" });
            if (v?["at"] is not JsonArray at) { fly.Hide(); return null; }
            body.Content = EventCardBody(v);
            var f = ActiveFrame();
            return new Windows.Foundation.Point(f.X + (double)at[0]!, f.Y + (double)at[1]! - 10);
        }
        if (Fill() is not { } spot) return;
        Follow(body, "event", () => Fill());
        fly.Closed += (_, _) =>
        {
            if (card?.Fly == fly) card = null;
            Here(new { fn = "windowPlace", cardClosed = of });
        };
        fly.ShowAt(Canvas, new FlyoutShowOptions { Position = spot, Placement = FlyoutPlacementMode.Top });
    }

    private static StackPanel EventCardBody(JsonNode v)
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
}
