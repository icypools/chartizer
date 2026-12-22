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
    /// <summary>The core's view of the shown list (list_ui.rs `view`): its rows, where a new symbol can go, what an empty one says.</summary>
    private JsonNode? listView;
    private bool reorderPending;

    private void Edit(JsonObject op)
    {
        var next = Native.WatchlistApply(watchlistJson, op.ToJsonString());
        if (next == null) return;
        watchlistJson = next;
        SaveWatchlist();
        ShowWatchlist();
    }

    private static JsonObject Op(string op, params (string Key, JsonNode? Value)[] args)
    {
        var o = new JsonObject { ["op"] = op };
        foreach (var (k, v) in args) o[k] = v;
        return o;
    }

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

    private MenuFlyout ListMenu() => WatchMenu(new JsonObject { ["menu"] = "lists", ["choices"] = true }, new JsonObject());

    /// <summary>A watchlist menu, the core's (list_ui.rs `menu`): the same items on every platform. <paramref name="about"/>:
    /// the row's symbol, the section or the list it is for.</summary>
    private MenuFlyout WatchMenu(JsonObject ask, JsonObject about) => CoreMenu(ListCall("listMenu", ask)?["items"], id => _ = RunWatchItem(id, about));

    private JsonNode? ListCall(string fn, JsonObject about)
    {
        var q = (JsonObject)about.DeepClone();
        (q["fn"], q["file"]) = (fn, watchlistJson);
        return Call(q);
    }

    /// <summary>Runs a watchlist menu's item: what it does is the core's answer (list_ui.rs `run`), which comes back; null when
    /// a name it asked for wasn't given. <paramref name="say"/> gets why it couldn't.</summary>
    private async Task<JsonNode?> RunWatchItem(string id, JsonObject about, Action<string>? say = null)
    {
        say ??= Notice;
        var q = (JsonObject)about.DeepClone();
        (q["id"], q["charted"]) = (id, Native.Symbol(chart));
        if (ListCall("listRun", q) is not { } r) return null;
        // Why it wasn't done: said where it was asked.
        if ((string?)r["problem"] is { } problem) { say(problem); return r; }
        if (r["edit"] is JsonObject edit)
        {
            var op = (JsonObject)edit.DeepClone();
            if (r["ask"] is { } ask)
            {
                if (await AskName((string?)ask["title"] ?? "", (string?)ask["name"] ?? "") is not { } name) return null;
                op["name"] = name;
            }
            Edit(op);
        }
        if (r["flag"] is JsonObject flag) FlagEdit((JsonObject)flag.DeepClone());
        if ((string?)r["toggle"] is { } section) ToggleCollapsed(section);
        if ((string?)r["compare"] is { } other && AddCompare(other) is { } why) say(why);
        if (((string?)r["show"] ?? (string?)r["open"]) is { } symbol)
        {
            if (SymbolChip.Visibility != Visibility.Visible) LeaveSearch();
            Load(symbol, null);
        }
        switch ((string?)r["panel"])
        {
            case "search": SymbolBox.Focus(FocusState.Programmatic); break;
            case "portfolio": _ = OpenPortfolios(); break;
            case "flagColors": FlagColorsDialog(); break;
        }
        return r;
    }

    // MARK: Collapsed sections and the tab strip

    /// <summary>prefs.json "watchlist.collapsed": "&lt;list id&gt;|&lt;SECTION&gt;" for each collapsed section (the Mac's keys;
    /// AI control's collapse_section writes the same).</summary>
    private static JsonArray CollapsedSections() => FilePref("watchlist.collapsed") as JsonArray ?? new();

    private void ToggleCollapsed(string section)
    {
        var next = Call(new JsonObject { ["fn"] = "toggleSection", ["list"] = CurrentListId, ["name"] = section, ["collapsed"] = CollapsedSections() })?["collapsed"] as JsonArray ?? new();
        SetFilePref("watchlist.collapsed", next.DeepClone());
        foreach (var w in OpenWindows) w.ShowWatchlist();
    }

    private static FontIcon Chevron(bool collapsed) => new()
    {
        Glyph = collapsed ? "\uE76C" : "\uE70D", FontSize = 9, Width = 18, Opacity = 0.6, VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>The lists as tabs (the Mac's strip): the shown one filled; click to open, drag to reorder, right-click to
    /// move, rename or delete. Hidden while there is one list.</summary>
    private void BuildListStrip()
    {
        ListStrip.Items.Clear();
        ListStrip.Visibility = ListNames.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        foreach (var (id, name) in ListNames)
        {
            var on = id == CurrentListId;
            var tab = new TextBlock
            {
                Text = name, Tag = id, Padding = new Thickness(10, 2, 10, 3), FontSize = 12,
                FontWeight = on ? Microsoft.UI.Text.FontWeights.SemiBold : Microsoft.UI.Text.FontWeights.Normal,
            };
            ToolTipService.SetToolTip(tab, W("rowHelp"));
            tab.ContextFlyout = WatchMenu(new JsonObject { ["menu"] = "tab", ["list"] = id }, new JsonObject { ["list"] = id });
            ListStrip.Items.Add(tab);
            if (!on) continue;
            ListStrip.SelectedItem = tab;
            tab.Loaded += (_, _) => tab.StartBringIntoView(new BringIntoViewOptions { HorizontalAlignmentRatio = 0.5, AnimationDesired = false });
        }
    }

    private void ListStrip_ItemClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is TextBlock { Tag: string id } && id != CurrentListId) Edit(Op("select", ("id", id)));
    }

    private void ListStrip_DragItemsCompleted(ListViewBase sender, DragItemsCompletedEventArgs e)
    {
        if (e.Items.FirstOrDefault() is not TextBlock { Tag: string id } tab) return;
        var by = ListStrip.Items.IndexOf(tab) - ListNames.FindIndex(l => l.Id == id);
        if (by != 0) Edit(Op("moveList", ("id", id), ("by", by)));
    }

    // MARK: Add flyout

    private List<JsonNode?> Places() => (listView?["places"] as JsonArray)?.ToList() ?? new();

    /// <summary>The + above the list is the core's (listView's "add"): a symbol's field drops down from it, the rest runs as a
    /// menu's item.</summary>
    private void ShowAddButton()
    {
        var add = listView?["add"];
        AddButton.Flyout = (string?)add?["id"] == "addSymbol" ? AddFlyout : null;
        ToolTipService.SetToolTip(AddButton, (string?)add?["label"]);
        AutomationNameOf(AddButton, (string?)add?["label"] ?? "");
    }

    private void AddButton_Click(object sender, RoutedEventArgs e)
    {
        if (AddButton.Flyout == null) _ = RunWatchItem((string?)listView?["add"]?["id"] ?? "", new JsonObject());
    }

    private void AddFlyout_Opening(object sender, object e)
    {
        AddBox.Description = null;
        AddSection.Items.Clear();
        foreach (var p in Places()) AddSection.Items.Add((string?)p?["label"] ?? "");
        AddSection.SelectedIndex = 0;
        AddSection.Visibility = Places().Count > 1 ? Visibility.Visible : Visibility.Collapsed;
    }

    private async void AddFromFlyout(string sym)
    {
        var place = Places().ElementAtOrDefault(AddSection.SelectedIndex);
        var r = await RunWatchItem($"add:{CurrentListId}|{(string?)place?["section"]}", new JsonObject { ["symbol"] = sym }, why => AddBox.Description = why);
        if ((bool?)r?["done"] != true) return;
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

    /// <summary>Right-click below the rows: the list's own menu.</summary>
    private void Watchlist_RightTapped(object sender, RightTappedRoutedEventArgs e)
    {
        WatchMenu(new JsonObject { ["menu"] = "area" }, new JsonObject()).ShowAt(Watchlist, e.GetPosition(Watchlist));
        e.Handled = true;
    }

    private void Row_Holding(object sender, HoldingRoutedEventArgs e)
    {
        if (e.HoldingState != Microsoft.UI.Input.HoldingState.Started || (sender as FrameworkElement)?.DataContext is not Row r) return;
        RowMenu(r).ShowAt((FrameworkElement)sender, e.GetPosition((FrameworkElement)sender));
        e.Handled = true;
    }

    /// <summary>A ticker's or a section header's menu. Rows are dragged to reorder.</summary>
    private MenuFlyout RowMenu(Row r) => r.IsSection
        ? WatchMenu(new JsonObject { ["menu"] = "section", ["section"] = r.Name, ["collapsed"] = CollapsedSections().DeepClone() }, new JsonObject { ["section"] = r.Name })
        : WatchMenu(new JsonObject { ["menu"] = "row", ["symbol"] = r.Symbol, ["drag"] = true, ["prefs"] = PrefsText() }, new JsonObject { ["symbol"] = r.Symbol });

    // MARK: Drag to reorder

    private void Watchlist_DragItemsStarting(object sender, DragItemsStartingEventArgs e) => reorderPending = true;

    private void Watchlist_DragItemsCompleted(ListViewBase sender, DragItemsCompletedEventArgs args)
    {
        if (!reorderPending || args.Items.FirstOrDefault() is not Row moved) return;
        reorderPending = false;
        var to = rows.IndexOf(moved);
        if (to < 0) return;
        // Rows of collapsed sections aren't shown: insert before the row now after it, as positions in the full list.
        var dst = to + 1 < rows.Count ? rows[to + 1].Index : (int?)listView?["count"] ?? 0;
        if (dst == moved.Index || dst == moved.Index + 1) { ShowWatchlist(); return; }
        Edit(Op("move", ("from", moved.Index), ("to", dst)));
    }

    // MARK: Live quotes and the tick flash

    // One stream for the app: every window shows its quotes and flashes.
    private static DispatcherTimer? flashTimer;
    private static readonly Stopwatch flashClock = Stopwatch.StartNew();
    /// <summary>Symbol → (when its flash started, in flashClock ms; up).</summary>
    private static readonly Dictionary<string, (long Start, bool Up)> flashes = new();
    private static JsonNode? flashStyle;
    /// <summary>What this window last asked the stream for.</summary>
    private string streamKey = "";
    private static string? flashHold;
    private static string? namedQuotes;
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

    private static void InitStream()
    {
        flashTimer = new() { Interval = TimeSpan.FromMilliseconds(30) };
        flashTimer.Tick += (_, _) => StepFlashes();
        StreamLoop();
    }

    /// <summary>Reads the stream when something changed: the core's streamWait blocks (on a pool thread) until a quote
    /// or a flash changes, so nothing runs while nothing changes.</summary>
    private static async void StreamLoop()
    {
        while (Main != null) ApplyStream(await Task.Run(() => Native.Call("""{"fn":"streamWait","ms":60000}""")));
    }

    /// <summary>Symbol → why its row has no quote (streamPoll's "missing"); shown under a dash in the price column.</summary>
    private static Dictionary<string, string> missingQuotes = new();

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

    /// <summary>Tells the stream what this window shows: its rows and its charts' symbols (kept live at the chart's pace whether
    /// or not a row shows them), after a list edit or a load, when the window gains or loses focus (the quotes' pace) or is
    /// minimised (nothing asked), and when "Flash Price Changes" changes. The core joins the windows.</summary>
    private void RefreshQuotes()
    {
        var syms = new JsonArray(rows.Where(r => !r.IsSection).Select(r => (JsonNode?)JsonValue.Create(r.Symbol)).ToArray());
        var charts = new JsonArray();
        lock (chartLock) foreach (var h in cells) if (Native.Symbol(h) is { Length: > 0 } c) charts.Add(c);
        var flash = flashPref;
        var req = new JsonObject { ["fn"] = "streamSet", ["window"] = windowId, ["symbols"] = syms, ["charts"] = charts, ["active"] = windowActive, ["visible"] = windowShown, ["demo"] = demo, ["flash"] = flash };
        var key = req.ToJsonString();
        if (key == streamKey) return;
        streamKey = key;
        Native.Call(key);
        if (!flash) ClearFlashes();
    }

    private bool reloadAsked;

    /// <summary>Bars whose time has come (the core's rule, pace.rs `bars_due`), on every chart of the window, without the
    /// "loading…" text and keeping the view. Called on a chart tick, so nothing runs while prices stand still.</summary>
    private async void ReloadIfStale()
    {
        if (demo || reloadAsked) return;
        reloadAsked = true;
        foreach (var h in cells.ToList())
        {
            var part = await Task.Run(() => Native.Load(chartLock, h, "", "", false, "due"));
            if (part.Stale) continue;
            ShowLoadError(h, part);
            Canvas.Invalidate();
            await LoadRest(h, part.More);
        }
        reloadAsked = false;
    }

    private static void ApplyStream(string text)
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
            if (json != lastQuotes) foreach (var w in OpenWindows) w.FillQuotes(json);
            // Stock names come with their first quote (the core caches them): refresh the subtitles then.
            var named = string.Join('\n', q.Select(x => x.Key).Order(StringComparer.Ordinal));
            if (named != namedQuotes) { namedQuotes = named; foreach (var w in OpenWindows) w.RefreshNames(); }
        }
        // Rows that have no quote and the core's reason ("FRED key needed"): shown in their place.
        var missing = (r["missing"] as JsonObject)?.Where(kv => kv.Value != null).ToDictionary(kv => kv.Key, kv => (string?)kv.Value ?? "") ?? new();
        if (!missing.OrderBy(kv => kv.Key).SequenceEqual(missingQuotes.OrderBy(kv => kv.Key)))
        {
            missingQuotes = missing;
            foreach (var w in OpenWindows) w.ShowMissing();
        }
        if (r["flash"] is JsonObject f && f.Count > 0)
        {
            foreach (var (sym, dir) in f) flashes[sym] = (flashClock.ElapsedMilliseconds, (string?)dir == "up");
            StepFlashes();
            flashTimer?.Start();
        }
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
                if (sym == Native.Symbol(w.chart)) w.QuoteFlash.Background = brush;
            }
            if (level <= 0) flashes.Remove(sym);
        }
        if (flashes.Count == 0) flashTimer?.Stop();
    }

    private static void ClearFlashes()
    {
        flashes.Clear();
        flashHold = null;
        flashTimer?.Stop();
        foreach (var w in OpenWindows)
        {
            foreach (var row in w.rows) if (row.FlashBrush != null) row.FlashBrush = null;
            w.QuoteFlash.Background = null;
        }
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
        foreach (var row in rows)
        {
            if (row.IsSection) continue;
            row.Subtitle = (string?)names[row.Symbol]?["subtitle"] ?? "";
            var d = names[row.Symbol]?["delay"];
            row.Delay = (string?)d?["badge"] ?? "";
            row.DelayTip = (string?)d?["tooltip"] ?? "";
            row.DelayBrush = (string?)d?["color"] is { } late ? new SolidColorBrush(ParseColor(late)) : Secondary;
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
        flashTimer?.Start();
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
            case "sync": _ = OpenPrefs("sync"); break;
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
