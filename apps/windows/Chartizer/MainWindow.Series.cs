using System.Linq;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Chartizer;

/// <summary>The chart's right-click menu (the core's: menus.rs `chart`) and what its items and Delete do to a line, the
/// volume, a profile, a compare or a pane (selectSeries, removeSeries, deleteSelected, moveLayer); the visual order is
/// prefs.json "chart.layers", as on the Mac.</summary>
public sealed partial class MainWindow
{
    private void InitSeriesMenu()
    {
        Canvas.PointerCanceled += Canvas_PointerReleased;
        Canvas.RightTapped += (_, e) =>
        {
            var raw = e.GetPosition(Canvas);
            Activate(CellAt(raw));
            Canvas.Invalidate();
            ChartMenu(Local(raw)).ShowAt(Canvas, raw);
            e.Handled = true;
        };
    }

    private void SelectSeries(string? key)
    {
        Cmd(new JsonObject { ["cmd"] = "selectSeries", ["key"] = key });
        ShowLegend();
        Canvas.Invalidate();
    }

    /// <summary>Removes a series (the volume and the moving averages are indicators: removed too); without a key, what
    /// is selected, a drawing too.</summary>
    private void Remove(string? key)
    {
        var r = key == null ? Cmd(new { cmd = "deleteSelected" }) : Cmd(new { cmd = "removeSeries", key });
        if ((bool?)r?["removed"] != true) return;
        if ((bool?)r?["prefs"] == true && Cmd(new { cmd = "prefs" })?["chart.hidden"] is JsonNode hidden)
            SetPref(new JsonObject { ["chart.hidden"] = hidden.DeepClone() });
        SaveChartSettings();
        SyncHeader();
        RefreshDrawTools();
        Canvas.Invalidate();
    }

    private void MoveLayer(JsonObject move)
    {
        move["cmd"] = "moveLayer";
        var r = Cmd(move);
        if ((bool?)r?["ok"] != true) return;
        var layers = r!["layers"] as JsonArray ?? new JsonArray();
        // Every chart takes the order; prefs.json keeps it (removed when it's the shipped one).
        ApplyPrefsAll(new JsonObject { ["chart.layers"] = layers.DeepClone() });
        SetFilePref("chart.layers", layers.Count > 0 ? layers.DeepClone() : null);
        Canvas.Invalidate();
    }

    /// <summary>The chart's right-click menu at p (menus.rs `chart`, from the session's "chartMenu": what's under the
    /// pointer), after Undo / Redo of your own changes.</summary>
    private MenuFlyout ChartMenu(Windows.Foundation.Point p)
    {
        var menu = new MenuFlyout();
        AddUndoItems(menu);
        var items = Cmd(new { cmd = "chartMenu", x = p.X, y = p.Y })?["items"];
        if (menu.Items.Count > 0 && items is JsonArray { Count: > 0 }) menu.Items.Add(new MenuFlyoutSeparator());
        AddCoreItems(menu.Items, items, RunChartMenu);
        return menu;
    }

    /// <summary>Runs a chart-menu item by its id ("layer:&lt;move&gt;:&lt;key&gt;", "remove:&lt;key&gt;",
    /// "anchorVwap:&lt;time&gt;" carry their argument).</summary>
    private void RunChartMenu(string id)
    {
        var i = id.IndexOf(':');
        var (head, arg) = i < 0 ? (id, "") : (id[..i], id[(i + 1)..]);
        switch (head)
        {
            case "deleteDrawing": Remove(null); break;
            case "layer":
                var j = arg.IndexOf(':');
                if (j > 0) MoveLayer(new JsonObject { ["key"] = arg[(j + 1)..], ["move"] = arg[..j] });
                break;
            case "layerReset": MoveLayer(new JsonObject { ["reset"] = true }); break;
            case "remove": Remove(arg); break;
            case "resetView": AfterPointer(Cmd(new { cmd = "resetView" })); break;
            case "anchorVwap": MenuTool("add_indicator", new JsonObject { ["name"] = "VWAP", ["anchor"] = arg }); break;
            case "priceUp": MenuTool("move_pane", new JsonObject { ["id"] = "price", ["direction"] = "up" }); break;
            case "priceDown": MenuTool("move_pane", new JsonObject { ["id"] = "price", ["direction"] = "down" }); break;
            case "clearCompares": Cmd(new { cmd = "clearCompares" }); SaveChartSettings(); RefreshCompares(); Canvas.Invalidate(); break;
        }
    }

