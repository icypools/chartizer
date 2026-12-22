using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Chartizer;

/// <summary>Watchlist editing: the list menu, the add flyout, row menus and drag to reorder. Every edit is a JSON
/// operation the Rust core applies (WatchlistFile::apply), the same ones the Linux and Android apps send.
/// Live quotes come from the core's stream (cz_call streamSet / streamPoll: crypto over venue websockets, the rest
/// polled), with the tick flash (CryptoStream.swift) and the names under the symbols (symbolNames, futures decoded).
/// Debug hook: CHARTIZER_FLASH=SYMBOL keeps that row's flash lit (CI screenshot).</summary>
public sealed partial class MainWindow
{
    private string CurrentListId = "", CurrentListName = "";
    private List<(string Id, string Name)> ListNames = new();
    /// <summary>The read-only list of the portfolios (watchlist.rs).</summary>
    private static readonly string PortfoliosId = (string?)Call(new { fn = "portfoliosListId" }) ?? "";
    private bool reorderPending;

    private void Edit(JsonObject op)
    {
        var next = Native.WatchlistApply(watchlistJson, op.ToJsonString());
        if (next == null) return;
        watchlistJson = next;
        SaveWatchlist();
        ShowWatchlist();
        var kind = (string?)op["op"];
        if (kind is "add" or "addMatches" or "select" or "newList") RefreshQuotes();
    }

    private static JsonObject Op(string op, params (string Key, JsonNode? Value)[] args)
    {
        var o = new JsonObject { ["op"] = op };
        foreach (var (k, v) in args) o[k] = v;
        return o;
    }

    private List<string> Sections() => rows.Where(r => r.IsSection).Select(r => r.Name).ToList();

    private static string Title(string s) => Call(new JsonObject { ["fn"] = "sectionTitle", ["name"] = s })?["title"]?.GetValue<string>() ?? s;

    private async Task<string?> AskName(string title, string initial = "")
    {
        var box = new TextBox { Text = initial, Width = 280 };
        box.SelectAll();
        var d = new ContentDialog
        {
            Title = title, Content = box, PrimaryButtonText = W("save"), CloseButtonText = W("cancel"),
            DefaultButton = ContentDialogButton.Primary, XamlRoot = Root.XamlRoot,
        };
        return await d.ShowAsync() == ContentDialogResult.Primary && box.Text.Trim().Length > 0 ? box.Text.Trim() : null;
    }

    // MARK: List menu

    private void ListButton_Click(object sender, RoutedEventArgs e) => ListMenu().ShowAt(ListButton);

    /// <summary>The core's watchlists menu (menus.rs), the same items on every platform.</summary>
    private MenuFlyout ListMenu() =>
        CoreMenu(Call(new JsonObject { ["fn"] = "watchlistsMenu", ["lists"] = ListsJson(), ["current"] = CurrentListId, ["choices"] = true }),
            id => RunListMenu(id, CurrentListId, CurrentListName));

    private JsonArray ListsJson() => new(ListNames.Select(l => (JsonNode)new JsonObject { ["id"] = l.Id, ["name"] = l.Name }).ToArray());

    /// <summary>A watchlists or tab menu's item on one list.</summary>
    private async void RunListMenu(string item, string id, string name)
    {
        if (item.StartsWith("list:")) { Edit(Op("select", ("id", item[5..]))); return; }
        switch (item)
        {
            case "addSection": if (await AskName(W("newSection")) is { } s) Edit(Op("addSection", ("name", s))); break;
            case "newList": if (await AskName(W("newWatchlist")) is { } n) Edit(Op("newList", ("name", n), ("id", Native.NewId()))); break;
            case "renameList": if (await AskName(W("renameWatchlist"), name) is { } r) Edit(Op("renameList", ("id", id), ("name", r))); break;
            case "deleteList": Edit(Op("deleteList", ("id", id))); break;
            case "moveLeft": Edit(Op("moveList", ("id", id), ("by", -1))); break;
            case "moveRight": Edit(Op("moveList", ("id", id), ("by", 1))); break;
        }
    }

