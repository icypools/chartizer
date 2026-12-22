using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;

namespace Chartizer;

/// <summary>The app's windows (ChartWindowState on the Mac): each MainWindow is one window with its own chart grid;
/// they share the watchlists, layouts and prefs. grid.json keeps them all (the core's saved_windows.rs), and the app ends
/// with the last one. Window numbers (AI control's `window`) are the order they were opened in.</summary>
public sealed partial class MainWindow
{
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr hwnd);

    /// <summary>The window where it was last time, or beside the one it came from; else, and when no screen shows that
    /// place, 1440 × 900 at 100 % (AppWindow takes pixels, so scaled by the display's scaling) centred on the screen. Its
    /// place is saved as it moves or resizes (FrameJson in grid.json), as the Mac keeps its windows'.</summary>
    private void PlaceWindow()
    {
        if (startGrid?["frame"] is JsonArray f && f.Count == 4 && (int?)f[2] is >= 600 && (int?)f[3] is >= 400)
        {
            var r = new Windows.Graphics.RectInt32((int?)f[0] ?? 0, (int?)f[1] ?? 0, (int?)f[2] ?? 0, (int?)f[3] ?? 0);
            var on = Microsoft.UI.Windowing.DisplayArea.GetFromRect(r, Microsoft.UI.Windowing.DisplayAreaFallback.None)?.WorkArea;
            if (on is { } a && r.X < a.X + a.Width - 100 && r.Y < a.Y + a.Height - 60 && r.X + r.Width > a.X + 100 && r.Y >= a.Y - 20)
            {
                AppWindow.MoveAndResize(r);
                return;
            }
        }
        var scale = Math.Max(1.0, GetDpiForWindow(WindowHandle) / 96.0);
        var area = Microsoft.UI.Windowing.DisplayArea.GetFromWindowId(AppWindow.Id, Microsoft.UI.Windowing.DisplayAreaFallback.Primary).WorkArea;
        var (w, h) = ((int)Math.Min(1440 * scale, area.Width * 0.92), (int)Math.Min(900 * scale, area.Height * 0.92));
        AppWindow.MoveAndResize(new Windows.Graphics.RectInt32(area.X + (area.Width - w) / 2, area.Y + (area.Height - h) / 2, w, h));
    }

    private DispatcherTimer? frameSave;

    /// <summary>A move or resize: the window's place saved a second after it stops.</summary>
    private void NoteFrame()
    {
        // Not before the first load is done (the first placement, the start's own resizes).
        if (!drawDemoDone || Minimized) return;
        if (frameSave == null)
        {
            frameSave = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
            frameSave.Tick += (_, _) => { frameSave.Stop(); SaveGrid(); };
        }
        frameSave.Stop();
        frameSave.Start();
    }

    private bool Minimized => AppWindow.Presenter is Microsoft.UI.Windowing.OverlappedPresenter { State: Microsoft.UI.Windowing.OverlappedPresenterState.Minimized };

    /// <summary>The open windows, in window-number order.</summary>
    private static readonly List<MainWindow> OpenWindows = new();
    /// <summary>The first of them, null once the last has closed. chart.json is its chart; the next one takes its place
    /// when it closes.</summary>
    private static MainWindow? Main => OpenWindows.FirstOrDefault();
    private readonly string windowId;
    private bool IsMainWindow => Main == this;
    /// <summary>The UI thread's queue, for the app's own work (quotes, sync, AI control), which no window owns.</summary>
    private static readonly Microsoft.UI.Dispatching.DispatcherQueue UiQueue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();

    /// <summary>This window's number (1-based).</summary>
    private int WindowNumber => OpenWindows.IndexOf(this) + 1;

    /// <summary>The windows grid.json keeps (the core's saved_windows.rs), none for a missing or damaged file.</summary>
    private static JsonArray SavedWindows() => SavedWindowsCall(new JsonObject())?["windows"] as JsonArray ?? new JsonArray();

    private static JsonNode? SavedWindowsCall(JsonObject o)
    {
        (o["fn"], o["file"]) = ("savedWindows", ReadUser(GridPath) ?? "");
        return Call(o);
    }

    /// <summary>Writes this window's snapshot into grid.json, keeping the other windows'.</summary>
    private void WriteWindow(JsonObject snap)
    {
        snap["id"] = windowId;
        if ((string?)SavedWindowsCall(new JsonObject { ["op"] = "put", ["window"] = snap })?["text"] is not { } text) return;
        Directory.CreateDirectory(ConfigDir);
        WriteUser(GridPath, text);
    }

    /// <summary>Forgets a closed window's snapshot.</summary>
    private static void ForgetWindow(string id)
    {
        if ((string?)SavedWindowsCall(new JsonObject { ["op"] = "forget", ["id"] = id })?["text"] is { } text) WriteUser(GridPath, text);
    }

    /// <summary>The window that was last in front (AI control's default window).</summary>
    private static MainWindow? LastActive;
    /// <summary>The snapshot the window starts from (saved, or a copy of the active chart); null on a first launch.</summary>
    private readonly JsonObject? startGrid;
    /// <summary>The snapshot is on the charts: from here on what the window has is saved over it.</summary>
    private bool restored;
    /// <summary>The window is in front; and it isn't minimised or behind another tab.</summary>
    private bool windowActive = true, windowShown = true;

    /// <summary>Keeps what the app knows of the window: whether it is in front and on screen (the quotes' pace follows).</summary>
    private void TrackActive()
    {
        Activated += (_, e) =>
        {
            windowActive = e.WindowActivationState != WindowActivationState.Deactivated;
            if (windowActive) LastActive = this;
            RefreshQuotes();
        };
        AppWindow.Changed += (_, e) =>
        {
            if (!e.DidPresenterChange && !e.DidVisibilityChange && !e.DidSizeChange) return;
            var shown = AppWindow.IsVisible && !Minimized;
            if (shown == windowShown) return;
            windowShown = shown;
            RefreshQuotes();
        };
    }

    /// <summary>The window last in front.</summary>
    private static MainWindow? Front => LastActive ?? Main;

    /// <summary>The window a command is for: `window` N, else the one last in front.</summary>
    private static MainWindow TargetWindow(JsonObject args)
    {
        if (args["window"] is JsonNode n && (int?)n is int k && k >= 1 && k <= OpenWindows.Count) return OpenWindows[k - 1];
        return Front ?? throw new InvalidOperationException(W("appNotReady"));
    }

    /// <summary>A window other than the first, before its first load: its active chart's setup on the session.</summary>
    private void ApplyStartChart()
    {
        if (startGrid?["cells"] is not JsonArray c || c.Count == 0) return;
        var a = Math.Clamp((int?)startGrid["active"] ?? 0, 0, c.Count - 1);
        if (c[a] is JsonObject l) Native.Command(chart, new JsonObject { ["cmd"] = "applyLayout", ["layout"] = l.DeepClone() }.ToJsonString());
    }

    /// <summary>The window's place and size, saved with its grid; minimized, Windows gives a place off every screen, so
    /// the last one it had stands.</summary>
    private JsonArray FrameJson()
    {
        if (!Minimized || frame == null) frame = new(AppWindow.Position.X, AppWindow.Position.Y, AppWindow.Size.Width, AppWindow.Size.Height);
        return (JsonArray)frame.DeepClone();
    }
    private JsonArray? frame;

    private void WindowClosed()
    {
        // The charts are freed after this: nothing may tick on them any more (a pending save runs now).
        perpTimer?.Stop();
        reconnectPoll?.Stop();
        speakSoon.Stop();
        if (viewSave?.IsEnabled == true) { viewSave.Stop(); SaveView(); }
        if (frameSave?.IsEnabled == true) { frameSave.Stop(); SaveGrid(); }
        var first = IsMainWindow;
        OpenWindows.Remove(this);
        if (LastActive == this) LastActive = null;
        // The last window stays saved: the next start opens it.
        if (Main is not { } next) { Application.Current.Exit(); return; }
        TabClosed();
        ForgetWindow(windowId);
        if (first) next.SaveChartSettings();
        Call(new { fn = "streamClose", window = windowId });
    }

    /// <summary>What a new window or tab starts from: one chart, a copy of the active one, in this window's place.</summary>
    private JsonObject ChartCopy() => new()
    {
        ["preset"] = JsonNode.Parse("""{"groups":[1],"columns":false}"""),
        ["cells"] = new JsonArray(CommandOn(chart, new { cmd = "layout", includeSymbol = true })?.DeepClone()),
        ["cellIDs"] = new JsonArray(Guid.NewGuid().ToString()),
        ["active"] = 0,
        ["showWatchlist"] = watchlistShown,
        ["frame"] = FrameJson(),
    };

    /// <summary>A new window (File > New Window on the Mac): its own grid, starting with a copy of the active chart.</summary>
    private MainWindow OpenNewWindow()
    {
        var start = ChartCopy();
        (start["frame"]![0], start["frame"]![1]) = ((int)start["frame"]![0]! + 32, (int)start["frame"]![1]! + 32);
        var w = new MainWindow(Guid.NewGuid().ToString(), start);
        w.Activate();
        return w;
    }

    /// <summary>At start: the windows open last time open again (for CI captures the first alone).</summary>
    internal static void OpenSaved()
    {
        var saved = SavedWindows().OfType<JsonObject>().Where(w => (string?)w["id"] is { Length: > 0 }).Select(w => (JsonObject)w.DeepClone()).ToList();
        // "main" is what the core calls the window of a file from before there were several.
        new MainWindow((string?)saved.FirstOrDefault()?["id"] ?? "main", saved.FirstOrDefault()).Activate();
        if (Environment.GetEnvironmentVariable("CHARTIZER_SCREENSHOT") is { Length: > 0 } || Environment.GetEnvironmentVariable("CHARTIZER_POPUP") is { Length: > 0 }) return;
        foreach (var w in saved.Skip(1)) new MainWindow((string)w["id"]!, w).Activate();
        HideBackTabs();
    }

    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr hwnd);

    /// <summary>The app was started again: the window last in front comes forward (App.xaml.cs).</summary>
    internal static void ComeForward() => UiQueue.TryEnqueue(() =>
    {
        if (Front is not { } w) return;
        if (w.Minimized) ((Microsoft.UI.Windowing.OverlappedPresenter)w.AppWindow.Presenter).Restore();
        w.Activate();
        SetForegroundWindow(w.WindowHandle);
    });
}
