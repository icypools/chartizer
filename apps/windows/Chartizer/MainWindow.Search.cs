using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Symbol search in the header's box (Store.searchSymbols): built-in instruments and the watchlists at
/// once, then Yahoo's search of every instrument type. A hit opens the chart; its buttons add it to the watchlist
/// or compare it. The other fields for a symbol (compare, add to the watchlist, a holding) suggest the same matches.</summary>
public sealed partial class MainWindow
{
    public sealed class Hit
    {
        public string Symbol { get; init; } = "";
        public string Display { get; init; } = "";
        public string Name { get; init; } = "";
        /// <summary>"Tokyo · stock", and the exchange's country ("JP") whose flag goes before it, if any.</summary>
        public string Place { get; init; } = "";
        public string? Flag { get; init; }
        /// <summary>"In your watchlists: Tech", empty when in none.</summary>
        public string Lists { get; init; } = "";
        /// <summary>The delayed mark (DelayMark), null when the prices are live.</summary>
        public JsonNode? Delay { get; init; }
        public override string ToString() => Display;
    }

    /// <summary>What a search shows (list_ui.rs `search_view`); with "online" in <paramref name="q"/> it blocks on the network.</summary>
    private Task<JsonNode?> SearchView(JsonObject q)
    {
        (q["fn"], q["file"], q["platform"]) = ("searchView", watchlistJson, "windows");
        return (bool?)q["online"] == true ? Ci.Run(() => Call(q)) : Task.FromResult(Call(q));
    }

    private static List<Hit> HitsOf(JsonNode? view) =>
        Arr(view?["hits"]).Select(h => new Hit
        {
            Symbol = (string?)h!["symbol"] ?? "", Display = (string?)h["display"] ?? "", Name = (string?)h["name"] ?? "",
            Place = (string?)h["place"] ?? "", Flag = (string?)h["flag"], Lists = (string?)h["lists"] ?? "", Delay = h["delay"],
        }).ToList();

    /// <summary>The matches of a symbol field as its text changes: the core's own at once, the online ones after its pause.
    /// <paramref name="panel"/>: a panel's switcher or a form's field, not the header's search. <paramref name="show"/> draws an answer.</summary>
    private sealed class Matches(MainWindow window, bool panel, Action<JsonNode?> show)
    {
        public List<Hit> Hits { get; private set; } = new();
        /// <summary>The symbol the arrow keys moved to for the text typed; it stays picked when the online matches come.</summary>
        public string? Moved { get; set; }
        public int Picked => Math.Max(0, Hits.FindIndex(h => h.Symbol == Moved));
        private string shownFor = "";
        private int asked;

        public void Stop() => asked++;

        public async Task Look(string q)
        {
            var t = ++asked;
            Moved = null;
            async Task<JsonNode?> Ask(bool online)
            {
                var view = await window.SearchView(new JsonObject { ["q"] = q, ["panel"] = panel, ["online"] = online });
                if (t != asked) return null;
                (Hits, shownFor) = (HitsOf(view), q);
                show(view);
                return view;
            }
            var local = await Ask(false);
            if (q.Length == 0) return;
            await Ci.Delay((int?)local?["pauseMs"] ?? 0);
            if (t == asked) await Ask(true);
        }

        /// <summary>The symbol Enter opens for <paramref name="q"/>; the picked row counts when it is a match of that very text.</summary>
        public string? Choice(string q) =>
            (string?)window.ListCall("searchChoice", new JsonObject { ["q"] = q, ["picked"] = shownFor == q.Trim() ? Hits.ElementAtOrDefault(Picked)?.Symbol : null })?["symbol"];
    }

