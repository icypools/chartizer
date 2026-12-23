using System.Text.Json.Nodes;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The futures curve dialog (FuturesCurveView): summary tiles, the curve with 1W / 1M / 3M / 1Y ago overlays
/// drawn by the core (`curveView`; hover shows a contract's numbers), and the contract table.</summary>
public sealed partial class MainWindow
{
    private void Curve_Click(object sender, RoutedEventArgs e) => _ = OpenCurve();

    private async Task OpenCurve(string? forSymbol = null)
    {
        var symbol = forSymbol ?? this.symbol;
        if (Debug("CURVE_OVERLAYS") is { } picked) SetPref("curve.overlays", picked);
        double? hoverX = null;
        double width = 820;
        var dark = IsDark;
        // Null while the contracts are on their way: "curve" tells when they are in.
        JsonNode? Ask() => Call(new { fn = "curveView", symbol, w = width, h = 300.0, dark, hover = hoverX }) is { } v && !On(v, "loading") ? v : null;

        var height = Math.Min(640, Root.ActualHeight - 200);
        var host = new Grid { Width = Math.Min(860, Root.ActualWidth - 120), Height = height };
        host.Children.Add(new ProgressRing { IsActive = true, Width = 40, Height = 40 });
        ContentDialog? dlgRef = null;
        var titleBar = SwitcherTitle(symbol, W("futuresCurve"), out var titleText, s => SwitchPanel(dlgRef!, s, x => OpenCurve(x)));
        var dlg = new ContentDialog { Title = titleBar, Content = host, CloseButtonText = W("close"), XamlRoot = Root.XamlRoot };
        dlgRef = dlg;
        dlg.Resources["ContentDialogMaxWidth"] = 940.0;
        dlg.Resources["ContentDialogMaxHeight"] = 820.0;
        void Read()
        {
            if (Ask() is not { } v) return;
            host.Children.Clear();
            var none = (string?)v["empty"];
            host.Height = none != null ? 160 : height;
            if (none == null) titleText.Text = $"{Text(v, "title")}  ·  {Text(v, "subtitle")}";
            host.Children.Add(none != null
                ? new TextBlock { Text = none, Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center }
                : new ScrollViewer { Content = CurvePage(v, x => { hoverX = x; return Ask(); }, w => { width = w; return Ask(); }) });
        }
        Follow(host, "curve", Read);
        Follow(host, "prefs", Read);
        Read();
        void Themed(FrameworkElement s, object e) { dark = IsDark; Read(); }
        Root.ActualThemeChanged += Themed;
        await dlg.ShowAsync();
        Root.ActualThemeChanged -= Themed;
    }

    /// <summary>What the dialog shows once the contracts are in; `hovered` and `sized` answer the curve drawn again.</summary>
    private StackPanel CurvePage(JsonNode v, Func<double?, JsonNode?> hovered, Func<double, JsonNode?> sized)
    {
        var stack = new StackPanel { Spacing = 14, Padding = new Thickness(0, 0, 16, 8) };
        var tiles = new Grid { ColumnSpacing = 28 };
        var summary = v["summary"]!.AsArray();
        for (int i = 0; i < summary.Count; i++)
        {
            tiles.ColumnDefinitions.Add(new ColumnDefinition());
            var s = summary[i]!;
            var p = new StackPanel { Spacing = 2 };
            p.Children.Add(new TextBlock { Text = (string)s[0]!, FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
            var val = new TextBlock { Text = (string)s[1]!, FontSize = 15, FontWeight = FontWeights.SemiBold };
            if ((string?)s[2] is string c) val.Foreground = HexBrush(c);
            p.Children.Add(val);
            if ((string?)s[3] is { Length: > 0 } help) ToolTipService.SetToolTip(p, help);
            Grid.SetColumn(p, i);
            tiles.Children.Add(p);
        }
        stack.Children.Add(tiles);

        var canvas = new OpsChart(300);
        canvas.Show((string?)v["ops"] ?? "[]");
        void Redraw(JsonNode? n)
        {
            if (n == null) return;
            canvas.Show((string?)n["ops"] ?? "[]");
            ToolTipService.SetToolTip(canvas, (string?)n["tip"]?["text"]);
        }
        canvas.SizeChanged += (_, _) => Redraw(sized(canvas.ActualWidth));
        canvas.PointerMoved += (_, e) => Redraw(hovered(e.GetCurrentPoint(canvas).Position.X));
        canvas.PointerExited += (_, _) => Redraw(hovered(null));

        var toggles = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 14 };
        var today = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, VerticalAlignment = VerticalAlignment.Center };
        today.Children.Add(Ellipse8(HexBrush((string)v["today"]!["color"]!)));
        today.Children.Add(new TextBlock { Text = (string)v["today"]!["title"]! });
        toggles.Children.Add(today);
        foreach (var o in v["overlays"]!.AsArray())
        {
            var id = (string)o!["id"]!;
            var label = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            label.Children.Add(Ellipse8(HexBrush((string)o["color"]!)));
            label.Children.Add(new TextBlock { Text = (string)o["title"]! });
            var cb = new CheckBox { Content = label, IsChecked = (bool)o["on"]!, MinWidth = 0 };
            cb.Click += (_, _) => Call(new { fn = "curveToggle", id });
            toggles.Children.Add(cb);
        }
        stack.Children.Add(toggles);
        stack.Children.Add(canvas);

        var table = new Grid { ColumnSpacing = 18, RowSpacing = 3 };
        var t = v["table"]!;
        var cols = t["columns"]!.AsArray();
        for (int c = 0; c < cols.Count; c++)
        {
            table.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            Cell(new TextBlock { Text = (string)cols[c]!, FontSize = 11, FontWeight = FontWeights.SemiBold, Foreground = Secondary }, 0, c);
        }
        table.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var rows = t["rows"]!.AsArray();
        for (int r = 0; r < rows.Count; r++)
        {
            table.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var row = rows[r]!;
            Cell(new TextBlock { Text = (string)row["label"]!, FontSize = 11, FontWeight = FontWeights.Medium }, r + 1, 0);
            Cell(new TextBlock { Text = (string)row["symbol"]!, FontSize = 11, Foreground = Secondary }, r + 1, 1);
            Cell(new TextBlock { Text = (string)row["last"]!, FontSize = 11 }, r + 1, 2);
            var vs = row["vs"]!.AsArray();
            for (int k = 0; k < vs.Count; k++)
            {
                var tb = new TextBlock { Text = (string)vs[k]![0]!, FontSize = 11 };
                tb.Foreground = (string?)vs[k]![1] is string c ? HexBrush(c) : Secondary;
                Cell(tb, r + 1, 3 + k);
            }
        }
        void Cell(TextBlock tb, int r, int c)
        {
            if (c >= 2) tb.HorizontalAlignment = HorizontalAlignment.Right;
            Grid.SetRow(tb, r); Grid.SetColumn(tb, c);
            table.Children.Add(tb);
        }
        stack.Children.Add(table);
        stack.Children.Add(new TextBlock { Text = (string?)v["source"] ?? "", FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
        return stack;
    }

    /// <summary>An 8 px colored dot (legend keys).</summary>
    private static Microsoft.UI.Xaml.Shapes.Ellipse Ellipse8(Brush fill) =>
        new() { Width = 8, Height = 8, Fill = fill, VerticalAlignment = VerticalAlignment.Center };
}