    // MARK: Collapsed sections and the tab strip

    /// <summary>How many entries the shown list has (sections included), hidden rows too.</summary>
    private int listCount;

    /// <summary>prefs.json "watchlist.collapsed": "&lt;list id&gt;|&lt;SECTION&gt;" for each collapsed section (the Mac's keys;
    /// AI control's collapse_section writes the same).</summary>
    private JsonArray CollapsedSections()
    {
        try
        {
            if (File.Exists(PrefsPath) && JsonNode.Parse(ReadUser(PrefsPath) ?? "null")?["watchlist.collapsed"] is JsonArray a)
                return a.DeepClone().AsArray();
        }
        catch (Exception ex) when (ex is JsonException or IOException) { }
        return new();
    }

    private void ToggleCollapsed(string section)
    {
        var next = Call(new JsonObject { ["fn"] = "toggleSection", ["list"] = CurrentListId, ["name"] = section, ["collapsed"] = CollapsedSections() })?["collapsed"] as JsonArray ?? new();
        JsonObject file;
        try { file = File.Exists(PrefsPath) ? JsonNode.Parse(ReadUser(PrefsPath) ?? "null") as JsonObject ?? new() : new(); }
        catch (JsonException) { file = new(); }
        if (next.Count == 0) file.Remove("watchlist.collapsed");
        else file["watchlist.collapsed"] = next.DeepClone();
        Directory.CreateDirectory(ConfigDir);
        WriteUser(PrefsPath, file.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
        ShowWatchlist();
        RefreshQuotes();
    }

    private static FontIcon Chevron(bool collapsed) => new()
    {
        Glyph = collapsed ? "\uE76C" : "\uE70D", FontSize = 9, Width = 18, Opacity = 0.6, VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>The lists as tabs (the Mac's strip): the shown one filled; click to open, right-click to move,
    /// rename or delete. Hidden while there is one list.</summary>
    private void BuildListStrip()
    {
        ListStrip.Children.Clear();
        ListStripScroll.Visibility = ListNames.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        for (var k = 0; k < ListNames.Count; k++)
        {
            var (id, name) = ListNames[k];
            var on = id == CurrentListId;
            var tab = new ToggleButton
            {
                Content = name, IsChecked = on, CornerRadius = new CornerRadius(12), Padding = new Thickness(10, 2, 10, 3), MinHeight = 0, MinWidth = 0,
                FontSize = 12, FontWeight = on ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal,
            };
            ToolTipService.SetToolTip(tab, W("rowHelp"));
            tab.Click += (_, _) => { if (id != CurrentListId) Edit(Op("select", ("id", id))); else tab.IsChecked = true; };
            tab.ContextFlyout = TabMenu(id, name);
            ListStrip.Children.Add(tab);
            if (on) tab.Loaded += (_, _) => tab.StartBringIntoView(new BringIntoViewOptions { HorizontalAlignmentRatio = 0.5, AnimationDesired = false });
        }
    }

    /// <summary>A watchlist tab's menu, the core's (menus.rs).</summary>
    private MenuFlyout TabMenu(string id, string name) =>
        CoreMenu(Call(new JsonObject { ["fn"] = "listTabMenu", ["lists"] = ListsJson(), ["id"] = id }), item => RunListMenu(item, id, name));

    // MARK: Add flyout

    private void AddFlyout_Opening(object sender, object e)
    {
        AddSection.Items.Clear();
        foreach (var s in Sections()) AddSection.Items.Add("In " + Title(s));
        AddSection.Items.Add(W("atTheEnd"));
        AddSection.SelectedIndex = 0;
        AddSection.Visibility = Sections().Count > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private void AddSymbol_Click(object sender, RoutedEventArgs e) => AddFromFlyout();

    private void AddBox_KeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == Windows.System.VirtualKey.Enter) AddFromFlyout();
    }

    private void AddFromFlyout()
    {
        var sym = AddBox.Text.Trim();
        if (sym.Length == 0) return;
        var secs = Sections();
        JsonNode? sec = AddSection.SelectedIndex >= 0 && AddSection.SelectedIndex < secs.Count ? secs[AddSection.SelectedIndex] : null;
        Edit(Op("add", ("symbol", sym), ("section", sec)));
        AddBox.Text = "";
        AddFlyout.Hide();
    }

    // MARK: Row menus

    private void Row_RightTapped(object sender, RightTappedRoutedEventArgs e)
    {
        if ((sender as FrameworkElement)?.DataContext is not Row r) return;
        RowMenu(r).ShowAt((FrameworkElement)sender, e.GetPosition((FrameworkElement)sender));
        e.Handled = true;
    }

    private void Row_Holding(object sender, HoldingRoutedEventArgs e)
    {
        if (e.HoldingState != Microsoft.UI.Input.HoldingState.Started || (sender as FrameworkElement)?.DataContext is not Row r) return;
        RowMenu(r).ShowAt((FrameworkElement)sender, e.GetPosition((FrameworkElement)sender));
        e.Handled = true;
    }

    private MenuFlyout RowMenu(Row r)
    {
        if (r.IsSection)
        {
            // The core's section menu (menus.rs), the same items on every platform.
            var sec = Call(new JsonObject { ["fn"] = "sectionMenu", ["name"] = r.Name, ["collapsed"] = r.Folded });
            return CoreMenu(sec, async id =>
            {
                switch (id)
                {
                    case "toggle": ToggleCollapsed(r.Name); break;
                    case "rename": if (await AskName(W("renameSection"), Title(r.Name)) is { } n) Edit(Op("renameSection", ("old", r.Name), ("name", n))); break;
                    case "addSection": if (await AskName(W("newSection")) is { } a) Edit(Op("addSection", ("name", a))); break;
                    case "removeSection": Edit(Op("removeSection", ("name", r.Name))); break;
                    case "deleteSection": Edit(Op("deleteSection", ("name", r.Name))); break;
                }
            });
        }
        // A ticker: the core's row menu (menus.rs), the same items as every platform's. Rows are dragged to reorder.
        var list = JsonNode.Parse(watchlistJson)?["watchlists"]?.AsArray().FirstOrDefault(w => (string?)w?["id"] == CurrentListId);
        var items = Call(new JsonObject
        {
            ["fn"] = "rowMenu", ["symbol"] = r.Symbol, ["drag"] = true, ["flags"] = FlagsView(),
            ["list"] = new JsonObject { ["id"] = CurrentListId, ["symbols"] = list?["symbols"]?.DeepClone() ?? new JsonArray() },
        });
        return CoreMenu(items, id => RunRowMenu(id, r));
    }

    private async void RunRowMenu(string id, Row r)
    {
        var colon = id.IndexOf(':');
        var (head, arg) = colon < 0 ? (id, "") : (id[..colon], id[(colon + 1)..]);
        switch (head)
        {
            case "compare": AddCompare(r.Symbol); break;
            case "flag": lastFlagColor = arg; FlagEdit(new JsonObject { ["op"] = "set", ["symbol"] = r.Symbol, ["color"] = arg }); break;
            case "flagColors": FlagColorsDialog(); break;
            case "unflag": FlagEdit(new JsonObject { ["op"] = "clear", ["symbol"] = r.Symbol }); break;
            case "unflagAll": FlagEdit(new JsonObject { ["op"] = "clearAll" }); break;
            case "editPortfolio": _ = OpenPortfolios(); break;
            case "contract": SwitchRowContract(r, arg); break;
            case "section": Edit(Op("moveToSection", ("symbol", r.Symbol), ("section", arg.Length == 0 ? null : arg))); break;
            case "addSectionAbove": if (await AskName(W("newSection")) is { } n) Edit(Op("addSection", ("name", n), ("before", r.Symbol))); break;
            case "remove": Edit(Op("remove", ("symbol", r.Symbol))); break;
        }
    }

    // MARK: Drag to reorder

    private void Watchlist_DragItemsStarting(object sender, DragItemsStartingEventArgs e) => reorderPending = true;

    private void Watchlist_DragItemsCompleted(ListViewBase sender, DragItemsCompletedEventArgs args)
    {
        if (!reorderPending || args.Items.FirstOrDefault() is not Row moved) return;
        reorderPending = false;
        var to = rows.IndexOf(moved);
        if (to < 0) return;
        // Rows of collapsed sections aren't shown: insert before the row now after it, as positions in the full list.
        var dst = to + 1 < rows.Count ? rows[to + 1].Index : listCount;
        if (dst == moved.Index || dst == moved.Index + 1) { ShowWatchlist(); return; }
        Edit(Op("move", ("from", moved.Index), ("to", dst)));
    }

    // MARK: Live quotes and the tick flash

    private readonly DispatcherTimer flashTimer = new() { Interval = TimeSpan.FromMilliseconds(30) };
    private readonly Stopwatch flashClock = Stopwatch.StartNew();
    /// <summary>Symbol → (when its flash started, in flashClock ms; up).</summary>
    private readonly Dictionary<string, (long Start, bool Up)> flashes = new();
    private JsonNode? flashStyle;
    private bool windowActive = true;
    /// <summary>The window isn't minimised: a minimised window asks for nothing and streams nothing.</summary>
    private bool windowShown = true;
    private bool streamClosed;
    private string streamKey = "";
    private string? flashHold;
    private int namedQuotes = -1;
    /// <summary>prefs.json "flashTicks" and "watchlist.futuresNames", read when prefs change (not on each poll, which
    /// mustn't wait for the chart lock while bars load).</summary>
    private bool flashPref = true, futuresNamesPref = true;

    /// <summary>After any prefs change: re-reads the watchlist's prefs, re-subscribes and refreshes the names.</summary>
    private void WatchlistPrefsChanged()
    {
        var p = Cmd(new { cmd = "prefs" });
        flashPref = (bool?)p?["flashTicks"] != false;
        futuresNamesPref = (bool?)p?["watchlist.futuresNames"] != false;
        RefreshQuotes();
        RefreshNames();
    }

    private void InitStream()
    {
        Activated += (_, e) =>
        {
            windowActive = e.WindowActivationState != WindowActivationState.Deactivated;
            RefreshQuotes();
        };
        AppWindow.Changed += (_, e) =>
        {
            if (!e.DidPresenterChange && !e.DidVisibilityChange && !e.DidSizeChange) return;
            var shown = AppWindow.IsVisible && !(AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter { State: Microsoft.UI.Windowing.OverlappedPresenterState.Minimized });
            if (shown == windowShown) return;
            windowShown = shown;
            RefreshQuotes();
        };
        Closed += (_, _) => streamClosed = true;
        flashTimer.Tick += (_, _) => StepFlashes();
        RefreshQuotes();
        StreamLoop();
    }

    /// <summary>Reads the stream when something changed: the core's streamWait blocks (on a pool thread) until a quote
    /// or a flash changes, so nothing runs while nothing changes.</summary>
    private async void StreamLoop()
    {
        while (!streamClosed)
        {
            var text = await Task.Run(() => Native.Call("""{"fn":"streamWait","ms":60000}"""));
            if (streamClosed) return;
            ApplyStream(text);
        }
    }

    /// <summary>(Re)subscribes the stream to the watchlist's symbols: on start, after list edits, when the window
    /// gains or loses focus (5 s or 30 s polls) and when "Flash Price Changes" changes.</summary>
    /// <summary>Symbol → why its row has no quote (streamPoll's "missing"); shown under a dash in the price column.</summary>
    private Dictionary<string, string> missingQuotes = new();

    private void ShowMissing()
    {
        foreach (var r in rows)
            if (!r.IsSection && r.ShownQuote == null && missingQuotes.TryGetValue(r.Symbol, out var why))
            {
                r.Price = "—";
                r.Change = "";
                r.Ext = why;
                r.ExtChange = "";
            }
    }

    private void RefreshQuotes()
    {
        // One stream for the app: the main window's (the others show its quotes).
        if (!IsMainWindow) { OpenWindows.FirstOrDefault(w => w.IsMainWindow)?.RefreshQuotes(); return; }
        var syms = new JsonArray(rows.Where(r => !r.IsSection).Select(r => (JsonNode?)JsonValue.Create(r.Symbol)).ToArray());
        var flash = flashPref;
        // The symbols every window's charts show: kept live at the chart's pace whether or not a row shows them. (A
        // window whose chart is loading holds its lock: its symbols come with the call at the end of that load.)
        var charts = new JsonArray();
        foreach (var w in OpenWindows)
        {
            if (!Monitor.TryEnter(w.chartLock)) continue;
            try { foreach (var h in w.cells) { var c = Native.Symbol(h); if (c.Length > 0 && !charts.Any(x => (string?)x == c)) charts.Add(c); } }
            finally { Monitor.Exit(w.chartLock); }
        }
        var req = new JsonObject { ["fn"] = "streamSet", ["symbols"] = syms, ["charts"] = charts, ["active"] = windowActive, ["visible"] = windowShown, ["demo"] = demo, ["flash"] = flash };
        var key = req.ToJsonString();
        if (key == streamKey) return;
        streamKey = key;
        Native.Call(key);
        if (!flash) ClearFlashes();
    }

    /// <summary>When the chart last took a full set of bars.</summary>
    private DateTime barsLoadedAt = DateTime.UtcNow;

    /// <summary>An intraday chart whose market is open takes fresh bars a minute after its last load (volumes,
    /// corrections), without the "loading…" text and keeping the view. Called on a chart tick, so nothing runs while
    /// prices stand still.</summary>
    private bool reloadAsked;
    private async void ReloadIfStale()
    {
        var age = (DateTime.UtcNow - barsLoadedAt).TotalSeconds;
        if (demo || reloadAsked || !Monitor.TryEnter(chartLock)) return;
        string sym, iv;
        try { sym = Native.Symbol(chart); iv = Native.Interval(chart); }
        finally { Monitor.Exit(chartLock); }
        var (token, handle) = (loadToken, chart);
        // The core's rule (pace.rs `bars_due`): an intraday chart in an open market, a minute after its last load.
        reloadAsked = true;
        var due = await Task.Run(() => (double?)JsonNode.Parse(Native.Call(new JsonObject { ["fn"] = "swift.barsDue", ["symbol"] = sym, ["interval"] = iv, ["age"] = age }.ToJsonString()))?["in"]);
        reloadAsked = false;
        if (due is not 0 || token != loadToken || handle != chart) return;
        barsLoadedAt = DateTime.UtcNow;
        await Task.Run(() => Native.Load(chartLock, handle, "", "", false));
        if (token == loadToken) Canvas.Invalidate();
    }

    private void ApplyStream(string text)
    {
        if (JsonNode.Parse(text) is not JsonObject r) return;
        if (r["style"] is JsonObject st) flashStyle = st;
        // A chart's symbol ticked: the charts redraw (the core moves the newest bar or starts the next), and an
        // intraday chart whose bars are a minute old reloads them quietly.
        if (r["charts"] is JsonArray ticked && ticked.Count > 0)
            foreach (var w in OpenWindows) { w.Canvas.Invalidate(); w.ReloadIfStale(); }
        if (r["quotes"] is JsonObject q && q.Count > 0)
        {
            var json = q.ToJsonString();
            if (json != lastQuotes)
            {
                FillQuotes(json);
                // The other windows' watchlists show the same quotes (one stream, the main window's).
                foreach (var w in OpenWindows.Where(w => w != this)) w.FillQuotes(json);
            }
            // Stock names come with their first quote (the core caches them): refresh the subtitles then.
            if (q.Count != namedQuotes) { namedQuotes = q.Count; RefreshNames(); }
        }
        // Rows that have no quote and the core's reason ("FRED key needed"): shown in their place.
        var missing = (r["missing"] as JsonObject)?.Where(kv => kv.Value != null).ToDictionary(kv => kv.Key, kv => (string?)kv.Value ?? "") ?? new();
        if (!missing.OrderBy(kv => kv.Key).SequenceEqual(missingQuotes.OrderBy(kv => kv.Key)))
            foreach (var w in OpenWindows) { w.missingQuotes = missing; w.ShowMissing(); }
        if (r["flash"] is JsonObject f && f.Count > 0)
        {
            foreach (var (sym, dir) in f) flashes[sym] = (flashClock.ElapsedMilliseconds, (string?)dir == "up");
            StepFlashes();
            flashTimer.Start();
        }
    }

    /// <summary>The flash (Mac): the patch behind the price tinted at strength × level, level 1 for a step, then half for a step, then
    /// fading out over a step.</summary>
    private void StepFlashes()
    {
        var now = flashClock.ElapsedMilliseconds;
        var step = Math.Max(30.0, (double?)flashStyle?["stepMs"] ?? 180);
        var strength = (double?)flashStyle?["strength"] ?? 0.35;
        var half = (double?)flashStyle?["half"] ?? 0.45;
        var upColor = ParseColor((string?)flashStyle?["up"] ?? "#089981");
        var downColor = ParseColor((string?)flashStyle?["down"] ?? "#F23645");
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
            foreach (var row in rows)
                if (!row.IsSection && row.Symbol == sym) row.FlashBrush = brush;
            if (sym == Native.Symbol(chart)) QuoteFlash.Background = brush;
            if (level <= 0) flashes.Remove(sym);
        }
        if (flashes.Count == 0) flashTimer.Stop();
    }

    private void ClearFlashes()
    {
        flashes.Clear();
        flashHold = null;
        flashTimer.Stop();
        foreach (var row in rows) if (row.FlashBrush != null) row.FlashBrush = null;
        QuoteFlash.Background = null;
    }

    /// <summary>The second line of each row: "Corn · Dec 2026" for futures (the legend label with "Show Futures Names"
    /// off), a coin's or an index's name once known; none for a company or fund that has its own logo.</summary>
    private void RefreshNames()
    {
        var syms = rows.Where(r => !r.IsSection).Select(r => r.Symbol).Distinct().ToList();
        if (syms.Count == 0) return;
        var show = futuresNamesPref;
        var req = new JsonObject
        {
            ["fn"] = "symbolNames",
            ["symbols"] = new JsonArray(syms.Select(x => (JsonNode?)JsonValue.Create(x)).ToArray()),
            ["futuresNames"] = show,
        };
        if (JsonNode.Parse(Native.Call(req.ToJsonString())) is not JsonObject names) return;
        var orange = new SolidColorBrush(ParseColor("#FF9800"));
        foreach (var row in rows)
        {
            if (row.IsSection) continue;
            // A company or fund with its own logo shows no name (the Mac's WatchRow); coins, futures and the rest do.
            var k = LogoKind(row.Symbol);
            var company = (string?)k["kind"] == "remote" && !((string?)k["key"] ?? "").StartsWith("coin-");
            row.Subtitle = company ? "" : (string?)names[row.Symbol]?["subtitle"] ?? "";
            var d = names[row.Symbol]?["delay"];
            row.Delay = (string?)d?["badge"] ?? "";
            row.DelayTip = (string?)d?["tooltip"] ?? "";
            row.DelayBrush = (string?)d?["kind"] == "delayed" ? orange : Secondary;
        }
    }

    // MARK: Debug hooks (CI screenshots)

    /// <summary>CHARTIZER_FLASH=SYMBOL: once the watchlist shows, flash that row up and keep it lit.</summary>
    private void FlashDebug()
    {
        // CHARTIZER_EXT=SYMBOL:price:label: a pre / post-market price on that row (the stream's next poll shows it).
        if (Environment.GetEnvironmentVariable("CHARTIZER_EXT") is { Length: > 0 } ext && ext.Split(':') is { Length: 3 } e
            && double.TryParse(e[1], System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var px))
        {
            // Again every second for a while: the row's quote must have arrived, and a live refresh would clear it.
            var t = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
            var n = 0;
            t.Tick += (_, _) =>
            {
                Native.Call(new JsonObject { ["fn"] = "streamInject", ["symbol"] = e[0], ["ext"] = px, ["extLabel"] = e[2] }.ToJsonString());
                if (++n >= 30) t.Stop();
            };
            t.Start();
        }
        if (Environment.GetEnvironmentVariable("CHARTIZER_FLASH") is not { Length: > 0 } sym) return;
        sym = sym.Trim();
        flashHold = sym;
        RefreshQuotes();
        Native.Call(new JsonObject { ["fn"] = "streamFlash", ["symbol"] = sym, ["up"] = true }.ToJsonString());
        // Shown at once (the next poll delivers the core's flash too).
        flashes[sym] = (flashClock.ElapsedMilliseconds, true);
        StepFlashes();
        flashTimer.Start();
    }

    private void ApplyDebugWatchlistOps()
    {
        if (Environment.GetEnvironmentVariable("CHARTIZER_WATCHLIST_OPS") is not { Length: > 0 } ops) return;
        foreach (var op in JsonNode.Parse(ops)?.AsArray() ?? new JsonArray())
            if (op != null && Native.WatchlistApply(watchlistJson, op.ToJsonString()) is { } next) watchlistJson = next;
        SaveWatchlist();
        ShowWatchlist();
    }

    private void OpenDebugPopup()
    {
        switch (Environment.GetEnvironmentVariable("CHARTIZER_POPUP"))
        {
            case "lists": ListMenu().ShowAt(ListButton); break;
            case "indicators": StudiesButton.Flyout?.ShowAt(StudiesButton); break;
            case "studies": OpenChartSettings(0); break;
            case "averages": OpenChartSettings(1); break;
            case "add": AddButton.Flyout?.ShowAt(AddButton); break;
            case "compare": CompareButton.Flyout?.ShowAt(CompareButton); break;
            case "grid": GridFlyout().ShowAt(GridButton); break;
            case "prefs": _ = OpenPrefs(); break;
            case "style": _ = OpenChartStyle(); break;
            case "sync": syncScrollIntoView = true; _ = OpenPrefs(); break;
            case "data-sources": _ = OpenDataSources(); break;
            case "theme-edit": _ = OpenThemeEditorHook(); break;
            case "curve": _ = OpenCurve(); break;
            case "portfolios": _ = OpenPortfolios(); break;
            case "screener": _ = OpenScreener(); break;
            case "options": _ = OpenOptions(Environment.GetEnvironmentVariable("CHARTIZER_OPTIONS_PRESET")); break;
            case "financials": _ = OpenFinancials(Environment.GetEnvironmentVariable("CHARTIZER_FIN_TAB"), Environment.GetEnvironmentVariable("CHARTIZER_FIN_ANNUAL") is { Length: > 0 }); break;
            case "layouts": LayoutMenu().ShowAt(LayoutButton); break;
            case "timeframes": IntervalMore.Flyout?.ShowAt(IntervalMore); break;
            case "feed": _ = ShowFeedMenu(); break;
            // An agent's build_strategy (CHARTIZER_OPTIONS_PRESET), saved as CHARTIZER_OPTIONS_SAVE when set: the
            // Options dialog opens showing it.
            case "options-agent":
                RunSession("build_strategy", new JsonObject { ["preset"] = Environment.GetEnvironmentVariable("CHARTIZER_OPTIONS_PRESET") ?? "Iron Condor" }, toast: true);
                if (Environment.GetEnvironmentVariable("CHARTIZER_OPTIONS_SAVE") is { Length: > 0 } save)
                    RunSession("save_strategy", new JsonObject { ["name"] = save }, toast: false);
                break;
            case string r when r.StartsWith("row:") && int.TryParse(r[4..], out var i) && i < rows.Count:
                if (Watchlist.ContainerFromIndex(i) is FrameworkElement c) RowMenu(rows[i]).ShowAt(c, new Windows.Foundation.Point(120, 20));
                break;
        }
    }
}
