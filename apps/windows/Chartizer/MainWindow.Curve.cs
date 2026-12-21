using System.Text.Json.Nodes;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The futures curve dialog (FuturesCurveView): summary tiles, the curve with 1W / 1M / 3M / 1Y ago overlays
/// drawn by the core (cz_call curveView; hover shows a contract's numbers), and the contract table.</summary>
public sealed partial class MainWindow
{
    private static string CurveOverlaysPath => System.IO.Path.Combine(ConfigDir, "curve-overlays.txt");

    private void Curve_Click(object sender, RoutedEventArgs e) => _ = OpenCurve();

    private async Task OpenCurve(string? forSymbol = null)
    {
        var symbol = forSymbol ?? Native.Symbol(chart);
        var demo = Environment.GetEnvironmentVariable("CHARTIZER_DEMO") is { Length: > 0 };
        var overlays = Environment.GetEnvironmentVariable("CHARTIZER_CURVE_OVERLAYS")
            ?? (ReadUser(CurveOverlaysPath)?.Trim() ?? "1M");
        double? hoverX = null;
        double width = 820;
        var dark = IsDark;
        JsonObject? Fetch() => JsonNode.Parse(Native.Call(new JsonObject
        {
            ["fn"] = "curveView", ["symbol"] = symbol, ["demo"] = demo, ["overlays"] = overlays, ["w"] = width, ["h"] = 300.0,
            ["dark"] = dark, ["hover"] = hoverX,
        }.ToJsonString())) as JsonObject;

        var host = new Grid { Width = Math.Min(860, Root.ActualWidth - 120), Height = Math.Min(640, Root.ActualHeight - 200) };
        host.Children.Add(new ProgressRing { IsActive = true, Width = 40, Height = 40 });
        ContentDialog? dlgRef = null;
        var titleBar = SwitcherTitle(symbol, "Futures Curve", out var titleText, s => SwitchPanel(dlgRef!, s, x => OpenCurve(x)));
        var dlg = new ContentDialog { Title = titleBar, Content = host, CloseButtonText = "Close", XamlRoot = Root.XamlRoot };
        dlgRef = dlg;
        dlg.Resources["ContentDialogMaxWidth"] = 940.0;
        dlg.Resources["ContentDialogMaxHeight"] = 820.0;
        var shown = dlg.ShowAsync();
        var v = await Ci.Run(Fetch);
        host.Children.Clear();
        if (v == null || v["empty"] is JsonNode empty)
        {
            host.Height = 160;
            host.Children.Add(new TextBlock { Text = (string?)v?["empty"] ?? "No futures curve for this symbol.", Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center });
            await shown;
            return;
        }
        titleText.Text = $"{(string?)v["title"]}  ·  {(string?)v["subtitle"]}";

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

        string ops = (string?)v["ops"] ?? "[]";
        var canvas = new CanvasControl { Height = 300, HorizontalAlignment = HorizontalAlignment.Stretch };
        canvas.Draw += (s, a) => ChartPainter.Paint(a.DrawingSession, s, ops);
        void Redraw()
        {
            var n = Fetch();
            if (n == null) return;
            v = n;
            ops = (string?)n["ops"] ?? "[]";
            canvas.Invalidate();
            if (n["tip"] is JsonObject tip)
                ToolTipService.SetToolTip(canvas, (string)tip["title"]! + string.Concat(tip["lines"]!.AsArray().Select(l => "\n" + (string)l![0]!)));
            else ToolTipService.SetToolTip(canvas, null);
        }
        canvas.SizeChanged += (_, _) => { width = canvas.ActualWidth; Redraw(); };
        canvas.PointerMoved += (_, e) => { hoverX = e.GetCurrentPoint(canvas).Position.X; Redraw(); };
        canvas.PointerExited += (_, _) => { hoverX = null; Redraw(); };

        var toggles = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 14 };
        var today = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, VerticalAlignment = VerticalAlignment.Center };
        today.Children.Add(Ellipse8(HexBrush("#2962FF")));
        today.Children.Add(new TextBlock { Text = "Today" });
        toggles.Children.Add(today);
        foreach (var o in v["overlays"]!.AsArray())
        {
            var id = (string)o!["id"]!;
            var label = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            label.Children.Add(Ellipse8(HexBrush((string)o["color"]!)));
            label.Children.Add(new TextBlock { Text = (string)o["title"]! });
            var cb = new CheckBox { Content = label, IsChecked = (bool)o["on"]!, MinWidth = 0 };
            cb.Click += (_, _) =>
            {
                var set = overlays.Split(',', StringSplitOptions.RemoveEmptyEntries).ToHashSet();
                if (cb.IsChecked == true) set.Add(id); else set.Remove(id);
                overlays = string.Join(",", set);
                try { Directory.CreateDirectory(ConfigDir); WriteUser(CurveOverlaysPath, overlays); } catch (IOException) { }
                Redraw();
            };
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
        host.Children.Add(new ScrollViewer { Content = stack });
        await shown;
    }

    /// <summary>An 8 px colored dot (legend keys).</summary>
    private static Microsoft.UI.Xaml.Shapes.Ellipse Ellipse8(Brush fill) =>
        new() { Width = 8, Height = 8, Fill = fill, VerticalAlignment = VerticalAlignment.Center };
}
