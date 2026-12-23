using System.Text.Json.Nodes;
using Microsoft.UI.Xaml.Controls;

namespace Chartizer;

/// <summary>Debug hooks on the chart, once it has its bars (CI's captures).</summary>
public sealed partial class MainWindow
{
    private static Windows.Foundation.Point? Spot(JsonNode? at) => (double?)at?["x"] is { } x && (double?)at["y"] is { } y ? new(x, y) : null;

    private void OpenChartMenu(Windows.Foundation.Point at) => ChartMenu(at).ShowAt(Canvas, at);

    private void ChartDebug()
    {
        // (What is where on the chart is known once it is drawn.)
        Native.Draw(chart, Canvas.ActualWidth, Canvas.ActualHeight).Dispose();
        // CHARTIZER_HOVER=x,y: the pointer there.
        if (Debug("HOVER")?.Split(',') is { Length: 2 } p) Pointer("move", new(double.Parse(p[0]), double.Parse(p[1])));
        // CHARTIZER_EVENTS=demo: generated events; =card: with the latest earnings card open.
        if (Debug("EVENTS") is { } events)
        {
            Cmd(new { cmd = "demoEvents" });
            Native.Draw(chart, Canvas.ActualWidth, Canvas.ActualHeight).Dispose();
            if (events == "card" && Spot(Cmd(new { cmd = "eventSpots", last = "earnings" })) is { } bubble) { Pointer("tap", bubble); ShowNow(); }
        }
        // CHARTIZER_CHART_MENU=scan: the chart's menu over the first series (not volume) down the middle of the chart;
        // =scanpane: in the bottom indicator pane, just above the time axis.
        var menu = Debug("CHART_MENU") switch
        {
            "scan" => Spot(Cmd(new { cmd = "seriesSpot" })),
            "scanpane" => new(Canvas.ActualWidth * 0.4, Canvas.ActualHeight - 50),
            _ => (Windows.Foundation.Point?)null,
        };
        if (menu is { } at) OpenChartMenu(at);
        Redraw();
    }

    /// <summary>CHARTIZER_KEYS=search types "N" over the chart (the search starts with it); =indicators presses Ctrl+/;
    /// =newwindow opens a second window, =newtab a tab; =drawmenu the drawing tools that don't fit.</summary>
    private void KeysDebug()
    {
        switch (Debug("KEYS"))
        {
            case "search": SearchFor("N"); break;
            case "indicators": Run("indicators"); break;
            case "newwindow": Run("newWindow"); break;
            case "newtab": Run("newTab"); break;
            case "drawmenu" when moreTools is { } mt && mt.Names.Count > 0:
                SetTool(mt.Names[0]);
                mt.Button.Flyout?.ShowAt(mt.Button);
                break;
        }
    }
}
