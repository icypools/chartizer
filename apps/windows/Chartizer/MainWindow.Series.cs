using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Chartizer;

/// <summary>Lines, volume, profiles and compares on the price chart (ChartView's seriesHit and its menus): a click
/// selects what's under it (drawn stronger), Delete removes it (the volume and the moving averages too); the chart's right-click menu
/// has Visual order for what's under the pointer and Arrange all (front to back), with Reset order. The hit test, the
/// order and the moves are the core's (seriesAt, selectSeries, removeSeries, layers, moveLayer); the order is
/// prefs.json "chart.layers", as on the Mac.</summary>
public sealed partial class MainWindow
{
    private string? selectedSeries;

    private static readonly (string Key, string Title)[] LayerMoves =
        { ("front", "Bring to front"), ("forward", "Bring forward"), ("backward", "Send backward"), ("back", "Send to back") };

    private void InitSeriesMenu()
    {
        Canvas.RightTapped += (_, e) =>
        {
            var raw = e.GetPosition(Canvas);
            Activate(CellAt(raw));
            ChartMenu(Local(raw)).ShowAt(Canvas, raw);
            e.Handled = true;
        };
    }

    /// <summary>After a click that placed or picked no drawing: select the series under it (or none).</summary>
    private void SelectSeriesAt(double x, double y)
    {
        // Not on a line of the price chart: a click in an indicator pane selects that indicator (ChartView.tap).
        var key = (string?)Cmd(new { cmd = "seriesAt", x, y })?["key"] ?? (string?)Cmd(new { cmd = "paneAt", x, y })?["key"];
        SelectSeries(key);
    }

    private void SelectSeries(string? key)
    {
        if (key == null && selectedSeries == null) return;
        Cmd(new JsonObject { ["cmd"] = "selectSeries", ["key"] = key });
        selectedSeries = key;
        Canvas.Invalidate();
    }

    /// <summary>Removes a series (the volume and the moving averages are indicators: removed too); false when nothing
    /// was removed.</summary>
    private bool RemoveSeries(string key)
    {
        var r = Cmd(new { cmd = "removeSeries", key });
        if ((bool?)r?["removed"] != true) return false;
        if (selectedSeries == key) selectedSeries = null;
        if ((bool?)r?["prefs"] == true && Cmd(new { cmd = "prefs" })?["chart.hidden"] is JsonNode hidden)
            SetPref(new JsonObject { ["chart.hidden"] = hidden.DeepClone() });
        SaveChartSettings();
        SyncHeader();
        Canvas.Invalidate();
        return true;
    }

    /// <summary>Delete with a selected series: removes it (true), else the drawing's Delete runs.</summary>
    private bool DeleteSelectedSeries() => selectedSeries is { } k && RemoveSeries(k);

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

    private string SeriesTitle(string key, JsonArray items)
    {
        var k = key.StartsWith("ma:") ? "ma" : key;
        if ((string?)items.FirstOrDefault(i => (string?)i!["key"] == k)?["title"] is { } t) return t;
        // An indicator in its own pane ("st:<id>", not in the price chart's visual order): its short name.
        if (key.StartsWith("st:") && (Cmd(new { cmd = "studies" }) as JsonArray)?.FirstOrDefault(x => (string?)x?["id"] == key[3..]) is { } st)
            return (string?)st["short"] ?? (string?)st["name"] ?? key;
        return key;
    }

