using System.Runtime.InteropServices;
using System.Text.Json.Nodes;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Graphics;

namespace Chartizer;

/// <summary>The app's windows and their tabs. The core has them (windows.rs: which are open, their charts, their places,
/// which share a tab strip and which tab is in front); there is a native window for each (`Arrange`). A tab is a window of
/// its own: those of a group show one at a time, in the same place, under a strip that lists them all. The app ends with
/// the last window.</summary>
public sealed partial class MainWindow
{
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("comctl32.dll")] private static extern bool SetWindowSubclass(IntPtr hwnd, WindowProc proc, nuint id, nuint data);
    [DllImport("comctl32.dll")] private static extern nint DefSubclassProc(IntPtr hwnd, uint message, nint w, nint l);
    private delegate nint WindowProc(IntPtr hwnd, uint message, nint w, nint l, nuint id, nuint data);

    /// <summary>No window is narrower than 800 points, which the fully folded header needs beside the watchlist
    /// (WM_GETMINMAXINFO; ptMinTrackSize is 24 bytes in). Held here and naming no window, so that a closed one is
    /// freed.</summary>
    private static readonly WindowProc Narrowest = (hwnd, message, w, l, _, _) =>
    {
        var done = DefSubclassProc(hwnd, message, w, l);
        if (message == 0x24) Marshal.WriteInt32(l, 24, (int)(800 * GetDpiForWindow(hwnd) / 96));
        return done;
    };

    /// <summary>The open windows, in the core's order (AI control's window numbers).</summary>
    private static readonly List<MainWindow> OpenWindows = new();
    /// <summary>The first window of a start: the debug hooks are for it.</summary>
    private readonly bool first;
    /// <summary>The window last in front.</summary>
    private static MainWindow? lastActive;
    private static MainWindow? Front => lastActive ?? OpenWindows.FirstOrDefault();
    /// <summary>The UI thread's queue, for the app's own work, which no window owns.</summary>
    private static readonly Microsoft.UI.Dispatching.DispatcherQueue UiQueue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();

    private readonly string windowId;
    private IntPtr WindowHandle => WinRT.Interop.WindowNative.GetWindowHandle(this);
    private bool Minimized => AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized };

    /// <summary>At start: the windows open last time (for a capture the first alone).</summary>
    internal static void OpenSaved()
    {
        var saved = Arr(Call(new { fn = "windowSaved" })?["windows"]);
        if (Debug("SCREENSHOT") != null || Debug("POPUP") != null) saved = new JsonArray(saved[0]!.DeepClone());
        Arrange(saved);
        Listen();
    }

    /// <summary>The native windows as the core has them now: a new one opens, a closed one goes, of each group of tabs the
    /// one in front shows, where the group is.</summary>
    private static void Arrange(JsonArray open)
    {
        foreach (var w in OpenWindows.Where(w => open.All(o => Text(o, "id") != w.windowId)).ToList()) { w.closed = true; w.Close(); }
        foreach (var o in open)
            // (None for one closed since.)
            if (OpenWindows.All(w => w.windowId != Text(o, "id")) && Call(new { fn = "windowOpen", window = Text(o, "id") }) is { } view)
                new MainWindow(Text(o, "id"), view).Activate();
        var order = open.Join(OpenWindows, o => Text(o, "id"), w => w.windowId, (o, w) => (Of: o, Window: w)).ToList();
        OpenWindows.Clear();
        OpenWindows.AddRange(order.Select(x => x.Window));
        // (The tab in front first: its group is never without a window.)
        foreach (var (o, w) in order.OrderBy(x => !On(x.Of, "tabShown")))
        {
            w.tabGroup = (string?)o!["tabGroup"];
            if (!On(o, "tabShown")) { w.AppWindow.Hide(); continue; }
            if (w.AppWindow.IsVisible) continue;
            if (Place(o["frame"]) is { } at) w.AppWindow.MoveAndResize(at);
            w.AppWindow.Show();
            w.Activate();
        }
        foreach (var w in OpenWindows) w.ShowTabs();
    }

    private static RectInt32? Place(JsonNode? frame) =>
        frame is JsonArray { Count: 4 } f ? new RectInt32((int)Num(f, 0), (int)Num(f, 1), (int)Num(f, 2), (int)Num(f, 3)) : null;

    /// <summary>The window where it was last time; else, and when no screen shows that place, as large as the core says (in
    /// points: AppWindow takes pixels) in the middle of the screen.</summary>
    private void PlaceWindow()
    {
        if (Place(view["frame"]) is { Width: >= 600, Height: >= 400 } r)
        {
            var on = DisplayArea.GetFromRect(r, DisplayAreaFallback.None)?.WorkArea;
            if (on is { } a && r.X < a.X + a.Width - 100 && r.Y < a.Y + a.Height - 60 && r.X + r.Width > a.X + 100 && r.Y >= a.Y - 20)
            {
                AppWindow.MoveAndResize(r);
                return;
            }
        }
        var scale = Math.Max(1.0, GetDpiForWindow(WindowHandle) / 96.0);
        var area = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        var size = Call(new { fn = "windowSize", width = area.Width / scale, height = area.Height / scale });
        var (w, h) = ((int)(Num(size, "width") * scale), (int)(Num(size, "height") * scale));
        AppWindow.MoveAndResize(new RectInt32(area.X + (area.Width - w) / 2, area.Y + (area.Height - h) / 2, w, h));
    }

    /// <summary>Tells the core what only the app knows of the window: where it is (minimized, Windows gives a place off every
    /// screen), and whether it is in front and on the screen.</summary>
    private void TrackWindow()
    {
        Activated += Fronted;
        AppWindow.Changed += Moved;
        Closed += Gone;
    }

    private void Fronted(object _, WindowActivatedEventArgs e)
    {
        var front = e.WindowActivationState != WindowActivationState.Deactivated;
        if (front) lastActive = this;
        Tell(new { front });
        TakeKeys();
    }

    private void Tell(object o)
    {
        var q = Body(o);
        q["fn"] = "windowPlace";
        Here(q);
    }

    private void Moved(AppWindow _, AppWindowChangedEventArgs e)
    {
        if (closed) return;
        if (e.DidSizeChange) Inset();
        var shown = AppWindow.IsVisible && !Minimized;
        if (e.DidVisibilityChange || e.DidPresenterChange || e.DidSizeChange) Tell(new { visible = shown });
        if (shown && (e.DidSizeChange || e.DidPositionChange))
            Tell(new { frame = new[] { AppWindow.Position.X, AppWindow.Position.Y, AppWindow.Size.Width, AppWindow.Size.Height } });
    }

    private void Gone(object _, WindowEventArgs e)
    {
        speakSoon.Stop();
        OpenWindows.Remove(this);
        if (lastActive == this) lastActive = null;
        // A closed window is freed with all in it, unless what the framework can't see into points back at it: the window's
        // own events, the watchlist's rows, and the canvas for as long as the window has it (late work finds an empty one).
        Activated -= Fronted;
        Closed -= Gone;
        Watchlist.ItemsSource = null;
        Canvas.RemoveFromVisualTree();
        Canvas = new();
        // (Closed by the core's word: it knows.)
        if (!closed) Here(new { fn = "windowClose" });
        closed = true;
        if (OpenWindows.Count > 0) return;
        Call(new { fn = "flush" });
        Application.Current.Exit();
    }

    private bool closed;

    /// <summary>The app was started again: the window last in front comes forward (App.xaml.cs).</summary>
    internal static void ComeForward() => UiQueue.TryEnqueue(() => Front?.BringForward());

    private void BringForward()
    {
        if (Minimized) ((OverlappedPresenter)AppWindow.Presenter).Restore();
        Activate();
        SetForegroundWindow(WindowHandle);
    }

    // MARK: Tabs

    private string? tabGroup;
    private readonly TabView tabStrip = new()
    {
        Visibility = Visibility.Collapsed, IsAddTabButtonVisible = true, TabWidthMode = TabViewWidthMode.SizeToContent,
        Margin = new Thickness(8, 0, 8, 4), CanReorderTabs = false, CanDragTabs = false,
    };
    private bool syncingTabs;
    private string shownTabs = "";

    /// <summary>The strip: a row under the title bar, there while the window has another tab.</summary>
    private void InitTabs()
    {
        Root.RowDefinitions.Insert(1, new RowDefinition { Height = GridLength.Auto });
        foreach (var c in Root.Children.OfType<FrameworkElement>())
            if (Grid.GetRow(c) is >= 1 and var r) Grid.SetRow(c, r + 1);
        tabStrip.AddTabButtonClick += (_, _) => Run("newTab");
        tabStrip.TabCloseRequested += (_, e) => OpenWindows.First(w => w.windowId == (string)e.Tab.Tag).Close();
        tabStrip.SelectionChanged += (_, _) =>
        {
            if (syncingTabs || tabStrip.SelectedItem is not TabViewItem { Tag: string id } || id == windowId) return;
            Call(new { fn = "windowShow", window = id });
            // (Another window shows now: this one's strip marks its own tab when it comes back.)
            SelectOwnTab();
        };
        Grid.SetRow(tabStrip, 1);
        Grid.SetColumnSpan(tabStrip, 2);
        Root.Children.Add(tabStrip);
    }

    private List<MainWindow> Tabs() => OpenWindows.Where(w => w == this || (tabGroup != null && w.tabGroup == tabGroup)).ToList();

    private void ShowTabs()
    {
        var tabs = Tabs();
        var now = string.Join("\n", tabs.Select(t => t.windowId + t.AppWindow.Title));
        if (now == shownTabs) return;
        shownTabs = now;
        syncingTabs = true;
        tabStrip.TabItems.Clear();
        foreach (var t in tabs) tabStrip.TabItems.Add(new TabViewItem { Header = t.AppWindow.Title, Tag = t.windowId });
        tabStrip.Visibility = Shown(tabs.Count > 1);
        SelectOwnTab();
    }

    private void SelectOwnTab()
    {
        syncingTabs = true;
        tabStrip.SelectedItem = tabStrip.TabItems.First(t => (string)((TabViewItem)t).Tag == windowId);
        syncingTabs = false;
    }
}
