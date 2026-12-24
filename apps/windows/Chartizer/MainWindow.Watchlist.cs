using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>The watchlist beside the chart: the core's view of the shown list (list_ui.rs `view`), its menus and edits
/// (`listMenu`, `listRun`), and its rows' prices, names and tick flashes as the core tells them.</summary>
public sealed partial class MainWindow
{
    private JsonNode listView = new JsonObject();
    private string shownList = "";
    private bool reorderPending;

    /// <summary>The shown list, in every window, as the core has it now.</summary>
    private void ShowWatchlist()
    {
        listView = Call(new { fn = "listView" })!;
        // The flags apart: a new one colors its row's marker and leaves the list (and where it is scrolled to) alone.
        var flags = Arr(listView["rows"]).Select(r => { var hex = (string?)r!["flag"]; r.AsObject().Remove("flag"); return hex; }).ToList();
        var text = listView.ToJsonString();
        if (text != shownList) BuildList();
        shownList = text;
        for (var i = 0; i < rows.Count; i++) rows[i].FlagBrush = flags[i] is { } hex ? HexBrush(hex) : null;
    }

    private void BuildList()
    {
        rows.Clear();
        foreach (var r in Arr(listView["rows"]))
        {
            var sym = Text(r, "symbol");
            rows.Add((string?)r!["section"] is { } section
                ? new Row { Symbol = sym, Name = section, Section = section, Place = rows.Count, Logo = Chevron(On(r, "collapsed")) }
                : new Row { Symbol = sym, Name = Text(r, "display"), Place = rows.Count, Logo = Logo(sym) });
        }
        // The Portfolios list follows the saved portfolios: its rows have a menu but don't move.
        Watchlist.CanDragItems = Watchlist.CanReorderItems = !On(listView, "readOnly");
        EmptyList.Visibility = rows.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        (EmptyTitle.Text, EmptyText.Text) = (Text(listView, "emptyTitle"), Text(listView, "emptyText"));
        ListButton.Content = Text(listView, "name");
        ShowAddButton();
        BuildListStrip();
        FillRows();
        SelectChartRow();
    }

    /// <summary>The rows' prices, names and marks as the core last told them (of the symbols in <paramref name="only"/>).</summary>
    private void FillRows(HashSet<string>? only = null)
    {
        foreach (var r in rows)
        {
            if (r.IsSection || only?.Contains(r.Symbol) == false || !quotes.TryGetValue(r.Symbol, out var q)) continue;
            r.Price = Text(q, "price");
            r.Change = Text(q, "change");
            r.ChangeBrush = MoveBrush((int?)q["dir"] ?? 0, IsDark);
            r.Ext = Text(q, "ext");
            r.ExtChange = Text(q, "extChange");
            r.ExtBrush = MoveBrush((int?)q["extDir"] ?? 0, IsDark);
            r.Subtitle = Text(q, "name");
            r.Tip = (string?)q["tip"];
            r.Delay = Text(q["delay"], "badge");
            r.DelayTip = Text(q["delay"], "tooltip");
            r.DelayBrush = (string?)q["delay"]?["color"] is { } late ? HexBrush(late) : Secondary;
        }
    }

    private static Brush? lightFlat, darkFlat;

    /// <summary>A move's brush by the core's direction (format.rs quote_text): up green, down red, flat grey.</summary>
    private static Brush MoveBrush(int dir, bool dark)
    {
        if (dir != 0) return MoveBrush(dir);
        return dark ? darkFlat ??= HexBrush((string?)moveColors.Value?["flat"]?["dark"])
                    : lightFlat ??= HexBrush((string?)moveColors.Value?["flat"]?["light"]);
    }

