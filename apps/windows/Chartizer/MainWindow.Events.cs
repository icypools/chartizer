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
            return new Windows.Foundation.Point(f.X + Num(at, 0), f.Y + Num(at, 1) - 10);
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
        var panel = new StackPanel { Spacing = 6, Width = 260 };
        var title = new TextBlock { Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"] };
        title.Inlines.Add(new Run { Text = Text(v, "title"), Foreground = HexBrush(Text(v, "color")) });
        if ((string?)v["side"] is { } side) title.Inlines.Add(new Run { Text = "  " + side, Foreground = Secondary });
        panel.Children.Add(title);
        if ((string?)v["subtitle"] is { } sub) panel.Children.Add(Caption(sub));
        foreach (var s in Arr(v["sections"]))
        {
            panel.Children.Add(new MenuFlyoutSeparator());
            if ((string?)s?["heading"] is { } h) panel.Children.Add(Strong(h));
            var rows = new Grid { ColumnSpacing = 16, RowSpacing = 4 };
            rows.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            rows.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            foreach (var r in Arr(s?["rows"]))
            {
                rows.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                var name = new TextBlock { Text = Text(r, 0), Foreground = Secondary };
                var value = new TextBlock { Text = Text(r, 1), HorizontalAlignment = HorizontalAlignment.Right };
                if ((string?)At(r, 2) is { } c) value.Foreground = HexBrush(c);
                Grid.SetRow(name, rows.RowDefinitions.Count - 1);
                Grid.SetRow(value, rows.RowDefinitions.Count - 1);
                Grid.SetColumn(value, 1);
                rows.Children.Add(name);
                rows.Children.Add(value);
            }
            panel.Children.Add(rows);
        }
        if (On(v, "loading")) panel.Children.Add(new ProgressRing { IsActive = true, Width = 18, Height = 18, HorizontalAlignment = HorizontalAlignment.Left });
        foreach (var n in Arr(v["notes"])) panel.Children.Add(Caption(Text(n)));
        return panel;
    }
}
