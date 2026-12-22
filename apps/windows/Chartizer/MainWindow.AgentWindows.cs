using System.Text.Json.Nodes;

namespace Chartizer;

/// <summary>The agent's undo of window and grid commands: the core keeps the steps (control/window_steps.rs) among its
/// own, this app puts back what one names: closes a window the agent opened, reopens one it closed with its grid, or
/// restores a grid.</summary>
public sealed partial class MainWindow
{
    private static JsonNode? WindowSteps(JsonObject q)
    {
        q["fn"] = "windowSteps";
        return Call(q);
    }

    private static JsonObject GridsNow() => new(OpenWindows.Select(w => KeyValuePair.Create(w.windowId, (JsonNode?)w.Snapshot())));

    /// <summary>The undo tool and the notice's Undo: the latest window step, else the core's.</summary>
    private JsonNode AgentUndo(JsonObject args)
    {
        var t = WindowSteps(new JsonObject { ["op"] = "take" });
        foreach (var step in t?["steps"] as JsonArray ?? new JsonArray()) if (step is JsonObject s) UndoWindowStep(s);
        var r = (bool?)t?["core"] == true
            ? TargetWindow(args).RunSession("undo", args, false)
            : new JsonObject { ["ok"] = true, ["result"] = new JsonObject { ["undone"] = true }, ["mutates"] = false, ["changes"] = new JsonObject() };
        if (r["result"] is JsonObject res) res["remaining"] = WindowSteps(new JsonObject())?["left"]?.DeepClone();
        return r;
    }

    private static void UndoWindowStep(JsonObject step)
    {
        var id = (string?)step["id"] ?? "";
        var open = OpenWindows.FirstOrDefault(w => w.windowId == id);
        switch ((string?)step["kind"])
        {
            case "close":
                if (open is { IsMainWindow: false }) open.Close();
                break;
            case "reopen" when open == null && step["grid"] is JsonObject snap:
            {
                var w = new MainWindow(id, (JsonObject)snap.DeepClone());
                w.Activate();
                // A tab comes back behind the tab in front of its group.
                if (w.tabGroup != null && OpenWindows.Any(m => m != w && m.tabGroup == w.tabGroup && !m.hiddenAsTab))
                {
                    w.hiddenAsTab = true;
                    w.AppWindow.Hide();
                }
                else if (w.tabGroup != null && !OpenWindows.Any(m => m != w && m.tabGroup == w.tabGroup)) w.tabGroup = null;
                RefreshTabStrips();
                break;
            }
            case "cell" when open != null && (int?)step["cell"] is { } k && k < open.cells.Count:
                lock (open.chartLock)
                    Native.Control(open.cells[k], new JsonObject { ["command"] = "restore", ["args"] = new JsonObject { ["snapshot"] = step["before"]?.DeepClone() } }.ToJsonString());
                open.Canvas.Invalidate();
                break;
            case "grid" when open != null:
                open.EditWindow(new JsonObject { ["op"] = "restore", ["snapshot"] = step["grid"]?.DeepClone() });
                break;
        }
    }
}
