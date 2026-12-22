using System.Numerics;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.Graphics.Canvas;
using Microsoft.Graphics.Canvas.Text;
using Microsoft.Graphics.Canvas.UI.Xaml;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;

namespace Chartizer;

/// <summary>Several charts in the window and saved layouts: the core's window (window.rs) drawn here. Every chart is a core
/// session; <c>chart</c> is the active one, which the header, the watchlist and the drawing tools act on. All of them
/// draw into the one canvas at their frames; a press or wheel on another chart makes it active.</summary>
public sealed partial class MainWindow
{
    private const double Gap = 4;
    private readonly List<IntPtr> cells = new();
    /// <summary>The grid's shape, the active chart, what the charts follow, the dividers' places (window.rs `Window`), as
    /// the core's last answer has it.</summary>
    private JsonObject grid = new();
    private int active => (int?)grid["active"] ?? 0;
    private bool watchlistShown => (bool?)grid["showWatchlist"] != false;
    private List<Windows.Foundation.Rect> frames = new();
    private JsonNode? dividerDrag;
    private bool dividerVertical;
    private double dividerStart;
    private double dividerLast;
    private readonly Dictionary<IntPtr, string> cellOps = new();
    private bool syncingHeader;

    private static string LayoutsPath => System.IO.Path.Combine(ConfigDir, "layouts.json");
    private static string GridPath => System.IO.Path.Combine(ConfigDir, "grid.json");
    private string layoutsFile = "";

    private static JsonNode? Call(object o) => JsonNode.Parse(Native.Call(JsonSerializer.Serialize(o)));

    private static readonly JsonNode? Words = Call(new { fn = "words", platform = "windows" });

    /// <summary>A label, tooltip or prompt from the core's table (words.rs), the same words in every app.</summary>
    internal static string W(string key) => (string?)Words?[key] ?? "";

    /// <summary>A text with a name in it.</summary>
    internal static string W(string key, string? name) => W(key).Replace("{name}", name ?? "");

    private static JsonNode? CommandOn(IntPtr h, object o) => JsonNode.Parse(Native.Command(h, JsonSerializer.Serialize(o)));

    private void InitGrid()
    {
        cells.Add(chart);
        grid = Detached(WindowCall(new JsonObject { ["op"] = "activate", ["cell"] = 0 })["grid"]);
        layoutsFile = ReadUser(LayoutsPath) ?? "";
        LegendPanel.SizeChanged += (_, _) => Canvas.Invalidate();
    }

    private static JsonObject Detached(JsonNode? o) => o?.DeepClone() as JsonObject ?? new JsonObject();

    /// <summary>A read or edit of the window in the core (window.rs `Window::call`), on its charts; `cells` comes back as
    /// the edit left it.</summary>
    private JsonObject WindowCall(JsonObject q)
    {
        q["grid"] = grid.DeepClone();
        q["window"] = WindowNumber;
        lock (chartLock) return JsonNode.Parse(Native.Window(cells, q.ToJsonString())) as JsonObject ?? new JsonObject { ["error"] = W("noAnswer") };
    }

    /// <summary>Runs an edit of the window, then loads, saves and shows what came of it. Answers {"error"}, a name the edit
    /// asks for ("ask") or an AI-control command's "result".</summary>
    private JsonObject EditWindow(JsonObject op)
    {
        FlushView();
        var (was, shown) = (cells.ToList(), watchlistShown);
        var r = WindowCall(op);
        if (r["grid"] is not JsonObject g) return r;
        grid = Detached(g);
        foreach (var h in was.Except(cells)) { cellOps.Remove(h); cellSourceBottom.Remove(h); cellLegends.Remove(h); keptClear.Remove(h); failed.Remove(h); }
        // The message is about the chart it is under.
        if (chart != cells[active]) { chart = cells[active]; ShowFailed(); }
        if (watchlistShown != shown) ShowWatchlistPanel();
        if ((string?)r["file"] is { } file)
        {
            ShareLayouts(file);
            Directory.CreateDirectory(ConfigDir);
            WriteUser(LayoutsPath, file);
            NoteEdit();
        }
        var load = (r["load"] as JsonArray ?? new JsonArray()).Select(k => (int)k!).ToList();
        if (r["prefs"] is JsonObject prefs)
        {
            // A layout was applied: what it hides and its order are saved, and what its indicators need is fetched.
            WriteKeys(prefs);
            // Every window's charts take the hours; hidden parts and order are the active chart's.
            if (prefs["chart.eth"] is JsonValue eth) ApplyPrefsAll(new JsonObject { ["chart.eth"] = eth.DeepClone() });
            SaveChartSettings();
            if (!load.Contains(active)) LoadExtras();
        }
        foreach (var i in load) LoadCell(i);
        if (load.Contains(active) && restored) SaveChartSettings();
        SaveGrid();
        Canvas.Invalidate();
        DispatcherQueue.TryEnqueue(SyncHeader);
        return r;
    }

