using System.Text.Json.Nodes;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>Undo / redo of your own changes (Store.undoUserChange on the Mac): the active chart's settings
/// (indicators, averages, drawings, compares, scales, style), the watchlists, layouts, portfolios, strategies and
/// settings. The core's edit history decides what
/// is a step (changes within a second are one), what an undo or redo puts back and when a snapshot is forgotten
/// (control's `history`); the shell hands it the state before each change and puts back what it returns. Ctrl+Z,
/// Ctrl+Y / Ctrl+Shift+Z, and Undo / Redo at the top of the chart's menu. An AI agent's changes keep their own Undo
/// (the notice's button and the undo tool).</summary>
public sealed partial class MainWindow
{
    private JsonObject? lastSnap;
    private bool restoring, canUndo, canRedo;

    private static JsonObject? History(string op, JsonNode? snap)
    {
        var args = new JsonObject { ["op"] = op };
        if (snap != null) args["snap"] = snap.DeepClone();
        var r = JsonNode.Parse(Native.Control(IntPtr.Zero, new JsonObject { ["command"] = "history", ["args"] = args }.ToJsonString()));
        return r?["result"] as JsonObject;
    }

    private JsonObject SnapNow() => new()
    {
        ["settings"] = Cmd(new { cmd = "settings" })?.DeepClone() ?? new JsonObject(),
        ["watchlists"] = watchlistJson,
        // Whose chart settings these are (several windows share one history).
        ["window"] = windowId,
        ["cell"] = active,
        // Layouts, portfolios, strategies and prefs.json, as on the Mac (the core's userFilesNow).
        ["files"] = Call(new { fn = "swift.userFilesNow", dir = ConfigDir })?["files"]?.DeepClone(),
    };

    private static bool filesNoted;
    /// <summary>One of the user's files was saved: once the current event is handled, that is a change of yours.</summary>
    private static void UserFileSaved(string path)
    {
        if (filesNoted || System.IO.Path.GetFileName(path) is not ("layouts.json" or "portfolios.json" or "strategies.json" or "prefs.json")) return;
        if ((OpenWindows.FirstOrDefault(x => x.windowActive) ?? OpenWindows.FirstOrDefault()) is not { } w) return;
        filesNoted = true;
        if (!w.DispatcherQueue.TryEnqueue(() => { filesNoted = false; w.NoteEdit(); })) filesNoted = false;
    }

    /// <summary>Starts from the state as it is (at start, after switching the active chart): no step.</summary>
    private void ResetUndoBase() => lastSnap = SnapNow();

    /// <summary>After a change of yours (the chart's settings or the watchlists were saved): the state before it goes
    /// into the history.</summary>
    private void NoteEdit()
    {
        if (restoring) return;
        var now = SnapNow();
        var before = lastSnap;
        lastSnap = now;
        // The lists and the files are every window's: another window's next step starts from them as they are.
        foreach (var w in OpenWindows)
            if (w != this && w.lastSnap is { } s) { s["watchlists"] = now["watchlists"]?.DeepClone(); s["files"] = now["files"]?.DeepClone(); }
        if (before == null || before.ToJsonString() == now.ToJsonString()) return;
        if (History("note", before) is { } r) { canUndo = (bool?)r["can_undo"] == true; canRedo = (bool?)r["can_redo"] == true; }
    }

    /// <summary>"undo" or "redo": puts back the state the history returns; compares not loaded yet are fetched.</summary>
    private void UndoRedo(string op)
    {
        // A step of another open window, or of another chart of the grid: that one is shown and puts it back (and the
        // state a redo needs is its own).
        var of = History("peek_" + op, null);
        var w = (string?)of?["window"] is { } wid ? OpenWindows.FirstOrDefault(x => x.windowId == wid) ?? this : this;
        if ((int?)of?["cell"] is { } cell) w.Activate(cell);
        var r = History(op, w.SnapNow());
        if (r == null) return;
        w.canUndo = canUndo = (bool?)r["can_undo"] == true;
        w.canRedo = canRedo = (bool?)r["can_redo"] == true;
        if (r["restore"] is JsonObject back) w.Restore(back);
    }

    private async void Restore(JsonObject back)
    {
        restoring = true;
        try
        {
            if (back["settings"] is JsonObject st) Cmd(new JsonObject { ["cmd"] = "applySettings", ["settings"] = st.DeepClone() });
            if ((string?)back["watchlists"] is { Length: > 0 } w && w != watchlistJson)
            {
                watchlistJson = w;
                SaveWatchlist();
                ShowWatchlist();
                if (IsMainWindow) RefreshQuotes();
            }
            if (back["files"] is JsonObject files && Call(new { fn = "swift.userFilesPutBack", dir = ConfigDir, files })?["changed"] is JsonArray changed && changed.Count > 0)
                ReloadSynced(changed.Select(n => (string?)n ?? "").ToHashSet());
            SelectSeries(null);
            SaveChartSettings();
            SyncHeader();
            RefreshDrawTools();
            Canvas.Invalidate();
            var h = chart;
            var isDemo = demo;
            await Ci.Run(() => Native.Load(chartLock, h, "", "", isDemo, "compares"));
            LoadExtras();
            Canvas.Invalidate();
        }
        finally { restoring = false; }
        lastSnap = SnapNow();
    }

    /// <summary>Undo and Redo for the chart's menu, while there is something to undo or redo.</summary>
    private void AddUndoItems(MenuFlyout menu)
    {
        if (!canUndo && !canRedo) return;
        var u = new MenuFlyoutItem { Text = W("undo"), IsEnabled = canUndo, Icon = new SymbolIcon(Symbol.Undo) };
        u.Click += (_, _) => UndoRedo("undo");
        var rd = new MenuFlyoutItem { Text = W("redo"), IsEnabled = canRedo, Icon = new SymbolIcon(Symbol.Redo) };
        rd.Click += (_, _) => UndoRedo("redo");
        u.KeyboardAcceleratorTextOverride = "Ctrl+Z";
        rd.KeyboardAcceleratorTextOverride = "Ctrl+Y";
        menu.Items.Add(u);
        menu.Items.Add(rd);
        menu.Items.Add(new MenuFlyoutSeparator());
    }

    /// <summary>Debug hook: CHARTIZER_UNDO=undo removes the first indicator (a change of yours) and opens the chart's
    /// menu with Undo / Redo; =undone also undoes it (CI).</summary>
    private async void UndoDebug()
    {
        if (Environment.GetEnvironmentVariable("CHARTIZER_UNDO") is not ({ Length: > 0 } mode)) return;
        if ((Cmd(new { cmd = "studies" }) as JsonArray)?.FirstOrDefault()?["id"] is not JsonNode id) return;
        Cmd(new { cmd = "removeStudy", id = (string?)id });
        SaveChartSettings();
        Canvas.Invalidate();
        await Ci.Delay(1200);
        if (mode == "undone") UndoRedo("undo");
        else ChartMenu(new Windows.Foundation.Point(200, 200)).ShowAt(Canvas, new Windows.Foundation.Point(200, 200));
    }
}
