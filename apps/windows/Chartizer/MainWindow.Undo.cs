using System.Text.Json.Nodes;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>Undo / redo of your own changes, on the core's edit history (control/more.rs), the same one an AI agent's
/// changes and its undo_edit / redo_edit tools use. The app says when something was saved (edit_changed) and what is no
/// edit (edit_base); the core tells what changed, what is one step, and what an undo puts back. Ctrl+Z, Ctrl+Y /
/// Ctrl+Shift+Z, and Undo / Redo at the top of the chart's menu.</summary>
public sealed partial class MainWindow
{
    private static bool canUndo, canRedo;
    private bool editSaved;

    private JsonNode? EditCall(string command, JsonObject? args = null)
    {
        string raw;
        lock (chartLock) raw = Native.Control(chart, new JsonObject { ["command"] = command, ["args"] = args ?? new JsonObject(), ["state"] = ControlState() }.ToJsonString());
        var r = JsonNode.Parse(raw)?["result"];
        if ((bool?)r?["can_undo"] is { } u) (canUndo, canRedo) = (u, (bool?)r["can_redo"] == true);
        return r;
    }

    /// <summary>One of the user's files was saved: maybe a change of yours in the window in front.</summary>
    private static void UserFileSaved() => (OpenWindows.FirstOrDefault(x => x.windowActive) ?? OpenWindows.FirstOrDefault())?.NoteEdit();

    /// <summary>The state as it is now is where the next change starts from: no step.</summary>
    private void ResetUndoBase() => EditCall("edit_base");

    /// <summary>Something was saved: once the current event is handled, what changed is a step of yours.</summary>
    private void NoteEdit()
    {
        if (editSaved) return;
        editSaved = true;
        if (!DispatcherQueue.TryEnqueue(() => { editSaved = false; if (OpenWindows.Contains(this)) EditCall("edit_changed"); })) editSaved = false;
    }

    /// <summary>"undo" or "redo", in the window and the chart the step is of.</summary>
    private void UndoRedo(string op)
    {
        var of = (string?)EditCall("edit_peek", new JsonObject { ["redo"] = op == "redo" })?["desk"];
        var w = OpenWindows.FirstOrDefault(x => x.windowId == of) ?? this;
        if (w != this) w.Activate();
        if ((bool?)w.RunSession(op + "_edit", new JsonObject(), false)["ok"] != true) w.Notice(W(op == "redo" ? "nothingToRedo" : "nothingToUndo"));
        ResetUndoBase();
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
