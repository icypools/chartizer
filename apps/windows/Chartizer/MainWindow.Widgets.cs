using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Small pieces that several parts of the window use.</summary>
public sealed partial class MainWindow
{
    /// <summary>A list, a text and a yes of the core's answer (empty, "" and no when it isn't there).</summary>
    private static JsonArray Arr(JsonNode? n) => n as JsonArray ?? new JsonArray();
    private static string Text(JsonNode? n, string k) => (string?)n?[k] ?? "";
    private static bool On(JsonNode? n, string k) => (bool?)n?[k] == true;

    /// <summary>"#RRGGBB" as a color; gray when there is none.</summary>
    private static Windows.UI.Color ParseColor(string? hex)
    {
        var h = hex is { Length: 7 } ? hex[1..] : "787B86";
        return Windows.UI.Color.FromArgb(255, Convert.ToByte(h[..2], 16), Convert.ToByte(h[2..4], 16), Convert.ToByte(h[4..6], 16));
    }

    private static SolidColorBrush HexBrush(string? hex) => new(ParseColor(hex));

    /// <summary>Small secondary text that wraps: a page's explanation, a status.</summary>
    private static TextBlock Caption(string? text = null) => new()
    {
        Text = text ?? "", TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = Res("TextFillColorSecondaryBrush"),
        VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>A number with its arrows; an emptied field changes nothing.</summary>
    private static NumberBox Number(string name, double value, double min, double max, double step, Action<double> changed)
    {
        var n = new NumberBox { Value = value, Minimum = min, Maximum = max, SmallChange = step, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline };
        AutomationProperties.SetName(n, name);
        n.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) changed(e.NewValue); };
        return n;
    }

    /// <summary>"Save as My Default" and the Reset menu of an indicator's or the averages' settings, from the core's
    /// "defaults": <paramref name="reset"/> gets "mine" or "shipped".</summary>
    private static (Button Save, DropDownButton Reset) DefaultButtons(JsonNode? d, Action save, Action<string> reset)
    {
        var keep = new Button { Content = Text(d, "save") };
        ToolTipService.SetToolTip(keep, Text(d, "saveHelp"));
        var mine = new MenuFlyoutItem { Text = Text(d, "mineTitle"), Visibility = d?["mine"] is JsonValue ? Visibility.Visible : Visibility.Collapsed };
        var shipped = new MenuFlyoutItem { Text = Text(d, "shipped") };
        mine.Click += (_, _) => reset("mine");
        shipped.Click += (_, _) => reset("shipped");
        var menu = new DropDownButton { Content = Text(d, "reset"), Flyout = new MenuFlyout { Items = { mine, shipped } } };
        ToolTipService.SetToolTip(menu, Text(d, "resetHelp"));
        keep.Click += (_, _) =>
        {
            save();
            keep.Content = Text(d, "saved");
            mine.Visibility = Visibility.Visible;
        };
        return (keep, menu);
    }

    /// <summary>How far apart the first two fingers are (1 with fewer).</summary>
    private static double Spread(Dictionary<uint, Windows.Foundation.Point> fingers)
    {
        var f = fingers.Values.ToArray();
        return f.Length < 2 ? 1 : Math.Max(1, Math.Sqrt(Math.Pow(f[0].X - f[1].X, 2) + Math.Pow(f[0].Y - f[1].Y, 2)));
    }
}
