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

/// <summary>A watchlist row: a symbol with its latest quote, or a section's header.</summary>
public sealed class Row : INotifyPropertyChanged
{
    public string Symbol { get; init; } = "";
    public string Name { get; init; } = "";
    /// <summary>The section a header is of.</summary>
    public string? Section { get; init; }
    public bool IsSection => Section != null;
    /// <summary>Which of the rows shown it is, as the core has them.</summary>
    public int Place { get; init; }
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

    /// <summary>The native window of the core's window <paramref name="id"/>.</summary>
    private MainWindow(string id)
    {
        windowId = id;
        first ??= this;
        OpenWindows.Add(this);
        InitializeComponent();
        view = Here(new { fn = "windowOpen" })!;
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
        speakSoon.Tick += (_, _) => Speak();
        resting.Tick += (_, _) =>
        {
            resting.Stop();
            if (fingers.Count == 1) Pointer("hold", fingers.Values.First(), more: new { touch = true });
        };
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
        InitReloadTip();
        BuildIndicatorPicker();
        Watchlist.ItemsSource = rows;
        ApplyAppearance();
        ShowWatchlist();
        Show(view);
        if (this != first) return;

        // The app's own, and the debug hooks.
        if (Debug("POPUP") != null)
        {
            // Desktop captures in CI: fill the (small) screen and stay above the runner's console.
            if (AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter op) { op.IsAlwaysOnTop = true; op.Maximize(); }
            var popupHold = Ci.Hold();
            Root.Loaded += async (_, _) => { await Ci.Delay(1500); OpenDebugPopup(); popupHold.Dispose(); };
        }
        Ci.ReadyHook();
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
        DrawDemoIfAsked(); ScaleDebug(); FlashDebug(); SettingsBundleDebug(); ChartDebug(); UndoDebug(); KeysDebug();
        Ci.MarkLoaded();
        // CHARTIZER_SCREENSHOT=<file>: captured there once settled (Ci.cs), then the app quits.
        if (Debug("SCREENSHOT") is not { } shot) return;
        await Ci.Settled(1000, 60000);
        await SaveScreenshot(shot);
        Application.Current.Exit();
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

    // What the mouse, a touchpad and fingers do on the charts is the core's (windows/pointer.rs): this passes on what
    // happened and draws again.

    /// <summary>The fingers on the charts, where they are.</summary>
    private readonly Dictionary<uint, Windows.Foundation.Point> fingers = new();
    /// <summary>A button or a finger is down on the charts.</summary>
    private bool pressed;
    /// <summary>Runs while a finger rests, for as long as the core says until that shows the crosshair.</summary>
    private readonly DispatcherTimer resting = new();

    private JsonNode Pointer(string phase, Windows.Foundation.Point at = default, PointerRoutedEventArgs? e = null, object? more = null)
    {
        var q = Body(more ?? new JsonObject());
        q["fn"] = "windowPointer";
        q["phase"] = phase;
        q["x"] = at.X;
        q["y"] = at.Y;
        q["w"] = Canvas.ActualWidth;
        q["h"] = Canvas.ActualHeight;
        if (e != null)
        {
            q["touch"] = Touch(e);
            q["snap"] = e.KeyModifiers.HasFlag(Windows.System.VirtualKeyModifiers.Control);
        }
        var r = Here(q)!;
        if (On(r, "moved")) { ShowLegend(); Canvas.Invalidate(); }
        return r;
    }

    /// <summary>What a click, a drag or a key may have changed around the charts.</summary>
    private void AfterPointer()
    {
        RefreshDrawTools();
        SyncScaleButtons();
        Redraw();
    }

    private static bool Touch(PointerRoutedEventArgs e) => e.Pointer.PointerDeviceType != Microsoft.UI.Input.PointerDeviceType.Mouse;

    private void Pinch() => Pointer("pinch", fingers.Values.First(), more: new { touch = true, fingers = fingers.Values.Select(f => new[] { f.X, f.Y }).ToArray() });

    private void Canvas_PointerMoved(object sender, PointerRoutedEventArgs e)
    {
        var at = e.GetCurrentPoint(Canvas).Position;
        if (fingers.ContainsKey(e.Pointer.PointerId)) fingers[e.Pointer.PointerId] = at;
        if (fingers.Count == 2) { Pinch(); return; }
        var r = Pointer("move", at, e);
        if (!pressed) SetChartCursor((string?)r["cursor"]);
    }

    private void Canvas_PointerExited(object sender, PointerRoutedEventArgs e) => Pointer("leave");

    private void Canvas_PointerPressed(object sender, PointerRoutedEventArgs e)
    {
        var p = e.GetCurrentPoint(Canvas);
        if (!p.Properties.IsLeftButtonPressed && !Touch(e)) return;
        Canvas.CapturePointer(e.Pointer);
        resting.Stop();
        if (Touch(e)) fingers[e.Pointer.PointerId] = p.Position;
        if (fingers.Count > 1)
        {
            if (fingers.Count == 2) Pinch();
            return;
        }
        pressed = true;
        if ((double?)Pointer("down", p.Position, e)["hold"] is not { } ms) return;
        resting.Interval = TimeSpan.FromMilliseconds(ms);
        resting.Start();
    }

    private void Canvas_PointerReleased(object sender, PointerRoutedEventArgs e) => PointerOver(e, "up");

    private void Canvas_PointerLost(object sender, PointerRoutedEventArgs e) => PointerOver(e, "cancel");

    private void PointerOver(PointerRoutedEventArgs e, string how)
    {
        resting.Stop();
        var at = e.GetCurrentPoint(Canvas).Position;
        var two = fingers.Count == 2;
        var lifted = fingers.Remove(e.Pointer.PointerId);
        if (lifted && two) { Pointer("pinchEnd", at); return; }
        if (fingers.Count > 0 || !pressed) return;
        pressed = false;
        Pointer(how, at, e);
        Canvas.ReleasePointerCapture(e.Pointer);
        AfterPointer();
    }

    private void Canvas_PointerWheelChanged(object sender, PointerRoutedEventArgs e)
    {
        var pt = e.GetCurrentPoint(Canvas);
        var notches = pt.Properties.MouseWheelDelta / 120.0;
        var sideways = pt.Properties.IsHorizontalMouseWheel;
        Pointer("wheel", pt.Position, e, new { dx = sideways ? -notches : 0, dy = sideways ? 0 : notches });
        e.Handled = true;
    }

    private void Canvas_DoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        Pointer("double", e.GetPosition(Canvas));
        AfterPointer();
    }

    /// <summary>A right click, or a finger that rested and was lifted: the chart's menu.</summary>
    private void Canvas_RightTapped(object sender, RightTappedRoutedEventArgs e)
    {
        var at = e.GetPosition(Canvas);
        ChartMenu(at).ShowAt(Canvas, at);
        e.Handled = true;
    }

    // MARK: Controls

    private void TypeBox_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!syncingHeader && TypeBox.SelectedIndex >= 0) Run("type:" + typeIds[TypeBox.SelectedIndex]);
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
            await File.WriteAllBytesAsync(path, await Png(Root));
        }
        catch (Exception ex)
        {
            await File.WriteAllTextAsync(path + ".error.txt", ex.ToString());
        }
    }
}
