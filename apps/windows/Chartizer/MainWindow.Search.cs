using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Symbol search in the header's box: a hit opens the chart, its buttons add it to a watchlist or compare it. The
/// other fields for a symbol (compare, add to the watchlist, a holding) suggest the same matches.</summary>
public sealed partial class MainWindow
{
    /// <summary>The matches of a symbol field as its text changes (pages.rs `searchView`), with a desk of their own in the core,
    /// which knows the row the arrow keys are on: those it has at once, the online ones when they come.
    /// <paramref name="field"/>: "panel" (a panel's switcher), "form" (a form's field), null (the header's search).
    /// <paramref name="show"/> draws an answer.</summary>
    private sealed class Matches
    {
        private static int fields;
        private readonly string desk = "field " + ++fields;
        private readonly string? field;
        private readonly Action<JsonNode> show;
        /// <summary>The text looked for (null: nothing is).</summary>
        private string? text;

        public Matches(FrameworkElement on, string? field, Action<JsonNode> show)
        {
            (this.field, this.show) = (field, show);
            Follow(on, "search/" + desk, Show);
        }

        public void Stop() => text = null;

        public void Look(string q)
        {
            text = q;
            Show();
        }

        private void Show()
        {
            if (text != null) show(View());
        }

        /// <summary>The matches now: after a <paramref name="step"/> of the arrow keys, or with the <paramref name="row"/> they went to.</summary>
        public JsonNode View(int? step = null, int? row = null) => Call(new { fn = "searchView", desk, q = text, field, step, row })!;

        /// <summary>The symbol Enter opens for <paramref name="q"/>.</summary>
        public string? Choice(string q) => (string?)Call(new { fn = "searchChoice", desk, q })?["symbol"];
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

    /// <summary>A result row (built in code: the list shows the elements themselves, each tagged with its symbol).</summary>
    private Grid HitRow(JsonNode h)
    {
        var symbol = Text(h, "symbol");
        var g = new Grid { ColumnSpacing = 10, Padding = new Thickness(0, 4, 0, 4), MinWidth = 480, Tag = symbol };
        foreach (var w in new[] { 130.0, -1, 0, 0, 0 })
            g.ColumnDefinitions.Add(new ColumnDefinition { Width = w > 0 ? new GridLength(w) : w < 0 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto });
        void Put(FrameworkElement e, int col) { Grid.SetColumn(e, col); g.Children.Add(e); }
        var name = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        name.Children.Add(Logo(symbol, 18));
        name.Children.Add(new TextBlock { Text = Text(h, "display"), FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center });
        if (DelayMark(h["delay"]) is { } late) name.Children.Add(late);
        if (Text(h, "lists") is { Length: > 0 } lists)
        {
            var listed = new FontIcon { Glyph = "\uE8FD", FontSize = 10, Foreground = Secondary };
            ToolTipService.SetToolTip(listed, lists);
            name.Children.Add(listed);
        }
        Put(name, 0);
        Put(new TextBlock { Text = Text(h, "name"), TextTrimming = TextTrimming.CharacterEllipsis }, 1);
        // The flag as its image (Windows draws flag emoji as letters), then the text.
        var where = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 5, VerticalAlignment = VerticalAlignment.Center };
        if ((string?)h["flag"] is { } cc) where.Children.Add(Flag(cc, 13));
        where.Children.Add(new TextBlock { Text = Text(h, "place"), Opacity = 0.65, FontSize = 12, VerticalAlignment = VerticalAlignment.Center });
        Put(where, 2);
        // The +: a section of the shown list or its end, or another list (list_ui.rs `add_menu`); a check once it is in.
        var inList = On(h, "inList");
        var add = IconButton(inList ? "\uE73E" : "\uE710", Text(h, "addTip"));
        add.IsEnabled = !inList;
        add.Click += (_, _) => WatchMenu("add", new { symbol }).ShowAt(add);
        Put(add, 3);
        var compare = IconButton("\uE8A9", W("compareWithChart"));
        compare.Click += (_, _) => _ = RunWatchItem("compare", new { symbol });
        Put(compare, 4);
        return g;
    }

