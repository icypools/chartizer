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

    private static Visibility Shown(bool on) => on ? Visibility.Visible : Visibility.Collapsed;

    private static void AutomationNameOf(UIElement e, string name) => AutomationProperties.SetName(e, name);

    /// <summary>"#RRGGBB" as a color; gray when there is none.</summary>
    private static Windows.UI.Color ParseColor(string? hex)
    {
        var h = hex is { Length: 7 } ? hex[1..] : "787B86";
        return Windows.UI.Color.FromArgb(255, Convert.ToByte(h[..2], 16), Convert.ToByte(h[2..4], 16), Convert.ToByte(h[4..6], 16));
    }

    private static SolidColorBrush HexBrush(string? hex) => new(ParseColor(hex));

    private static Brush Res(string key) => (Brush)Application.Current.Resources[key];

    private static Brush Secondary => Res("TextFillColorSecondaryBrush");

    /// <summary>A button that is an icon; its tooltip is its spoken name too. <paramref name="flat"/>: without a frame.</summary>
    private static Button IconButton(string glyph, string tip, bool flat = false, double size = 14)
    {
        var b = new Button { Content = new FontIcon { Glyph = glyph, FontSize = size }, Padding = flat ? new Thickness(5) : new Thickness(8, 6, 8, 6), VerticalAlignment = VerticalAlignment.Center };
        if (flat) (b.Background, b.BorderThickness, b.MinWidth, b.MinHeight) = (new SolidColorBrush(Microsoft.UI.Colors.Transparent), new Thickness(0), 0, 0);
        ToolTipService.SetToolTip(b, tip);
        AutomationProperties.SetName(b, tip);
        return b;
    }

    /// <summary>What sits on a panel's or a page's card.</summary>
    private static Border Card(UIElement child) => new()
    {
        Child = child, Padding = new Thickness(14, 10, 14, 12), CornerRadius = new CornerRadius(8), BorderThickness = new Thickness(1),
        Background = Res("CardBackgroundFillColorDefaultBrush"), BorderBrush = Res("CardStrokeColorDefaultBrush"),
    };

    /// <summary><paramref name="left"/> over the width there is, <paramref name="right"/> at its end.</summary>
    private static Grid Ends(FrameworkElement left, FrameworkElement right)
    {
        var g = new Grid { ColumnSpacing = 12 };
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        left.VerticalAlignment = right.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(right, 1);
        g.Children.Add(left);
        g.Children.Add(right);
        return g;
    }

    /// <summary>Small secondary text that wraps: a page's explanation, a status.</summary>
    private static TextBlock Caption(string? text = null) => new()
    {
        Text = text ?? "", TextWrapping = TextWrapping.Wrap, Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = Secondary,
        VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>A heading over a group.</summary>
    private static TextBlock Strong(string? text) => new() { Text = text ?? "", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"], TextWrapping = TextWrapping.Wrap };

    /// <summary>The figures at the top of a page, each a caption over its value ([caption, value, color?, tooltip?]).</summary>
    private static Grid Figures(JsonNode? rows, int across, double gap = 16)
    {
        var g = new Grid { ColumnSpacing = gap, RowSpacing = 10 };
        for (var c = 0; c < across; c++) g.ColumnDefinitions.Add(new ColumnDefinition());
        foreach (var r in Arr(rows))
        {
            var i = g.Children.Count;
            if (i % across == 0) g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var f = r as JsonArray;
            var value = new TextBlock { Text = (string?)f?[1], FontSize = 15, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap };
            if ((string?)f?.ElementAtOrDefault(2) is { } color) value.Foreground = HexBrush(color);
            var p = new StackPanel { Spacing = 2, Children = { Caption((string?)f?[0]), value } };
            if ((string?)f?.ElementAtOrDefault(3) is { Length: > 0 } help) ToolTipService.SetToolTip(p, help);
            Grid.SetRow(p, i / across);
            Grid.SetColumn(p, i % across);
            g.Children.Add(p);
        }
        return g;
    }

    /// <summary>A number with its arrows; an emptied field changes nothing.</summary>
    private static NumberBox Number(string name, double value, double min, double max, double step, Action<double> changed)
    {
        var n = new NumberBox { Value = value, Minimum = min, Maximum = max, SmallChange = step, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline };
        AutomationProperties.SetName(n, name);
        n.ValueChanged += (_, e) => { if (!double.IsNaN(e.NewValue)) changed(e.NewValue); };
        return n;
    }

    /// <summary>"Save as My Default" and the Reset menu of an indicator's or the averages' settings, from the core's
    /// "defaults", and what shows them after an edit: <paramref name="reset"/> gets the way back that was picked.</summary>
    private (StackPanel Buttons, Action<JsonNode?> Show) DefaultButtons(JsonNode of, Action save, Action<string> reset)
    {
        var keep = new Button();
        keep.Click += (_, _) => save();
        var menu = new DropDownButton();
        void Show(JsonNode? d)
        {
            (keep.Content, keep.IsEnabled) = (Text(d, "save"), On(d, "canSave"));
            ToolTipService.SetToolTip(keep, Text(d, "saveHelp"));
            menu.Content = Text(d, "reset");
            ToolTipService.SetToolTip(menu, Text(d, "resetHelp"));
            menu.Flyout = CoreMenu(d?["resets"], reset);
        }
        Show(of);
        return (new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, Children = { keep, menu } }, Show);
    }
}
