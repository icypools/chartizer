using System.Text.Json.Nodes;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The Financials dialog (FinancialsView): Overview (valuation, next report's consensus, revenue and EPS by
/// quarter), Earnings (EPS adjusted or GAAP, revenue; quarterly or annual, earlier / later, reported vs estimate with
/// surprises), Estimates (actuals and the consensus fan), Dividends (per share, adjusted or as paid; recent payments)
/// and Statements (the income statement). The core fetches the data and draws the charts (cz_call finView).</summary>
public sealed partial class MainWindow
{
    private static Brush HexBrush(string h) => new SolidColorBrush(Hex(h));

    private void Financials_Click(object sender, RoutedEventArgs e) => _ = OpenFinancials();

    private Brush Secondary => (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"];

    private async Task OpenFinancials(string? startTab = null, bool startAnnual = false, string? forSymbol = null)
    {
        var symbol = forSymbol ?? Native.Symbol(chart);
        var demo = Environment.GetEnvironmentVariable("CHARTIZER_DEMO") is { Length: > 0 };
        var dark = IsDark;
        JsonObject Base(string tab, double w) => new() { ["fn"] = "finView", ["symbol"] = symbol, ["demo"] = demo, ["dark"] = dark, ["tab"] = tab, ["w"] = w };
        async Task<JsonObject?> View(JsonObject o) => await Ci.Run(() => JsonNode.Parse(Native.Call(o.ToJsonString())) as JsonObject);

        var host = new Grid { Width = Math.Min(860, Root.ActualWidth - 120), Height = Math.Min(640, Root.ActualHeight - 200) };
        host.Children.Add(new ProgressRing { IsActive = true, Width = 40, Height = 40 });
        ContentDialog? dlgRef = null;
        var titleBar = SwitcherTitle(symbol, $"{symbol} · Financials", out var titleText, s => SwitchPanel(dlgRef!, s, x => OpenFinancials(startTab, startAnnual, x)));
        var dlg = new ContentDialog { Title = titleBar, Content = host, CloseButtonText = "Close", XamlRoot = Root.XamlRoot };
        dlgRef = dlg;
        dlg.Resources["ContentDialogMaxWidth"] = 940.0;
        dlg.Resources["ContentDialogMaxHeight"] = 820.0;
        var shown = dlg.ShowAsync();

        // The copy kept from the last time shows at once, with a small ring while the fresh one loads; a failed
        // refresh keeps it.
        var cachedQuery = Base("overview", 400);
        cachedQuery["cached"] = true;
        var cached = demo ? null : await View(cachedQuery);
        var tabNames = new[] { ("overview", "Overview"), ("earnings", "Earnings"), ("estimates", "Estimates"), ("dividends", "Dividends"), ("statements", "Statements") };
        var tabIndex = Array.FindIndex(tabNames, t => t.Item1 == startTab);
        if (tabIndex < 0) tabIndex = 1;
        if (cached != null && cached["error"] == null)
        {
            Show(cached, true);
            var fresh = await View(Base("overview", 400));
            if (fresh != null && fresh["error"] == null) Show(fresh, false);
            else Show(cached, false);
            await shown;
            return;
        }
        var ov = await View(Base("overview", 400));
        host.Children.Clear();
        if (ov == null || ov["error"] != null)
        {
            var err = new StackPanel { Spacing = 8, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
            err.Children.Add(new TextBlock { Text = $"No financials available for {symbol}", Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"] });
            err.Children.Add(new TextBlock { Text = (string?)ov?["error"] ?? "", Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
            host.Children.Add(err);
            host.Height = 220;
            await shown;
            return;
        }
        Show(ov, false);
        await shown;

        // The tabs for these financials (again after a refresh, on the tab in view); answers that tab's index.
        int Show(JsonObject data, bool refreshing)
        {
            if ((string?)data["name"] is { Length: > 0 } name) titleText.Text = $"{name} · Financials";
            var content = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch };
            var tabs = new SelectorBar();
            foreach (var (_, text) in tabNames) tabs.Items.Add(new SelectorBarItem { Text = text });
            UIElement Page(string tab)
            {
                var stack = new StackPanel { Spacing = 16, Padding = new Thickness(0, 4, 16, 8) };
                switch (tab)
                {
                    case "overview": BuildOverview(stack, data, symbol); break;
                    case "estimates": stack.Children.Add(EstimatesCard(startAnnual, Base, View)); break;
                    case "dividends": stack.Children.Add(DividendsPage(startAnnual, Base, View)); break;
                    case "statements": stack.Children.Add(StatementsCard(startAnnual, Base, View)); break;
                    default:
                        stack.Children.Add(MetricCard("eps", startAnnual, Base, View));
                        stack.Children.Add(MetricCard("revenue", startAnnual, Base, View));
                        break;
                }
                // The statement has its own source line (SEC filings).
                if (tab != "statements")
                    stack.Children.Add(new TextBlock { Text = (string?)data["source"] ?? "", Foreground = Secondary, FontSize = 12, TextWrapping = TextWrapping.Wrap });
                return new ScrollViewer { Content = stack };
            }
            tabs.SelectionChanged += (_, _) =>
            {
                var i = tabs.SelectedItem is SelectorBarItem it ? tabs.Items.IndexOf(it) : 1;
                tabIndex = Math.Max(0, i);
                content.Content = Page(tabNames[tabIndex].Item1);
            };
            var bar = new Grid();
            bar.ColumnDefinitions.Add(new ColumnDefinition());
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            bar.Children.Add(tabs);
            if (refreshing)
            {
                var ring = new ProgressRing { IsActive = true, Width = 18, Height = 18, VerticalAlignment = VerticalAlignment.Center };
                ToolTipService.SetToolTip(ring, "Refreshing…");
                Grid.SetColumn(ring, 1);
                bar.Children.Add(ring);
            }
            var root = new Grid { RowSpacing = 12 };
            root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            root.RowDefinitions.Add(new RowDefinition());
            root.Children.Add(bar);
            Grid.SetRow(content, 1);
            root.Children.Add(content);
            host.Children.Clear();
            host.Children.Add(root);
            tabs.SelectedItem = tabs.Items[tabIndex];
            return tabIndex;
        }
    }

    private Border Card(params UIElement[] children)
    {
        var p = new StackPanel { Spacing = 8 };
        foreach (var c in children) p.Children.Add(c);
        return new Border
        {
            Child = p, Padding = new Thickness(12), CornerRadius = new CornerRadius(8),
            Background = (Brush)Application.Current.Resources["CardBackgroundFillColorDefaultBrush"],
            BorderBrush = (Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"], BorderThickness = new Thickness(1),
        };
    }

    private static TextBlock CardTitle(string t) => new() { Text = t, Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] };

    private static CanvasControl OpsCanvas(Func<double, string> ops, double height)
    {
        var c = new CanvasControl { Height = height, HorizontalAlignment = HorizontalAlignment.Stretch };
        c.Draw += (s, a) => ChartPainter.Paint(a.DrawingSession, s, ops(s.ActualWidth));
        return c;
    }

    private void BuildOverview(StackPanel stack, JsonObject ov, string symbol)
    {
        var stats = new Grid { ColumnSpacing = 12, RowSpacing = 12 };
        for (int c = 0; c < 4; c++) stats.ColumnDefinitions.Add(new ColumnDefinition());
        var arr = ov["stats"]!.AsArray();
        for (int i = 0; i < arr.Count; i++)
        {
            if (i % 4 == 0) stats.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var p = new StackPanel { Spacing = 2 };
            p.Children.Add(new TextBlock { Text = (string)arr[i]![0]!, FontSize = 12, Foreground = Secondary });
            p.Children.Add(new TextBlock { Text = (string)arr[i]![1]!, FontSize = 15, FontWeight = FontWeights.SemiBold });
            Grid.SetRow(p, i / 4);
            Grid.SetColumn(p, i % 4);
            stats.Children.Add(p);
        }
        stack.Children.Add(stats);
        var charts = new Grid { ColumnSpacing = 16 };
        charts.ColumnDefinitions.Add(new ColumnDefinition());
        charts.ColumnDefinitions.Add(new ColumnDefinition());
        var ca = ov["charts"]!.AsArray();
        for (int i = 0; i < ca.Count; i++)
        {
            var c = ca[i]!;
            var groups = c["groups"]!.ToJsonString();
            bool eps = i == 1;
            UIElement body = groups == "[]"
                ? new TextBlock { Text = "No data", Foreground = Secondary }
                : OpsCanvas(w => Native.Call(new JsonObject { ["fn"] = "finView", ["symbol"] = symbol, ["demo"] = Environment.GetEnvironmentVariable("CHARTIZER_DEMO") is { Length: > 0 }, ["dark"] = IsDark, ["tab"] = "overview", ["w"] = w }.ToJsonString()) is var s && JsonNode.Parse(s) is JsonObject o ? (string?)o["charts"]![eps ? 1 : 0]!["ops"] ?? "[]" : "[]", 170);
            var card = Card(CardTitle((string)c["title"]!), body);
            Grid.SetColumn(card, i);
            charts.Children.Add(card);
        }
        stack.Children.Add(charts);
        if (ov["next"] is JsonObject n)
        {
            var lines = n["lines"]!.AsArray().Select(l => (UIElement)new TextBlock { Text = (string)l! }).Prepend(CardTitle((string)n["title"]!)).ToArray();
            stack.Children.Add(Card(lines));
        }
    }

    /// <summary>A metric card: title, basis, earlier / later, quarterly / annual; the chart (hover shades a group and
    /// shows its numbers); Reported / Estimate / Surprise under their bars; a note.</summary>
    private Border MetricCard(string which, bool startAnnual, Func<string, double, JsonObject> baseFor, Func<JsonObject, Task<JsonObject?>> view)
    {
        bool annual = startAnnual;
        int basis = 0, shift = 0, window = 10;
        int? hover = null;
        JsonObject? v = null;
        var titleRow = new Grid { ColumnSpacing = 8 };
        foreach (var w in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto, GridLength.Auto })
            titleRow.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
        void Put(FrameworkElement e, int col) { Grid.SetColumn(e, col); e.VerticalAlignment = VerticalAlignment.Center; titleRow.Children.Add(e); }
        Put(CardTitle(which switch { "eps" => "EPS", "revenue" => "Revenue", _ => "Dividends per Share" }), 0);
        var basisBar = new SelectorBar();
        Put(basisBar, 1);
        var earlier = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, Padding = new Thickness(8, 6, 8, 6) };
        var later = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, Padding = new Thickness(8, 6, 8, 6) };
        ToolTipService.SetToolTip(earlier, "Earlier periods");
        ToolTipService.SetToolTip(later, "Later periods");
        Put(earlier, 3);
        Put(later, 4);
        var period = new SelectorBar();
        var q = new SelectorBarItem { Text = "Quarterly" };
        var y = new SelectorBarItem { Text = "Annual" };
        period.Items.Add(q);
        period.Items.Add(y);
        period.SelectedItem = annual ? y : q;
        Put(period, 5);

        var legend = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 14 };
        foreach (var (t, c) in new[] { ("Reported", "#2962FF"), ("Estimate", "#B2B5BE") })
        {
            var item = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            item.Children.Add(new Border { Width = 10, Height = 10, CornerRadius = new CornerRadius(2), Background = HexBrush(c), VerticalAlignment = VerticalAlignment.Center });
            item.Children.Add(new TextBlock { Text = t, FontSize = 12, Foreground = Secondary });
            legend.Children.Add(item);
        }
        string ops = "[]";
        var canvas = new CanvasControl { Height = 210, HorizontalAlignment = HorizontalAlignment.Stretch };
        canvas.Draw += (s, a) => ChartPainter.Paint(a.DrawingSession, s, ops);
        var table = new Grid { RowSpacing = 4 };
        var note = new TextBlock { FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap };
        bool basisSync = false;

        async Task Refresh()
        {
            var w = canvas.ActualWidth > 0 ? canvas.ActualWidth : 820;
            var o = baseFor(which, w);
            o["annual"] = annual; o["basis"] = basis; o["shift"] = shift; o["window"] = window;
            if (hover is int h) o["hover"] = h;
            v = await view(o);
            if (v == null || v["error"] != null) return;
            ops = (string?)v["ops"] ?? "[]";
            canvas.Invalidate();
            earlier.IsEnabled = (int)v["shift"]! < (int)v["maxShift"]!;
            later.IsEnabled = (int)v["shift"]! > 0;
            legend.Visibility = (bool)v["showEstimate"]! ? Visibility.Visible : Visibility.Collapsed;
            note.Text = (string?)v["note"] ?? "";
            note.Visibility = v["note"] == null ? Visibility.Collapsed : Visibility.Visible;
            basis = (int)v["basis"]!;
            var bases = v["bases"]!.AsArray();
            basisSync = true;
            if (basisBar.Items.Count != bases.Count)
            {
                basisBar.Items.Clear();
                if (bases.Count > 1) foreach (var b in bases) basisBar.Items.Add(new SelectorBarItem { Text = (string)b! });
            }
            if (bases.Count > 1) basisBar.SelectedItem = basisBar.Items[basis];
            basisSync = false;
            // The rows under the bars, in the same slots as the chart's groups (the axis gutter holds the row titles).
            var groups = v["groups"]!.AsArray();
            table.Children.Clear();
            table.ColumnDefinitions.Clear();
            table.RowDefinitions.Clear();
            for (int i = 0; i < groups.Count; i++) table.ColumnDefinitions.Add(new ColumnDefinition());
            table.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength((double)v["axisWidth"]!) });
            var rows = new List<(string title, string key)> { ("Reported", "reportedText") };
            if ((bool)v["showEstimate"]!) rows.Add(("Estimate", "estimateText"));
            if ((bool)v["showSurprise"]!) rows.Add(("Surprise", "surpriseText"));
            for (int r = 0; r < rows.Count; r++)
            {
                table.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                for (int i = 0; i < groups.Count; i++)
                {
                    var g = groups[i]!;
                    var text = (string?)g[rows[r].key];
                    var tb = new TextBlock { Text = text ?? "—", FontSize = 11, HorizontalAlignment = HorizontalAlignment.Center };
                    if (rows[r].key == "surpriseText" && g["surprise"] is JsonNode s) tb.Foreground = HexBrush((double)s >= 0 ? "#089981" : "#F23645");
                    else if (rows[r].key != "reportedText" || text == null) tb.Foreground = Secondary;
                    Grid.SetRow(tb, r); Grid.SetColumn(tb, i);
                    table.Children.Add(tb);
                }
                var t = new TextBlock { Text = rows[r].title, FontSize = 11, Foreground = Secondary, Margin = new Thickness(6, 0, 0, 0) };
                Grid.SetRow(t, r); Grid.SetColumn(t, groups.Count);
                table.Children.Add(t);
            }
        }

        earlier.Click += async (_, _) => { shift += window / 2; await Refresh(); };
        later.Click += async (_, _) => { shift = Math.Max(0, shift - window / 2); await Refresh(); };
        period.SelectionChanged += async (_, _) => { annual = period.SelectedItem == y; shift = 0; await Refresh(); };
        basisBar.SelectionChanged += async (_, _) =>
        {
            if (basisSync || basisBar.SelectedItem == null) return;
            basis = basisBar.Items.IndexOf(basisBar.SelectedItem); shift = 0; await Refresh();
        };
        canvas.PointerMoved += async (_, e) =>
        {
            var n = v?["groups"]?.AsArray().Count ?? 0;
            var x = e.GetCurrentPoint(canvas).Position.X;
            var w = canvas.ActualWidth - 58;
            int? i = x < w && n > 0 ? (int)(x / (w / n)) : null;
            if (i == hover) return;
            hover = i;
            if (i is int k && v?["groups"]?[k] is JsonNode g)
            {
                var tip = (string)g["label"]! + ((bool)g["forecast"]! ? " (forecast)" : "");
                foreach (var (key, t) in new[] { ("reportedText", "Reported"), ("estimateText", "Estimate"), ("surpriseText", "Surprise") })
                    if ((string?)g[key] is string val) tip += $"\n{t}  {val}";
                ToolTipService.SetToolTip(canvas, tip);
            }
            else ToolTipService.SetToolTip(canvas, null);
            await Refresh();
        };
        canvas.PointerExited += async (_, _) => { hover = null; await Refresh(); };
        canvas.SizeChanged += async (_, _) => await Refresh();
        _ = Refresh();
        return Card(titleRow, legend, canvas, table, note);
    }
    /// <summary>Estimates: EPS or revenue, quarterly or annual; the actual line and the consensus fan (hover shows a
    /// point's numbers); Actual / Average / High / Low / # est. under each point; where the consensus comes from.</summary>
    private Border EstimatesCard(bool startAnnual, Func<string, double, JsonObject> baseFor, Func<JsonObject, Task<JsonObject?>> view)
    {
        bool annual = startAnnual, revenue = false;
        int? hover = null;
        JsonObject? v = null;
        var titleRow = new Grid { ColumnSpacing = 8 };
        foreach (var w in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto })
            titleRow.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
        void Put(FrameworkElement e, int col) { Grid.SetColumn(e, col); e.VerticalAlignment = VerticalAlignment.Center; titleRow.Children.Add(e); }
        Put(CardTitle("Estimates"), 0);
        var metric = new SelectorBar();
        var epsItem = new SelectorBarItem { Text = "EPS" };
        var revItem = new SelectorBarItem { Text = "Revenue" };
        metric.Items.Add(epsItem);
        metric.Items.Add(revItem);
        metric.SelectedItem = epsItem;
        Put(metric, 1);
        var period = new SelectorBar();
        var q = new SelectorBarItem { Text = "Quarterly" };
        var y = new SelectorBarItem { Text = "Annual" };
        period.Items.Add(q);
        period.Items.Add(y);
        period.SelectedItem = annual ? y : q;
        Put(period, 3);

        var legend = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 14 };
        foreach (var (t, c, dashed) in new[] { ("Actual", "#2962FF", false), ("Average estimate", "#FF9800", true), ("High", "#089981", false), ("Low", "#F23645", false) })
        {
            var item = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            var line = new Microsoft.UI.Xaml.Shapes.Line { X1 = 0, Y1 = 5, X2 = 14, Y2 = 5, Stroke = HexBrush(c), StrokeThickness = 2, Width = 14, Height = 10, VerticalAlignment = VerticalAlignment.Center };
            if (dashed) line.StrokeDashArray = new DoubleCollection { 2, 1 };
            item.Children.Add(line);
            item.Children.Add(new TextBlock { Text = t, FontSize = 12, Foreground = Secondary });
            legend.Children.Add(item);
        }
        string ops = "[]";
        var canvas = new CanvasControl { Height = 260, HorizontalAlignment = HorizontalAlignment.Stretch };
        canvas.Draw += (s, a) => ChartPainter.Paint(a.DrawingSession, s, ops);
        var table = new Grid { RowSpacing = 4 };
        var note = new TextBlock { FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap };
        var empty = new TextBlock { Text = "No estimates available", Foreground = Secondary, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 48, 0, 48), Visibility = Visibility.Collapsed };

        async Task Refresh()
        {
            var o = baseFor("estimates", canvas.ActualWidth > 0 ? canvas.ActualWidth : 820);
            o["metric"] = revenue ? "revenue" : "eps"; o["annual"] = annual;
            if (hover is int h) o["hover"] = h;
            v = await view(o);
            if (v == null || v["error"] != null) return;
            var isEmpty = v["empty"] != null;
            empty.Visibility = isEmpty ? Visibility.Visible : Visibility.Collapsed;
            foreach (var e in new FrameworkElement[] { legend, canvas, table, note }) e.Visibility = isEmpty ? Visibility.Collapsed : Visibility.Visible;
            ops = (string?)v["ops"] ?? "[]";
            canvas.Invalidate();
            note.Text = (string?)v["footnote"] ?? "";
            var rows = v["rows"]!.AsArray();
            var n = v["points"]!.AsArray().Count;
            table.Children.Clear();
            table.ColumnDefinitions.Clear();
            table.RowDefinitions.Clear();
            for (int i = 0; i < n; i++) table.ColumnDefinitions.Add(new ColumnDefinition());
            table.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength((double)v["axisWidth"]!) });
            for (int r = 0; r < rows.Count; r++)
            {
                table.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                var cells = rows[r]!["cells"]!.AsArray();
                for (int i = 0; i < cells.Count; i++)
                {
                    var text = (string?)cells[i];
                    var tb = new TextBlock { Text = text ?? "—", FontSize = 11, HorizontalAlignment = HorizontalAlignment.Center };
                    if (text == null) tb.Foreground = Secondary;
                    Grid.SetRow(tb, r); Grid.SetColumn(tb, i);
                    table.Children.Add(tb);
                }
                var t = new TextBlock { Text = (string)rows[r]!["title"]!, FontSize = 11, Foreground = Secondary, Margin = new Thickness(6, 0, 0, 0) };
                Grid.SetRow(t, r); Grid.SetColumn(t, cells.Count);
                table.Children.Add(t);
            }
        }

        metric.SelectionChanged += async (_, _) => { revenue = metric.SelectedItem == revItem; await Refresh(); };
        period.SelectionChanged += async (_, _) => { annual = period.SelectedItem == y; await Refresh(); };
        canvas.PointerMoved += async (_, e) =>
        {
            var n = v?["points"]?.AsArray().Count ?? 0;
            var x = e.GetCurrentPoint(canvas).Position.X;
            var w = canvas.ActualWidth - 58;
            int? i = x < w && n > 0 ? (int)(x / (w / n)) : null;
            if (i == hover) return;
            hover = i;
            ToolTipService.SetToolTip(canvas, i is int k ? (string?)v?["points"]?[k]?["tip"] : null);
            await Refresh();
        };
        canvas.PointerExited += async (_, _) => { hover = null; await Refresh(); };
        canvas.SizeChanged += async (_, _) => await Refresh();
        _ = Refresh();
        return Card(titleRow, legend, empty, canvas, table, note);
    }

    /// <summary>Dividends: yield, annual amount, payout ratio and the next dates; the dividends-per-share card
    /// (adjusted to today's shares or as paid); the last eight payments, specials marked.</summary>
    private StackPanel DividendsPage(bool startAnnual, Func<string, double, JsonObject> baseFor, Func<JsonObject, Task<JsonObject?>> view)
    {
        var stack = new StackPanel { Spacing = 16 };
        stack.Children.Add(new ProgressRing { IsActive = true, Width = 32, Height = 32 });
        async Task Fill()
        {
            var v = await view(baseFor("dividends", 820));
            stack.Children.Clear();
            if (v == null || v["error"] != null)
            {
                stack.Children.Add(new TextBlock { Text = (string?)v?["error"] ?? "", Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
                return;
            }
            if ((string?)v["empty"] is string none)
            {
                stack.Children.Add(new TextBlock { Text = none, Foreground = Secondary, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 48, 0, 48) });
                return;
            }
            var stats = new Grid { ColumnSpacing = 24 };
            var arr = v["stats"]!.AsArray();
            for (int i = 0; i < arr.Count; i++)
            {
                stats.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
                var p = new StackPanel { Spacing = 2 };
                p.Children.Add(new TextBlock { Text = (string)arr[i]![0]!, FontSize = 12, Foreground = Secondary });
                p.Children.Add(new TextBlock { Text = (string)arr[i]![1]!, FontSize = 15, FontWeight = FontWeights.SemiBold });
                Grid.SetColumn(p, i);
                stats.Children.Add(p);
            }
            stack.Children.Add(stats);
            stack.Children.Add(MetricCard("dividends", startAnnual, baseFor, view));
            var recent = new Grid { ColumnSpacing = 24, RowSpacing = 4 };
            for (int c = 0; c < 3; c++) recent.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            void Cell(UIElement e, int r, int c) { Grid.SetRow((FrameworkElement)e, r); Grid.SetColumn((FrameworkElement)e, c); recent.Children.Add(e); }
            recent.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Cell(new TextBlock { Text = "Ex-Date", Foreground = Secondary }, 0, 0);
            Cell(new TextBlock { Text = "Amount", Foreground = Secondary }, 0, 1);
            var rows = v["recent"]!.AsArray();
            for (int r = 0; r < rows.Count; r++)
            {
                recent.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                Cell(new TextBlock { Text = (string)rows[r]!["date"]! }, r + 1, 0);
                Cell(new TextBlock { Text = (string)rows[r]!["amount"]!, HorizontalAlignment = HorizontalAlignment.Right }, r + 1, 1);
                if ((bool)rows[r]!["special"]!)
                    Cell(new Border
                    {
                        CornerRadius = new CornerRadius(8), Padding = new Thickness(6, 1, 6, 1), VerticalAlignment = VerticalAlignment.Center,
                        Background = new SolidColorBrush(Windows.UI.Color.FromArgb(38, 0xFF, 0x98, 0x00)),
                        Child = new TextBlock { Text = "Special", FontSize = 11, FontWeight = FontWeights.SemiBold, Foreground = HexBrush("#FF9800") },
                    }, r + 1, 2);
            }
            stack.Children.Add(Card(CardTitle("Recent dividends"), recent));
        }
        _ = Fill();
        return stack;
    }

    /// <summary>Statements: the income statement by quarter or year, margins dimmed under their lines, losses in
    /// red.</summary>
    private Border StatementsCard(bool startAnnual, Func<string, double, JsonObject> baseFor, Func<JsonObject, Task<JsonObject?>> view)
    {
        bool annual = startAnnual;
        var titleRow = new Grid();
        titleRow.ColumnDefinitions.Add(new ColumnDefinition());
        titleRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var title = CardTitle("Income Statement");
        title.VerticalAlignment = VerticalAlignment.Center;
        titleRow.Children.Add(title);
        var period = new SelectorBar();
        var q = new SelectorBarItem { Text = "Quarterly" };
        var y = new SelectorBarItem { Text = "Annual" };
        period.Items.Add(q);
        period.Items.Add(y);
        period.SelectedItem = annual ? y : q;
        Grid.SetColumn(period, 1);
        titleRow.Children.Add(period);
        var body = new StackPanel { Spacing = 8 };

        async Task Refresh()
        {
            var o = baseFor("statements", 820);
            o["annual"] = annual;
            var v = await view(o);
            body.Children.Clear();
            if (v == null || v["error"] != null) return;
            if ((string?)v["empty"] is string none)
            {
                body.Children.Add(new TextBlock { Text = none, Foreground = Secondary, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 40, 0, 40) });
                return;
            }
            var cols = v["columns"]!.AsArray();
            var rows = v["rows"]!.AsArray();
            var g = new Grid { RowSpacing = 6, ColumnSpacing = 8 };
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(150) });
            for (int c = 0; c < cols.Count; c++) g.ColumnDefinitions.Add(new ColumnDefinition());
            for (int r = 0; r < rows.Count + 2; r++) g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            void Put(FrameworkElement e, int r, int c) { Grid.SetRow(e, r); Grid.SetColumn(e, c); g.Children.Add(e); }
            for (int c = 0; c < cols.Count; c++)
                Put(new TextBlock { Text = (string)cols[c]!, FontSize = 12, FontWeight = FontWeights.SemiBold, Foreground = Secondary, HorizontalAlignment = HorizontalAlignment.Right }, 0, c + 1);
            var rule = new Border { Height = 1, Background = (Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"] };
            Grid.SetColumnSpan(rule, cols.Count + 1);
            Put(rule, 1, 0);
            for (int r = 0; r < rows.Count; r++)
            {
                var row = rows[r]!;
                var strong = (bool)row["strong"]!;
                var t = new TextBlock { Text = (string)row["title"]!, FontSize = 13, FontWeight = strong ? FontWeights.SemiBold : FontWeights.Normal };
                if (!strong) t.Foreground = Secondary;
                Put(t, r + 2, 0);
                var cells = row["cells"]!.AsArray();
                for (int c = 0; c < cells.Count; c++)
                {
                    var text = (string?)cells[c]!["text"];
                    var tb = new TextBlock { Text = text ?? "—", FontSize = 13, HorizontalAlignment = HorizontalAlignment.Right };
                    if (text != null && (bool)cells[c]!["negative"]!) tb.Foreground = HexBrush("#F23645");
                    else if (text == null || !strong) tb.Foreground = Secondary;
                    Put(tb, r + 2, c + 1);
                }
            }
            body.Children.Add(g);
            body.Children.Add(new TextBlock { Text = (string?)v["footnote"] ?? "", FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
        }

        period.SelectionChanged += async (_, _) => { annual = period.SelectedItem == y; await Refresh(); };
        _ = Refresh();
        return Card(titleRow, body);
    }
}