    private List<Windows.Foundation.Rect> Frames(double w, double h)
    {
        var n = cells.Count;
        var f = Call(new JsonObject { ["fn"] = "gridFrames", ["preset"] = grid["preset"]?.DeepClone(), ["w"] = w, ["h"] = h, ["gap"] = n > 1 ? Gap : 0, ["outer"] = grid["outer"]?.DeepClone(), ["inner"] = grid["inner"]?.DeepClone() })?.AsArray();
        return f?.Select(r => new Windows.Foundation.Rect((double)r![0]!, (double)r[1]!, Math.Max(1, (double)r[2]!), Math.Max(1, (double)r[3]!))).ToList()
            ?? new() { new(0, 0, w, h) };
    }

    /// <summary>The other cells' legend lines (made once): each one line, cut with an ellipsis at its chart's price axis.</summary>
    private static readonly CanvasTextFormat CellLegendFormat = new()
    {
        FontFamily = "Segoe UI Variable Text", FontSize = 12, WordWrapping = CanvasWordWrapping.NoWrap,
        TrimmingGranularity = CanvasTextTrimmingGranularity.Character, TrimmingSign = CanvasTrimmingSign.Ellipsis,
    };

    /// <summary>The price axis' width (the core's, known once the chart is drawn): a legend stops before it.</summary>
    private double axisWidth;

    /// <summary>Where the source label's bottom sits above each chart's bottom edge (core sourceLabelBottom), by chart.</summary>
    private readonly Dictionary<IntPtr, double> cellSourceBottom = new();
    private double sourceBottom = 46, plotTop;

    /// <summary>How far into its chart a legend line at `top` starts: `inset`, or clear of the drawing tools beside it
    /// (the core's rule).</summary>
    private double LegendLeft(Windows.Foundation.Rect f, double top, double height, double inset = 12)
    {
        return (double?)Cmd(new { cmd = "legendInset", tools = ToolsBox(), x = f.X, @base = inset, top, height })?["left"] ?? inset;
    }

    /// <summary>The drawing tools' box in the chart area (vertically centred at its left edge), if they show.</summary>
    private object? ToolsBox()
    {
        var (w, h) = (toolRailHost?.ActualWidth ?? 0, toolRailHost?.ActualHeight ?? 0);
        return w > 0 ? new { x = toolRailHost!.Margin.Left, y = (ChartGrid.ActualHeight - h) / 2, w, h } : null;
    }

    /// <summary>Another chart's legend (the core's legendLines), each line cut with an ellipsis at the price axis.</summary>
    private void DrawCellLegend(CanvasDrawingSession ds, IntPtr cell, Windows.Foundation.Rect f)
    {
        JsonNode? v;
        lock (chartLock) v = CommandOn(cell, new { cmd = "legendLines", x = f.X, y = f.Y, tools = ToolsBox(), folded = LegendFolded });
        var plain = IsDark ? Microsoft.UI.Colors.Gainsboro : Microsoft.UI.Colors.DimGray;
        var box = Windows.Foundation.Rect.Empty;
        foreach (var l in v?["lines"] as JsonArray ?? new JsonArray())
        {
            var runs = (l?["runs"] as JsonArray ?? new JsonArray()).ToList();
            var texts = runs.Select((r, k) => (k > 0 ? "  " : "") + ((string?)r?[0] ?? "")).ToList();
            using var line = new CanvasTextLayout(ds, string.Concat(texts), CellLegendFormat, (float)(double)l!["width"]!, 20);
            for (int k = 0, at = 0; k < runs.Count; at += texts[k++].Length)
            {
                var c = (string?)runs[k]?[1] is { } hex ? ParseColor(hex) : plain;
                if ((bool?)runs[k]?[2] == true) c.A = (byte)((string?)runs[k]?[1] is null ? 160 : 90);
                if (texts[k].Length > 0) line.SetColor(at, texts[k].Length, c);
            }
            ds.DrawTextLayout(line, (float)(double)l["x"]!, (float)((double)l["y"]! - 8), plain);
            box.Union(new Windows.Foundation.Rect((double)l["x"]!, (double)l["y"]! - 8, line.LayoutBounds.Width, 16));
        }
        cellLegends[cell] = box.IsEmpty ? default : box;
    }

    /// <summary>Where each other chart's legend was last drawn, in its own coordinates.</summary>
    private readonly Dictionary<IntPtr, Windows.Foundation.Rect> cellLegends = new();
    /// <summary>What the core last heard covers each chart.</summary>
    private readonly Dictionary<IntPtr, string> keptClear = new();

