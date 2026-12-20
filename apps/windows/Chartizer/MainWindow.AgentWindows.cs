using System.Text.Json.Nodes;

namespace Chartizer;

/// <summary>The agent's undo of window and grid commands (the Mac's ShellSnapshot: windows and their grids): the core's
/// undo stack holds the charts' state, this one what the shell keeps. After each agent command, what it changed in the
/// windows becomes one step: a window it opened closes again, a window it closed reopens with its grid, a grid goes
/// back (its layout, the other charts' symbols and timeframes, sync, shared timeframe, watchlist shown). A step
/// remembers the core's undo depth just after it, so the undo tool and the notice's Undo take the latest step of
/// either stack (a command that made both is undone in both).</summary>
public sealed partial class MainWindow
{
    private sealed record WindowStep(string Kind, string Id, JsonObject? Snap);

    private static readonly List<(int Depth, bool Core, long No, WindowStep Step)> WindowUndo = new();
    private static long agentCommandNo;

    private static int CoreUndoDepth() => (int?)Call(new { fn = "controlUndoDepth" })?["depth"] ?? 0;

    private static Dictionary<string, JsonObject> GridsNow() => OpenWindows.ToDictionary(w => w.windowId, w => w.Snapshot());

    /// <summary>What a grid step compares: the grid's shape and each chart's symbol and timeframe (the rest of the active
    /// chart is the core's undo).</summary>
    private static string GridKey(JsonObject s)
    {
        var cells = s["cells"] as JsonArray ?? new JsonArray();
        var a = (int?)s["active"] ?? 0;
        var others = new JsonArray(cells.Select(c => (JsonNode)$"{(string?)c?["symbol"]}|{(string?)c?["interval"]}").ToArray());
        return new JsonObject
        {
            ["preset"] = s["preset"]?.DeepClone(), ["active"] = a, ["cells"] = others, ["sync"] = s["sync"]?.DeepClone(),
            ["sharedInterval"] = s["sharedInterval"]?.DeepClone(), ["ownInterval"] = s["ownInterval"]?.DeepClone(),
            ["showWatchlist"] = s["showWatchlist"]?.DeepClone(),
        }.ToJsonString();
    }

    /// <summary>After an agent's command: what it changed in the windows and grids, as one undo step.</summary>
    private static void NoteWindowSteps(Dictionary<string, JsonObject> before, int depth0)
    {
        var after = GridsNow();
        var depth = CoreUndoDepth();
        var core = depth > depth0;
        var no = ++agentCommandNo;
        var steps = new List<WindowStep>();
        foreach (var id in after.Keys.Where(k => !before.ContainsKey(k))) steps.Add(new WindowStep("close", id, null));
        foreach (var (id, snap) in before.Where(p => !after.ContainsKey(p.Key))) steps.Add(new WindowStep("reopen", id, snap));
        foreach (var (id, snap) in before.Where(p => after.ContainsKey(p.Key)))
            if (GridKey(snap) != GridKey(after[id])) steps.Add(new WindowStep("grid", id, snap));
        foreach (var s in steps) WindowUndo.Add((depth, core, no, s));
        // As deep as the core's stack keeps.
        if (WindowUndo.Count > 50) WindowUndo.RemoveRange(0, WindowUndo.Count - 50);
    }

    /// <summary>The undo tool and the notice's Undo.</summary>
    private JsonNode AgentUndo(JsonObject args)
    {
        var depth = CoreUndoDepth();
        if (WindowUndo.Count > 0 && WindowUndo[^1].Depth == depth)
        {
            var no = WindowUndo[^1].No;
            var core = false;
            while (WindowUndo.Count > 0 && WindowUndo[^1].No == no)
            {
                var e = WindowUndo[^1];
                WindowUndo.RemoveAt(WindowUndo.Count - 1);
                core |= e.Core;
                UndoWindowStep(e.Step);
            }
            if (core) TargetWindow(new JsonObject()).RunSession("undo", new JsonObject(), false);
            return new JsonObject
            {
                ["ok"] = true, ["result"] = new JsonObject { ["undone"] = true, ["remaining"] = CoreUndoDepth() + WindowUndo.Count },
                ["mutates"] = false, ["changes"] = new JsonObject(),
            };
        }
        var r = TargetWindow(args).RunSession("undo", args, false);
        if (r["result"] is JsonObject res && res["remaining"] != null) res["remaining"] = CoreUndoDepth() + WindowUndo.Count;
        return r;
    }

    private static void UndoWindowStep(WindowStep step)
    {
        var open = OpenWindows.FirstOrDefault(w => w.windowId == step.Id);
        switch (step.Kind)
        {
            case "close":
                if (open is { IsMainWindow: false }) open.Close();
                break;
            case "reopen" when open == null && step.Snap is { } snap:
            {
                var w = new MainWindow(step.Id, (JsonObject)snap.DeepClone());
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
            case "cell" when open != null && step.Snap is { } c && (int?)c["cell"] is { } k && k < open.cells.Count:
                lock (open.chartLock)
                    Native.Control(open.cells[k], new JsonObject { ["command"] = "restore", ["args"] = new JsonObject { ["snapshot"] = c["before"]?.DeepClone() } }.ToJsonString());
                open.Canvas.Invalidate();
                break;
            case "grid" when open != null && step.Snap is { } g:
                open.ApplySnapshot(g, false);
                open.SetWatchlistShown((bool?)g["showWatchlist"] != false);
                open.SaveGrid();
                open.Canvas.Invalidate();
                break;
        }
    }
}
