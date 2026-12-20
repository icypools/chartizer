using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Symbol search in the header's box (Store.searchSymbols): built-in instruments and the watchlists at
/// once, then Yahoo's search of every instrument type. A hit opens the chart; its buttons add it to the watchlist
/// or compare it.</summary>
public sealed partial class MainWindow
{
    private int searchToken;

    public sealed class Hit
    {
        public string Symbol { get; init; } = "";
        public string Display { get; init; } = "";
        public string Name { get; init; } = "";
        public string Where { get; init; } = "";
        public override string ToString() => Display;
    }

    private string WatchlistSymbolsJson()
    {
        var all = JsonNode.Parse(watchlistJson)?["watchlists"]?.AsArray() ?? new JsonArray();
        return JsonSerializer.Serialize(all.SelectMany(w => w?["symbols"]?.AsArray() ?? new JsonArray()).Select(s => (string?)s ?? "").Distinct());
    }

    private static List<Hit> Hits(string json) =>
        (JsonNode.Parse(json)?.AsArray() ?? new JsonArray()).Select(h => new Hit
        {
            Symbol = (string?)h!["symbol"] ?? "", Display = (string?)h["display"] ?? "", Name = (string?)h["name"] ?? "",
            Where = string.Join(" · ", new[] { (string?)h["exchange"], (string?)h["kind"] }.Where(x => !string.IsNullOrEmpty(x))),
        }).ToList();

    /// <summary>A result row (built in code: the list shows the elements themselves, each tagged with its hit).</summary>
    private Grid HitRow(Hit h)
    {
        var g = new Grid { ColumnSpacing = 10, Padding = new Thickness(0, 4, 0, 4), MinWidth = 480, Tag = h };
        foreach (var w in new[] { 90.0, -1, 0, 0, 0 })
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = w > 0 ? new GridLength(w) : w < 0 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
        void Put(FrameworkElement e, int col) { Grid.SetColumn(e, col); g.Children.Add(e); }
        Put(new TextBlock { Text = h.Display, FontWeight = FontWeights.SemiBold }, 0);
        Put(new TextBlock { Text = h.Name, TextTrimming = TextTrimming.CharacterEllipsis }, 1);
        // "🇯🇵 Tokyo · stock": the flag as its image (Windows draws flag emoji as letters), then the text.
        var where = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 5, VerticalAlignment = VerticalAlignment.Center };
        var whereText = h.Where;
        if (FlagCode(whereText) is { } cc)
        {
            where.Children.Add(Flag(cc, 13));
            whereText = string.Concat(whereText.EnumerateRunes().Skip(2).Select(r => r.ToString())).TrimStart();
        }
        where.Children.Add(new TextBlock { Text = whereText, Opacity = 0.65, FontSize = 12, VerticalAlignment = VerticalAlignment.Center });
        Put(where, 2);
        Button Small(string glyph, string tip, Action click)
        {
            var b = new Button { Content = new FontIcon { Glyph = glyph, FontSize = 12 }, Padding = new Thickness(6, 3, 6, 3), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0) };
            ToolTipService.SetToolTip(b, tip);
            b.Click += (_, _) => click();
            return b;
        }
        var inList = JsonNode.Parse(watchlistJson)?["watchlists"]?.AsArray().FirstOrDefault(w => (string?)w?["id"] == CurrentListId)?["symbols"]?.AsArray()
            .Any(x => (string?)x == h.Symbol.ToUpperInvariant()) == true;
        Button? add = null;
        add = Small(inList ? "\uE73E" : "\uE710", inList ? "In the watchlist" : "Add to the watchlist", () =>
        {
            Edit(Op("add", ("symbol", h.Symbol)));
            add!.Content = new FontIcon { Glyph = "\uE73E", FontSize = 12 };
            add.IsEnabled = false;
        });
        add.IsEnabled = !inList;
        Put(add, 3);
        Put(Small("\uE8A9", "Compare with the chart", () => { AddCompare(h.Symbol); searchToken++; SymbolBox.Text = ""; SymbolBox.ItemsSource = null; }), 4);
        return g;
    }

    private void BuildSearch()
    {
        SymbolBox.PlaceholderText = "Symbol, name or formula";
        SymbolBox.UpdateTextOnSelect = false;
        // The results list is as wide as the box by default: let it be wide enough for names and exchanges.
        SymbolBox.Loaded += (_, _) =>
        {
            // Tickers read best in capitals: what is typed shows in uppercase at once.
            if (FindTextBox(SymbolBox) is { } field) field.CharacterCasing = CharacterCasing.Upper;
            if (FindPopup(SymbolBox) is { Child: FrameworkElement c })
            {
                c.MinWidth = 560;
                if (c is Border { Child: FrameworkElement list }) list.MinWidth = 560;
            }
        };
        SymbolBox.TextChanged += async (box, args) =>
        {
            if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
            var q = box.Text.Trim();
            var token = ++searchToken;
            if (q.Length == 0) { box.ItemsSource = null; return; }
            var wl = WatchlistSymbolsJson();
            box.ItemsSource = Hits(Native.Search(q, wl, false)).Select(HitRow).ToList();
            var online = await Ci.Run(() => Native.Search(q, wl, true));
            if (token == searchToken) box.ItemsSource = Hits(online).Select(HitRow).ToList();
        };
        // Debug hook: CHARTIZER_SEARCH=text shows the results for it (CI screenshots).
        if (Environment.GetEnvironmentVariable("CHARTIZER_SEARCH") is { Length: > 0 } q)
        {
            SymbolBox.Loaded += async (_, _) =>
            {
                await Ci.Delay(1500);
                SymbolBox.Text = q;
                SymbolBox.Focus(FocusState.Programmatic);
                var wl = WatchlistSymbolsJson();
                var online = await Ci.Run(() => Native.Search(q, wl, true));
                SymbolBox.ItemsSource = Hits(online).Select(HitRow).ToList();
                SymbolBox.IsSuggestionListOpen = true;
            };
        }
    }


    private static TextBox? FindTextBox(DependencyObject d)
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(d); i++)
        {
            var c = VisualTreeHelper.GetChild(d, i);
            if (c is TextBox t) return t;
            if (FindTextBox(c) is { } found) return found;
        }
        return null;
    }

    private static Microsoft.UI.Xaml.Controls.Primitives.Popup? FindPopup(DependencyObject d)
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(d); i++)
        {
            var c = VisualTreeHelper.GetChild(d, i);
            if (c is Microsoft.UI.Xaml.Controls.Primitives.Popup p) return p;
            if (FindPopup(c) is { } found) return found;
        }
        return null;
    }
}