    /// <summary>The mark of delayed prices ("D", "EOD") beside a symbol; null when they are live.</summary>
    private TextBlock? DelayMark(JsonNode? d)
    {
        if ((string?)d?["badge"] is not { Length: > 0 } badge) return null;
        var mark = new TextBlock
        {
            Text = badge, FontSize = 8, FontWeight = FontWeights.Bold, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(-4, 2, 0, 0),
            Foreground = (string?)d["color"] is { } late ? HexBrush(late) : Secondary,
        };
        ToolTipService.SetToolTip(mark, (string?)d["tooltip"]);
        return mark;
    }

    /// <summary>A result row (built in code: the list shows the elements themselves, each tagged with its hit).</summary>
    private Grid HitRow(Hit h)
    {
        var g = new Grid { ColumnSpacing = 10, Padding = new Thickness(0, 4, 0, 4), MinWidth = 480, Tag = h };
        foreach (var w in new[] { 130.0, -1, 0, 0, 0 })
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = w > 0 ? new GridLength(w) : w < 0 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
        void Put(FrameworkElement e, int col) { Grid.SetColumn(e, col); g.Children.Add(e); }
        var name = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        name.Children.Add(Logo(h.Symbol, 18));
        name.Children.Add(new TextBlock { Text = h.Display, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center });
        if (DelayMark(h.Delay) is { } late) name.Children.Add(late);
        if (h.Lists.Length > 0)
        {
            var listed = new FontIcon { Glyph = "\uE8FD", FontSize = 10, Foreground = Secondary };
            ToolTipService.SetToolTip(listed, h.Lists);
            name.Children.Add(listed);
        }
        Put(name, 0);
        Put(new TextBlock { Text = h.Name, TextTrimming = TextTrimming.CharacterEllipsis }, 1);
        // The flag as its image (Windows draws flag emoji as letters), then the text.
        var where = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 5, VerticalAlignment = VerticalAlignment.Center };
        if (h.Flag is { } cc) where.Children.Add(Flag(cc, 13));
        where.Children.Add(new TextBlock { Text = h.Place, Opacity = 0.65, FontSize = 12, VerticalAlignment = VerticalAlignment.Center });
        Put(where, 2);
        Button Small(string glyph, string tip)
        {
            var b = new Button { Content = new FontIcon { Glyph = glyph, FontSize = 12 }, Padding = new Thickness(6, 3, 6, 3), Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0) };
            ToolTipService.SetToolTip(b, tip);
            Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(b, tip);
            return b;
        }
        // The +: a section of the shown list or its end, or another list (list_ui.rs `add_menu`); a check once it is in.
        var menu = ListCall("listMenu", new JsonObject { ["menu"] = "add", ["symbol"] = h.Symbol });
        var inList = (bool?)menu?["inList"] == true;
        var add = Small(inList ? "\uE73E" : "\uE710", (string?)menu?["tip"] ?? "");
        add.IsEnabled = !inList;
        if (!inList) add.Flyout = CoreMenu(menu?["items"], id => AddFound(id, h.Symbol));
        Put(add, 3);
        var compare = Small("\uE8A9", W("compareWithChart"));
        compare.Click += (_, _) => { Notice(AddCompare(h.Symbol)); LeaveSearch(); };
        Put(compare, 4);
        return g;
    }

    /// <summary>Adds a result to a watchlist (an item of the + menu); the search closes once it is in.</summary>
    private async void AddFound(string item, string symbol)
    {
        if ((bool?)(await RunWatchItem(item, new JsonObject { ["symbol"] = symbol }))?["done"] == true) LeaveSearch();
    }

    /// <summary>A match as a line: the logo, the symbol and the name.</summary>
    private StackPanel SymbolRow(Hit h)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Tag = h };
        var logo = Logo(h.Symbol, 20);
        logo.VerticalAlignment = VerticalAlignment.Center;
        row.Children.Add(logo);
        row.Children.Add(new TextBlock { Text = h.Display, FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center });
        if (DelayMark(h.Delay) is { } late) row.Children.Add(late);
        row.Children.Add(new TextBlock { Text = h.Name, Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = 220, VerticalAlignment = VerticalAlignment.Center });
        return row;
    }

    /// <summary>The search box's next change of text is one of <see cref="SearchFor"/>.</summary>
    private bool typedSearch;

    /// <summary>The symbol search with a text put in for the person (a letter typed over the window, AI control), searched
    /// as if typed there.</summary>
    private void SearchFor(string text)
    {
        typedSearch = text != SymbolBox.Text;
        SymbolBox.Text = text;
        // Programmatic focus: keyboard focus selects the box's text, and the next letter would replace the first.
        SymbolBox.Focus(FocusState.Programmatic);
    }

    /// <summary>Makes a box a field for a symbol or formula: the matches under it as the person types, those known here at
    /// once and the online ones after a pause, then what the core says of them (searching, none, how a formula charts).
    /// <paramref name="pick"/> gets the match clicked or Enter's symbol; <paramref name="keys"/> the shortcuts for the match picked
    /// (or the first), true when it took one.</summary>
    private void Suggest(AutoSuggestBox box, Func<Hit, FrameworkElement> row, double width, Action<string> pick, Func<string, string, bool>? keys = null)
    {
        bool placing = false, put = false;
        box.UpdateTextOnSelect = false;
        ListView? List() => FindChild<Microsoft.UI.Xaml.Controls.Primitives.Popup>(box)?.Child is { } c ? FindChild<ListView>(c) : null;
        box.Loaded += (_, _) =>
        {
            // Tickers read best in capitals: what is typed shows in uppercase at once.
            if (FindChild<TextBox>(box) is { } field) field.CharacterCasing = CharacterCasing.Upper;
            // The list is as wide as the box by default: wide enough for the names.
            if (FindChild<Microsoft.UI.Xaml.Controls.Primitives.Popup>(box) is { Child: FrameworkElement c })
            {
                c.MinWidth = width;
                if (c is Border { Child: FrameworkElement list }) list.MinWidth = width;
            }
        };
        Matches matches = null!;
        matches = new(this, box != SymbolBox, view =>
        {
            var items = matches.Hits.Select(row).ToList();
            if (Text(view, "note") is { Length: > 0 } note)
                items.Add(new TextBlock { Text = note, FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
            box.ItemsSource = items;
            // (The box opens its list by itself only for its own keys.)
            if (put && items.Count > 0) box.IsSuggestionListOpen = true;
            // The row the arrow keys moved to stays picked when the online matches come.
            if (matches.Moved == null || matches.Hits.Count == 0 || List() is not { } list) return;
            placing = true;
            list.SelectedIndex = matches.Picked;
            placing = false;
        });
        box.SuggestionChosen += (_, e) => { if (!placing) matches.Moved = ((e.SelectedItem as FrameworkElement)?.Tag as Hit)?.Symbol; };
        box.TextChanged += (sender, e) =>
        {
            matches.Stop();
            put = typedSearch && box == SymbolBox;
            if (put) typedSearch = false;
            if (!put && e.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
            if (box.Text.Trim() is { Length: > 0 } q) _ = matches.Look(q);
            else box.ItemsSource = null;
        };
        if (keys != null)
            box.PreviewKeyDown += (_, e) =>
            {
                var combo = Combo(e);
                if (!Has("searchCompare", combo) && !Has("searchAdd", combo)) return;
                if (matches.Choice(box.Text) is { } s && keys(combo, s)) e.Handled = true;
            };
        box.QuerySubmitted += (_, e) =>
        {
            if (e.QueryText.Trim().Length == 0) return;
            // A chosen match, else the core's rule: a formula as typed, the first row, the text's own first match, the text.
            if (e.ChosenSuggestion is FrameworkElement { Tag: Hit h }) pick(h.Symbol);
            else if (matches.Choice(e.QueryText) is { } s) pick(s);
        };
    }

    private void BuildSearch()
    {
        SymbolBox.PlaceholderText = W("searchPrompt");
        Suggest(SymbolBox, HitRow, 560, s => { LeaveSearch(); Load(s, null); }, keys: (combo, s) =>
        {
            if (Has("searchCompare", combo)) { Notice(AddCompare(s)); LeaveSearch(); }
            else if (Has("searchAdd", combo)) AddFound("add", s);
            else return false;
            return true;
        });
        Suggest(AddBox, SymbolRow, 300, AddFromFlyout);
        // The box under the chip doesn't show through it.
        SymbolChip.RegisterPropertyChangedCallback(UIElement.VisibilityProperty, (_, _) => SymbolBox.Opacity = SymbolChip.Visibility == Visibility.Visible ? 0 : 1);
        SymbolBox.Opacity = 0;
        // The search box shows while it has focus; then the symbol chip again (Escape, a choice, a click elsewhere).
        SymbolBox.GotFocus += (_, _) => SymbolChip.Visibility = Visibility.Collapsed;
        SymbolBox.LostFocus += (_, _) => DispatcherQueue.TryEnqueue(() =>
        {
            if (SymbolBox.IsSuggestionListOpen) return;
            if (FocusManager.GetFocusedElement(Root.XamlRoot) is DependencyObject f && IsInside(f, SymbolBox)) return;
            SymbolBox.Text = "";
            SymbolChip.Visibility = Visibility.Visible;
        });
        // Before the suggestion list takes it (it would only close the list), as on the Mac: one Escape leaves the search.
        SymbolBox.PreviewKeyDown += (_, e) =>
        {
            if (e.Key != Windows.System.VirtualKey.Escape) return;
            e.Handled = true;
            LeaveSearch();
        };
        // Debug hook: CHARTIZER_SEARCH=text shows the results for it (CI screenshots).
        if (Environment.GetEnvironmentVariable("CHARTIZER_SEARCH") is { Length: > 0 } q)
        {
            SymbolBox.Loaded += async (_, _) =>
            {
                await Ci.Delay(1500);
                SearchFor(q);
            };
        }
    }

    /// <summary>The symbol chip: the chart's logo, its symbol and the delayed mark ("D", "EOD"), as the Mac's symbol
    /// button; the search box under it takes over while it has focus.</summary>
    private void ShowSymbolChip()
    {
        var sym = Native.Symbol(chart);
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        row.Children.Add(Logo(sym, 16));
        row.Children.Add(new TextBlock { Text = Native.Display(sym), FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = 140, VerticalAlignment = VerticalAlignment.Center });
        var d = Call(new { fn = "symbolNames", symbols = new[] { sym }, futuresNames = futuresNamesPref })?[sym]?["delay"];
        if (DelayMark(d) is { } mark) row.Children.Add(mark);
        SymbolChip.Content = row;
        ShowContractButton(sym);
        // As wide as the symbol needs (never narrower than the search box).
        SymbolChip.Measure(new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity));
        SymbolBox.Width = Math.Max(128, SymbolChip.DesiredSize.Width);
        // XamlRoot is null until the window is up: a load that fails at once (offline) gets here before that.
        if (Root.XamlRoot is not { } xr || FocusManager.GetFocusedElement(xr) is not DependencyObject f || !IsInside(f, SymbolBox))
            SymbolChip.Visibility = Visibility.Visible;
    }

    private static bool IsInside(DependencyObject e, DependencyObject parent)
    {
        for (var x = e; x != null; x = VisualTreeHelper.GetParent(x)) if (x == parent) return true;
        return false;
    }

    /// <summary>Back from the search box to the symbol chip (the chip takes the focus).</summary>
    private void LeaveSearch()
    {
        SymbolBox.Text = "";
        SymbolBox.ItemsSource = null;
        SymbolChip.Visibility = Visibility.Visible;
        SymbolChip.Focus(FocusState.Programmatic);
    }

    private void SymbolChip_Click(object sender, RoutedEventArgs e)
    {
        SymbolBox.Text = "";
        SymbolBox.Focus(FocusState.Programmatic);
    }
}