    /// <summary>Tells the core what covers chart <paramref name="i"/> at <paramref name="f"/> (its legend, the drawing tools):
    /// labels keep clear of it.</summary>
    private void KeepClear(int i, Windows.Foundation.Rect f)
    {
        var legend = i == active
            ? new Windows.Foundation.Rect(LegendPanel.Margin.Left - f.X, LegendPanel.Margin.Top - f.Y, LegendPanel.ActualWidth, LegendPanel.ActualHeight)
            : cellLegends.GetValueOrDefault(cells[i]);
        var boxes = new List<double[]> { new[] { Math.Round(legend.X), Math.Round(legend.Y), Math.Ceiling(legend.Width), Math.Ceiling(legend.Height) } };
        if (toolRailHost is { ActualWidth: > 0 } rail)
            boxes.Add(new[] { Math.Round(rail.Margin.Left - f.X), Math.Round((ChartGrid.ActualHeight - rail.ActualHeight) / 2 - f.Y), Math.Ceiling(rail.ActualWidth), Math.Ceiling(rail.ActualHeight) });
        var text = JsonSerializer.Serialize(new { cmd = "keepouts", boxes });
        if (keptClear.GetValueOrDefault(cells[i]) == text) return;
        keptClear[cells[i]] = text;
        Native.Command(cells[i], text);
    }

    // MARK: Charts with a timeframe of their own

    private readonly List<(int Cell, Button Button)> pins = new();

    /// <summary>The mark in the corner of each chart with a timeframe of its own (window.rs `marks`); a click goes back to the
    /// shared one.</summary>
    private void ShowPins()
    {
        foreach (var (_, b) in pins) ChartGrid.Children.Remove(b);
        pins.Clear();
        if (cells.Count < 2) return;
        var marks = WindowCall(new JsonObject { ["op"] = "marks" })["result"] as JsonArray ?? new JsonArray();
        for (var i = 0; i < marks.Count; i++)
        {
            if (marks[i] is not JsonObject m) continue;
            var cell = i;
            void Back() => EditWindow(new JsonObject { ["op"] = "interval", ["cell"] = cell });
            var accent = (Brush)Application.Current.Resources["AccentTextFillColorPrimaryBrush"];
            var b = new Button
            {
                Content = new StackPanel
                {
                    Orientation = Orientation.Horizontal, Spacing = 3,
                    Children = { new FontIcon { Glyph = "\uE718", FontSize = 9, Foreground = accent }, new TextBlock { Text = (string?)m["label"], FontSize = 11, Foreground = accent } },
                },
                Padding = new Thickness(7, 1, 7, 2), MinWidth = 0, MinHeight = 0, CornerRadius = new CornerRadius(10),
                HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Bottom,
                Background = (Brush)Application.Current.Resources["AcrylicInAppFillColorDefaultBrush"],
            };
            ToolTipService.SetToolTip(b, (string?)m["tooltip"]);
            AutomationNameOf(b, (string?)m["item"] ?? "");
            b.Click += (_, _) => Back();
            var back = new MenuFlyoutItem { Text = (string?)m["item"] };
            back.Click += (_, _) => Back();
            b.ContextFlyout = new MenuFlyout { Items = { back } };
            pins.Add((cell, b));
            ChartGrid.Children.Add(b);
        }
        PlacePins();
    }

    private void PlacePins()
    {
        foreach (var (i, b) in pins)
            if (i < frames.Count) b.Margin = new Thickness(frames[i].X + 6, 0, 0, Math.Max(0, ChartGrid.ActualHeight - frames[i].Bottom) + 3);
    }

    /// <summary>The active chart's place in the chart area.</summary>
    private Windows.Foundation.Rect ActiveFrame() =>
        cells.Count > 1 && active < frames.Count ? frames[active] : new Windows.Foundation.Rect(0, 0, ChartGrid.ActualWidth, ChartGrid.ActualHeight);