    private void Watchlist_ItemClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is not Row r) return;
        if (r.IsSection) _ = RunWatchItem("toggle", About(r));
        else Does(new { op = "symbol", symbol = r.Symbol });
    }

    // MARK: List menu

    private void ListButton_Click(object sender, RoutedEventArgs e) => ListMenu().ShowAt(ListButton);

    private MenuFlyout ListMenu() => WatchMenu("lists", new { });

    /// <summary>A watchlist menu, the core's (list_ui.rs `menu`): the same items on every platform. <paramref name="about"/>:
    /// the row's symbol, the section or the list it is for. <paramref name="say"/> gets why an item couldn't run.</summary>
    private MenuFlyout WatchMenu(string menu, object about, Action<string>? say = null)
    {
        var q = (JsonObject)Body(about).DeepClone();
        (q["fn"], q["menu"]) = ("listMenu", menu);
        return CoreMenu(Here(q)?["items"], id => _ = RunWatchItem(id, about, say));
    }

    /// <summary>Runs a watchlist menu's item. The core does it (list_ui.rs `run`, effects.rs), after the name it asks for;
    /// what comes back says what is left to show. Null: no name was given. <paramref name="say"/> gets why it couldn't.</summary>
    private async Task<JsonNode?> RunWatchItem(string id, object about, Action<string>? say = null)
    {
        JsonNode Run(string? name)
        {
            var q = (JsonObject)Body(about).DeepClone();
            (q["fn"], q["id"], q["name"]) = ("listRun", id, name);
            return Here(q)!;
        }
        var r = Run(null);
        if (r["ask"] is { } ask)
        {
            if (await AskName(ask) is not { } name) return null;
            r = Run(name);
        }
        if ((string?)r["problem"] is { } problem)
        {
            if (say != null) say(problem); else Notice(new JsonObject { ["text"] = problem });
        }
        if (On(r, "done")) LeaveSearch();
        // It shows on the chart: the panel over it closes.
        if (On(r, "close")) await CloseDialogs();
        if ((string?)r["panel"] == "flagColors") FlagColorsDialog();
        else if ((string?)r["panel"] is { } panel) _ = Open(panel);
        return r;
    }

    // MARK: The tab strip

    private static FontIcon Chevron(bool collapsed) => new()
    {
        Glyph = collapsed ? "\uE76C" : "\uE70D", FontSize = 9, Width = 18, Opacity = 0.6, VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>The lists as tabs (the Mac's strip): the shown one filled; click to open, drag to reorder, right-click to
    /// move, rename or delete.</summary>
    private void BuildListStrip()
    {
        ListStrip.Items.Clear();
        foreach (var l in Arr(listView["lists"]))
        {
            var (id, name) = (Text(l, "id"), Text(l, "name"));
            var on = id == Text(listView, "id");
            var tab = new TextBlock
            {
                Text = name, Tag = id, Padding = new Thickness(10, 2, 10, 3), FontSize = 12,
                FontWeight = on ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal,
            };
            ToolTipService.SetToolTip(tab, W("rowHelp"));
            ListStrip.Items.Add(tab);
            if (!on) continue;
            ListStrip.SelectedItem = tab;
            tab.Loaded += (_, _) => tab.StartBringIntoView(new BringIntoViewOptions { HorizontalAlignmentRatio = 0.5, AnimationDesired = false });
        }
    }

    private void ListStrip_ItemClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is TextBlock { Tag: string id }) _ = RunWatchItem("list:" + id, new { });
    }

    private void ListStrip_ContextRequested(UIElement sender, ContextRequestedEventArgs e)
    {
        var on = (DependencyObject)e.OriginalSource;
        if (ListStrip.Items.FirstOrDefault(t => IsInside(on, ListStrip.ContainerFromItem(t))) is not TextBlock { Tag: string id } tab) return;
        var menu = WatchMenu("tab", new { list = id });
        if (e.TryGetPosition(tab, out var at)) menu.ShowAt(tab, at); else menu.ShowAt(tab);
        e.Handled = true;
    }

    private void ListStrip_DragItemsCompleted(ListViewBase sender, DragItemsCompletedEventArgs e)
    {
        if (e.Items.FirstOrDefault() is not TextBlock { Tag: string id } tab) return;
        _ = RunWatchItem("moveList", new { list = id, to = ListStrip.Items.IndexOf(tab) });
    }

    // MARK: Add flyout

    private JsonArray Places() => Arr(listView["places"]);

    /// <summary>The + above the list is the core's (listView's "add"): a symbol's field drops down from it, the rest runs as a
    /// menu's item.</summary>
    private void ShowAddButton()
    {
        var add = listView["add"];
        AddButton.Flyout = Text(add, "id") == "addSymbol" ? AddFlyout : null;
        ToolTipService.SetToolTip(AddButton, Text(add, "label"));
        AutomationNameOf(AddButton, Text(add, "label"));
    }

    private void AddButton_Click(object sender, RoutedEventArgs e)
    {
        if (AddButton.Flyout == null) _ = RunWatchItem(Text(listView["add"], "id"), new { });
    }

    private void AddFlyout_Opening(object sender, object e)
    {
        AddBox.Description = null;
        AddSection.Items.Clear();
        foreach (var p in Places()) AddSection.Items.Add(Text(p, "label"));
        AddSection.SelectedIndex = 0;
        AddSection.Visibility = Places().Count > 1 ? Visibility.Visible : Visibility.Collapsed;
    }

    private async void AddFromFlyout(string sym)
    {
        var place = Places().ElementAtOrDefault(AddSection.SelectedIndex);
        var r = await RunWatchItem(Text(place, "id"), new { symbol = sym }, why => AddBox.Description = why);
        if (!On(r, "done")) return;
        AddBox.Text = "";
        AddFlyout.Hide();
    }

    // MARK: Row menus

    /// <summary>A right click, a resting finger or the menu key: the row's menu, below the rows the list's own.</summary>
    private void Watchlist_ContextRequested(UIElement sender, ContextRequestedEventArgs e)
    {
        var on = e.OriginalSource as FrameworkElement;
        var menu = ((on as ListViewItem)?.Content ?? on?.DataContext) is Row r ? RowMenu(r) : WatchMenu("area", new { });
        if (e.TryGetPosition(Watchlist, out var at)) menu.ShowAt(Watchlist, at); else menu.ShowAt(on ?? Watchlist);
        e.Handled = true;
    }

    /// <summary>A ticker's or a section header's menu. Rows are dragged to reorder.</summary>
    private MenuFlyout RowMenu(Row r) => WatchMenu(r.IsSection ? "section" : "row", About(r));

    private static object About(Row r) => r.IsSection ? new { section = r.Section } : new { symbol = r.Symbol };

    // MARK: Drag to reorder

    private void Watchlist_DragItemsStarting(object sender, DragItemsStartingEventArgs e) => reorderPending = true;

    private void Watchlist_DragItemsCompleted(ListViewBase sender, DragItemsCompletedEventArgs args)
    {
        if (!reorderPending || args.Items.FirstOrDefault() is not Row moved) return;
        reorderPending = false;
        var to = rows.IndexOf(moved);
        if (to < 0) return;
        // (Dropped where it was, or refused: the rows as the core has them.)
        shownList = "";
        _ = RunWatchItem("moveRows", new { from = new[] { moved.Place }, to = to + 1 < rows.Count ? rows[to + 1].Place : rows.Count });
        ShowWatchlist();
    }

    // MARK: The tick flash

    private static readonly DispatcherTimer flashTimer = NewFlashTimer();
    private static readonly Stopwatch flashClock = Stopwatch.StartNew();
    /// <summary>Symbol → (when its flash started, in flashClock ms; up).</summary>
    private static readonly Dictionary<string, (long Start, bool Up)> flashes = new();
    private static JsonNode? flashStyle;
    private static string? flashHold;

    private static DispatcherTimer NewFlashTimer()
    {
        var t = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(30) };
        t.Tick += (_, _) => StepFlashes();
        return t;
    }

    /// <summary>The prices that just moved, by symbol ("up", "down").</summary>
    private static void Flash(JsonObject news)
    {
        if (news["style"] is JsonObject st) flashStyle = st;
        if (news["flash"] is not JsonObject { Count: > 0 } f) return;
        foreach (var (sym, dir) in f) flashes[sym] = (flashClock.ElapsedMilliseconds, (string?)dir == "up");
        StepFlashes();
        flashTimer.Start();
    }

    /// <summary>The flash (Mac): the patch behind the price tinted at strength × level, level 1 for a step, then half for a step, then
    /// fading out over a step.</summary>
    private static void StepFlashes()
    {
        // (The core sends the style with the first flash.)
        if (flashStyle is not { } style) return;
        var now = flashClock.ElapsedMilliseconds;
        var step = Math.Max(30.0, (double)style["stepMs"]!);
        var strength = (double)style["strength"]!;
        var half = (double)style["half"]!;
        var upColor = ParseColor((string?)style["up"]);
        var downColor = ParseColor((string?)style["down"]);
        foreach (var sym in flashes.Keys.ToList())
        {
            var (start, up) = flashes[sym];
            var t = now - start;
            double level = sym == flashHold ? 1 : t < step ? 1 : t < 2 * step ? half : t < 3 * step ? half * (1 - (t - 2 * step) / step) : 0;
            Brush? brush = null;
            if (level > 0)
            {
                var c = up ? upColor : downColor;
                brush = new SolidColorBrush(Windows.UI.Color.FromArgb((byte)Math.Round(255 * Math.Clamp(strength * level, 0, 1)), c.R, c.G, c.B));
            }
            foreach (var w in OpenWindows)
            {
                foreach (var row in w.rows)
                    if (!row.IsSection && row.Symbol == sym) row.FlashBrush = brush;
                if (sym == w.symbol) w.QuoteFlash.Background = brush;
            }
            if (level <= 0) flashes.Remove(sym);
        }
        if (flashes.Count == 0) flashTimer.Stop();
    }

    // MARK: Debug hooks (CI screenshots)

    /// <summary>CHARTIZER_FLASH=SYMBOL: once the watchlist shows, flash that row up and keep it lit.</summary>
    private void FlashDebug()
    {
        // CHARTIZER_EXT=SYMBOL:price:label: a pre / post-market price on that row (the stream's next poll shows it).
        if (Debug("EXT") is { } ext && ext.Split(':') is { Length: 3 } e
            && double.TryParse(e[1], System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var px))
        {
            // Again every second for a while: the row's quote must have arrived, and a live refresh would clear it.
            var t = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
            var n = 0;
            t.Tick += (_, _) =>
            {
                Call(new { fn = "streamInject", symbol = e[0], ext = px, extLabel = e[2] });
                if (++n >= 30) t.Stop();
            };
            t.Start();
        }
        flashHold = Debug("FLASH")?.Trim();
        if (flashHold != null) Call(new { fn = "streamFlash", symbol = flashHold, up = true });
    }

    /// <summary>CHARTIZER_POPUP: the menus by the button they hang on, the pages by the core's name, an indicator's settings by
    /// its id; "row:&lt;n&gt;" is that row's menu, "none" only fills the screen.</summary>
    private void OpenDebugPopup()
    {
        switch (Debug("POPUP"))
        {
            case null or "none": break;
            case "lists": ListMenu().ShowAt(ListButton); break;
            case "add": AddButton.Flyout?.ShowAt(AddButton); break;
            case "grid": GridFlyout().ShowAt(GridButton); break;
            case "layouts": LayoutMenu().ShowAt(LayoutButton); break;
            case "timeframes": IntervalMore.Flyout?.ShowAt(IntervalMore); break;
            case "feed": _ = ShowFeedMenu(); break;
            // The drawing tools that aren't on the strip, the first one in use.
            case "draw-tools" when moreTools is { } more:
                SetTool(more.Names[0]);
                // (Once the strip is laid out again: it closes with the button it hangs on.)
                DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, () => more.Button.Flyout.ShowAt(more.Button));
                break;
            case "prefs": _ = Open("settings"); break;
            case "sync": Run("settings:sync"); break;
            case "data-sources": _ = Open("data"); break;
            case "portfolios": _ = Open("portfolio"); break;
            case "theme-edit": EditTheme(Text(Call(new { fn = "themeDo", op = "edit" }), "edit"), OpenPrefs); break;
            // An agent's build_strategy (CHARTIZER_OPTIONS_PRESET), saved as CHARTIZER_OPTIONS_SAVE when set: the
            // Options dialog opens showing it.
            case "options-agent": _ = Task.Run(() =>
                {
                    Call(new { fn = "control", command = "build_strategy", args = new { preset = Debug("OPTIONS_PRESET") } });
                    if (Debug("OPTIONS_SAVE") is { } name) Call(new { fn = "control", command = "save_strategy", args = new { name } });
                });
                break;
            case var r when r.StartsWith("row:") && int.TryParse(r[4..], out var i) && i < rows.Count:
                if (Watchlist.ContainerFromIndex(i) is FrameworkElement c) RowMenu(rows[i]).ShowAt(c, new Windows.Foundation.Point(120, 20));
                break;
            case var page: _ = Open(page); break;
        }
    }
}
