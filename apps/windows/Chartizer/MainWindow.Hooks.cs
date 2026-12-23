using System.Globalization;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>Debug hooks on the chart, once it has its bars (CI's captures).</summary>
public sealed partial class MainWindow
{
    /// <summary>A hook's "x,y", null when it isn't that.</summary>
    private static Windows.Foundation.Point? DebugPoint(string name)
    {
        var p = (Debug(name) ?? "").Split(',');
        return p.Length == 2 && double.TryParse(p[0], NumberStyles.Float, CultureInfo.InvariantCulture, out var x)
            && double.TryParse(p[1], NumberStyles.Float, CultureInfo.InvariantCulture, out var y) ? new(x, y) : null;
    }

    private static Windows.Foundation.Point? Spot(JsonNode? at) => (double?)at?["x"] is { } x && (double?)at["y"] is { } y ? new(x, y) : null;

    private void OpenChartMenu(Windows.Foundation.Point at) => ChartMenu(at).ShowAt(Canvas, at);

    private void ChartDebug()
    {
        // (What is where on the chart is known once it is drawn.)
        Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
        // CHARTIZER_HOVER=x,y: the pointer there.
        if (DebugPoint("HOVER") is { } over) Pointer("move", over);
        // CHARTIZER_ZOOM_IN=n: zoomed in n wheel steps.
        if (int.TryParse(Debug("ZOOM_IN"), out var n))
            for (var k = 0; k < n; k++) Pointer("wheel", new(Canvas.ActualWidth / 2, Canvas.ActualHeight / 2), more: new { dy = 1 });
        // CHARTIZER_EXT_LINE=1: an after-hours quote on the chart (the extended-hours price line).
        if (Debug("EXT_LINE") != null) Cmd(new { cmd = "demoExtended" });
        // CHARTIZER_EVENTS=demo: generated events; =card: with the latest earnings card open.
        if (Debug("EVENTS") is { } events)
        {
            Cmd(new { cmd = "demoEvents" });
            Native.Render(chart, Canvas.ActualWidth, Canvas.ActualHeight);
            if (events == "card" && Spot(Cmd(new { cmd = "eventSpots", last = "earnings" })) is { } bubble) { Pointer("tap", bubble); ShowNow(); }
        }
        // CHARTIZER_SELECT_SERIES=x,y or a key (volume, cmp:MSFT): that one selected.
        if (DebugPoint("SELECT_SERIES") is { } s) Pointer("tap", s);
        else if (Debug("SELECT_SERIES") is { } key) SelectSeries(key);
        // CHARTIZER_LEGEND_MENU=n: the menu of the legend's n-th line (from 1: the rows, the compares, the panes);
        // CHARTIZER_LEGEND_HOVER=n: that line as under the pointer.
        var lines = LegendRows.Children.Concat(CompareChips.Children).Concat(paneLines).OfType<LegendLine>().Where(l => l.Key != "").ToList();
        if (int.TryParse(Debug("LEGEND_MENU"), out var line)) lines.ElementAtOrDefault(line - 1)?.OpenMenu(new(20, 8));
        if (int.TryParse(Debug("LEGEND_HOVER"), out var under)) lines.ElementAtOrDefault(under - 1)?.Hover(true);
        // CHARTIZER_CHART_MENU=x,y: the chart's menu there; =scan: over the first series (not volume) down the middle of the
        // chart; =scanpane: in the bottom indicator pane, just above the time axis.
        var menu = Debug("CHART_MENU") switch
        {
            null => null,
            "scan" => Spot(Cmd(new { cmd = "seriesSpot" })),
            "scanpane" => new(Canvas.ActualWidth * 0.4, Canvas.ActualHeight - 50),
            _ => DebugPoint("CHART_MENU"),
        };
        if (menu is { } at) OpenChartMenu(at);
        Redraw();
    }

    /// <summary>CHARTIZER_UNDO=undo removes the first indicator and opens the chart's menu with Undo and Redo; =undone also
    /// undoes it.</summary>
    private async void UndoDebug()
    {
        if (Debug("UNDO") is not { } mode || Arr(Cmd(new { cmd = "studies" })).FirstOrDefault()?["id"] is not { } id) return;
        Cmd(new { cmd = "removeStudy", id = (string?)id });
        await Ci.Delay(1200);
        if (mode == "undone") Run("undo");
        else OpenChartMenu(new(200, 200));
    }

    /// <summary>CHARTIZER_KEYS=search types "N" over the chart (the search starts with it); =indicators presses Ctrl+/;
    /// =newwindow opens a second window, =newtab a tab; =drawmenu the drawing tools that don't fit.</summary>
    private void KeysDebug()
    {
        switch (Debug("KEYS"))
        {
            case "search": SearchFor("N"); break;
            case "indicators": Run("indicators"); break;
            case "newwindow": OpenNew(tab: false); break;
            case "newtab": OpenNew(tab: true, "NVDA"); break;
            case "drawmenu" when moreTools is { } mt && mt.Names.Count > 0:
                SetTool(mt.Names[0]);
                mt.Button.Flyout?.ShowAt(mt.Button);
                break;
        }
    }
}