    /// <summary>One of the chart menu's items that the core's tools run (as an agent's would), noted as a step of
    /// your own undo.</summary>
    private void MenuTool(string name, JsonObject args)
    {
        var state = ControlState();
        state["shellUndo"] = true; // not a step of the agent's history
        var q = new JsonObject { ["command"] = name, ["args"] = args.DeepClone(), ["state"] = state };
        string raw;
        lock (chartLock) raw = Native.Control(chart, q.ToJsonString());
        if (JsonNode.Parse(raw)?["changes"] is JsonObject ch) ApplyControlChanges(ch);
        NoteEdit();
        Canvas.Invalidate();
    }

    /// <summary>Debug hook: CHARTIZER_SELECT_SERIES=x,y (or a key: volume, cmp:MSFT) selects that once the chart shows;
    /// CHARTIZER_CHART_MENU=x,y opens the chart's menu there (CI).</summary>
    private void SeriesDebug()
    {
        static Windows.Foundation.Point? At(string name)
        {
            if (Environment.GetEnvironmentVariable(name) is not { Length: > 0 } v) return null;
            var p = v.Split(',');
            return p.Length == 2 && double.TryParse(p[0], System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var x)
                && double.TryParse(p[1], System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var y) ? new(x, y) : null;
        }
        if (At("CHARTIZER_SELECT_SERIES") is { } s)
        {
            lock (chartLock) Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
            Cmd(new { cmd = "click", x = s.X, y = s.Y });
            Canvas.Invalidate();
        }
        else if (Environment.GetEnvironmentVariable("CHARTIZER_SELECT_SERIES") is { Length: > 0 } key) SelectSeries(key);
        // =scanpane: the menu over the first indicator pane found up from the bottom of the chart.
        // CHARTIZER_LEGEND_MENU=<n>: the menu of the legend's n-th line (from 1: the rows, the compares, the panes);
        // CHARTIZER_LEGEND_HOVER=<n>: that line as under the pointer.
        var legendLines = LegendRows.Children.Concat(CompareChips.Children).Concat(paneLines).OfType<LegendLine>().Where(l => l.Key != "").ToList();
        if (int.TryParse(Environment.GetEnvironmentVariable("CHARTIZER_LEGEND_MENU"), out var line) && legendLines.ElementAtOrDefault(line - 1) is { } row)
            row.OpenMenu(new Windows.Foundation.Point(20, 8));
        if (int.TryParse(Environment.GetEnvironmentVariable("CHARTIZER_LEGEND_HOVER"), out var over)) legendLines.ElementAtOrDefault(over - 1)?.Hover(true);
        if (Environment.GetEnvironmentVariable("CHARTIZER_CHART_MENU") == "scanpane")
        {
            lock (chartLock) Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
            var x = Canvas.ActualWidth * 0.4;
            for (var y = Canvas.ActualHeight - 40; y > 40; y -= 2)
            {
                if ((string?)Cmd(new { cmd = "click", x, y })?["on"] == "pane")
                {
                    var at = new Windows.Foundation.Point(x, y);
                    ChartMenu(at).ShowAt(Canvas, at);
                    break;
                }
            }
        }
        // =scan: the menu over the first series (not volume) found down the middle of the chart.
        if (Environment.GetEnvironmentVariable("CHARTIZER_CHART_MENU") == "scan")
        {
            lock (chartLock) Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
            var x = Canvas.ActualWidth * 0.6;
            for (var y = 30.0; y < Canvas.ActualHeight - 120; y += 1)
            {
                if ((string?)Cmd(new { cmd = "click", x, y })?["series"] is { Length: > 0 } k && k != "volume")
                {
                    var at = new Windows.Foundation.Point(x, y);
                    ChartMenu(at).ShowAt(Canvas, at);
                    break;
                }
            }
        }
        if (At("CHARTIZER_CHART_MENU") is { } m)
        {
            lock (chartLock) Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
            ChartMenu(m).ShowAt(Canvas, m);
        }
    }
}
