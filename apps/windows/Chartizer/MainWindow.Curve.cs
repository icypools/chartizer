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
    private async Task OpenCurve(string? forSymbol = null)
    {
        var symbol = forSymbol ?? this.symbol;
        double? hover = null;
        double width = 820;
        JsonNode Ask() => Call(new { fn = "curveView", symbol, w = width, h = 300.0, hover })!;

        var height = Math.Min(640, Root.ActualHeight - 200);
        var host = new Grid { Width = Math.Min(860, Root.ActualWidth - 120), Height = height };
        var none = new TextBlock { Foreground = Secondary, VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Center };
        var ring = new ProgressRing { IsActive = true, Width = 40, Height = 40 };
        var page = new ScrollViewer();
        foreach (var part in new UIElement[] { page, none, ring }) host.Children.Add(part);
        ContentDialog? dlgRef = null;
        var titleBar = SwitcherTitle(symbol, W("futuresCurve"), out var titleText, s => SwitchPanel(dlgRef!, s, x => OpenCurve(x)));
        var dlg = new ContentDialog { Title = titleBar, Content = host, CloseButtonText = W("close"), XamlRoot = Root.XamlRoot };
        dlgRef = dlg;
        dlg.Resources["ContentDialogMaxWidth"] = 940.0;
        dlg.Resources["ContentDialogMaxHeight"] = 820.0;
        void Read()
        {
            // The contracts are on their way: "curve" tells when they are in.
            if (Ask() is not { } v || On(v, "loading")) return;
            none.Text = Text(v, "empty");
            var empty = v["empty"] != null;
            (ring.IsActive, none.Visibility, page.Visibility) = (false, Shown(empty), Shown(!empty));
            host.Height = empty ? 160 : height;
            if (empty) return;
            titleText.Text = $"{Text(v, "title")}  ·  {Text(v, "subtitle")}";
            page.Content = CurvePage(v, x => { hover = x; return Ask(); }, w => { width = w; return Ask(); });
        }
        Follow(host, "curve", Read);
        Follow(host, "prefs", Read);
        Read();
        await dlg.ShowAsync();
    }

    /// <summary>What the dialog shows once the contracts are in; <paramref name="hovered"/> and <paramref name="sized"/> answer
    /// the curve drawn again.</summary>
    private StackPanel CurvePage(JsonNode v, Func<double?, JsonNode> hovered, Func<double, JsonNode> sized)
    {
        var stack = new StackPanel { Spacing = 14, Padding = new Thickness(0, 0, 16, 8) };
        stack.Children.Add(Figures(v["summary"], Math.Max(1, Arr(v["summary"]).Count), 28));

        var canvas = new OpsChart(300);
        void Redraw(JsonNode n)
        {
            canvas.Show(Text(n, "ops"));
            ToolTipService.SetToolTip(canvas, (string?)n["tip"]?["text"]);
        }
        Redraw(v);
        canvas.SizeChanged += (_, _) => Redraw(sized(canvas.ActualWidth));
        canvas.PointerMoved += (_, e) => Redraw(hovered(e.GetCurrentPoint(canvas).Position.X));
        canvas.PointerExited += (_, _) => Redraw(hovered(null));

        var toggles = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 14 };
        // A line's color and name.
        static StackPanel Mark(JsonNode? o) => new()
        {
            Orientation = Orientation.Horizontal, Spacing = 4, VerticalAlignment = VerticalAlignment.Center,
            Children = { new Microsoft.UI.Xaml.Shapes.Ellipse { Width = 8, Height = 8, Fill = HexBrush((string?)o?["color"]), VerticalAlignment = VerticalAlignment.Center }, new TextBlock { Text = Text(o, "title") } },
        };
        toggles.Children.Add(Mark(v["today"]));
        foreach (var o in Arr(v["overlays"]))
        {
            var id = Text(o, "id");
            var cb = new CheckBox { Content = Mark(o), IsChecked = On(o, "on"), MinWidth = 0 };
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
        stack.Children.Add(Caption(Text(v, "source")));
        return stack;
    }
}
