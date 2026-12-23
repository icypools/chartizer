using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The Financials dialog: an overview, earnings, estimates, dividends and the income statement. The core has the
/// data, the words, what is picked and the charts (fin_desk.rs, its `finView` and `finCard`); this lays them out.</summary>
public sealed partial class MainWindow
{
    private static readonly Lazy<JsonNode?> moveColors = new(() => Call(new { fn = "moveColors" }));
    /// <summary>A move's green or red, the core's (format.rs `move_colors`).</summary>
    private static Brush MoveBrush(int dir) => dir >= 0 ? upBrush ??= Of("up") : downBrush ??= Of("down");
    private static Brush? upBrush, downBrush;
    private static Brush Of(string k) => HexBrush((string?)moveColors.Value?[k]);

    /// <summary>A text in one of the core's tones ("title", "value", "secondary", "up", "down").</summary>
    private static TextBlock Toned(string? text, string? tone, double size)
    {
        var t = new TextBlock { Text = text ?? "", FontSize = size, FontWeight = tone == "title" ? FontWeights.SemiBold : FontWeights.Normal };
        if (tone is "up" or "down" or "secondary") t.Foreground = tone == "secondary" ? Secondary : Of(tone);
        return t;
    }

    /// <summary>The dialog, on the tab last used.</summary>
    private async Task OpenFinancials(string? forSymbol = null)
    {
        var symbol = forSymbol ?? this.symbol;
        JsonNode View(string? tab = null) => Call(new { fn = "finView", symbol, tab })!;

        var first = View();
        var height = Math.Min(640, Root.ActualHeight - 200);
        var host = new Grid { Width = Math.Min(860, Root.ActualWidth - 120), Height = height };
        ContentDialog? dlgRef = null;
        var titleBar = SwitcherTitle(symbol, Text(first, "windowTitle"), out var titleText, s => SwitchPanel(dlgRef!, s, x => OpenFinancials(x)));
        var dlg = new ContentDialog { Title = titleBar, Content = host, CloseButtonText = W("close"), XamlRoot = Root.XamlRoot };
        dlgRef = dlg;
        dlg.Resources["ContentDialogMaxWidth"] = 940.0;
        dlg.Resources["ContentDialogMaxHeight"] = 820.0;

        // What there is while nothing is in, or nothing could be had; the tabs and the page of the one picked.
        var loading = new ProgressRing { IsActive = true, Width = 40, Height = 40 };
        var failed = new StackPanel { Spacing = 8, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        var tabs = new SelectorBar();
        foreach (var t in Arr(first["tabs"])) tabs.Items.Add(new SelectorBarItem { Text = (string?)t![1], Tag = (string?)t[0] });
        // The copy kept from the last time shows at once, with a small ring while the fresh one loads.
        var refreshing = new ProgressRing { IsActive = true, Width = 18, Height = 18 };
        ToolTipService.SetToolTip(refreshing, W("fin.refreshing"));
        var page = new ScrollViewer();
        Grid.SetRow(page, 1);
        var body = new Grid { RowSpacing = 12, RowDefinitions = { new RowDefinition { Height = GridLength.Auto }, new RowDefinition() }, Children = { Ends(tabs, refreshing), page } };
        foreach (var part in new UIElement[] { loading, failed, body }) host.Children.Add(part);

        // The page as it is drawn, and its cards.
        JsonNode? shown = null;
        var cards = new List<FinCard>();
        void Show(string? tab = null)
        {
            var v = View(tab).AsObject();
            refreshing.Visibility = Shown(On(v, "refreshing"));
            v.Remove("refreshing");
            var (waits, error) = (On(v, "loading"), (string?)v["error"]);
            (loading.IsActive, failed.Visibility, body.Visibility) = (waits, Shown(!waits && error != null), Shown(!waits && error == null));
            if (waits) return;
            host.Height = error != null ? 220 : height;
            if (error != null)
            {
                failed.Children.Clear();
                failed.Children.Add(new TextBlock { Text = Text(v, "heading"), Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"] });
                failed.Children.Add(new TextBlock { Text = error, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
                return;
            }
            var same = JsonNode.DeepEquals(shown, v);
            shown = v;
            titleText.Text = Text(v, "windowTitle");
            tabs.SelectedItem = tabs.Items.FirstOrDefault(t => (string)t.Tag == Text(v, "tab"));
            if (same) foreach (var c in cards) c.Read();
            else page.Content = Page(v);
        }

        StackPanel Page(JsonNode v)
        {
            var stack = new StackPanel { Spacing = 16, Padding = new Thickness(0, 4, 16, 8) };
            if (On(v, "waiting")) stack.Children.Add(new ProgressRing { IsActive = true, Width = 32, Height = 32 });
            if ((string?)v["empty"] is { } none)
                stack.Children.Add(new TextBlock { Text = none, Foreground = Secondary, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 48, 0, 48) });
            var stats = Arr(v["stats"]).Count;
            if (stats > 0) stack.Children.Add(Figures(v["stats"], stats > 5 ? 4 : stats));
            cards.Clear();
            // The overview's two side by side.
            var pair = Text(v, "tab") == "overview" ? new Grid { ColumnSpacing = 16 } : null;
            if (pair != null) stack.Children.Add(pair);
            foreach (var id in Arr(v["cards"]))
            {
                var name = (string?)id;
                var card = new FinCard((ask, w) =>
                {
                    (ask["fn"], ask["symbol"], ask["card"], ask["w"]) = ("finCard", symbol, name, w);
                    return Here(ask)!;
                });
                cards.Add(card);
                if (pair == null) { stack.Children.Add(card.Root); continue; }
                pair.ColumnDefinitions.Add(new ColumnDefinition());
                Grid.SetColumn(card.Root, pair.Children.Count);
                pair.Children.Add(card.Root);
            }
            if (v["next"] is { } next)
            {
                var lines = new StackPanel { Spacing = 8, Children = { Strong(Text(next, "title")) } };
                foreach (var l in Arr(next["lines"])) lines.Children.Add(new TextBlock { Text = (string?)l });
                stack.Children.Add(Card(lines));
            }
            if (v["recent"] is { } recent) stack.Children.Add(Card(new StackPanel { Spacing = 8, Children = { Strong(Text(recent, "title")), Recent(recent) } }));
            if ((string?)v["source"] is { } source) stack.Children.Add(Caption(source));
            return stack;
        }

        tabs.SelectionChanged += (_, _) => { if (tabs.SelectedItem?.Tag is string t && t != Text(shown, "tab")) Show(t); };
        Show();
        Follow(host, "financials", () => Show());
        dlg.Closed += (_, _) => Here(new { fn = "finClose" });
        await dlg.ShowAsync();
    }

    private static void Put(Grid g, FrameworkElement e, int row, int column)
    {
        while (g.RowDefinitions.Count <= row) g.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetRow(e, row);
        Grid.SetColumn(e, column);
        g.Children.Add(e);
    }

    /// <summary>The last dividends, the special ones marked.</summary>
    private static Grid Recent(JsonNode v)
    {
        var g = new Grid { ColumnSpacing = 24, RowSpacing = 4 };
        for (var c = 0; c < 3; c++) g.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var row = 0;
        foreach (var h in Arr(v["columns"])) Put(g, new TextBlock { Text = (string?)h, Foreground = Secondary }, 0, g.Children.Count);
        foreach (var d in Arr(v["rows"]))
        {
            row++;
            Put(g, new TextBlock { Text = (string?)d![0] }, row, 0);
            Put(g, new TextBlock { Text = (string?)d[1], HorizontalAlignment = HorizontalAlignment.Right }, row, 1);
            if ((string?)d[2] is not { } mark) continue;
            Put(g, new Border
            {
                CornerRadius = new CornerRadius(8), Padding = new Thickness(6, 1, 6, 1), VerticalAlignment = VerticalAlignment.Center,
                Background = new SolidColorBrush(((SolidColorBrush)Of("mark")).Color) { Opacity = 0.15 },
                Child = new TextBlock { Text = mark, FontSize = 11, FontWeight = FontWeights.SemiBold, Foreground = Of("mark") },
            }, row, 2);
        }
        return g;
    }

    /// <summary>One card: its title, what can be picked on it, the chart with its legend and rows (or the statement), a note.
    /// `ask` gets the core's answer for what was picked, at the chart's width.</summary>
    private sealed class FinCard
    {
        public readonly Border Root;
        private readonly Func<JsonObject, double, JsonNode> ask;
        private readonly TextBlock title = Strong(null), empty = Caption(), note = Caption();
        private readonly SelectorBar choice = new(), periods = new();
        private readonly Button earlier = IconButton("\uE76B", W("fin.earlier"), size: 12), later = IconButton("\uE76C", W("fin.later"), size: 12);
        private readonly StackPanel legend = new() { Orientation = Orientation.Horizontal, Spacing = 14 };
        private readonly OpsChart chart = new(0);
        private readonly StackPanel lines = new();
        private readonly Border tip;
        private readonly Grid plot, table = new() { RowSpacing = 4 };
        /// <summary>The core's answer as it is drawn.</summary>
        private JsonNode? drawn;

        public FinCard(Func<JsonObject, double, JsonNode> ask)
        {
            this.ask = ask;
            tip = new Border
            {
                Child = lines, Padding = new Thickness(8, 6, 8, 6), Margin = new Thickness(0, 20, 0, 0), CornerRadius = new CornerRadius(6), BorderThickness = new Thickness(1), IsHitTestVisible = false,
                HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Background = Res("SolidBackgroundFillColorBaseBrush"), BorderBrush = Res("CardStrokeColorDefaultBrush"),
            };
            plot = new Grid { Children = { chart, tip } };
            var bar = new Grid { ColumnSpacing = 8 };
            foreach (var e in new FrameworkElement[] { title, choice, new Border(), earlier, later, periods })
            {
                bar.ColumnDefinitions.Add(new ColumnDefinition { Width = e is Border ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
                e.VerticalAlignment = VerticalAlignment.Center;
                Put(bar, e, 0, bar.Children.Count);
            }
            empty.Margin = new Thickness(0, 40, 0, 40);
            Root = Card(new StackPanel { Spacing = 8, Children = { bar, empty, legend, plot, table, note } });
            earlier.Click += (_, _) => Show(Ask(new() { ["step"] = "earlier" }));
            later.Click += (_, _) => Show(Ask(new() { ["step"] = "later" }));
            Picks(choice, "choice", "choice");
            Picks(periods, "periods", "period");
            // The column under the pointer shows its numbers in a bubble.
            chart.PointerMoved += (_, e) => Hover(e.GetCurrentPoint(chart).Position.X);
            chart.PointerExited += (_, _) => Hover(null);
            chart.SizeChanged += (_, e) => { if (e.NewSize.Width != e.PreviousSize.Width) Draw(Ask(new())); };
            Read();
        }

        public void Read() => Show(Ask(new()));

        private JsonNode Ask(JsonObject picked) => ask(picked, chart.ActualWidth > 0 ? chart.ActualWidth : 820);

        private void Picks(SelectorBar bar, string of, string op) => bar.SelectionChanged += (_, _) =>
        {
            var k = bar.SelectedItem is { } it ? bar.Items.IndexOf(it) : -1;
            if (k >= 0 && k != (int?)drawn?[of]?["picked"]) Show(Ask(new() { [op] = k }));
        };

        private void Hover(double? x)
        {
            var v = Ask(new() { ["x"] = x });
            if (!JsonNode.DeepEquals(v["tip"], drawn?["tip"])) Draw(v);
        }

        private void Draw(JsonNode v)
        {
            drawn = v;
            chart.Show((string?)v["ops"] is { Length: > 0 } ops ? ops : "[]");
            lines.Children.Clear();
            foreach (var l in Arr(v["tip"])) lines.Children.Add(Toned((string?)l![0], (string?)l[1], 12));
            tip.Visibility = Shown(lines.Children.Count > 0);
            tip.Margin = new Thickness((double?)v["tipX"] ?? 0, 20, 0, 0);
        }

        private void Show(JsonNode v)
        {
            drawn = v;
            title.Text = Text(v, "title");
            Fill(choice, v["choice"]);
            Fill(periods, v["periods"]);
            var steps = v["steps"];
            earlier.Visibility = later.Visibility = Shown(steps != null);
            (earlier.IsEnabled, later.IsEnabled) = (On(steps, "earlier"), On(steps, "later"));
            foreach (var (t, k) in new[] { (empty, "empty"), (note, "note") })
            {
                t.Text = Text(v, k);
                t.Visibility = Shown(t.Text.Length > 0);
            }
            legend.Children.Clear();
            foreach (var l in Arr(v["legend"])) legend.Children.Add(Mark(l!));
            legend.Visibility = Shown(legend.Children.Count > 0);
            plot.Visibility = Shown(v["ops"] != null && v["empty"] == null);
            chart.Height = (double?)v["height"] ?? 0;
            table.Children.Clear();
            table.ColumnDefinitions.Clear();
            table.RowDefinitions.Clear();
            table.ColumnSpacing = 0;
            if (v["columns"] is JsonArray columns) Statement(v, columns); else Rows(v);
            Draw(v);
        }

        private static void Fill(SelectorBar bar, JsonNode? c)
        {
            bar.Visibility = Shown(c != null);
            if (c == null) return;
            var names = Arr(c["names"]).Select(n => (string?)n).ToList();
            if (!names.SequenceEqual(bar.Items.Select(i => i.Text)))
            {
                bar.Items.Clear();
                foreach (var n in names) bar.Items.Add(new SelectorBarItem { Text = n });
            }
            bar.SelectedItem = bar.Items.ElementAtOrDefault((int?)c["picked"] ?? 0);
        }

        /// <summary>A line of the legend ([title, color, "square" | "line" | "dashed"]).</summary>
        private static StackPanel Mark(JsonNode l)
        {
            var color = HexBrush((string?)l[1]);
            FrameworkElement sign = new Border { Width = 10, Height = 10, CornerRadius = new CornerRadius(2), Background = color };
            if ((string?)l[2] is "line" or "dashed")
            {
                var line = new Microsoft.UI.Xaml.Shapes.Line { X1 = 0, Y1 = 5, X2 = 14, Y2 = 5, Stroke = color, StrokeThickness = 2, Width = 14, Height = 10 };
                if ((string?)l[2] == "dashed") line.StrokeDashArray = new DoubleCollection { 2, 1 };
                sign = line;
            }
            sign.VerticalAlignment = VerticalAlignment.Center;
            return new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, Children = { sign, Caption((string?)l[0]) } };
        }

        /// <summary>The core's rows under a chart, each value under its column; the row's title has the axis's width.</summary>
        private void Rows(JsonNode v)
        {
            var y = 0;
            foreach (var row in Arr(v["rows"]))
            {
                var cells = Arr(row!["cells"]);
                while (table.ColumnDefinitions.Count < cells.Count) table.ColumnDefinitions.Add(new ColumnDefinition());
                if (table.ColumnDefinitions.Count == cells.Count) table.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength((double)v["axisWidth"]!) });
                for (var i = 0; i < cells.Count; i++)
                {
                    var t = Toned(Text(cells[i], "text"), (string?)cells[i]!["tone"], 11);
                    t.HorizontalAlignment = HorizontalAlignment.Center;
                    Put(table, t, y, i);
                }
                Put(table, new TextBlock { Text = Text(row, "title"), FontSize = 11, Foreground = Secondary, Margin = new Thickness(6, 0, 0, 0) }, y++, cells.Count);
            }
        }

        /// <summary>The income statement: margins dimmed under their lines, losses in red.</summary>
        private void Statement(JsonNode v, JsonArray columns)
        {
            table.ColumnSpacing = 8;
            table.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(150) });
            foreach (var c in columns)
            {
                table.ColumnDefinitions.Add(new ColumnDefinition());
                Put(table, new TextBlock { Text = (string?)c, FontSize = 12, FontWeight = FontWeights.SemiBold, Foreground = Secondary, HorizontalAlignment = HorizontalAlignment.Right }, 0, table.ColumnDefinitions.Count - 1);
            }
            var rule = new Border { Height = 1, Background = Res("CardStrokeColorDefaultBrush") };
            Grid.SetColumnSpan(rule, columns.Count + 1);
            Put(table, rule, 1, 0);
            var y = 2;
            foreach (var row in Arr(v["rows"]))
            {
                Put(table, Toned(Text(row, "title"), On(row, "strong") ? "title" : "secondary", 13), y, 0);
                var x = 1;
                foreach (var c in Arr(row!["cells"]))
                {
                    var t = Toned(Text(c, "text"), (string?)c!["tone"], 13);
                    t.HorizontalAlignment = HorizontalAlignment.Right;
                    Put(table, t, y, x++);
                }
                y++;
            }
        }
    }
}
