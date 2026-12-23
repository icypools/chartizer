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
    /// <summary>The second line under the symbol: the name ("Corn · Dec 2026" for futures).</summary>
    public string Subtitle
    {
        get => subtitle;
        set { if (subtitle == value) return; subtitle = value; Changed(nameof(Subtitle)); Changed(nameof(SubtitleVisibility)); }
    }
    public Visibility SubtitleVisibility => subtitle.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    private string? tip;
    /// <summary>The name in full with its exchange, when the core knows it.</summary>
    public string? Tip { get => tip; set { if (tip == value) return; tip = value; Changed(nameof(Tip)); } }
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
    private readonly ObservableCollection<Row> rows = new();
    /// <summary>The chart types' saved names, in the type picker's order (it shows their labels).</summary>
    private readonly List<string> typeIds = new();
    private bool dragging;

    /// <summary>The native window of the core's window <paramref name="id"/>.</summary>
    private MainWindow(string id)
    {
        windowId = id;
        first ??= this;
        OpenWindows.Add(this);
        InitializeComponent();
        view = Here(new { fn = "windowOpen", dark = IsDark })!;
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleBar);
        // Keep the header's controls clear of the caption buttons (minimize, maximize, close).
        void Inset() => TitleBar.Padding = new Thickness(0, 0, AppWindow.TitleBar.RightInset / (Root.XamlRoot?.RasterizationScale ?? 1.0), 0);
        Root.Loaded += (_, _) => Inset();
        AppWindow.Changed += (_, e) => { if (e.DidSizeChange) Inset(); };
        PlaceWindow();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "chartizer.ico"));
        TrackWindow();
        InitTabs();
        InitNotices();

        chart = (ulong)view["charts"]![(int)view["active"]!]!["chart"]!;
        LegendPanel.SizeChanged += (_, _) => Canvas.Invalidate();
        Root.ActualThemeChanged += (_, _) =>
        {
            foreach (var h in cells) Native.cz_chart_set_dark(h, IsDark ? 1 : 0);
            Canvas.Invalidate();
            FillRows();
            ApplyWindowTheme();
        };
        // The style page's types.
        foreach (var t in Arr(Arr(Cmd(new { cmd = "stylePage" })?["rows"]).First(r => Text(r, "id") == "type")!["options"]))
        {
            typeIds.Add(Text(t, "value"));
            TypeBox.Items.Add(Text(t, "title"));
        }
        BuildIndicatorPicker();
        speakSoon.Tick += (_, _) => Speak();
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
        InitReconnectBar();
        InitKeys();
        Watchlist.ItemsSource = rows;
        ApplyAppearance();
        ShowWatchlist();
        Show(view);
        if (this != first) return;

        // The app's own, and the debug hooks.
        InitControl();
        if (Debug("POPUP") != null)
        {
            // Desktop captures in CI: fill the (small) screen and stay above the runner's console.
            if (AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter op) { op.IsAlwaysOnTop = true; op.Maximize(); }
            var popupHold = Ci.Hold();
            Root.Loaded += async (_, _) => { await Ci.Delay(1500); OpenDebugPopup(); popupHold.Dispose(); };
        }
        Ci.ReadyHook();
        var hover = (Debug("HOVER") ?? "").Split(',');
        if (hover.Length == 2 && double.TryParse(hover[0], out var hx) && double.TryParse(hover[1], out var hy)) Native.cz_chart_hover(chart, hx, hy);
    }

    private bool IsDark => Root.ActualTheme == ElementTheme.Dark
        || (Root.ActualTheme == ElementTheme.Default && Application.Current.RequestedTheme == ApplicationTheme.Dark);

    // MARK: Chart

    private bool loaded;

    /// <summary>No chart waits for its bars. The first time, the debug hooks for the chart run (CI's captures).</summary>
    private async void Loaded()
    {
        if (loaded || this != first) return;
        loaded = true;
        do await Ci.Delay(300); while (Canvas.ActualWidth == 0);
        DrawDemoIfAsked(); EventsDebug(); ScaleDebug(); FlashDebug(); SettingsBundleDebug(); SeriesDebug(); UndoDebug(); KeysDebug();
        // CHARTIZER_ZOOM_IN=n: zoomed in n wheel steps.
        if (int.TryParse(Debug("ZOOM_IN"), out var n)) for (var k = 0; k < n; k++) AfterPointer(Cmd(new { cmd = "wheel", dy = 1 }));
        Ci.MarkLoaded();
        // CHARTIZER_SCREENSHOT=<file>: captured there once settled (Ci.cs), then the app quits.
        if (Debug("SCREENSHOT") is not { } shot) return;
        await Ci.Settled(1000, 60000);
        await SaveScreenshot(shot);
        Application.Current.Exit();
    }

    /// <summary>Debug hook: CHARTIZER_UNDO=undo removes the first indicator and opens the chart's menu with Undo / Redo;
    /// =undone also undoes it (CI).</summary>
    private async void UndoDebug()
    {
        if (Debug("UNDO") is not { } mode || Arr(Cmd(new { cmd = "studies" })).FirstOrDefault()?["id"] is not { } id) return;
        Cmd(new { cmd = "removeStudy", id = (string?)id });
        await Ci.Delay(1200);
        if (mode == "undone") Undo();
        else ChartMenu(new Windows.Foundation.Point(200, 200)).ShowAt(Canvas, new Windows.Foundation.Point(200, 200));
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
        AutomationNameOf(Canvas, Text(Cmd(new { cmd = "spoken" }), "text"));
    }

    // What the pointer does is the core's: on the lines between charts and on which chart (`windowPointer`), then on the
    // chart itself (pointer.rs). This passes it on, and shows an event's card when the answer has one.

    /// <summary>The pointer in the window ("move", "down", "up", "double"): whether a line between charts takes it, and the
    /// chart under it.</summary>
    private JsonNode Pointer(string phase, Windows.Foundation.Point at)
    {
        var r = Here(new { fn = "windowPointer", phase, x = at.X, y = at.Y, w = Canvas.ActualWidth, h = Canvas.ActualHeight })!;
        if (On(r, "moved")) { PlaceLegend(); Canvas.Invalidate(); }
        return r;
    }

    private static bool Touch(PointerRoutedEventArgs e) => e.Pointer.PointerDeviceType != Microsoft.UI.Input.PointerDeviceType.Mouse;

    private void Canvas_PointerMoved(object sender, PointerRoutedEventArgs e)
    {
        var raw = e.GetCurrentPoint(Canvas).Position;
        var p = Local(raw);
        if (fingers.ContainsKey(e.Pointer.PointerId)) fingers[e.Pointer.PointerId] = p;
        if (!dragging)
        {
            var on = Pointer("move", raw);
            if (on["divider"] is { } line) { SetChartCursor(On(line, "vertical") ? "resizeSideways" : "resize"); return; }
            // The crosshair shows in the chart under the pointer.
            var under = (int)on["chart"]!;
            for (var i = 0; i < cells.Count && i < frames.Count; i++)
                if (i != active) Native.cz_chart_hover(cells[i], i == under ? raw.X - frames[i].X : -1, i == under ? raw.Y - frames[i].Y : -1);
            if (under != active) { Native.cz_chart_hover(chart, -1, -1); SetChartCursor(null); Canvas.Invalidate(); return; }
        }
        if (pinch is { } z) Cmd(new { cmd = "pinch", x = z.X, y = z.Y, magnification = Spread(fingers) / z.Spread });
        if (dragging) { Cmd(new { cmd = "pointerMove", x = p.X, y = p.Y }); SyncScaleButtons(); }
        else SetChartCursor((string?)Cmd(new { cmd = "cursorAt", x = p.X, y = p.Y })?["cursor"]);
        Native.cz_chart_hover(chart, p.X, p.Y);
        ShowLegend();
        Canvas.Invalidate();
    }

    private void Canvas_PointerExited(object sender, PointerRoutedEventArgs e)
    {
        if (dragging) return;
        foreach (var h in cells) Native.cz_chart_hover(h, -1, -1);
        ShowLegend();
        Canvas.Invalidate();
    }

    /// <summary>The fingers on the chart, and two of them as a pinch: where it began and how far apart they were.</summary>
    private readonly Dictionary<uint, Windows.Foundation.Point> fingers = new();
    private (double X, double Y, double Spread)? pinch;
    private Windows.Foundation.Point press;
    private bool dividing;

    private void Canvas_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        var p = e.GetCurrentPoint(Canvas);
        var touch = Touch(e);
        if (!p.Properties.IsLeftButtonPressed && !touch) return;
        Canvas.CapturePointer(e.Pointer);
        if (fingers.Count == 0)
        {
            var on = Pointer("down", p.Position);
            dividing = On(on, "dragging");
            if (dividing) return;
            Activate((int)on["chart"]!);
        }
        var at = Local(p.Position);
        if (touch) fingers[e.Pointer.PointerId] = at;
        if (fingers.Count == 2)
        {
            var f = fingers.Values.ToArray();
            pinch = ((f[0].X + f[1].X) / 2, (f[0].Y + f[1].Y) / 2, Spread(fingers));
        }
        if (fingers.Count > 1) return;
        dragging = true;
        press = at;
        Cmd(new { cmd = "pointerDown", x = at.X, y = at.Y, touch });
    }

    private void Canvas_PointerReleased(object sender, PointerRoutedEventArgs e)
    {
        Canvas.ReleasePointerCapture(e.Pointer);
        if (dividing) { dividing = false; Pointer("up", e.GetCurrentPoint(Canvas).Position); return; }
        var pinched = pinch != null;
        fingers.Remove(e.Pointer.PointerId);
        if (pinched && fingers.Count < 2) { pinch = null; AfterPointer(Cmd(new { cmd = "pinchEnd" })); }
        if (!dragging || (pinched && fingers.Count > 0)) return;
        dragging = false;
        var r = Cmd(new { cmd = "pointerUp" });
        AfterPointer(r);
        if (!On(r, "moved") && !pinched) AfterPointer(Cmd(new { cmd = "click", x = press.X, y = press.Y, touch = Touch(e) }));
    }

    private void AfterPointer(JsonNode? r)
    {
        if (r?["event"] is JsonObject spot) EventCard(spot);
        ShowLegend();
        RefreshDrawTools();
        Canvas.Invalidate();
    }

    private void Canvas_PointerWheelChanged(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(Canvas);
        Activate((int)Pointer("move", pt.Position)["chart"]!);
        var notches = pt.Properties.MouseWheelDelta / 120.0;
        var sideways = pt.Properties.IsHorizontalMouseWheel;
        AfterPointer(Cmd(new { cmd = "wheel", dx = sideways ? -notches : 0, dy = sideways ? 0 : notches }));
        e.Handled = true;
    }

    private void Canvas_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        var raw = e.GetPosition(Canvas);
        if (Pointer("double", raw)["divider"] != null) return;
        var p = Local(raw);
        AfterPointer(Cmd(new { cmd = "doubleClick", x = p.X, y = p.Y }));
    }

    // MARK: Controls

    private void TypeBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!syncingHeader && TypeBox.SelectedIndex >= 0) EditStyle("type", typeIds[TypeBox.SelectedIndex]);
    }

    // MARK: Screenshots (debug hook CHARTIZER_SCREENSHOT)

    private async Task SaveScreenshot(string path)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(path))!);
        // What the header holds (CI: which controls show, e.g. the Feed button and the perpetual's line).
        File.WriteAllText(path + ".header.txt", string.Join("\n", Controls.Children.OfType<FrameworkElement>().Select(c =>
            $"{c.Name}|{c.GetType().Name}|{c.Visibility}|{c.ActualWidth:0}|{(c as ContentControl)?.Content as string ?? (c as TextBlock)?.Text}"))
            + $"\nsymbol={symbol}");
        // The chart alone, rendered offscreen at 2x.
        var w = (float)Canvas.ActualWidth; var h = (float)Canvas.ActualHeight;
        using (var target = new CanvasRenderTarget(CanvasDevice.GetSharedDevice(), w, h, 192))
        {
            using (var ds = target.CreateDrawingSession())
                ChartPainter.Paint(ds, target, Native.Render(chart, w, h));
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
