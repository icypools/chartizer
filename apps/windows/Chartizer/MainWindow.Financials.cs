using System.Text.Json.Nodes;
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
    /// <summary>The window's words, the core's (fin_view.rs `words`).</summary>
    private static readonly Lazy<JsonObject> finWords = new(() => Call(new { fn = "finWords" }) as JsonObject ?? new());
    private static string Fw(string key) => (string?)finWords.Value[key] ?? key;

    private static Brush HexBrush(string h) => new SolidColorBrush(Hex(h));

    private static readonly Lazy<JsonNode?> moveColors = new(() => JsonNode.Parse(Native.Call("{\"fn\":\"moveColors\"}")));
    /// <summary>A move's green or red, the core's (format.rs `move_colors`).</summary>
    private static Brush MoveBrush(int dir) => dir >= 0 ? upBrush ??= Of("up") : downBrush ??= Of("down");
    private static Brush? upBrush, downBrush;
    private static Brush Of(string k) => HexBrush((string?)moveColors.Value?[k] ?? "#787B86");

    private void Financials_Click(object sender, RoutedEventArgs e) => _ = OpenFinancials();

    private Brush Secondary => (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"];

    private async Task OpenFinancials(string? startTab = null, bool startAnnual = false, string? forSymbol = null)
    {
        var symbol = forSymbol ?? Native.Symbol(chart);
        var demo = Environment.GetEnvironmentVariable("CHARTIZER_DEMO") is { Length: > 0 };
        var dark = IsDark;
        // The kept copy is showing (the core's "stale"): every tab asks for it.
        var fromCache = false;
        JsonObject Base(string tab, double w) => new() { ["fn"] = "finView", ["symbol"] = symbol, ["demo"] = demo, ["dark"] = dark, ["tab"] = tab, ["w"] = w, ["cached"] = fromCache };
        async Task<JsonObject?> View(JsonObject o) => await Ci.Run(() => JsonNode.Parse(Native.Call(o.ToJsonString())) as JsonObject);

        // The tabs, and the one asked for, else the one last used ("fin.tab").
        var words = Call(new { fn = "finWords", tab = startTab ?? (string?)FilePref("fin.tab"), symbol })!;
        var host = new Grid { Width = Math.Min(860, Root.ActualWidth - 120), Height = Math.Min(640, Root.ActualHeight - 200) };
        host.Children.Add(new ProgressRing { IsActive = true, Width = 40, Height = 40 });
        ContentDialog? dlgRef = null;
        var titleBar = SwitcherTitle(symbol, (string?)words["windowTitle"] ?? "", out var titleText, s => SwitchPanel(dlgRef!, s, x => OpenFinancials(startTab, startAnnual, x)));
        var dlg = new ContentDialog { Title = titleBar, Content = host, CloseButtonText = W("close"), XamlRoot = Root.XamlRoot };
        dlgRef = dlg;
        dlg.Resources["ContentDialogMaxWidth"] = 940.0;
        dlg.Resources["ContentDialogMaxHeight"] = 820.0;
        var shown = dlg.ShowAsync();

        var tabNames = words["tabs"]!.AsArray().Select(t => ((string)t![0]!, (string)t![1]!)).ToArray();
        var tabIndex = Math.Max(0, Array.FindIndex(tabNames, t => t.Item1 == (string?)words["tab"]));
        // The copy kept from the last time shows at once, with a small ring while the fresh one loads.
        var fresh = Base("overview", 400);
        fromCache = true;
        if (await View(Base("overview", 400)) is { } kept && kept["uncached"] == null) Show(kept, true);
        var ov = await View(fresh);
        fromCache = (bool?)ov?["stale"] == true;
        host.Children.Clear();
        if (ov == null || ov["error"] != null)
        {
            var err = new StackPanel { Spacing = 8, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
            err.Children.Add(new TextBlock { Text = (string?)ov?["heading"] ?? "", Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"] });
            err.Children.Add(new TextBlock { Text = (string?)ov?["error"] ?? "", Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
            host.Children.Add(err);
            host.Height = 220;
            await shown;
            return;
        }
        Show(ov, false);
        async void Themed(FrameworkElement s, object e)
        {
            dark = IsDark;
            if (await View(Base("overview", 400)) is { } now && now["error"] == null) Show(now, false);
        }
        Root.ActualThemeChanged += Themed;
        await shown;
        Root.ActualThemeChanged -= Themed;

        // The tabs for these financials (again after a refresh, on the tab in view); answers that tab's index.
        int Show(JsonObject data, bool refreshing)
        {
            titleText.Text = (string?)data["windowTitle"] ?? "";
            var content = new ContentControl { HorizontalContentAlignment = HorizontalAlignment.Stretch };
            var tabs = new SelectorBar();
            foreach (var (_, text) in tabNames) tabs.Items.Add(new SelectorBarItem { Text = text });
            UIElement Page(string tab)
            {
                var stack = new StackPanel { Spacing = 16, Padding = new Thickness(0, 4, 16, 8) };
                switch (tab)
                {
                    case "overview": BuildOverview(stack, data, Base, View); break;
                    case "estimates": stack.Children.Add(EstimatesCard(startAnnual, Base, View)); break;
                    case "dividends": stack.Children.Add(DividendsPage(startAnnual, Base, View)); break;
                    case "statements": stack.Children.Add(StatementsCard(startAnnual, Base, View)); break;
                    default:
                        stack.Children.Add(MetricCard("eps", startAnnual, Base, View));
                        stack.Children.Add(MetricCard("revenue", startAnnual, Base, View));
                        break;
                }
                if (words["tabs"]!.AsArray().Any(t => (string?)t![0] == tab && (string?)t[2] == "source"))
                    stack.Children.Add(new TextBlock { Text = (string?)data["source"] ?? "", Foreground = Secondary, FontSize = 12, TextWrapping = TextWrapping.Wrap });
                return new ScrollViewer { Content = stack };
            }
            tabs.SelectionChanged += (_, _) =>
            {
                var i = tabs.SelectedItem is SelectorBarItem it ? tabs.Items.IndexOf(it) : 1;
                tabIndex = Math.Max(0, i);
                if ((string?)FilePref("fin.tab") != tabNames[tabIndex].Item1) SetFilePref("fin.tab", tabNames[tabIndex].Item1);
                content.Content = Page(tabNames[tabIndex].Item1);
            };
            var bar = new Grid();
            bar.ColumnDefinitions.Add(new ColumnDefinition());
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            bar.Children.Add(tabs);
            if (refreshing)
            {
                var ring = new ProgressRing { IsActive = true, Width = 18, Height = 18, VerticalAlignment = VerticalAlignment.Center };
                ToolTipService.SetToolTip(ring, Fw("refreshing"));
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

    /// <summary>One of the overview's compact charts, drawn by the core at its width; hover shades a group and shows its
    /// numbers.</summary>
    private static OpsChart OverviewChart(int index, JsonNode first, Func<string, double, JsonObject> baseFor, Func<JsonObject, Task<JsonObject?>> view)
    {
        int? hover = null;
        var canvas = new OpsChart((double)first["height"]!);
        async Task Refresh()
        {
            if (canvas.ActualWidth <= 0) return;
            var o = baseFor("overview", canvas.ActualWidth);
            o["chart"] = index;
            if (hover is int h) o["hover"] = h;
            if ((string?)(await view(o))?["charts"]?[index]?["ops"] is not string drawn) return;
            canvas.Show(drawn);
        }
        HoverTips(canvas, () => first["groups"] as JsonArray, () => (double)first["axisWidth"]!, i => { hover = i; return Refresh(); });
        canvas.SizeChanged += async (_, _) => await Refresh();
        return canvas;
    }

    /// <summary>Tells `changed` which of the chart's columns is under the pointer, and shows that column's "tip" (the
    /// core's lines) as a tooltip.</summary>
    private static void HoverTips(OpsChart canvas, Func<JsonArray?> items, Func<double> axisWidth, Func<int?, Task> changed)
    {
        int? hover = null;
        canvas.PointerMoved += async (_, e) =>
        {
            var list = items();
            var n = list?.Count ?? 0;
            var x = e.GetCurrentPoint(canvas).Position.X;
            var w = canvas.ActualWidth - axisWidth();
            int? i = x >= 0 && x < w && n > 0 ? Math.Min(n - 1, (int)(x / (w / n))) : null;
            if (i == hover) return;
            hover = i;
            ToolTipService.SetToolTip(canvas, i is int k ? string.Join("\n", list![k]!["tip"]!.AsArray().Select(l => (string)l![0]!)) : null);
            await changed(i);
        };
        canvas.PointerExited += async (_, _) => { hover = null; await changed(null); };
    }

    /// <summary>A cell's color by its tone (fin_view.rs: "value", "secondary", "up", "down").</summary>
    private void Tone(TextBlock t, JsonNode cell)
    {
        t.Text = (string?)cell["text"] ?? "—";
        switch ((string?)cell["tone"])
        {
            case "up": t.Foreground = MoveBrush(1); break;
            case "down": t.Foreground = MoveBrush(-1); break;
            case "secondary": t.Foreground = Secondary; break;
        }
    }

    /// <summary>The core's rows under a chart, each value under its column; the row titles in the axis gutter.</summary>
    private void FillRows(Grid table, JsonObject v)
    {
        var rows = v["rows"]!.AsArray();
        table.Children.Clear();
        table.ColumnDefinitions.Clear();
        table.RowDefinitions.Clear();
        var n = rows.Count > 0 ? rows[0]!["cells"]!.AsArray().Count : 0;
        for (int i = 0; i < n; i++) table.ColumnDefinitions.Add(new ColumnDefinition());
        table.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength((double)v["axisWidth"]!) });
        for (int r = 0; r < rows.Count; r++)
        {
            table.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var cells = rows[r]!["cells"]!.AsArray();
            for (int i = 0; i < cells.Count; i++)
            {
                var tb = new TextBlock { FontSize = 11, HorizontalAlignment = HorizontalAlignment.Center };
                Tone(tb, cells[i]!);
                Grid.SetRow(tb, r); Grid.SetColumn(tb, i);
                table.Children.Add(tb);
            }
            var t = new TextBlock { Text = (string)rows[r]!["title"]!, FontSize = 11, Foreground = Secondary, Margin = new Thickness(6, 0, 0, 0) };
            Grid.SetRow(t, r); Grid.SetColumn(t, cells.Count);
            table.Children.Add(t);
        }
    }

    /// <summary>The core's legend ([[title, color, dashed]]): squares for bars, lines when `lines`.</summary>
    private void FillLegend(StackPanel legend, JsonArray entries, bool lines)
    {
        legend.Children.Clear();
        foreach (var e in entries)
        {
            var color = HexBrush((string)e![1]!);
            var item = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            if (lines)
            {
                var line = new Microsoft.UI.Xaml.Shapes.Line { X1 = 0, Y1 = 5, X2 = 14, Y2 = 5, Stroke = color, StrokeThickness = 2, Width = 14, Height = 10, VerticalAlignment = VerticalAlignment.Center };
                if ((bool)e[2]!) line.StrokeDashArray = new DoubleCollection { 2, 1 };
                item.Children.Add(line);
            }
            else item.Children.Add(new Border { Width = 10, Height = 10, CornerRadius = new CornerRadius(2), Background = color, VerticalAlignment = VerticalAlignment.Center });
            item.Children.Add(new TextBlock { Text = (string)e[0]!, FontSize = 12, Foreground = Secondary });
            legend.Children.Add(item);
        }
        legend.Visibility = entries.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>The Quarterly / Annual switch.</summary>
    private static SelectorBar PeriodBar(bool annual, Func<bool, Task> changed)
    {
        var bar = new SelectorBar();
        foreach (var k in new[] { "quarterly", "annual" }) bar.Items.Add(new SelectorBarItem { Text = Fw(k) });
        bar.SelectedItem = bar.Items[annual ? 1 : 0];
        bar.SelectionChanged += async (_, _) => await changed(bar.SelectedItem == bar.Items[1]);
        return bar;
    }

    private void BuildOverview(StackPanel stack, JsonObject ov, Func<string, double, JsonObject> baseFor, Func<JsonObject, Task<JsonObject?>> view)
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
            UIElement body = (string?)c["empty"] is string none ? new TextBlock { Text = none, Foreground = Secondary } : OverviewChart(i, c, baseFor, view);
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
        int basis = 0, shift = 0;
        int? hover = null;
        JsonObject? v = null;
        var titleRow = new Grid { ColumnSpacing = 8 };
        foreach (var w in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto, GridLength.Auto })
            titleRow.ColumnDefinitions.Add(new ColumnDefinition { Width = w });
        void Put(FrameworkElement e, int col) { Grid.SetColumn(e, col); e.VerticalAlignment = VerticalAlignment.Center; titleRow.Children.Add(e); }
        var title = CardTitle("");
        Put(title, 0);
        var basisBar = new SelectorBar();
        Put(basisBar, 1);
        var earlier = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, Padding = new Thickness(8, 6, 8, 6) };
        var later = new Button { Content = new FontIcon { Glyph = "", FontSize = 12 }, Padding = new Thickness(8, 6, 8, 6) };
        ToolTipService.SetToolTip(earlier, Fw("earlier"));
        ToolTipService.SetToolTip(later, Fw("later"));
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(earlier, Fw("earlier"));
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(later, Fw("later"));
        Put(earlier, 3);
        Put(later, 4);
        var legend = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 14 };
        var canvas = new OpsChart(0);
        var table = new Grid { RowSpacing = 4 };
        var note = new TextBlock { FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap };
        bool basisSync = false;

        async Task Refresh()
        {
            var w = canvas.ActualWidth > 0 ? canvas.ActualWidth : 820;
            var o = baseFor(which, w);
            o["annual"] = annual; o["basis"] = basis; o["shift"] = shift;
            if (hover is int h) o["hover"] = h;
            v = await view(o);
            if (v == null || v["error"] != null) return;
            canvas.Height = (double)v["height"]!;
            canvas.Show((string?)v["ops"] ?? "[]");
            title.Text = (string)v["title"]!;
            earlier.IsEnabled = v["earlier"] != null;
            later.IsEnabled = v["later"] != null;
            FillLegend(legend, v["legend"]!.AsArray(), false);
            note.Text = (string?)v["note"] ?? "";
            note.Visibility = v["note"] == null ? Visibility.Collapsed : Visibility.Visible;
            // Annual EPS is GAAP only: the choice stands for when it is quarterly again.
            var drawn = (int)v["basis"]!;
            var bases = v["bases"]!.AsArray();
            basisSync = true;
            if (basisBar.Items.Count != bases.Count)
            {
                basisBar.Items.Clear();
                if (bases.Count > 1) foreach (var b in bases) basisBar.Items.Add(new SelectorBarItem { Text = (string)b! });
            }
            if (bases.Count > 1) basisBar.SelectedItem = basisBar.Items[drawn];
            basisSync = false;
            FillRows(table, v);
        }

        // Each arrow goes where the core says ("earlier", "later").
        earlier.Click += async (_, _) => { if ((int?)v?["earlier"] is int to) { shift = to; await Refresh(); } };
        later.Click += async (_, _) => { if ((int?)v?["later"] is int to) { shift = to; await Refresh(); } };
        basisBar.SelectionChanged += async (_, _) =>
        {
            if (basisSync || basisBar.SelectedItem == null) return;
            basis = basisBar.Items.IndexOf(basisBar.SelectedItem); shift = 0; await Refresh();
        };
        HoverTips(canvas, () => v?["groups"] as JsonArray, () => (double?)v?["axisWidth"] ?? 0, i => { hover = i; return Refresh(); });
        canvas.SizeChanged += async (_, _) => await Refresh();
        Put(PeriodBar(annual, a => { annual = a; shift = 0; return Refresh(); }), 5);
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
        var metric = new SelectorBar();
        var epsItem = new SelectorBarItem { Text = Fw("eps") };
        var revItem = new SelectorBarItem { Text = Fw("revenue") };
        metric.Items.Add(epsItem);
        metric.Items.Add(revItem);
        metric.SelectedItem = epsItem;
        Put(metric, 1);
        var legend = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 14 };
        var canvas = new OpsChart(0);
        var table = new Grid { RowSpacing = 4 };
        var note = new TextBlock { FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap };
        var empty = new TextBlock { Foreground = Secondary, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 48, 0, 48), Visibility = Visibility.Collapsed };

        async Task Refresh()
        {
            var o = baseFor("estimates", canvas.ActualWidth > 0 ? canvas.ActualWidth : 820);
            o["metric"] = revenue ? "revenue" : "eps"; o["annual"] = annual;
            if (hover is int h) o["hover"] = h;
            v = await view(o);
            if (v == null || v["error"] != null) return;
            var isEmpty = v["empty"] != null;
            empty.Visibility = isEmpty ? Visibility.Visible : Visibility.Collapsed;
            empty.Text = (string?)v["empty"] ?? "";
            FillLegend(legend, v["legend"]!.AsArray(), true);
            foreach (var e in new FrameworkElement[] { legend, canvas, table, note }) e.Visibility = isEmpty ? Visibility.Collapsed : Visibility.Visible;
            canvas.Height = (double)v["height"]!;
            canvas.Show((string?)v["ops"] ?? "[]");
            note.Text = (string?)v["footnote"] ?? "";
            FillRows(table, v);
        }

        metric.SelectionChanged += async (_, _) => { revenue = metric.SelectedItem == revItem; await Refresh(); };
        HoverTips(canvas, () => v?["points"] as JsonArray, () => (double?)v?["axisWidth"] ?? 0, i => { hover = i; return Refresh(); });
        canvas.SizeChanged += async (_, _) => await Refresh();
        Put(PeriodBar(annual, a => { annual = a; return Refresh(); }), 3);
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
            Cell(new TextBlock { Text = Fw("exDate"), Foreground = Secondary }, 0, 0);
            Cell(new TextBlock { Text = Fw("amount"), Foreground = Secondary }, 0, 1);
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
                        Background = new SolidColorBrush(((SolidColorBrush)Of("mark")).Color) { Opacity = 0.15 },
                        Child = new TextBlock { Text = Fw("special"), FontSize = 11, FontWeight = FontWeights.SemiBold, Foreground = Of("mark") },
                    }, r + 1, 2);
            }
            stack.Children.Add(Card(CardTitle(Fw("recent")), recent));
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
        var title = CardTitle("");
        title.VerticalAlignment = VerticalAlignment.Center;
        titleRow.Children.Add(title);
        var body = new StackPanel { Spacing = 8 };

        async Task Refresh()
        {
            var o = baseFor("statements", 820);
            o["annual"] = annual;
            var v = await view(o);
            body.Children.Clear();
            if (v == null || v["error"] != null) return;
            title.Text = (string)v["title"]!;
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
                    var tb = new TextBlock { FontSize = 13, HorizontalAlignment = HorizontalAlignment.Right };
                    Tone(tb, cells[c]!);
                    Put(tb, r + 2, c + 1);
                }
            }
            body.Children.Add(g);
            body.Children.Add(new TextBlock { Text = (string?)v["footnote"] ?? "", FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
        }

        var period = PeriodBar(annual, a => { annual = a; return Refresh(); });
        Grid.SetColumn(period, 1);
        titleRow.Children.Add(period);
        _ = Refresh();
        return Card(titleRow, body);
    }
}
