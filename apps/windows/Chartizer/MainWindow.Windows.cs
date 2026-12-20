using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;

namespace Chartizer;

/// <summary>The app's windows (ChartWindowState on the Mac): each MainWindow is one window with its own chart grid;
/// they share the watchlists, layouts and prefs. grid.json keeps them all, {"windows": [snapshot + "id"]}, the main
/// window first (an older grid.json, one snapshot, is the main window's). Window numbers (AI control's `window`) are
/// the order they were opened in, the main window 1.</summary>
public sealed partial class MainWindow
{
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr hwnd);

    /// <summary>The main window where it was last time, else 1440 × 900 at 100 % (AppWindow takes pixels, so scaled by
    /// the display's scaling) centred on the screen; kept within a screen's work area. Its place is saved as it moves
    /// or resizes (FrameJson in grid.json), as the Mac keeps its windows'.</summary>
    private void PlaceWindow()
    {
        if (IsMainWindow && SavedWindow()?["frame"] is JsonArray f && f.Count == 4 && (int?)f[2] is >= 600 && (int?)f[3] is >= 400)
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
        // Not before the saved grid is back (the first placement, the start's own resizes): that would save over it.
        if (!drawDemoDone) return;
        if (frameSave == null)
        {
            frameSave = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
            frameSave.Tick += (_, _) => { frameSave.Stop(); SaveGrid(); };
        }
        frameSave.Stop();
        frameSave.Start();
    }

    private const string MainWindowId = "main";
    /// <summary>The open windows, in window-number order.</summary>
    private static readonly List<MainWindow> OpenWindows = new();
    private string windowId = MainWindowId;
    private bool IsMainWindow => windowId == MainWindowId;

    /// <summary>This window's number (1-based).</summary>
    private int WindowNumber => OpenWindows.IndexOf(this) + 1;

    /// <summary>The windows grid.json keeps (an older single snapshot read as the main window's).</summary>
    private static JsonArray SavedWindows()
    {
        if (!File.Exists(GridPath)) return new JsonArray();
        JsonNode? saved;
        try { saved = JsonNode.Parse(ReadUser(GridPath) ?? "null"); } catch { return new JsonArray(); }
        if (saved?["windows"] is JsonArray list) return (JsonArray)list.DeepClone();
        if (saved is JsonObject one && one["preset"] != null)
        {
            var main = (JsonObject)one.DeepClone();
            main["id"] = MainWindowId;
            return new JsonArray(main);
        }
        return new JsonArray();
    }

    /// <summary>This window's saved snapshot, or null.</summary>
    private JsonObject? SavedWindow() =>
        SavedWindows().OfType<JsonObject>().FirstOrDefault(w => (string?)w["id"] == windowId) is { } w ? (JsonObject)w.DeepClone() : null;

    /// <summary>Writes this window's snapshot into grid.json, keeping the other windows'.</summary>
    private void WriteWindow(JsonObject snap)
    {
        snap["id"] = windowId;
        var list = SavedWindows();
        var at = list.Select((w, i) => (w, i)).FirstOrDefault(p => (string?)p.w?["id"] == windowId);
        if (at.w != null) list[at.i] = snap; else list.Add(snap);
        Directory.CreateDirectory(ConfigDir);
        WriteUser(GridPath, new JsonObject { ["windows"] = list }.ToJsonString());
    }

    /// <summary>Forgets a closed window's snapshot.</summary>
    private static void ForgetWindow(string id)
    {
        var list = SavedWindows();
        var keep = new JsonArray(list.Where(w => (string?)w?["id"] != id).Select(w => w!.DeepClone()).ToArray());
        if (keep.Count == list.Count) return;
        WriteUser(GridPath, new JsonObject { ["windows"] = keep }.ToJsonString());
    }

    /// <summary>The window that was last in front (AI control's default window).</summary>
    private static MainWindow? LastActive;
    /// <summary>The main window closed: the app quits and the other windows stay saved for the next start.</summary>
    private static bool closingApp;
    /// <summary>Another window's grid to start from (saved, or a copy of the active chart).</summary>
    private JsonObject? startGrid;

    private void TrackActive() => Activated += (_, e) => { if (e.WindowActivationState != WindowActivationState.Deactivated) LastActive = this; };

    /// <summary>The window a command is for: `window` N, else the one last in front.</summary>
    private MainWindow TargetWindow(JsonObject args)
    {
        if (args["window"] is JsonNode n && (int?)n is int k && k >= 1 && k <= OpenWindows.Count) return OpenWindows[k - 1];
        return LastActive is { } l && OpenWindows.Contains(l) ? l : this;
    }

    /// <summary>Another window, before its first load: its active chart's setup on the session.</summary>
    private void ApplyStartChart()
    {
        if (startGrid?["cells"] is not JsonArray c || c.Count == 0) return;
        var a = Math.Clamp((int?)startGrid["active"] ?? 0, 0, c.Count - 1);
        if (c[a] is JsonObject l) Native.Command(chart, new JsonObject { ["cmd"] = "applyLayout", ["layout"] = l.DeepClone() }.ToJsonString());
    }

    /// <summary>Another window, after its first load: the rest of its grid, then saved.</summary>
    private void RestoreStartGrid()
    {
        if (startGrid is { } g)
        {
            if ((g["cells"] as JsonArray)?.Count > 1) ApplySnapshot(g, false);
            if ((bool?)g["showWatchlist"] == false) SetWatchlistShown(false);
        }
        SaveGrid();
    }

    /// <summary>Another window's own setup: placed where it was (or beside the window it came from), tracked.</summary>
    private void InitOtherWindow()
    {
        if (startGrid?["frame"] is JsonArray f && f.Count == 4)
        {
            AppWindow.Move(new Windows.Graphics.PointInt32((int?)f[0] ?? 0, (int?)f[1] ?? 0));
            AppWindow.Resize(new Windows.Graphics.SizeInt32(Math.Max(600, (int?)f[2] ?? 1440), Math.Max(400, (int?)f[3] ?? 900)));
        }
    }

    /// <summary>The window's place and size, saved with its grid.</summary>
    private JsonArray FrameJson() => new(AppWindow.Position.X, AppWindow.Position.Y, AppWindow.Size.Width, AppWindow.Size.Height);

    private void WindowClosed()
    {
        // The charts are freed after this: nothing may tick on them any more (a pending zoom save runs now).
        perpTimer?.Stop();
        if (zoomSave?.IsEnabled == true) { zoomSave.Stop(); SaveChartSettings(); }
        OpenWindows.Remove(this);
        if (LastActive == this) LastActive = null;
        if (IsMainWindow)
        {
            closingApp = true;
            foreach (var w in OpenWindows.ToList()) { w.SaveGrid(); w.Close(); }
            Application.Current.Exit();
        }
        else
        {
            TabClosed();
            if (!closingApp) ForgetWindow(windowId);
        }
    }

    /// <summary>A new window (File > New Window on the Mac): its own grid, starting with a copy of the active chart.</summary>
    private MainWindow OpenNewWindow()
    {
        var start = new JsonObject
        {
            ["preset"] = JsonNode.Parse("""{"groups":[1],"columns":false}"""),
            ["cells"] = new JsonArray(CommandOn(chart, new { cmd = "layout", includeSymbol = true })?.DeepClone()),
            ["active"] = 0,
            ["showWatchlist"] = watchlistShown,
            ["frame"] = new JsonArray(AppWindow.Position.X + 32, AppWindow.Position.Y + 32, AppWindow.Size.Width, AppWindow.Size.Height),
        };
        var w = new MainWindow(Guid.NewGuid().ToString(), start);
        w.Activate();
        return w;
    }

    /// <summary>At start: the other windows open last time open again (not for CI captures).</summary>
    internal static void RestoreSavedWindows()
    {
        if (Environment.GetEnvironmentVariable("CHARTIZER_SCREENSHOT") is { Length: > 0 } || Environment.GetEnvironmentVariable("CHARTIZER_POPUP") is { Length: > 0 }) return;
        foreach (var saved in SavedWindows().OfType<JsonObject>())
        {
            if ((string?)saved["id"] is not { Length: > 0 } id || id == MainWindowId) continue;
            new MainWindow(id, (JsonObject)saved.DeepClone()).Activate();
        }
        // The main window's own tab group comes from its saved grid too.
        if (OpenWindows.FirstOrDefault(w => w.IsMainWindow) is { } main && main.SavedWindow() is { } ms)
        {
            main.tabGroup = (string?)ms["tabGroup"];
            main.startGrid ??= ms;
        }
        HideBackTabs();
    }
}
