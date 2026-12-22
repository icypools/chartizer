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

/// <summary>Several charts in the window (Grid.swift) and saved layouts (Layouts.swift). Every chart is a core
/// session; <c>chart</c> is the active one, which the header, the watchlist and the drawing tools act on. All of them
/// draw into the one canvas at their frames; a press or wheel on another chart makes it active.</summary>
public sealed partial class MainWindow
{
    private const double Gap = 4;
    private readonly List<IntPtr> cells = new();
    private int active;
    private JsonNode gridPreset = JsonNode.Parse("""{"groups":[1],"columns":false}""")!;
    private JsonObject gridSync = new() { ["symbol"] = false, ["interval"] = false, ["crosshair"] = true, ["time"] = false };
    private List<Windows.Foundation.Rect> frames = new();
    /// <summary>Each row's and cell's share (the dividers' places), saved with the grid as outer / inner.</summary>
    private JsonObject gridShares = new() { ["outer"] = new JsonArray(1.0), ["inner"] = new JsonArray(new JsonArray(1.0)) };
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
        layoutsFile = ReadUser(LayoutsPath) ?? "";
    }

    private List<Windows.Foundation.Rect> Frames(double w, double h)
    {
        var n = cells.Count;
        var f = Call(new JsonObject { ["fn"] = "gridFrames", ["preset"] = gridPreset.DeepClone(), ["w"] = w, ["h"] = h, ["gap"] = n > 1 ? Gap : 0, ["outer"] = gridShares["outer"]?.DeepClone(), ["inner"] = gridShares["inner"]?.DeepClone() })?.AsArray();
        return f?.Select(r => new Windows.Foundation.Rect((double)r![0]!, (double)r[1]!, Math.Max(1, (double)r[2]!), Math.Max(1, (double)r[3]!))).ToList()
            ?? new() { new(0, 0, w, h) };
    }

    /// <summary>The other cells' legend lines (made once): each one line, cut with an ellipsis at its chart's price axis.</summary>
    private static readonly CanvasTextFormat CellLegendFormat = new()
    {
        FontFamily = "Segoe UI Variable Text", FontSize = 12, WordWrapping = CanvasWordWrapping.NoWrap,
        TrimmingGranularity = CanvasTextTrimmingGranularity.Character, TrimmingSign = CanvasTrimmingSign.Ellipsis,
    };

    /// <summary>The price axis' width (core chart.rs AXIS_WIDTH): a legend stops before it.</summary>
    private const double AxisWidth = 76;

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
        }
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
        SyncCrosshair();
        SyncTimeRange();
        for (var i = 0; i < cells.Count && i < frames.Count; i++)
        {
            var f = frames[i];
            if (Monitor.TryEnter(chartLock))
            {
                try
                {
                    cellOps[cells[i]] = Native.Render(cells[i], f.Width, f.Height);
                    // Where the source label sits: on the price chart, above indicator panes and the time axis (core
                    // Chart::source_label_bottom at this size).
                    var sb = (double?)CommandOn(cells[i], new { cmd = "sourceLabelBottom" })?["bottom"] ?? 46;
                    cellSourceBottom[cells[i]] = sb;
                    // The price chart's top (the legend's place) moves when a pane goes above or below it.
                    var pt = (double?)CommandOn(cells[i], new { cmd = "plotRect" })?["y"] ?? 0;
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

    /// <summary>Crosshair sync (ChartView.syncTime): the other charts show a line at the time under the pointer.</summary>
    private void SyncCrosshair()
    {
        if (cells.Count <= 1 || !Monitor.TryEnter(chartLock)) return;
        try
        {
            double? t = null;
            var src = -1;
            if ((bool?)gridSync["crosshair"] != false)
                for (var i = 0; i < cells.Count && src < 0; i++)
                    if (CommandOn(cells[i], new { cmd = "hoverTime" })?["time"] is JsonValue v) { t = v.GetValue<double>(); src = i; }
            for (var i = 0; i < cells.Count; i++)
                Native.Command(cells[i], new JsonObject { ["cmd"] = "syncTime", ["time"] = i == src || t == null ? null : JsonValue.Create(t.Value) }.ToJsonString());
            // The source's time comes from its last drawn size: draw once more when it changed.
            if (t != lastSyncTime) { lastSyncTime = t; DispatcherQueue.TryEnqueue(() => Canvas.Invalidate()); }
        }
        finally { Monitor.Exit(chartLock); }
    }

    /// <summary>Time-range sync: the other charts show the dates the active chart (the one scrolled or zoomed) shows.</summary>
    private void SyncTimeRange()
    {
        if (cells.Count <= 1 || (bool?)gridSync["time"] != true || !Monitor.TryEnter(chartLock)) return;
        try
        {
            if (CommandOn(cells[active], new { cmd = "viewTimes" }) is JsonObject r && r["start"] != null)
                for (var i = 0; i < cells.Count; i++)
                    if (i != active) Native.Command(cells[i], new JsonObject { ["cmd"] = "showTimes", ["start"] = r["start"]!.DeepClone(), ["end"] = r["end"]!.DeepClone() }.ToJsonString());
        }
        finally { Monitor.Exit(chartLock); }
    }

    // MARK: Dividers

    private JsonObject GridCall(string fn) => new()
    {
        ["fn"] = fn, ["preset"] = gridPreset.DeepClone(), ["w"] = Canvas.ActualWidth, ["h"] = Canvas.ActualHeight, ["gap"] = Gap,
        ["outer"] = gridShares["outer"]?.DeepClone(), ["inner"] = gridShares["inner"]?.DeepClone(),
    };

    private JsonNode? DividerAt(Windows.Foundation.Point p)
    {
        if (cells.Count <= 1) return null;
        var o = GridCall("gridDivider");
        o["x"] = p.X; o["y"] = p.Y; o["slop"] = Gap / 2 + 3;
        return Call(o);
    }

    private void SetResizeCursor(bool? vertical)
    {
        // UIElement.ProtectedCursor is protected: set through reflection on the canvas.
        try
        {
            var cursor = vertical is bool v ? Microsoft.UI.Input.InputSystemCursor.Create(v ? Microsoft.UI.Input.InputSystemCursorShape.SizeWestEast : Microsoft.UI.Input.InputSystemCursorShape.SizeNorthSouth) : null;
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
            if (!dragging) SetResizeCursor(DividerAt(p) is JsonObject h ? (bool?)h["vertical"] == true : null);
            return false;
        }
        var along = (dividerVertical ? p.X : p.Y) - dividerStart;
        var o = GridCall("gridDrag");
        o["divider"] = dividerDrag.DeepClone();
        o["delta"] = along - dividerLast;
        dividerLast = along;
        if (Call(o) is JsonObject s) gridShares = s;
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
        if (Call(o) is JsonObject s) gridShares = s;
        SaveGrid();
        Canvas.Invalidate();
        return true;
    }

    private JsonObject SharesFor(JsonNode preset, JsonNode? outer, JsonNode? inner, string? text = null) =>
        Call(new JsonObject { ["fn"] = "gridShares", ["preset"] = preset.DeepClone(), ["outer"] = outer?.DeepClone(), ["inner"] = inner?.DeepClone(), ["text"] = text }) as JsonObject
            ?? new JsonObject { ["outer"] = new JsonArray(1.0), ["inner"] = new JsonArray(new JsonArray(1.0)) };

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
        active = i;
        chart = cells[i];
        SyncHeader();
        ResetUndoBase();
    }

    private void SyncHeader()
    {
        syncingHeader = true;
        BuildIntervalChips();
        var type = (string?)CommandOn(chart, new { cmd = "layout" })?["chartStyle"]?["type"];
        var ti = typeNames.IndexOf(type ?? "");
        if (ti >= 0) TypeBox.SelectedIndex = ti;
        syncingHeader = false;
        ShowLegend();
        SyncStudiesMenu();
        RefreshCompares();
        RefreshDrawTools();
        SyncFeedButton();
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
        // At the price chart's top, below any indicator pane moved above it (as on the Mac).
        LegendPanel.Margin = new Thickness(left, 8 + f.Y + Math.Max(0, plotTop), 0, 0);
        LegendPanel.MaxWidth = f.Width > 0 ? Math.Max(0, f.Width - (left - f.X) - AxisWidth) : double.PositiveInfinity;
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
        await Ci.Run(() => { lock (chartLock) Native.Load(h, "", "", demo || cellDemo); });
        RestoreZoom(i);
        Canvas.Invalidate();
        if (demo || cellDemo) { lock (chartLock) CommandOn(h, new { cmd = "demoEvents" }); Canvas.Invalidate(); }
        else await LoadEventsAfter(h);
    }

    private bool cellDemo;

    /// <summary>A new symbol's earnings and dividends arrive after its bars (they never hold the chart back): waits
    /// for them off the lock, shows them under it and redraws.</summary>
    private async Task LoadEventsAfter(IntPtr h)
    {
        var changed = await Ci.Run(() => Native.EventsWait(h) && Lock(() => Native.EventsApply(h)));
        if (changed) Canvas.Invalidate();
    }

    private bool Lock(Func<bool> f) { lock (chartLock) return f(); }

    /// <summary>Changes the grid: new charts copy the active one's setup and symbol (as setPreset).</summary>
    private void SetPreset(JsonNode preset)
    {
        var n = ((JsonArray)preset["groups"]!).Sum(g => (int)g!);
        if (n < 1 || n > 32) return;
        var model = CommandOn(chart, new { cmd = "layout", includeSymbol = true });
        var added = new List<int>();
        while (cells.Count < n)
        {
            var h = Native.cz_chart_new(IsDark ? 1 : 0);
            Native.Command(h, new JsonObject { ["cmd"] = "applyPrefs", ["prefs"] = CommandOn(chart, new { cmd = "prefs" }) }.ToJsonString());
            Native.Command(h, new JsonObject { ["cmd"] = "applyLayout", ["layout"] = model?.DeepClone() }.ToJsonString());
            cells.Add(h);
            added.Add(cells.Count - 1);
        }
        if (active >= n) { active = n - 1; chart = cells[active]; }
        while (cells.Count > n)
        {
            var h = cells[^1];
            cells.RemoveAt(cells.Count - 1);
            cellOps.Remove(h);
            Native.cz_chart_free(h);
        }
        gridPreset = preset.DeepClone();
        gridOwn = new JsonArray(gridOwn.Select(x => (int?)x ?? -1).Where(k => k >= 0 && k < n).Select(k => (JsonNode)k).ToArray());
        gridShares = SharesFor(gridPreset, null, null);
        foreach (var i in added) LoadCell(i);
        SaveGrid();
        Canvas.Invalidate();
        DispatcherQueue.TryEnqueue(SyncHeader);
    }

    /// <summary>Applies a symbol or timeframe change of the active chart to the others, when the grid follows it.
    /// The timeframe goes through the core's rules (controlPaneIntervals "active", Grid.swift's syncIntervalToGrid): one
    /// chart or "same timeframe" sync make it the shared one, else the active chart has its own unless it matches.</summary>
    private void FollowActive()
    {
        PlanIntervals(new JsonObject { ["op"] = "active", ["active"] = active, ["sync"] = (bool?)gridSync["interval"] == true, ["interval"] = Native.Interval(chart) }, reload: false);
        if (cells.Count <= 1) return;
        var sym = Native.Symbol(chart);
        for (var i = 0; i < cells.Count; i++)
        {
            if (i == active) continue;
            if ((bool?)gridSync["symbol"] != true || Native.Symbol(cells[i]) == sym) continue;
            lock (chartLock) Native.Command(cells[i], new JsonObject { ["cmd"] = "applyLayout", ["layout"] = new JsonObject { ["symbol"] = sym } }.ToJsonString());
            LoadCell(i);
        }
    }

    private JsonObject Snapshot()
    {
        var shares = SharesFor(gridPreset, gridShares["outer"], gridShares["inner"]);
        return new JsonObject
        {
            ["preset"] = gridPreset.DeepClone(),
            ["cells"] = new JsonArray(cells.Select(h => CommandOn(h, new { cmd = "layout", includeSymbol = true })).ToArray()),
            ["active"] = active,
            ["outer"] = shares["outer"]?.DeepClone(),
            ["inner"] = shares["inner"]?.DeepClone(),
            ["sync"] = gridSync.DeepClone(),
            ["sharedInterval"] = gridShared,
            ["ownInterval"] = gridOwn.DeepClone(),
            ["showWatchlist"] = watchlistShown,
            ["frame"] = FrameJson(),
            ["tabGroup"] = tabGroup,
            ["tabShown"] = !hiddenAsTab,
        };
    }

    private void SaveGrid()
    {
        WriteWindow(Snapshot());
    }

    /// <summary>Restores a GridSnapshot: its charts, with their symbols unless <paramref name="keepSymbols"/>.</summary>
    private void ApplySnapshot(JsonNode g, bool keepSymbols)
    {
        if (g["preset"] is not JsonObject preset) return;
        SetPreset(preset);
        var ls = g["cells"]?.AsArray() ?? new JsonArray();
        for (var i = 0; i < cells.Count && i < ls.Count; i++)
        {
            var l = ls[i]!.DeepClone().AsObject();
            if (keepSymbols) l.Remove("symbol");
            lock (chartLock) Native.Command(cells[i], new JsonObject { ["cmd"] = "applyLayout", ["layout"] = l }.ToJsonString());
        }
        if (g["sync"] is JsonObject s) gridSync = (JsonObject)s.DeepClone();
        gridShared = (string?)g["sharedInterval"];
        gridOwn = new JsonArray((g["ownInterval"] as JsonArray ?? new JsonArray()).Select(x => (int?)x ?? -1).Where(k => k >= 0 && k < cells.Count).Select(k => (JsonNode)k).ToArray());
        gridShares = SharesFor(gridPreset, g["outer"], g["inner"]);
        var a = Math.Clamp((int?)g["active"] ?? 0, 0, cells.Count - 1);
        active = a;
        chart = cells[a];
        for (var i = 0; i < cells.Count; i++) LoadCell(i);
        SaveGrid();
        SyncHeader();
    }

    /// <summary>The grid saved last time, or CHARTIZER_GRID=RxC (a debug hook: each chart a different watchlist symbol).</summary>
    private void RestoreGrid()
    {
        if (Environment.GetEnvironmentVariable("CHARTIZER_GRID") is { Length: > 0 } g && Call(new { fn = "gridParse", text = g }) is JsonObject p)
        {
            cellDemo = demo;
            SetPreset(p);
            var syms = rows.Where(r => !r.IsSection).Select(r => r.Symbol).ToList();
            for (var i = 1; i < cells.Count && i < syms.Count; i++)
            {
                lock (chartLock) Native.Command(cells[i], new JsonObject { ["cmd"] = "applyLayout", ["layout"] = new JsonObject { ["symbol"] = syms[i] } }.ToJsonString());
                LoadCell(i);
            }
            // CHARTIZER_GRID_SIZES="0.7,0.3;0.3,0.7": the rows' shares, then each row's cells' (dragged dividers).
            if (Environment.GetEnvironmentVariable("CHARTIZER_GRID_SIZES") is { Length: > 0 } sizes)
                gridShares = SharesFor(gridPreset, null, null, sizes);
            PlaceLegend();
            return;
        }
        if (SavedWindow() is { } saved)
        {
            if ((saved["cells"]?.AsArray().Count ?? 0) > 1) ApplySnapshot(saved, false);
            if ((bool?)saved["showWatchlist"] == false) SetWatchlistShown(false);
        }
    }

    // MARK: Menus

    private void GridButton_Click(object sender, RoutedEventArgs e) => GridFlyout().ShowAt(GridButton);

    private Flyout GridFlyout()
    {
        var panel = new StackPanel { Spacing = 6 };
        var fly = new Flyout { Content = panel, Placement = FlyoutPlacementMode.Bottom };
        foreach (var group in Call(new { fn = "gridPresets" })?.AsArray() ?? new JsonArray())
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            row.Children.Add(new TextBlock { Text = ((int)group!["count"]!).ToString(), Width = 22, VerticalAlignment = VerticalAlignment.Center, Opacity = 0.6 });
            foreach (var p in group["presets"]!.AsArray())
            {
                var preset = p!["preset"]!;
                // The grid in use is marked (checked), as the Mac's menu ticks it.
                var on = JsonNode.DeepEquals(preset, gridPreset);
                var b = new ToggleButton { Content = PresetIcon(preset), IsChecked = on, Padding = new Thickness(6, 4, 6, 4), BorderThickness = new Thickness(0) };
                if (!on) b.Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
                ToolTipService.SetToolTip(b, (string?)p["name"]);
                b.Click += (_, _) => { fly.Hide(); SetPreset(preset); };
                row.Children.Add(b);
            }
            panel.Children.Add(row);
        }
        panel.Children.Add(new MenuFlyoutSeparator());
        // What the charts follow, the core's toggles (menus.rs `grid_sync`).
        var sync = Call(new JsonObject { ["fn"] = "gridSyncItems", ["sync"] = gridSync.DeepClone() });
        panel.Children.Add(new TextBlock { Text = (string?)sync?["title"] ?? "", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        foreach (var it in sync?["items"]?.AsArray() ?? new JsonArray())
        {
            var key = ((string?)it!["id"] ?? "").Replace("sync:", "");
            var c = new CheckBox { Content = (string?)it["label"], IsChecked = (bool?)it["checked"] == true };
            ToolTipService.SetToolTip(c, (string?)it["help"]);
            c.Click += (_, _) => { gridSync[key] = c.IsChecked == true; FollowActive(); SaveGrid(); Canvas.Invalidate(); };
            panel.Children.Add(c);
        }
        return fly;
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

    private const string DefaultLayoutId = "00000000-0000-0000-0000-000000000001";

    private void EditLayouts(JsonObject op)
    {
        if (Call(new JsonObject { ["fn"] = "layoutsApply", ["file"] = layoutsFile, ["op"] = op }) is JsonValue v && v.GetValue<string>() is { } next)
        {
            layoutsFile = next;
            Directory.CreateDirectory(ConfigDir);
            WriteUser(LayoutsPath, JsonNode.Parse(next)!.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
        }
    }

    private JsonObject DefaultLayout()
    {
        var h = Native.cz_chart_new(0);
        var l = CommandOn(h, new { cmd = "layout", name = "Default" })!.AsObject();
        Native.cz_chart_free(h);
        l["id"] = DefaultLayoutId;
        return l;
    }

    private JsonObject Capture(string name, bool includeSymbol)
    {
        var l = CommandOn(chart, new { cmd = "layout", name, includeSymbol })!.AsObject();
        if (cells.Count > 1) l["grid"] = Snapshot();
        return l;
    }

    private void LayoutButton_Click(object sender, RoutedEventArgs e) => LayoutMenu().ShowAt(LayoutButton);

    private MenuFlyout LayoutMenu()
    {
        var m = new MenuFlyout { Placement = FlyoutPlacementMode.Bottom };
        var menu = Call(new { fn = "layoutsMenu", file = layoutsFile })!;
        var current = (string?)menu["current"] ?? DefaultLayoutId;
        var include = (bool?)menu["includeSymbol"] == true;
        var cur = current == DefaultLayoutId ? DefaultLayout() : Call(new { fn = "layoutGet", file = layoutsFile, id = current }) as JsonObject ?? DefaultLayout();
        var modified = (bool?)Call(new JsonObject { ["fn"] = "sameSetup", ["a"] = CommandOn(chart, new { cmd = "layout" }), ["b"] = cur.DeepClone() }) != true;
        // The core's Layouts menu (menus.rs `layouts`), the same items on every platform.
        AddCoreItems(m.Items, Call(new { fn = "layoutMenuItems", file = layoutsFile, modified })?["items"], async id =>
        {
            if (id.StartsWith("layout:"))
            {
                var lid = id[7..];
                var layout = lid == DefaultLayoutId ? DefaultLayout() : Call(new { fn = "layoutGet", file = layoutsFile, id = lid });
                EditLayouts(new JsonObject { ["op"] = "select", ["id"] = lid });
                if (layout is JsonObject lo) ApplyLayout(lo);
                return;
            }
            switch (id)
            {
                case "save": EditLayouts(new JsonObject { ["op"] = "save", ["id"] = current, ["layout"] = Capture("", include) }); break;
                case "saveAs":
                    if (await AskName(W("saveLayoutAs"), (string?)menu["copyName"] ?? "") is { } n)
                        EditLayouts(new JsonObject { ["op"] = "saveAs", ["layout"] = Capture(n, include) });
                    break;
                case "rename":
                    if (await AskName(W("renameLayout"), (string?)cur["name"] ?? "") is { } r) EditLayouts(new JsonObject { ["op"] = "rename", ["id"] = current, ["name"] = r });
                    break;
                case "revert": ApplyLayout((JsonObject)cur.DeepClone()); break;
                case "delete": EditLayouts(new JsonObject { ["op"] = "delete", ["id"] = current }); break;
                case "includeSymbol": EditLayouts(new JsonObject { ["op"] = "includeSymbol", ["on"] = !include }); break;
            }
        });
        // Another window, its own charts (File > New Window on the Mac).
        m.Items.Add(new MenuFlyoutSeparator());
        var nw = new MenuFlyoutItem { Text = W("newWindow"), KeyboardAcceleratorTextOverride = "Ctrl+N" };
        nw.Click += (_, _) => OpenNewWindow();
        m.Items.Add(nw);
        var nt = new MenuFlyoutItem { Text = W("newTab"), KeyboardAcceleratorTextOverride = "Ctrl+T" };
        nt.Click += (_, _) => OpenNewTab();
        m.Items.Add(nt);
        return m;
    }

    /// <summary>Applies a layout: its grid (or back to one chart), then the active chart's setup.</summary>
    private void ApplyLayout(JsonObject l)
    {
        if (l["grid"] is JsonObject g) ApplySnapshot(g, l["symbol"] == null);
        else if (cells.Count > 1) SetPreset(JsonNode.Parse("""{"groups":[1],"columns":false}""")!);
        var before = (Native.Symbol(chart), Native.Interval(chart));
        Cmd(new JsonObject { ["cmd"] = "applyLayout", ["layout"] = l.DeepClone() });
        SaveChartSettings();
        var missing = Cmd(new { cmd = "compares" })?["missing"]?.AsArray().Count ?? 0;
        if (before != (Native.Symbol(chart), Native.Interval(chart)) || missing > 0) Load(null, null);
        else LoadExtras();
        SyncHeader();
    }
}