    private MenuFlyout ChartMenu(Windows.Foundation.Point p)
    {
        var menu = new MenuFlyout();
        AddUndoItems(menu);
        var ds = Cmd(new { cmd = "drawState" });
        var drawing = ds?["selected"] != null;
        if (drawing)
        {
            var del = new MenuFlyoutItem { Text = "Delete Drawing" };
            del.Click += (_, _) => DeleteSelectedDrawing();
            menu.Items.Add(del);
        }
        var layers = Cmd(new { cmd = "layers" });
        var items = layers?["items"] as JsonArray ?? new JsonArray();
        var hit = (string?)Cmd(new { cmd = "seriesAt", x = p.X, y = p.Y })?["key"] ?? (string?)Cmd(new { cmd = "paneAt", x = p.X, y = p.Y })?["key"];
        // What's under the pointer, else the price (the drawings when one is selected).
        var target = drawing ? "drawings" : hit is { } h ? (h.StartsWith("ma:") ? "ma" : h) : "price";
        MenuFlyoutSubItem Moves(string text, string key)
        {
            var sub = new MenuFlyoutSubItem { Text = text };
            var item = items.FirstOrDefault(i => (string?)i!["key"] == key);
            foreach (var (m, title) in LayerMoves)
            {
                var mi = new MenuFlyoutItem { Text = title, IsEnabled = (bool?)item?["moves"]?[m] == true };
                mi.Click += (_, _) => MoveLayer(new JsonObject { ["key"] = key, ["move"] = m });
                sub.Items.Add(mi);
            }
            return sub;
        }
        if (items.Any(i => (string?)i!["key"] == target))
        {
            if (menu.Items.Count > 0) menu.Items.Add(new MenuFlyoutSeparator());
            menu.Items.Add(Moves("Visual order", target));
            var all = new MenuFlyoutSubItem { Text = "Arrange All (Front to Back)" };
            foreach (var i in items)
            {
                var key = (string?)i!["key"] ?? "";
                all.Items.Add(Moves((key == target ? "✓ " : "") + ((string?)i["title"] ?? key), key));
            }
            if ((bool?)layers?["custom"] == true)
            {
                all.Items.Add(new MenuFlyoutSeparator());
                var reset = new MenuFlyoutItem { Text = "Reset Order" };
                reset.Click += (_, _) => MoveLayer(new JsonObject { ["reset"] = true });
                all.Items.Add(reset);
            }
            menu.Items.Add(all);
        }
        if (hit != null)
        {
            var rm = new MenuFlyoutItem { Text = hit == "volume" ? "Remove volume" : $"Remove {SeriesTitle(hit, items)}" };
            rm.Click += (_, _) => RemoveSeries(hit);
            menu.Items.Add(rm);
        }
        menu.Items.Add(new MenuFlyoutSeparator());
        var resetView = new MenuFlyoutItem { Text = "Reset Chart View" };
        resetView.Click += (_, _) => { lock (chartLock) Native.cz_chart_reset_view(chart); NoteZoom(active); Canvas.Invalidate(); };
        menu.Items.Add(resetView);
        // Anchor a VWAP on the bar under the pointer (the crosshair's), in local time as on the Mac.
        // On the price chart: a time under the pointer and no indicator pane there (the crosshair goes to the
        // right-click's point, which a pen or touch press doesn't hover first).
        lock (chartLock) Native.cz_chart_hover(chart, p.X, p.Y);
        if (Cmd(new { cmd = "hoverTime" })?["time"] is JsonValue tv && tv.TryGetValue(out double t) && Cmd(new { cmd = "paneAt", x = p.X, y = p.Y })?["key"] is null)
        {
            var iv = Native.Interval(chart);
            var intraday = iv.Length > 0 && char.IsLower(iv[^1]);
            var when = DateTimeOffset.FromUnixTimeSeconds((long)t).ToLocalTime();
            var anchor = new MenuFlyoutItem { Text = $"Anchor VWAP here ({when.ToString(intraday ? "MMM d, yyyy HH:mm" : "MMM d, yyyy")})" };
            anchor.Click += (_, _) => MenuTool("add_indicator", new JsonObject { ["name"] = "VWAP", ["anchor"] = ((long)t).ToString() });
            menu.Items.Add(anchor);
        }
        // Move the price chart among the indicator panes (the Mac's two items).
        var stack = RunSession("list_panes", new JsonObject(), false)["result"] as JsonArray ?? new JsonArray();
        if (stack.Count > 1)
        {
            var at = stack.Select(x => (string?)x?["id"]).ToList().IndexOf("price");
            foreach (var (title, dir, can) in new[] { ("Move Price Chart Up", "up", at > 0), ("Move Price Chart Down", "down", at < stack.Count - 1) })
            {
                var mi = new MenuFlyoutItem { Text = title, IsEnabled = can };
                mi.Click += (_, _) => MenuTool("move_pane", new JsonObject { ["id"] = "price", ["direction"] = dir });
                menu.Items.Add(mi);
            }
        }
        return menu;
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
            SelectSeriesAt(s.X, s.Y);
        }
        else if (Environment.GetEnvironmentVariable("CHARTIZER_SELECT_SERIES") is { Length: > 0 } key) SelectSeries(key);
        // =scanpane: the menu over the first indicator pane found up from the bottom of the chart.
        if (Environment.GetEnvironmentVariable("CHARTIZER_CHART_MENU") == "scanpane")
        {
            lock (chartLock) Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
            var x = Canvas.ActualWidth * 0.4;
            for (var y = Canvas.ActualHeight - 40; y > 40; y -= 2)
            {
                if ((string?)Cmd(new { cmd = "paneAt", x, y })?["key"] is { Length: > 0 })
                {
                    var at = new Windows.Foundation.Point(x, y);
                    SelectSeriesAt(x, y);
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
                if ((string?)Cmd(new { cmd = "seriesAt", x, y })?["key"] is { Length: > 0 } k && k != "volume")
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