    /// <summary>Draws every chart at its frame; the active one is outlined when there are several.</summary>
    private void PaintGrid(CanvasControl sender, CanvasDrawingSession ds)
    {
        var before = frames;
        frames = Frames(sender.ActualWidth, sender.ActualHeight);
        // The legend and the source label follow the active chart when the frames move (a resize, a divider drag).
        if (!before.SequenceEqual(frames)) DispatcherQueue.TryEnqueue(() => PlaceLegend());
        SyncCharts();
        for (var i = 0; i < cells.Count && i < frames.Count; i++)
        {
            var f = frames[i];
            if (Monitor.TryEnter(chartLock))
            {
                try
                {
                    KeepClear(i, f);
                    cellOps[cells[i]] = Native.Render(cells[i], f.Width, f.Height);
                    var parts = CommandOn(cells[i], new { cmd = "parts", w = f.Width, h = f.Height });
                    axisWidth = (double?)parts?["axis"] ?? 0;
                    // Where the source label sits: on the price chart, above indicator panes and the time axis (core
                    // Chart::source_label_bottom at this size).
                    var sb = (double?)parts?["sourceLabelBottom"] ?? 46;
                    cellSourceBottom[cells[i]] = sb;
                    // The price chart's top (the legend's place) moves when a pane goes above or below it.
                    var pt = (double?)parts?["plot"]?[1] ?? 0;
                    if (i == active && (Math.Abs(sb - sourceBottom) > 0.5 || Math.Abs(pt - plotTop) > 0.5)) { sourceBottom = sb; plotTop = pt; DispatcherQueue.TryEnqueue(() => PlaceLegend()); }
                }
                finally { Monitor.Exit(chartLock); }
            }
            ds.Transform = Matrix3x2.CreateTranslation((float)f.X, (float)f.Y);
            using (ds.CreateLayer(1, new Windows.Foundation.Rect(0, 0, f.Width, f.Height)))
            {
                ChartPainter.Paint(ds, sender, cellOps.GetValueOrDefault(cells[i], "[]"));
                if (i != active && cells.Count > 1)
                {
                    DrawCellLegend(ds, cells[i], f);
                    string sym;
                    lock (chartLock) sym = Native.Symbol(cells[i]);
                    DrawCellSource(ds, sym, f, cellSourceBottom.GetValueOrDefault(cells[i], 46));
                }
            }
        }
        ds.Transform = Matrix3x2.Identity;
        if (cells.Count > 1 && active < frames.Count)
        {
            var f = frames[active];
            var accent = (Windows.UI.Color)Application.Current.Resources["SystemAccentColor"];
            ds.DrawRectangle((float)f.X + 1, (float)f.Y + 1, (float)f.Width - 2, (float)f.Height - 2, accent, 2);
        }
    }

    private double? lastSyncTime;

    /// <summary>Keeps the charts in step (the core's sync_grid): the others show a line at the time under the pointer
    /// and, with time-range sync, the dates the active chart shows.</summary>
    private void SyncCharts()
    {
        if (cells.Count <= 1 || !Monitor.TryEnter(chartLock)) return;
        try
        {
            var t = Native.GridSync(cells.ToArray(), active, (bool?)grid["sync"]?["crosshair"] == true, (bool?)grid["sync"]?["time"] == true);
            // The source's time comes from its last drawn size: draw once more when it changed.
            if (t != lastSyncTime) { lastSyncTime = t; DispatcherQueue.TryEnqueue(() => Canvas.Invalidate()); }
        }
        finally { Monitor.Exit(chartLock); }
    }

    // MARK: Dividers

    private JsonObject GridCall(string fn) => new()
    {
        ["fn"] = fn, ["preset"] = grid["preset"]?.DeepClone(), ["w"] = Canvas.ActualWidth, ["h"] = Canvas.ActualHeight, ["gap"] = Gap,
        ["outer"] = grid["outer"]?.DeepClone(), ["inner"] = grid["inner"]?.DeepClone(),
    };

    private void TakeShares(JsonNode? s)
    {
        if (s is JsonObject) foreach (var k in new[] { "outer", "inner" }) grid[k] = s[k]?.DeepClone();
    }

    private JsonNode? DividerAt(Windows.Foundation.Point p)
    {
        if (cells.Count <= 1) return null;
        var o = GridCall("gridDivider");
        o["x"] = p.X; o["y"] = p.Y; o["slop"] = Gap / 2 + 3;
        return Call(o);
    }

    /// <summary>"resize" (between panes or charts, up and down), "resizeSideways", "hand" (an event bubble) or null.</summary>
    private void SetChartCursor(string? kind)
    {
        // UIElement.ProtectedCursor is protected: set through reflection on the canvas.
        try
        {
            Microsoft.UI.Input.InputSystemCursorShape? shape = kind switch
            {
                "resize" => Microsoft.UI.Input.InputSystemCursorShape.SizeNorthSouth,
                "resizeSideways" => Microsoft.UI.Input.InputSystemCursorShape.SizeWestEast,
                "hand" => Microsoft.UI.Input.InputSystemCursorShape.Hand,
                _ => null,
            };
            var cursor = shape is { } at ? Microsoft.UI.Input.InputSystemCursor.Create(at) : null;
            typeof(UIElement).GetProperty("ProtectedCursor", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance)?.SetValue(Canvas, cursor);
        }
        catch (Exception) { }
    }

