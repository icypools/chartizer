using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Compare symbols and formulas drawn against the chart (in % by default, as on the Mac): the Compare flyout
/// to add them; each has a line in the legend (MainWindow.Legend.cs).</summary>
public sealed partial class MainWindow
{
    private readonly StackPanel compareList = new() { Spacing = 2 };
    private readonly HyperlinkButton compareClear = new() { Content = W("removeAll"), HorizontalAlignment = HorizontalAlignment.Right };

    private void BuildCompare()
    {
        var box = new AutoSuggestBox { PlaceholderText = W("comparePrompt"), QueryIcon = new SymbolIcon(Symbol.Add) };
        var hint = Caption(W("compareAbout"));
        hint.MaxWidth = 360;
        string? Add(string s) => (string?)Here(new { fn = "listRun", id = "compare", symbol = s })?["problem"];
        Suggest(box, SymbolRow, 380, s =>
        {
            var why = Add(s);
            if (why == null) box.Text = "";
            hint.Text = why ?? W("compareAbout");
        });
        box.TextChanged += (_, e) => { if (e.Reason == AutoSuggestionBoxTextChangeReason.UserInput) hint.Text = W("compareAbout"); };
        compareClear.Click += (_, _) => Run("clearCompares");
        CompareButton.Flyout = new Flyout
        {
            Placement = FlyoutPlacementMode.Bottom,
            Content = new StackPanel { Spacing = 8, Width = 380, Children = { box, hint, compareList, compareClear } },
        };
        // Debug hook: CHARTIZER_COMPARE=QQQ,AAPL/MSFT adds compares (CI screenshots).
        if (this == first) foreach (var s in Debug("COMPARE")?.Split(',') ?? []) Add(s);
    }

    /// <summary>Rebuilds the flyout's list from the core, and syncs the scale switches (a compare turns % on).</summary>
    private void RefreshCompares()
    {
        var v = Cmd(new { cmd = "compares" });
        if (v == null) return;
        SyncScaleButtons();
        compareList.Children.Clear();
        foreach (var c in Arr(v["compares"]))
        {
            var (sym, name) = (Text(c, "symbol"), Text(c, "display"));
            // The core's text: the change over the bars in view (the axis tag's number), "loading…" or "unavailable".
            var change = Text(c, "changeText");
            var brush = HexBrush((string?)c!["color"]);
            var remove = IconButton("\uE711", W("removeNamed", name), flat: true, size: 10);
            remove.Click += (_, _) => Run("remove:cmp:" + sym);
            var panel = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, VerticalAlignment = VerticalAlignment.Center };
            if ((string?)c["error"] is { Length: > 0 } why) ToolTipService.SetToolTip(panel, why);
            panel.Children.Add(new Microsoft.UI.Xaml.Shapes.Ellipse { Width = 9, Height = 9, Fill = brush, VerticalAlignment = VerticalAlignment.Center });
            panel.Children.Add(new TextBlock { Text = name, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center });
            panel.Children.Add(new TextBlock { Text = change, VerticalAlignment = VerticalAlignment.Center, Width = 80 });
            panel.Children.Add(remove);
            compareList.Children.Add(panel);
        }
        compareList.Visibility = compareClear.Visibility = compareList.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
    }
}
