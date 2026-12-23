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
    private List<Windows.Foundation.Rect> frames = new();
    /// <summary>Each chart's draw list as last painted.</summary>
    private readonly Dictionary<ulong, string> cellOps = new();
    private bool syncingHeader;

    /// <summary>The other cells' legend lines and source labels: each one line, cut with an ellipsis.</summary>
    private static readonly CanvasTextFormat CellFormat = new()
    {
        FontFamily = "Segoe UI Variable Text", FontSize = 12, WordWrapping = CanvasWordWrapping.NoWrap,
        TrimmingGranularity = CanvasTextTrimmingGranularity.Character, TrimmingSign = CanvasTrimmingSign.Ellipsis,
    };

    /// <summary>The price axis' width (the core's, known once the chart is drawn): a legend stops before it.</summary>
    private double axisWidth;

    /// <summary>Where the source label's bottom sits above each chart's bottom edge (core sourceLabelBottom), by chart.</summary>
    private readonly Dictionary<ulong, double> cellSourceBottom = new();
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
    private void DrawCellLegend(CanvasDrawingSession ds, ulong cell, Windows.Foundation.Rect f)
    {
        var v = CommandOn(cell, new { cmd = "legendLines", x = f.X, y = f.Y, tools = ToolsBox() });
        var plain = IsDark ? Microsoft.UI.Colors.Gainsboro : Microsoft.UI.Colors.DimGray;
        var box = Windows.Foundation.Rect.Empty;
        foreach (var l in v?["lines"] as JsonArray ?? new JsonArray())
        {
            var runs = (l?["runs"] as JsonArray ?? new JsonArray()).ToList();
            var texts = runs.Select((r, k) => (k > 0 ? "  " : "") + ((string?)r?[0] ?? "")).ToList();
            using var line = new CanvasTextLayout(ds, string.Concat(texts), CellFormat, (float)(double)l!["width"]!, 20);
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
    private readonly Dictionary<ulong, Windows.Foundation.Rect> cellLegends = new();
    /// <summary>What the core last heard covers each chart.</summary>
    private readonly Dictionary<ulong, string> keptClear = new();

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
        var marks = Arr(Reads(new { op = "marks" }));
        for (var i = 0; i < marks.Count; i++)
        {
            if (marks[i] is not JsonObject m) continue;
            var cell = i;
            void Back() => Does(new { op = "interval", cell });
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
        frames = Arr(Here(new { fn = "windowFrames", w = sender.ActualWidth, h = sender.ActualHeight })?["frames"])
            .Select(r => new Windows.Foundation.Rect((double)r![0]!, (double)r[1]!, (double)r[2]!, (double)r[3]!)).ToList();
        // The legend and the source label follow the active chart when the frames move (a resize, a divider drag).
        if (!before.SequenceEqual(frames)) DispatcherQueue.TryEnqueue(PlaceLegend);
        // The charts that follow each other's pointer or dates do; once more when they moved.
        if (On(Here(new { fn = "windowSync" }), "again")) DispatcherQueue.TryEnqueue(() => Canvas.Invalidate());
        for (var i = 0; i < cells.Count && i < frames.Count; i++)
        {
            var f = frames[i];
            KeepClear(i, f);
            cellOps[cells[i]] = Native.Render(cells[i], f.Width, f.Height);
            var parts = CommandOn(cells[i], new { cmd = "parts", w = f.Width, h = f.Height });
            // Where the source label sits: on the price chart, above indicator panes and the time axis (core
            // Chart::source_label_bottom at this size).
            var bottom = cellSourceBottom[cells[i]] = (double?)parts?["sourceLabelBottom"] ?? 0;
            if (i == active)
            {
                // The price chart's top (the legend's place) moves when a pane goes above or below it.
                var top = (double?)parts?["plot"]?[1] ?? 0;
                axisWidth = (double?)parts?["axis"] ?? 0;
                if (Math.Abs(bottom - sourceBottom) > 0.5 || Math.Abs(top - plotTop) > 0.5) { (sourceBottom, plotTop) = (bottom, top); DispatcherQueue.TryEnqueue(PlaceLegend); }
            }
            ds.Transform = Matrix3x2.CreateTranslation((float)f.X, (float)f.Y);
            using (ds.CreateLayer(1, new Windows.Foundation.Rect(0, 0, f.Width, f.Height)))
            {
                ChartPainter.Paint(ds, sender, cellOps.GetValueOrDefault(cells[i], "[]"));
                if (i != active && cells.Count > 1)
                {
                    DrawCellLegend(ds, cells[i], f);
                    DrawCellSource(ds, cells[i], f, cellSourceBottom.GetValueOrDefault(cells[i], 46));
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
        Native.cz_chart_hover(chart, -1, -1);
        Does(new { op = "activate", cell = i });
    }

    /// <summary>The header and what lies over the chart, as the active chart has them.</summary>
    private void SyncHeader()
    {
        syncingHeader = true;
        BuildIntervalChips();
        SyncTypeBox();
        syncingHeader = false;
        ShowSymbolChip();
        SyncPanelButtons();
        SyncStudiesMenu();
        RefreshCompares();
        RefreshDrawTools();
        ShowPins();
        SelectChartRow();
        PlaceLegend();
        Redraw();
        foreach (var t in Tabs()) t.ShowTabs();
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

    /// <summary>A grid's other chart's source label where the active one's badge sits: bottom left of the price chart,
    /// <paramref name="bottom"/> above the chart's bottom edge (core sourceLabelBottom: above indicator panes, the time
    /// axis and the lowest row of event bubbles), clear of the drawing strip at the area's left edge.</summary>
    private void DrawCellSource(CanvasDrawingSession ds, ulong cell, Windows.Foundation.Rect f, double bottom)
    {
        if ((string?)Call(new { fn = "chartSource", chart = cell })?["label"] is not { Length: > 0 } text) return;
        var left = f.X < 1 ? 56.0 : 12.0;
        var maxW = f.Width - left - 12 - 20;
        const double h = 21;
        var y = f.Height - bottom - h;
        if (maxW < 30 || y < 0) return;
        using var layout = new CanvasTextLayout(ds, text, CellFormat, (float)maxW, (float)h);
        var w = layout.LayoutBounds.Width + 20;
        var bg = IsDark ? Microsoft.UI.ColorHelper.FromArgb(217, 40, 40, 40) : Microsoft.UI.ColorHelper.FromArgb(217, 250, 250, 250);
        ds.FillRoundedRectangle((float)left, (float)y, (float)w, (float)h, 10, 10, bg);
        ds.DrawTextLayout(layout, (float)left + 10, (float)y + 2, IsDark ? Microsoft.UI.Colors.Gainsboro : Microsoft.UI.Colors.DimGray);
    }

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
        var m = Reads(new { op = "panel" });
        void Edit(object op) { Does(op); DispatcherQueue.TryEnqueue(() => FillGridPanel(panel)); }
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
        NumberBox Side(string key) => new()
        {
            Header = (string?)cu?[key + "Label"], Value = (int?)cu?[key] ?? 1, Minimum = 1, Maximum = (int?)cu?["side"] ?? 1, Width = 96,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact,
        };
        var (nr, nc) = (Side("rows"), Side("cols"));
        var apply = new Button { Content = (string?)cu?["apply"], VerticalAlignment = VerticalAlignment.Bottom };
        var many = new TextBlock { Text = (string?)cu?["tooMany"] ?? "", Visibility = Visibility.Collapsed, Foreground = (Brush)Application.Current.Resources["SystemFillColorCriticalBrush"] };
        int Count(NumberBox b) => double.IsNaN(b.Value) ? 1 : (int)b.Value;
        JsonNode? Own() => Call(new { fn = "gridCustom", rows = Count(nr), cols = Count(nc) })?["preset"];
        void Fits() { apply.IsEnabled = Own() != null; many.Visibility = apply.IsEnabled ? Visibility.Collapsed : Visibility.Visible; }
        nr.ValueChanged += (_, _) => Fits();
        nc.ValueChanged += (_, _) => Fits();
        apply.Click += (_, _) => Edit(new JsonObject { ["op"] = "preset", ["preset"] = Own()?.DeepClone() });
        var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        foreach (var c in new FrameworkElement[] { Dim(cu?["label"]), nr, nc, apply }) line.Children.Add(c);
        panel.Children.Add(line);
        panel.Children.Add(many);
        panel.Children.Add(new MenuFlyoutSeparator());
        // What the charts follow.
        panel.Children.Add(new TextBlock { Text = (string?)m?["sync"]?["title"] ?? "", Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"] });
        foreach (var it in m?["sync"]?["items"] as JsonArray ?? new JsonArray())
        {
            var id = (string?)it!["id"];
            var c = new CheckBox { Content = (string?)it["label"], IsChecked = (bool?)it["checked"] == true };
            ToolTipService.SetToolTip(c, (string?)it["help"]);
            c.Click += (_, _) => Edit(new { op = "menu", id });
            panel.Children.Add(c);
        }
        if (m?["shared"] is JsonObject sh)
        {
            var options = (sh["options"] as JsonArray ?? new JsonArray()).Select(o => ((string?)o?["id"] ?? "", (string?)o?["label"] ?? "")).ToList();
            var box = new ComboBox { ItemsSource = options.Select(o => o.Item2).ToList(), SelectedIndex = options.FindIndex(o => o.Item1 == (string?)sh["value"]), VerticalAlignment = VerticalAlignment.Center };
            box.SelectionChanged += (_, _) => { if (box.SelectedIndex >= 0) Edit(new { op = "shared", interval = options[box.SelectedIndex].Item1 }); };
            var follow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
            follow.Children.Add(Dim(sh["label"]));
            follow.Children.Add(box);
            panel.Children.Add(follow);
            if ((string?)sh["clear"] is { } text)
            {
                var clear = new Button { Content = text };
                clear.Click += (_, _) => Edit(new { op = "clear" });
                panel.Children.Add(clear);
            }
        }
        var help = Caption((string?)m?["help"]);
        (help.MaxWidth, help.HorizontalAlignment) = (380, HorizontalAlignment.Left);
        panel.Children.Add(help);
        var reset = new Button { Content = (string?)m?["reset"], HorizontalAlignment = HorizontalAlignment.Right };
        reset.Click += (_, _) => Edit(new { op = "reset" });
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

    private void LayoutButton_Click(object sender, RoutedEventArgs e) => LayoutMenu().ShowAt(LayoutButton);

    private MenuFlyout LayoutMenu()
    {
        var m = new MenuFlyout { Placement = FlyoutPlacementMode.Bottom };
        // The core's Layouts menu (menus.rs `layouts`), the same items on every platform.
        AddCoreItems(m.Items, Reads(new { op = "layoutMenu" })?["items"], id => LayoutAction(id));
        // Another window, its own charts (File > New Window on the Mac).
        m.Items.Add(new MenuFlyoutSeparator());
        var nw = new MenuFlyoutItem { Text = W("newWindow"), KeyboardAcceleratorTextOverride = KeyText("newWindow") };
        nw.Click += (_, _) => OpenNew(tab: false);
        m.Items.Add(nw);
        var nt = new MenuFlyoutItem { Text = W("newTab"), KeyboardAcceleratorTextOverride = KeyText("newTab") };
        nt.Click += (_, _) => OpenNew(tab: true);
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
        var ask = Does(new { op = "layoutAction", id, name })["ask"];
        if (ask != null && await AskName((string?)ask["title"] ?? "", (string?)ask["name"] ?? "") is { } n) LayoutAction((string?)ask["id"] ?? "", n);
    }
}
