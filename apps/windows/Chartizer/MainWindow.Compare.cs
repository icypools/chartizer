using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Compare symbols and formulas drawn against the chart (in % by default, as on the Mac): the Compare flyout
/// to add them, and chips under the legend with each one's color, change over the visible bars and a remove button.</summary>
public sealed partial class MainWindow
{
    private readonly StackPanel compareList = new() { Spacing = 2 };

    private void BuildCompare()
    {
        var box = new TextBox { PlaceholderText = "Symbol or formula, e.g. QQQ or AAPL/MSFT", Width = 300 };
        box.KeyDown += (_, e) =>
        {
            if (e.Key != Windows.System.VirtualKey.Enter) return;
            if (AddCompare(box.Text)) box.Text = "";
            e.Handled = true;
        };
        var add = new Button { Content = "Add", Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        add.Click += (_, _) => { if (AddCompare(box.Text)) box.Text = ""; };
        var clear = new HyperlinkButton { Content = "Remove All", HorizontalAlignment = HorizontalAlignment.Right };
        clear.Click += (_, _) => { Cmd(new { cmd = "clearCompares" }); SaveChartSettings(); RefreshCompares(); Canvas.Invalidate(); };
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { box, add } };
        var hint = new TextBlock
        {
            Text = "Drawn in % from the first visible bar. Formulas take + − × ÷ and parentheses.", TextWrapping = TextWrapping.Wrap, MaxWidth = 360,
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
        };
        CompareButton.Flyout = new Flyout
        {
            Placement = FlyoutPlacementMode.Bottom,
            Content = new StackPanel { Spacing = 8, Width = 380, Children = { row, hint, compareList, clear } },
        };
        // Debug hook: CHARTIZER_COMPARE=QQQ,AAPL/MSFT adds compares (CI screenshots); cz_chart_load fetches them.
        if (Environment.GetEnvironmentVariable("CHARTIZER_COMPARE") is { Length: > 0 } list)
            foreach (var s in list.Split(',')) Cmd(new { cmd = "addCompare", symbol = s });
    }

    private bool AddCompare(string text)
    {
        if ((bool?)Cmd(new { cmd = "addCompare", symbol = text })?["added"] != true) return false;
        SaveChartSettings();
        RefreshCompares();
        Canvas.Invalidate();
        _ = Ci.Run(() => { lock (chartLock) Native.Command(chart, $$"""{"cmd":"loadCompares","demo":{{(demo ? "true" : "false")}}}"""); })
            .ContinueWith(_ => DispatcherQueue.TryEnqueue(() => { RefreshCompares(); Canvas.Invalidate(); }));
        return true;
    }

    /// <summary>After a load: compares still without bars and not failed (added while the chart was loading) are
    /// fetched now; a fetch that fails marks the compare (the core), so this runs once per load.</summary>
    private void LoadMissingCompares()
    {
        var v = Cmd(new { cmd = "compares" });
        if (v?["compares"]?.AsArray().Any(c => (bool?)c?["loaded"] != true && c?["error"] == null) != true) return;
        _ = Ci.Run(() => { lock (chartLock) Native.Command(chart, $$"""{"cmd":"loadCompares","demo":{{(demo ? "true" : "false")}}}"""); })
            .ContinueWith(_ => DispatcherQueue.TryEnqueue(() => { RefreshCompares(); Canvas.Invalidate(); }));
    }

    /// <summary>Rebuilds the chips and the flyout's list from the core, and syncs the scale switches (a compare turns % on).</summary>
    private void RefreshCompares()
    {
        var v = Cmd(new { cmd = "compares" });
        if (v == null) return;
        SyncScaleButtons();
        CompareChips.Children.Clear();
        compareList.Children.Clear();
        foreach (var c in v["compares"]?.AsArray() ?? new JsonArray())
        {
            var sym = (string?)c!["symbol"] ?? "";
            var name = (string?)c["display"] ?? sym;
            // The core's text: the change over the bars in view (the axis tag's number), "loading…" or "unavailable".
            var change = (string?)c["changeText"] ?? "";
            var brush = new SolidColorBrush(ParseColor((string?)c["color"] ?? "#888888"));
            foreach (var chip in new[] { true, false })
            {
                var remove = new Button
                {
                    Content = new FontIcon { Glyph = "", FontSize = 10 }, Padding = new Thickness(4), MinWidth = 0, MinHeight = 0,
                    Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0),
                };
                ToolTipService.SetToolTip(remove, $"Remove {name}");
                remove.Click += (_, _) => { Cmd(new { cmd = "removeCompare", symbol = sym }); SaveChartSettings(); RefreshCompares(); Canvas.Invalidate(); };
                var panel = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6, VerticalAlignment = VerticalAlignment.Center };
                if ((string?)c["error"] is { Length: > 0 } why) ToolTipService.SetToolTip(panel, why);
                panel.Children.Add(new Microsoft.UI.Xaml.Shapes.Ellipse { Width = 9, Height = 9, Fill = brush, VerticalAlignment = VerticalAlignment.Center });
                var title = new TextBlock { Text = name, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center };
                if (chip) title.Foreground = brush;
                panel.Children.Add(title);
                panel.Children.Add(new TextBlock { Text = change, VerticalAlignment = VerticalAlignment.Center, Width = chip ? double.NaN : 80 });
                panel.Children.Add(remove);
                (chip ? CompareChips : compareList).Children.Add(panel);
            }
        }
        compareList.Visibility = compareList.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
    }
}