    /// <summary>A match as a line: the logo, the symbol and the name.</summary>
    private StackPanel SymbolRow(JsonNode h)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Tag = Text(h, "symbol") };
        var logo = Logo(Text(h, "symbol"), 20);
        logo.VerticalAlignment = VerticalAlignment.Center;
        row.Children.Add(logo);
        row.Children.Add(new TextBlock { Text = Text(h, "display"), FontWeight = FontWeights.SemiBold, VerticalAlignment = VerticalAlignment.Center });
        if (DelayMark(h["delay"]) is { } late) row.Children.Add(late);
        row.Children.Add(new TextBlock { Text = Text(h, "name"), Foreground = Secondary, TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = 220, VerticalAlignment = VerticalAlignment.Center });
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

    /// <summary>Makes a box a field for a symbol or formula: the matches under it as the person types, then what the core says
    /// of them (searching, none, how a formula charts). <paramref name="pick"/> gets the match clicked or Enter's symbol;
    /// <paramref name="keys"/> the shortcuts for the symbol Enter would open, true when it took one.</summary>
    private void Suggest(AutoSuggestBox box, Func<JsonNode, FrameworkElement> row, double width, Action<string> pick, Func<string, string, bool>? keys = null)
    {
        // moved: the arrow keys went to a row for the text typed; it stays picked when the online matches come.
        bool placing = false, put = false, moved = false;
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
        var matches = new Matches(box, box == SymbolBox ? null : "form", view =>
        {
            var items = Arr(view["hits"]).Select(h => row(h!)).ToList();
            if (Text(view, "note") is { Length: > 0 } note)
                items.Add(new TextBlock { Text = note, FontSize = 12, Foreground = Secondary, TextWrapping = TextWrapping.Wrap });
            box.ItemsSource = items;
            // (The box opens its list by itself only for its own keys.)
            if (put && items.Count > 0) box.IsSuggestionListOpen = true;
            if (!moved || (int?)view["pick"] is not { } at || List() is not { } list) return;
            placing = true;
            list.SelectedIndex = at;
            placing = false;
        });
        box.SuggestionChosen += (_, e) =>
        {
            if (placing || e.SelectedItem is not FrameworkElement { Tag: string } r || box.ItemsSource is not List<FrameworkElement> items) return;
            moved = true;
            matches.View(row: items.IndexOf(r));
        };
        box.TextChanged += (sender, e) =>
        {
            matches.Stop();
            moved = false;
            put = typedSearch && box == SymbolBox;
            if (put) typedSearch = false;
            if (!put && e.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
            if (box.Text.Trim().Length > 0) matches.Look(box.Text);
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
            // The match clicked or moved to, else the core's rule: a formula as typed, the first row, the text.
            if (e.ChosenSuggestion is FrameworkElement { Tag: string to }) pick(to);
            else if (matches.Choice(e.QueryText) is { } s) pick(s);
        };
    }

    private void BuildSearch()
    {
        SymbolBox.PlaceholderText = W("searchPrompt");
        // (The search is over once the core did what was asked: RunWatchItem.)
        Suggest(SymbolBox, HitRow, 560, symbol => _ = RunWatchItem("open", new { symbol }), keys: (combo, symbol) =>
        {
            _ = RunWatchItem(Has("searchCompare", combo) ? "compare" : "add", new { symbol });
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
        if (this == first && Debug("SEARCH") is { } q)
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
    private string shownChip = "";

    private void ShowSymbolChip(JsonNode? head)
    {
        var named = Text(head, "display");
        var delay = head?["delay"];
        var now = symbol + "\n" + named + "\n" + delay?.ToJsonString();
        if (now == shownChip) return;
        shownChip = now;
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        row.Children.Add(Logo(symbol, 16));
        row.Children.Add(new TextBlock { Text = named, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis, MaxWidth = 140, VerticalAlignment = VerticalAlignment.Center });
        if (DelayMark(delay) is { } mark) row.Children.Add(mark);
        SymbolChip.Content = row;
        ShowContractButton();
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
        if (SymbolChip.Visibility == Visibility.Visible) return;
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
