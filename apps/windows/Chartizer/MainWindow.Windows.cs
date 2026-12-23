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

    /// <summary>The open windows, in the core's order (AI control's window numbers).</summary>
    private static readonly List<MainWindow> OpenWindows = new();
    /// <summary>The first window of a start: the debug hooks are for it.</summary>
    private static MainWindow? first;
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
        foreach (var w in saved) new MainWindow(Text(w, "id")).Activate();
        Arrange(saved);
        Listen();
    }

    /// <summary>The native windows as the core has them now: a new one opens, a closed one goes, of each group of tabs the
    /// one in front shows, where the group is.</summary>
    private static void Arrange(JsonArray open)
    {
        foreach (var w in OpenWindows.Where(w => open.All(o => Text(o, "id") != w.windowId)).ToList()) { w.closed = true; w.Close(); }
        foreach (var o in open)
            if (OpenWindows.All(w => w.windowId != Text(o, "id"))) new MainWindow(Text(o, "id")).Activate();
        var order = open.Select(o => OpenWindows.First(w => w.windowId == Text(o, "id"))).ToList();
        OpenWindows.Clear();
        OpenWindows.AddRange(order);
        // (The tab in front first: its group is never without a window.)
        foreach (var (o, w) in open.Zip(order).OrderBy(x => !On(x.First, "tabShown")))
        {
            w.tabGroup = (string?)o!["tabGroup"];
            if (!On(o, "tabShown")) { w.AppWindow.Hide(); continue; }
            if (w.AppWindow.IsVisible) continue;
            if (Place(o["frame"]) is { } at) w.AppWindow.MoveAndResize(at);
            w.AppWindow.Show();
            w.Activate();
        }
        foreach (var w in order) w.ShowTabs();
    }

    private static RectInt32? Place(JsonNode? frame) =>
        frame is JsonArray { Count: 4 } f ? new RectInt32((int)(double)f[0]!, (int)(double)f[1]!, (int)(double)f[2]!, (int)(double)f[3]!) : null;

    /// <summary>The window where it was last time; else, and when no screen shows that place, 1440 × 900 at 100 % (AppWindow
    /// takes pixels, so scaled by the display's scaling) centred on the screen.</summary>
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
        var (w, h) = ((int)Math.Min(1440 * scale, area.Width * 0.92), (int)Math.Min(900 * scale, area.Height * 0.92));
        AppWindow.MoveAndResize(new RectInt32(area.X + (area.Width - w) / 2, area.Y + (area.Height - h) / 2, w, h));
    }

    /// <summary>Tells the core what only the app knows of the window: where it is (minimized, Windows gives a place off every
    /// screen), and whether it is in front and on the screen.</summary>
    private void TrackWindow()
    {
        void Tell(object o)
        {
            var q = Body(o);
            q["fn"] = "windowPlace";
            Here(q);
        }
        Activated += (_, e) =>
        {
            var front = e.WindowActivationState != WindowActivationState.Deactivated;
            if (front) lastActive = this;
            Tell(new { front });
        };
        AppWindow.Changed += (_, e) =>
        {
            if (closed) return;
            var shown = AppWindow.IsVisible && !Minimized;
            if (e.DidVisibilityChange || e.DidPresenterChange || e.DidSizeChange) Tell(new { visible = shown });
            if (shown && (e.DidSizeChange || e.DidPositionChange))
                Tell(new { frame = new[] { AppWindow.Position.X, AppWindow.Position.Y, AppWindow.Size.Width, AppWindow.Size.Height } });
        };
        Closed += (_, _) =>
        {
            speakSoon.Stop();
            OpenWindows.Remove(this);
            if (lastActive == this) lastActive = null;
            // (Closed by the core's word: it knows.)
            if (!closed) Here(new { fn = "windowClose" });
            closed = true;
            if (OpenWindows.Count == 0) Application.Current.Exit();
        };
    }

    private bool closed;

    /// <summary>A new window, or a tab beside this one, with a copy of the active chart.</summary>
    private void OpenNew(bool tab, string? symbol = null) => Call(new { fn = "windowOpen", from = windowId, tab, symbol, dark = IsDark });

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
        tabStrip.AddTabButtonClick += (_, _) => OpenNew(tab: true);
        tabStrip.TabCloseRequested += (_, e) => (e.Tab.Tag as MainWindow)?.Close();
        tabStrip.SelectionChanged += (_, _) =>
        {
            if (!syncingTabs && tabStrip.SelectedItem is TabViewItem { Tag: MainWindow w } && w != this) w.Here(new { fn = "windowShow" });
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
        foreach (var t in tabs)
        {
            var item = new TabViewItem { Header = t.AppWindow.Title, Tag = t };
            tabStrip.TabItems.Add(item);
            if (t == this) tabStrip.SelectedItem = item;
        }
        tabStrip.Visibility = tabs.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        syncingTabs = false;
    }

    // MARK: Undo

    /// <summary>Takes back the last change, the person's or an agent's (or does it again), in the window it was made in.</summary>
    private void Undo(bool redo = false)
    {
        var r = Here(new { fn = "undo", redo });
        if (OpenWindows.FirstOrDefault(w => w.windowId == Text(r, "window")) is { } w && w != this) w.Activate();
        Notice(Text(r, "text"));
    }
}