    /// <summary>A press on a divider starts moving it (true: the press is the divider's).</summary>
    private bool DividerPress(Windows.Foundation.Point p, Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
    {
        if (DividerAt(p) is not JsonObject hit) return false;
        dividerDrag = hit["divider"]!.DeepClone();
        dividerVertical = (bool?)hit["vertical"] == true;
        dividerStart = dividerVertical ? p.X : p.Y;
        dividerLast = 0;
        Canvas.CapturePointer(e.Pointer);
        return true;
    }

    private bool DividerMove(Windows.Foundation.Point p)
    {
        if (dividerDrag == null)
        {
            if (dragging || DividerAt(p) is not JsonObject h) return false;
            SetChartCursor((bool?)h["vertical"] == true ? "resizeSideways" : "resize");
            return true;
        }
        var along = (dividerVertical ? p.X : p.Y) - dividerStart;
        var o = GridCall("gridDrag");
        o["divider"] = dividerDrag.DeepClone();
        o["delta"] = along - dividerLast;
        dividerLast = along;
        TakeShares(Call(o));
        PlaceLegend();
        Canvas.Invalidate();
        return true;
    }

    private bool DividerRelease(Microsoft.UI.Xaml.Input.PointerRoutedEventArgs e)
    {
        if (dividerDrag == null) return false;
        dividerDrag = null;
        Canvas.ReleasePointerCapture(e.Pointer);
        SaveGrid();
        return true;
    }

    /// <summary>A double-click on a divider evens out its row (or the rows).</summary>
    private bool DividerEven(Windows.Foundation.Point p)
    {
        if (DividerAt(p) is not JsonObject hit) return false;
        var o = GridCall("gridEven");
        o["divider"] = hit["divider"]!.DeepClone();
        TakeShares(Call(o));
        SaveGrid();
        Canvas.Invalidate();
        return true;
    }

    private int CellAt(Windows.Foundation.Point p)
    {
        for (var i = 0; i < frames.Count && i < cells.Count; i++) if (frames[i].Contains(p)) return i;
        return active;
    }

    /// <summary>A point of the canvas in the active chart's coordinates.</summary>
    private Windows.Foundation.Point Local(Windows.Foundation.Point p)
    {
        if (cells.Count <= 1 || active >= frames.Count) return p;
        return new(p.X - frames[active].X, p.Y - frames[active].Y);
    }

    /// <summary>Makes chart <paramref name="i"/> the active one and brings the header and panels in step with it.</summary>
    private void Activate(int i)
    {
        if (i == active || i < 0 || i >= cells.Count) return;
        lock (chartLock) Native.cz_chart_hover(chart, -1, -1);
        EditWindow(new JsonObject { ["op"] = "activate", ["cell"] = i });
        SyncHeader();
        ResetUndoBase();
    }

    private void SyncHeader()
    {
        syncingHeader = true;
        BuildIntervalChips();
        SyncTypeBox();
        syncingHeader = false;
        ShowLegend();
        SyncStudiesMenu();
        RefreshCompares();
        RefreshDrawTools();
        SyncFeedButton();
        ShowPins();
        PlaceLegend();
        Canvas.Invalidate();
    }

    private void PlaceLegend()
    {
        var grid = cells.Count > 1 && active < frames.Count;
        var f = ActiveFrame();
        // Within the active chart, left of its price axis (the legend line ellipsizes), clear of the drawing strip.
        var left = f.X + LegendLeft(f, 8 + f.Y + Math.Max(0, plotTop), Math.Max(20, LegendPanel.ActualHeight));
        // The panes moved with the frame or the price chart.
        ShowLegend();
        PlacePaneLines();
        PlacePins();
        // At the price chart's top, below any indicator pane moved above it (as on the Mac).
        LegendPanel.Margin = new Thickness(left, 8 + f.Y + Math.Max(0, plotTop), 0, 0);
        LegendPanel.MaxWidth = f.Width > 0 ? Math.Max(0, f.Width - (left - f.X) - axisWidth) : double.PositiveInfinity;
        // The source label: bottom left of the active chart's price chart, above indicator panes, the time axis and
        // the lowest row of event bubbles (a grid's other charts draw theirs, DrawCellSource).
        if (sourceBadge != null)
            sourceBadge.Margin = grid
                ? new Thickness(f.X < 1 ? 56 : f.X + 12, 0, 0, Math.Max(0, ChartGrid.ActualHeight - f.Bottom) + sourceBottom)
                : new Thickness(56, 0, 0, sourceBottom);
    }

    /// <summary>A grid's other charts' source labels by symbol, with when each was read (Environment.TickCount64).</summary>
    private readonly Dictionary<string, (string? Label, long At)> cellSources = new();
    private static readonly CanvasTextFormat CellSourceFormat = new()
    {
        FontFamily = "Segoe UI Variable Text", FontSize = 12, WordWrapping = CanvasWordWrapping.NoWrap,
        TrimmingGranularity = CanvasTextTrimmingGranularity.Character, TrimmingSign = CanvasTrimmingSign.Ellipsis,
    };

    /// <summary>The source label of a grid's other chart (the core's source::label, no network: what served its last
    /// poll), read at most once a second per symbol however often the grid paints.</summary>
    private string? CellSourceLabel(string symbol)
    {
        var now = Environment.TickCount64;
        if (cellSources.TryGetValue(symbol, out var c) && now - c.At < 1000) return c.Label;
        if (cellSources.Count > 64) cellSources.Clear();
        var label = (string?)Call(new { fn = "sourceLabel", symbol })?["label"];
        cellSources[symbol] = (label, now);
        return label;
    }

    /// <summary>A grid's other chart's source label where the active one's badge sits: bottom left of the price chart,
    /// <paramref name="bottom"/> above the chart's bottom edge (core sourceLabelBottom: above indicator panes, the time
    /// axis and the lowest row of event bubbles), clear of the drawing strip at the area's left edge.</summary>
    private void DrawCellSource(CanvasDrawingSession ds, string symbol, Windows.Foundation.Rect f, double bottom)
    {
        if (CellSourceLabel(symbol) is not { Length: > 0 } text) return;
        var left = f.X < 1 ? 56.0 : 12.0;
        var maxW = f.Width - left - 12 - 20;
        const double h = 21;
        var y = f.Height - bottom - h;
        if (maxW < 30 || y < 0) return;
        using var layout = new CanvasTextLayout(ds, text, CellSourceFormat, (float)maxW, (float)h);
        var w = layout.LayoutBounds.Width + 20;
        var bg = IsDark ? Microsoft.UI.ColorHelper.FromArgb(217, 40, 40, 40) : Microsoft.UI.ColorHelper.FromArgb(217, 250, 250, 250);
        ds.FillRoundedRectangle((float)left, (float)y, (float)w, (float)h, 10, 10, bg);
        ds.DrawTextLayout(layout, (float)left + 10, (float)y + 2, IsDark ? Microsoft.UI.Colors.Gainsboro : Microsoft.UI.Colors.DimGray);
    }

    /// <summary>Loads chart <paramref name="i"/>'s bars (the active one goes through Load).</summary>
    private async void LoadCell(int i)
    {
        if (i == active) { Load(null, null); return; }
        var h = cells[i];
        var part = await Ci.Run(() => Native.Load(chartLock, h, "", "", demo));
        ShowLoadError(h, part);
        RestoreZoom(cells.IndexOf(h));
        Canvas.Invalidate();
        RefreshQuotes();
        if (demo) { lock (chartLock) CommandOn(h, new { cmd = "demoEvents" }); Canvas.Invalidate(); }
        else await LoadRest(h, part.More);
    }

    /// <summary>The parts of a load that come later (load.rs "more"): the bars an older copy stood in for, a new symbol's
    /// earnings and dividends.</summary>
    private async Task LoadRest(IntPtr h, JsonNode? more)
    {
        while (more != null)
        {
            var ask = more;
            var part = await Ci.Run(() => Native.More(chartLock, h, ask));
            if (part.Stale) return;
            ShowLoadError(h, part);
            if (h == chart) { RefreshCompares(); extrasLoaded?.Invoke(); }
            Canvas.Invalidate();
            more = part.More;
        }
    }

    /// <summary>The window with every chart's setup, as it is saved, with this app's place and tabs.</summary>
    private JsonObject Snapshot()
    {
        var v = Detached(WindowCall(new JsonObject { ["op"] = "snapshot" })["result"]);
        v["frame"] = FrameJson();
        v["tabGroup"] = tabGroup;
        v["tabShown"] = !hiddenAsTab;
        return v;
    }

    private void SaveGrid()
    {
        if (restored) WriteWindow(Snapshot());
    }

    /// <summary>The window as it was left (or a new one's start), its charts loaded: before anything is saved, which would
    /// be saved over it. Debug hooks: CHARTIZER_SYMBOL and CHARTIZER_INTERVAL start with that one chart; CHARTIZER_GRID=RxC
    /// a grid (each chart a different watchlist symbol; CHARTIZER_GRID_SIZES="0.7,0.3;0.3,0.7" moves the dividers: the
    /// rows' shares, then each row's cells').</summary>
    private void StartGrid()
    {
        var (symbol, interval) = IsMainWindow ? (Env("CHARTIZER_SYMBOL", ""), Env("CHARTIZER_INTERVAL", "")) : ("", "");
        var from = symbol.Length + interval.Length == 0 ? startGrid?.DeepClone()
            : new JsonObject { ["cells"] = new JsonArray(new JsonObject { ["symbol"] = symbol, ["interval"] = interval }) };
        EditWindow(new JsonObject { ["op"] = "start", ["snapshot"] = from });
        if (IsMainWindow && Env("CHARTIZER_GRID", "") is { Length: > 0 } g)
            EditWindow(new JsonObject
            {
                ["op"] = "demo", ["grid"] = g, ["sizes"] = Environment.GetEnvironmentVariable("CHARTIZER_GRID_SIZES"),
                ["symbols"] = new JsonArray(rows.Where(r => !r.IsSection).Select(r => (JsonNode)r.Symbol).ToArray()),
            });
        restored = true;
    }

    /// <summary>A chart's id, what its zoom is saved under.</summary>
    private string ChartId(int i) => (string?)grid["cellIDs"]?[i] ?? "";

    // MARK: Menus

    private void GridButton_Click(object sender, RoutedEventArgs e) => GridFlyout().ShowAt(GridButton);

    /// <summary>The core's grid panel (window.rs `Window::panel`), filled again after each edit.</summary>
    private Flyout GridFlyout()
    {
        var panel = new StackPanel { Spacing = 6 };
        FillGridPanel(panel);
        return new Flyout { Content = panel, Placement = FlyoutPlacementMode.Bottom };
    }

    private void FillGridPanel(StackPanel panel)
    {
        panel.Children.Clear();
        var m = WindowCall(new JsonObject { ["op"] = "panel", ["timeframes"] = Cmd(new { cmd = "prefs" })?["tf.custom"]?.DeepClone() })["result"];
        void Edit(JsonObject op) { EditWindow(op); DispatcherQueue.TryEnqueue(() => FillGridPanel(panel)); }
        TextBlock Dim(JsonNode? text) => new() { Text = (string?)text ?? "", VerticalAlignment = VerticalAlignment.Center, Opacity = 0.6 };
        foreach (var group in m?["presets"] as JsonArray ?? new JsonArray())
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            row.Children.Add(new TextBlock { Text = ((int)group!["count"]!).ToString(), Width = 22, VerticalAlignment = VerticalAlignment.Center, Opacity = 0.6 });
            foreach (var p in group["presets"]!.AsArray())
            {
                var preset = p!["preset"]!;
                var on = (bool?)p["selected"] == true;
                var b = new ToggleButton { Content = PresetIcon(preset), IsChecked = on, Padding = new Thickness(6, 4, 6, 4), BorderThickness = new Thickness(0) };
                if (!on) b.Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
                ToolTipService.SetToolTip(b, (string?)p["name"]);
                b.Click += (_, _) => Edit(new JsonObject { ["op"] = "preset", ["preset"] = preset.DeepClone() });
                row.Children.Add(b);
            }
            panel.Children.Add(row);
        }
        // Rows and columns of one's own.
        var cu = m?["custom"];
        var max = (int?)cu?["max"] ?? 32;
        NumberBox Side(string key) => new()
        {
            Header = (string?)cu?[key + "Label"], Value = (int?)cu?[key] ?? 1, Minimum = 1, Maximum = (int?)cu?["side"] ?? 8, Width = 96,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact,
        };
        var (nr, nc) = (Side("rows"), Side("cols"));
        var apply = new Button { Content = (string?)cu?["apply"], VerticalAlignment = VerticalAlignment.Bottom };
        var many = new TextBlock { Text = (string?)cu?["tooMany"] ?? "", Visibility = Visibility.Collapsed, Foreground = (Brush)Application.Current.Resources["SystemFillColorCriticalBrush"] };
        int Count(NumberBox b) => double.IsNaN(b.Value) ? 1 : (int)b.Value;
        void Fits() { apply.IsEnabled = Count(nr) * Count(nc) <= max; many.Visibility = apply.IsEnabled ? Visibility.Collapsed : Visibility.Visible; }
        nr.ValueChanged += (_, _) => Fits();
        nc.ValueChanged += (_, _) => Fits();
        apply.Click += (_, _) => Edit(new JsonObject
        {
            ["op"] = "preset",
            ["preset"] = new JsonObject { ["groups"] = new JsonArray(Enumerable.Repeat(Count(nc), Count(nr)).Select(k => (JsonNode)k).ToArray()), ["columns"] = false },
        });
        var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        foreach (var c in new FrameworkElement[] { Dim(cu?["label"]), nr, nc, apply }) line.Children.Add(c);
        panel.Children.Add(line);
        panel.Children.Add(many);
        panel.Children.Add(new MenuFlyoutSeparator());
        // What the charts follow.
        panel.Children.Add(new TextBlock { Text = (string?)m?["sync"]?["title"] ?? "", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        foreach (var it in m?["sync"]?["items"] as JsonArray ?? new JsonArray())
        {
            var key = ((string?)it!["id"] ?? "").Replace("sync:", "");
            var c = new CheckBox { Content = (string?)it["label"], IsChecked = (bool?)it["checked"] == true };
            ToolTipService.SetToolTip(c, (string?)it["help"]);
            c.Click += (_, _) => Edit(new JsonObject { ["op"] = "sync", ["sync"] = new JsonObject { [key] = c.IsChecked == true } });
            panel.Children.Add(c);
        }
        if (m?["shared"] is JsonObject sh)
        {
            var options = (sh["options"] as JsonArray ?? new JsonArray()).Select(o => ((string?)o?["id"] ?? "", (string?)o?["label"] ?? "")).ToList();
            var box = new ComboBox { ItemsSource = options.Select(o => o.Item2).ToList(), SelectedIndex = options.FindIndex(o => o.Item1 == (string?)sh["value"]), VerticalAlignment = VerticalAlignment.Center };
            box.SelectionChanged += (_, _) => { if (box.SelectedIndex >= 0) Edit(new JsonObject { ["op"] = "shared", ["interval"] = options[box.SelectedIndex].Item1 }); };
            var follow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            follow.Children.Add(Dim(sh["label"]));
            follow.Children.Add(box);
            panel.Children.Add(follow);
            if ((string?)sh["clear"] is { } text)
            {
                var clear = new Button { Content = text };
                clear.Click += (_, _) => Edit(new JsonObject { ["op"] = "clear" });
                panel.Children.Add(clear);
            }
        }
        panel.Children.Add(new TextBlock
        {
            Text = (string?)m?["help"] ?? "", TextWrapping = TextWrapping.Wrap, MaxWidth = 380, HorizontalAlignment = HorizontalAlignment.Left,
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"], Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
        });
        var reset = new Button { Content = (string?)m?["reset"], HorizontalAlignment = HorizontalAlignment.Right };
        reset.Click += (_, _) => Edit(new JsonObject { ["op"] = "reset" });
        panel.Children.Add(reset);
    }

    private static Canvas PresetIcon(JsonNode preset)
    {
        var c = new Canvas { Width = 28, Height = 20 };
        var f = Call(new JsonObject { ["fn"] = "gridFrames", ["preset"] = preset.DeepClone(), ["w"] = 27, ["h"] = 19, ["gap"] = 2 })?.AsArray() ?? new JsonArray();
        foreach (var r in f)
        {
            var rect = new Rectangle { Width = (double)r![2]! - 1, Height = (double)r[3]! - 1, Stroke = (Brush)Application.Current.Resources["TextFillColorPrimaryBrush"], StrokeThickness = 1.2 };
            Microsoft.UI.Xaml.Controls.Canvas.SetLeft(rect, (double)r[0]! + 0.5);
            Microsoft.UI.Xaml.Controls.Canvas.SetTop(rect, (double)r[1]! + 0.5);
            c.Children.Add(rect);
        }
        return c;
    }

    /// <summary>layouts.json as another window or a sync left it, for every window (they share the one file).</summary>
    private static void ShareLayouts(string text)
    {
        foreach (var w in OpenWindows) w.layoutsFile = text;
    }

    private void LayoutButton_Click(object sender, RoutedEventArgs e) => LayoutMenu().ShowAt(LayoutButton);

    private MenuFlyout LayoutMenu()
    {
        var m = new MenuFlyout { Placement = FlyoutPlacementMode.Bottom };
        // The core's Layouts menu (menus.rs `layouts`), the same items on every platform.
        AddCoreItems(m.Items, WindowCall(new JsonObject { ["op"] = "layoutMenu", ["file"] = layoutsFile })["result"]?["items"], id => LayoutAction(id));
        // Another window, its own charts (File > New Window on the Mac).
        m.Items.Add(new MenuFlyoutSeparator());
        var nw = new MenuFlyoutItem { Text = W("newWindow"), KeyboardAcceleratorTextOverride = KeyText("newWindow") };
        nw.Click += (_, _) => OpenNewWindow();
        m.Items.Add(nw);
        var nt = new MenuFlyoutItem { Text = W("newTab"), KeyboardAcceleratorTextOverride = KeyText("newTab") };
        nt.Click += (_, _) => OpenNewTab();
        m.Items.Add(nt);
        m.Items.Add(new MenuFlyoutSeparator());
        var keys = new MenuFlyoutItem { Text = W("keyboardShortcuts"), KeyboardAcceleratorTextOverride = KeyText("shortcuts") };
        keys.Click += (_, _) => _ = OpenShortcuts();
        m.Items.Add(keys);
        return m;
    }

    /// <summary>One item of the Layouts menu; one that asks for a name runs again with it.</summary>
    private async void LayoutAction(string id, string? name = null)
    {
        var ask = EditWindow(new JsonObject { ["op"] = "layoutAction", ["id"] = id, ["name"] = name, ["file"] = layoutsFile })["ask"];
        if (ask != null && await AskName((string?)ask["title"] ?? "", (string?)ask["name"] ?? "") is { } n) LayoutAction((string?)ask["id"] ?? "", n);
    }
}
