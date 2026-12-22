using System.Linq;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Chartizer;

/// <summary>A watchlist row: a symbol with its latest quote, or a section header ("###STOCKS").</summary>
public sealed class Row : INotifyPropertyChanged
{
    public string Symbol { get; init; } = "";
    public string Name { get; init; } = "";
    public bool IsSection { get; init; }
    /// <summary>Position in the list's symbols (sections included), for move operations.</summary>
    public int Index { get; init; }
    public Style NameStyle => (Style)Application.Current.Resources[IsSection ? "CaptionTextBlockStyle" : "BodyStrongTextBlockStyle"];
    public double NameOpacity => IsSection ? 0.6 : 1;
    private Brush? flagBrush;
    /// <summary>The symbol's flag: the marker at the row's left edge (MainWindow.Flags.cs); none without a flag.</summary>
    public Brush? FlagBrush { get => flagBrush; set { flagBrush = value; Changed(nameof(FlagBrush)); Changed(nameof(FlagVisibility)); } }
    public Visibility FlagVisibility => flagBrush is null ? Visibility.Collapsed : Visibility.Visible;
    private string price = "", change = "", subtitle = "";
    private Brush? changeBrush, flashBrush;
    public string Price { get => price; set { if (price == value) return; price = value; Changed(nameof(Price)); } }
    public string Change { get => change; set { if (change == value) return; change = value; Changed(nameof(Change)); } }
    public Brush? ChangeBrush { get => changeBrush; set { if (ReferenceEquals(changeBrush, value)) return; changeBrush = value; Changed(nameof(ChangeBrush)); } }
    /// <summary>The quote (and theme) the row last showed, so an unchanged one isn't formatted again on each tick.</summary>
    internal string? ShownQuote;
    /// <summary>The second line under the symbol: the name ("Corn · Dec 2026" for futures), from the core's symbolNames.</summary>
    public string Subtitle
    {
        get => subtitle;
        set { if (subtitle == value) return; subtitle = value; Changed(nameof(Subtitle)); Changed(nameof(SubtitleVisibility)); }
    }
    public Visibility SubtitleVisibility => subtitle.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    private UIElement? logo;
    /// <summary>The ticker's logo; on a section header, its collapse chevron.</summary>
    public UIElement? Logo { get => logo; set { logo = value; Changed(nameof(Logo)); } }
    private string delay = "", delayTip = "", ext = "";
    private Brush? delayBrush;
    /// <summary>"D" or "EOD" (empty when real-time), its color and tooltip.</summary>
    public string Delay { get => delay; set { if (delay == value) return; delay = value; Changed(nameof(Delay)); } }
    public Brush? DelayBrush { get => delayBrush; set { delayBrush = value; Changed(nameof(DelayBrush)); } }
    public string DelayTip { get => delayTip; set { if (delayTip == value) return; delayTip = value; Changed(nameof(DelayTip)); } }
    /// <summary>"post 187.20": the pre- or post-market price, when the quote has one.</summary>
    public string Ext
    {
        get => ext;
        set { if (ext == value) return; ext = value; Changed(nameof(Ext)); Changed(nameof(ExtVisibility)); }
    }
    public Visibility ExtVisibility => ext.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    private string extChange = "";
    private Brush? extBrush;
    /// <summary>"+0.63%": the pre- or post-market price against the day's close, in the up / down color.</summary>
    public string ExtChange { get => extChange; set { if (extChange == value) return; extChange = value; Changed(nameof(ExtChange)); } }
    public Brush? ExtBrush { get => extBrush; set { extBrush = value; Changed(nameof(ExtBrush)); } }
    /// <summary>The tick flash's tint behind the row (null: none).</summary>
    public Brush? FlashBrush { get => flashBrush; set { flashBrush = value; Changed(nameof(FlashBrush)); } }
    public event PropertyChangedEventHandler? PropertyChanged;
    private void Changed(string n) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(n));
    /// <summary>What a screen reader says for the row (the list's automation name): the name, then the quote.</summary>
    public override string ToString() => IsSection ? Name : string.Join(" ", new[] { Name, Subtitle, Price, Change, Ext, ExtChange, DelayTip }.Where(t => t.Length > 0));
}

public sealed partial class MainWindow : Window
{
    /// <summary>The active chart (MainWindow.Grid.cs holds them all).</summary>
    private IntPtr chart;
    private readonly object chartLock = new();
    private readonly ObservableCollection<Row> rows = new();
    /// <summary>The chart types' saved names, in the type picker's order (it shows their labels).</summary>
    private readonly List<string> typeIds = new();
    private int loadToken;
    private bool dragging;
    private static readonly bool demo = Environment.GetEnvironmentVariable("CHARTIZER_DEMO") is { Length: > 0 };
    /// <summary>CHARTIZER_SCREENSHOT (the first window only): capture there once settled (Ci.cs), then quit.</summary>
    private readonly string? screenshot;

    private static string Env(string k, string fallback) => Environment.GetEnvironmentVariable(k) is { Length: > 0 } v ? v : fallback;
    private static string ConfigDir => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Chartizer");

    /// <summary>A window with its id and the snapshot it starts from (<paramref name="start"/>: a saved one, for a new
    /// window a copy of the active chart; null on a first launch). Debug hooks act on the first window only.</summary>
    private MainWindow(string id, JsonObject? start)
    {
        windowId = id;
        startGrid = start;
        var atStart = Main == null;
        OpenWindows.Add(this);
        screenshot = IsMainWindow ? Environment.GetEnvironmentVariable("CHARTIZER_SCREENSHOT") : null;
        // Debug hook CHARTIZER_DISMISS_LOG=<file>: a line per dialog that a click outside will close (LightDismiss.cs).
        if (Environment.GetEnvironmentVariable("CHARTIZER_DISMISS_LOG") is { Length: > 0 } dismissLog)
        {
            LightDismiss.Hooked = d => File.AppendAllText(dismissLog, $"hooked {(d.Title as string) ?? d.GetType().Name}\n");
            LightDismiss.Missed = d => File.AppendAllText(dismissLog, $"missed {(d.Title as string) ?? d.GetType().Name}\n");
        }
        InitializeComponent();
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleBar);
        // Keep the header's controls clear of the caption buttons (minimize, maximize, close).
        void Inset() => TitleBar.Padding = new Thickness(0, 0, AppWindow.TitleBar.RightInset / (Root.XamlRoot?.RasterizationScale ?? 1.0), 0);
        Root.Loaded += (_, _) => Inset();
        AppWindow.Changed += (_, e) => { if (e.DidSizeChange) Inset(); if (e.DidSizeChange || e.DidPositionChange) NoteFrame(); };
        PlaceWindow();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "chartizer.ico"));

        TrackActive();
        InitTabs();
        InitNotices();
        chart = Native.cz_chart_new(IsDark ? 1 : 0);
        InitGrid();
        Root.ActualThemeChanged += (_, _) => { foreach (var h in cells) Native.cz_chart_set_dark(h, IsDark ? 1 : 0); Canvas.Invalidate(); FillQuotes(null); ApplyWindowTheme(); };

        // The style page's types.
        foreach (var t in Cmd(new { cmd = "stylePage" })!["rows"]!.AsArray().First(r => (string?)r!["id"] == "type")!["options"]!.AsArray())
        {
            typeIds.Add((string)t!["value"]!);
            TypeBox.Items.Add((string?)t["title"]);
        }
        if (IsMainWindow) LoadChartSettings();
        else ApplyStartChart();
        LoadZoomWidths();
        LoadPrefs();
        var initialStudies = IsMainWindow ? Env("CHARTIZER_STUDIES", "") : "";
        if (initialStudies.Length > 0) Native.cz_chart_set_studies(chart, initialStudies);
        if (IsMainWindow && Env("CHARTIZER_SETTINGS", "") is { Length: > 0 } set)
            Native.Command(chart, new JsonObject { ["cmd"] = "applySettings", ["settings"] = JsonNode.Parse(set) }.ToJsonString());
        BuildIndicatorPicker();
        SyncStudiesMenu();
        speakSoon.Tick += (_, _) => Speak();
        // The saved chart type (settings' chartStyle), without saving it again.
        SyncTypeBox();

        // The header's controls fit beside the caption buttons at every width (the watchlist stays 300 wide: narrower,
        // a row with an after-hours line cut off its Chg%).
        Root.SizeChanged += (_, e) => FitHeader(e.NewSize.Width);
        // The quote's width changes with the price: the controls beside it fit again.
        HeaderEnd.SizeChanged += (_, e) => { if (e.PreviousSize.Width != e.NewSize.Width) QueueFit(); };
        InitTimeframes();
        BuildDrawTools();
        BuildCompare();
        BuildSearch();
        InitFeeds();
        Watchlist.ItemsSource = rows;
        LoadWatchlist();
        if (IsMainWindow) ApplyDebugWatchlistOps();
        if (IsMainWindow && Environment.GetEnvironmentVariable("CHARTIZER_POPUP") is { Length: > 0 })
        {
            // Desktop captures in CI: fill the (small) screen and stay above the runner's console.
            if (AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter op) { op.IsAlwaysOnTop = true; op.Maximize(); }
        }
        if (IsMainWindow && Environment.GetEnvironmentVariable("CHARTIZER_POPUP") is { Length: > 0 })
        {
            var popupHold = Ci.Hold();
            Root.Loaded += async (_, _) => { await Ci.Delay(1500); OpenDebugPopup(); popupHold.Dispose(); };
        }
        if (IsMainWindow) Ci.ReadyHook();
        StartGrid();

        var hover = (IsMainWindow ? Env("CHARTIZER_HOVER", "") : "").Split(',');
        if (hover.Length == 2 && double.TryParse(hover[0], out var hx) && double.TryParse(hover[1], out var hy))
            Native.cz_chart_hover(chart, hx, hy);

        // The quote stream, AI control, sync and the data sources are the app's: started once, whichever windows are open.
        if (atStart)
        {
            InitStream();
            InitControl();
            InitSync();
            InitDataSources();
        }
        InitReconnectBar();
        // Freed under the chart lock: a background load or event apply holding it finishes first, and any that comes
        // later finds the handle gone (the core ignores calls on freed charts).
        Closed += (_, _) => { WindowClosed(); lock (chartLock) foreach (var h in cells) Native.cz_chart_free(h); };
    }

    private bool IsDark => Root.ActualTheme == ElementTheme.Dark
        || (Root.ActualTheme == ElementTheme.Default && Application.Current.RequestedTheme == ApplicationTheme.Dark);

    // MARK: Watchlist

    private string watchlistJson = "";
    private static string WatchlistPath => Path.Combine(ConfigDir, "watchlists.json");

    private void LoadWatchlist()
    {
        var stored = ReadUser(WatchlistPath) ?? "";
        watchlistJson = Native.Watchlists(stored, Convert.ToHexString(Guid.NewGuid().ToByteArray()));
        if (stored.Length == 0) SaveWatchlist();
        ShowWatchlist();
    }

    private void SaveWatchlist()
    {
        Directory.CreateDirectory(ConfigDir);
        WriteUser(WatchlistPath, watchlistJson);
        NoteEdit();
        // The other windows show the same lists.
        foreach (var w in OpenWindows.Where(w => w != this))
        {
            w.watchlistJson = watchlistJson;
            w.ShowWatchlist();
        }
    }

    /// <summary>Rebuilds the rows and the list picker from watchlistJson.</summary>
    private void ShowWatchlist()
    {
        // The core's view (list_ui.rs): every section header, and the tickers outside collapsed ones (Index stays the
        // position in the full list).
        listView = ListCall("listView", new JsonObject { ["collapsed"] = CollapsedSections().DeepClone(), ["platform"] = "windows" });
        CurrentListId = (string?)listView?["id"] ?? "";
        CurrentListName = (string?)listView?["name"] ?? "";
        ListNames = (listView?["lists"] as JsonArray ?? new()).Select(l => ((string?)l!["id"] ?? "", (string?)l["name"] ?? "")).ToList();
        rows.Clear();
        foreach (var r in listView?["rows"] as JsonArray ?? new())
        {
            var (sym, index, folded) = ((string?)r!["symbol"] ?? "", (int)r["index"]!, (bool?)r["collapsed"] == true);
            rows.Add((string?)r["section"] is { } section
                ? new Row { Symbol = sym, Name = section, IsSection = true, Index = index, Logo = Chevron(folded) }
                : new Row { Symbol = sym, Name = (string?)r["display"] ?? sym, Index = index, Logo = Logo(sym) });
        }
        // The Portfolios list follows the saved portfolios: its rows have a menu but don't move.
        Watchlist.CanDragItems = Watchlist.CanReorderItems = (bool?)listView?["readOnly"] != true;
        EmptyList.Visibility = (int?)listView?["count"] == 0 ? Visibility.Visible : Visibility.Collapsed;
        (EmptyTitle.Text, EmptyText.Text) = ((string?)listView?["emptyTitle"] ?? "", (string?)listView?["emptyText"] ?? "");
        ListButton.Content = CurrentListName;
        ShowAddButton();
        BuildListStrip();
        FillQuotes(null);
        RefreshNames();
        ApplyFlags();
        SelectChartRow();
        RefreshQuotes();
    }

    /// <summary>The stream's last quotes, the same for every window.</summary>
    private static string? lastQuotes;
    private static Brush? lightFlat, darkFlat;

    /// <summary>A move's brush by the core's direction (format.rs quote_text): up green, down red, flat grey.</summary>
    private static Brush MoveBrush(int dir, bool dark)
    {
        if (dir != 0) return MoveBrush(dir);
        return dark ? darkFlat ??= HexBrush((string?)moveColors.Value?["flat"]?["dark"] ?? "")
                    : lightFlat ??= HexBrush((string?)moveColors.Value?["flat"]?["light"] ?? "");
    }

    /// <summary>The core's text for every quote in the last fetch (format.rs quote_text), by symbol.</summary>
    private JsonDocument? quoteText;

    private static string Str(JsonElement o, string k) => o.TryGetProperty(k, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
    private static int Dir(JsonElement o, string k) => o.TryGetProperty(k, out var v) && v.ValueKind == JsonValueKind.Number ? v.GetInt32() : 0;

    private void FillQuotes(string? json)
    {
        if (json != null) SourceLabelQuoted();
        json ??= lastQuotes;
        if (json == null) { ShowMissing(); return; }
        lastQuotes = json;
        using var doc = JsonDocument.Parse(json);
        quoteText?.Dispose();
        quoteText = JsonDocument.Parse(Native.Call("{\"fn\":\"quoteText\",\"quotes\":" + json + "}"));
        var dark = IsDark;
        foreach (var r in rows)
        {
            if (r.IsSection || !doc.RootElement.TryGetProperty(r.Symbol, out var q)) continue;
            // (rows are rebuilt on every edit; quotes are filled in again from the last fetch). A tick changes a few
            // quotes: the rows of the others are left as they are.
            var shown = (dark ? "d" : "l") + q.GetRawText();
            if (r.ShownQuote == shown) continue;
            r.ShownQuote = shown;
            // The core's text: price, day's change, and the pre- / post-market or overnight ("night") line when the feed has one.
            if (!quoteText!.RootElement.TryGetProperty(r.Symbol, out var t)) continue;
            r.Price = Str(t, "price");
            r.Change = Str(t, "change");
            r.ChangeBrush = MoveBrush(Dir(t, "dir"), dark);
            r.Ext = Str(t, "ext");
            r.ExtChange = Str(t, "extChange");
            r.ExtBrush = MoveBrush(Dir(t, "extDir"), dark);
        }
        ShowMissing();
        ShowTopQuote();
    }

    private void Watchlist_ItemClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is Row { IsSection: false } r) Load(r.Symbol, null);
        else if (e.ClickedItem is Row { IsSection: true } s) ToggleCollapsed(s.Name);
    }

    // MARK: Chart

    private bool drawDemoDone;
    private bool screenshotScheduled;

    /// <summary>Counts the symbols and timeframes picked in the window.</summary>
    private int pickToken;

    private async void Load(string? symbol, string? interval)
    {
        var token = ++loadToken;
        shownLegendRows = null;
        Legend.Text = (string?)Call(new { fn = "windowTitle", symbol = symbol ?? Native.Symbol(chart), interval = interval ?? Native.Interval(chart) })?["loading"] ?? "";
        var picked = symbol != null || interval != null;
        var pick = picked ? ++pickToken : 0;
        var h = chart;
        var part = await Ci.Run(() => Native.Load(chartLock, h, symbol ?? "", interval ?? "", demo));
        // Another symbol or timeframe was picked for this chart meanwhile: that load finishes it.
        if (part.Stale) return;
        var at = cells.IndexOf(h);
        RestoreZoom(at);
        // Linked charts follow the one that changed, which may no longer be the active one; a later pick in the window wins.
        if (at >= 0 && picked && pick == pickToken) EditWindow(new JsonObject { ["op"] = "follow", ["cell"] = at });
        // Another chart of the grid was made the active one: this one is done, the header and panels are the other's.
        if (h != chart)
        {
            Canvas.Invalidate();
            if (!demo) _ = LoadRest(h, part.More);
            return;
        }
        if (token != loadToken) return;
        ShowLoadError(h, part);
        if (part.Error != null && screenshot != null) await Ci.Run(() => Native.Load(chartLock, h, "", "", true));
        ShowLegend();
        SyncTypeBox();
        // The window's title ("NVDA · D"), as the taskbar and list_tabs show it.
        AppWindow.Title = (string?)Call(new { fn = "windowTitle", symbol = Native.Symbol(chart), interval = Native.Interval(chart) })?["text"] ?? "";
        ShowTopQuote();
        SelectChartRow();
        // The chart's symbol with its logo over the search box (the Mac's symbol button).
        ShowSymbolChip();
        SyncPanelButtons();
        if (tabGroup != null) RefreshTabStrips();
        Canvas.Invalidate();
        // The chart's symbol is kept live whether or not the watchlist has it.
        RefreshQuotes();
        // Demo data has no fetched events: generated ones for the new bars, as at start (the same as Linux).
        if (demo) { lock (chartLock) CommandOn(chart, new { cmd = "demoEvents" }); Canvas.Invalidate(); }
        else _ = LoadRest(chart, part.More);
        RefreshDrawTools();
        RefreshCompares();
        SyncFeedButton();
        BuildIntervalChips();
        if (!drawDemoDone && !IsMainWindow) { drawDemoDone = true; SaveGrid(); ResetUndoBase(); }
        if (!drawDemoDone) { drawDemoDone = true; SaveGrid(); await Ci.Delay(300); DrawDemoIfAsked(); EventsDebug(); ScaleDebug(); FlashDebug(); SettingsBundleDebug(); ZoomDebug(); SeriesDebug(); ResetUndoBase(); UndoDebug(); KeysDebug(); }
        if (IsMainWindow) Ci.MarkLoaded();
        if (screenshot != null && !screenshotScheduled)
        {
            // Once settled (Ci.cs: the loads and debug hooks started by this one done, then a second without any).
            screenshotScheduled = true;
            await Ci.Settled(1000, 60000);
            await SaveScreenshot(screenshot);
            Application.Current.Exit();
        }
    }

    /// <summary>Why the active chart's bars didn't come, over the ones it still shows (a chart without any draws the message
    /// itself); gone once they do.</summary>
    private void ShowLoadError(IntPtr h, Native.Loaded part)
    {
        if (!part.Bars) return;
        if (part.Error != null && cells.Contains(h)) failed[h] = part.Error;
        else failed.Remove(h);
        if (h == chart) ShowFailed();
    }

    /// <summary>Each chart's reason, until its bars come.</summary>
    private readonly Dictionary<IntPtr, string> failed = new();

    private void ShowFailed()
    {
        Error.Message = failed.GetValueOrDefault(chart) ?? "";
        Error.IsOpen = Error.Message.Length > 0 && Cmd(new { cmd = "viewTimes" })?["start"] != null;
    }

    private void Canvas_Draw(CanvasControl sender, CanvasDrawEventArgs args)
    {
        PaintGrid(sender, args.DrawingSession);
        if (!speakSoon.IsEnabled) speakSoon.Start();
    }

    /// <summary>What a screen reader says of the chart (session.rs `spoken`), at most once a second as it changes.</summary>
    private readonly DispatcherTimer speakSoon = new() { Interval = TimeSpan.FromSeconds(1) };

    private void Speak()
    {
        speakSoon.Stop();
        AutomationNameOf(Canvas, (string?)Cmd(new { cmd = "spoken" })?["text"] ?? "");
    }

    private void Canvas_PointerMoved(object sender, PointerRoutedEventArgs e)
    {
        var raw = e.GetCurrentPoint(Canvas).Position;
        if (DividerMove(raw)) return;
        var p = Local(raw);
        if (fingers.ContainsKey(e.Pointer.PointerId)) fingers[e.Pointer.PointerId] = p;
        // The crosshair shows in the chart under the pointer.
        if (cells.Count > 1 && !dragging)
        {
            var under = CellAt(raw);
            lock (chartLock)
                for (var i = 0; i < cells.Count; i++)
                    if (i != active) Native.cz_chart_hover(cells[i], i == under ? raw.X - frames[i].X : -1, i == under ? raw.Y - frames[i].Y : -1);
            if (under != active) { lock (chartLock) Native.cz_chart_hover(chart, -1, -1); SetChartCursor(null); Canvas.Invalidate(); return; }
        }
        if (!Monitor.TryEnter(chartLock)) return;
        try
        {
            if (pinch is { } z) Cmd(new { cmd = "pinch", x = z.X, y = z.Y, magnification = Spread() / z.Spread });
            if (dragging) { Cmd(new { cmd = "pointerMove", x = p.X, y = p.Y }); SyncScaleButtons(); }
            else SetChartCursor((string?)Cmd(new { cmd = "cursorAt", x = p.X, y = p.Y })?["cursor"]);
            Native.cz_chart_hover(chart, p.X, p.Y);
            ShowLegend();
        }
        finally { Monitor.Exit(chartLock); }
        Canvas.Invalidate();
    }

    private void Canvas_PointerExited(object sender, PointerRoutedEventArgs e)
    {
        if (!dragging)
        {
            lock (chartLock)
            {
                Native.cz_chart_hover(chart, -1, -1);
                ShowLegend();
            }
            Canvas.Invalidate();
        }
    }

    /// <summary>The fingers on the chart, and two of them as a pinch: where it began and how far apart they were.</summary>
    private readonly Dictionary<uint, Windows.Foundation.Point> fingers = new();
    private (double X, double Y, double Spread)? pinch;

    private double Spread()
    {
        var f = fingers.Values.ToArray();
        return f.Length < 2 ? 1 : Math.Max(1, Math.Sqrt(Math.Pow(f[0].X - f[1].X, 2) + Math.Pow(f[0].Y - f[1].Y, 2)));
    }

    /// <summary>What the pointer does on the chart is the core's (pointer.rs); this passes it on and does what the
    /// answer asks: the chart's settings saved, its zoom and margin saved once the person stops, an event's card.</summary>
    private void Canvas_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        var p = e.GetCurrentPoint(Canvas);
        var touch = e.Pointer.PointerDeviceType != Microsoft.UI.Input.PointerDeviceType.Mouse;
        if (!p.Properties.IsLeftButtonPressed && !touch) return;
        if (DividerPress(p.Position, e)) return;
        if (fingers.Count == 0) Activate(CellAt(p.Position));
        var at = Local(p.Position);
        Canvas.CapturePointer(e.Pointer);
        if (touch) fingers[e.Pointer.PointerId] = at;
        if (fingers.Count == 2)
        {
            var f = fingers.Values.ToArray();
            pinch = ((f[0].X + f[1].X) / 2, (f[0].Y + f[1].Y) / 2, Spread());
        }
        if (fingers.Count > 1) return;
        dragging = true;
        press = at;
        Cmd(new { cmd = "pointerDown", x = at.X, y = at.Y, touch });
    }

    private Windows.Foundation.Point press;

    private void Canvas_PointerReleased(object sender, PointerRoutedEventArgs e)
    {
        if (DividerRelease(e)) return;
        Canvas.ReleasePointerCapture(e.Pointer);
        var pinched = pinch != null;
        fingers.Remove(e.Pointer.PointerId);
        if (pinched && fingers.Count < 2) { pinch = null; AfterPointer(Cmd(new { cmd = "pinchEnd" })); }
        if (!dragging || (pinched && fingers.Count > 0)) return;
        dragging = false;
        var touch = e.Pointer.PointerDeviceType != Microsoft.UI.Input.PointerDeviceType.Mouse;
        var r = Cmd(new { cmd = "pointerUp" });
        AfterPointer(r);
        if ((bool?)r?["moved"] != true && !pinched) AfterPointer(Cmd(new { cmd = "click", x = press.X, y = press.Y, touch }));
    }

    private void AfterPointer(JsonNode? r)
    {
        if ((bool?)r?["save"] == true) { SaveChartSettings(); SyncScaleButtons(); }
        if ((bool?)r?["zoom"] == true || (bool?)r?["margin"] == true) NoteView();
        if (r?["event"] is JsonObject spot) EventCard(spot);
        ShowLegend();
        RefreshDrawTools();
        Canvas.Invalidate();
    }

    private void Canvas_PointerWheelChanged(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(Canvas);
        Activate(CellAt(pt.Position));
        var notches = pt.Properties.MouseWheelDelta / 120.0;
        var sideways = pt.Properties.IsHorizontalMouseWheel;
        AfterPointer(Cmd(new { cmd = "wheel", dx = sideways ? -notches : 0, dy = sideways ? 0 : notches }));
        e.Handled = true;
    }

    private void Canvas_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        if (DividerEven(e.GetPosition(Canvas))) return;
        var p = Local(e.GetPosition(Canvas));
        AfterPointer(Cmd(new { cmd = "doubleClick", x = p.X, y = p.Y }));
    }

    // MARK: Controls

    private void TypeBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (syncingHeader) return;
        if (TypeBox.SelectedIndex >= 0) EditStyle("type", typeIds[TypeBox.SelectedIndex]);
    }

    // MARK: Screenshots (debug hook CHARTIZER_SCREENSHOT)

    private async Task SaveScreenshot(string path)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(path))!);
        // What the header holds (CI: which controls show, e.g. the Feed button and the perpetual's line).
        File.WriteAllText(path + ".header.txt", string.Join("\n", Controls.Children.OfType<FrameworkElement>().Select(c =>
            $"{c.Name}|{c.GetType().Name}|{c.Visibility}|{c.ActualWidth:0}|{(c as ContentControl)?.Content as string ?? (c as TextBlock)?.Text}"))
            + $"\nsymbol={Native.Symbol(chart)}");
        // The chart alone, rendered offscreen at 2x.
        var w = (float)Canvas.ActualWidth; var h = (float)Canvas.ActualHeight;
        using (var target = new CanvasRenderTarget(CanvasDevice.GetSharedDevice(), w, h, 192))
        {
            using (var ds = target.CreateDrawingSession())
            {
                string ops;
                lock (chartLock) ops = Native.Render(chart, w, h);
                ChartPainter.Paint(ds, target, ops);
            }
            await target.SaveAsync(Path.ChangeExtension(path, ".chart.png"));
        }
        // The whole window. Mica isn't part of a XAML capture, so the capture gets the solid color Mica falls back to.
        try
        {
            Root.Background = (Brush)Application.Current.Resources["SolidBackgroundFillColorBaseBrush"];
            await Task.Delay(300);
            var rtb = new RenderTargetBitmap();
            await rtb.RenderAsync(Root);
            var pixels = await rtb.GetPixelsAsync();
            using var stream = new InMemoryRandomAccessStream();
            var enc = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
            enc.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, (uint)rtb.PixelWidth, (uint)rtb.PixelHeight, 96, 96, pixels.ToArray());
            await enc.FlushAsync();
            stream.Seek(0);
            var bytes = new byte[stream.Size];
            await stream.AsStream().ReadAsync(bytes);
            await File.WriteAllBytesAsync(path, bytes);
        }
        catch (Exception ex)
        {
            await File.WriteAllTextAsync(path + ".error.txt", ex.ToString());
        }
    }
}
