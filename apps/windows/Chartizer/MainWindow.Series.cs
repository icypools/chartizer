using System.Linq;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Chartizer;

/// <summary>The chart's right-click menu (the core's: menus.rs `chart`), and what its items do here (the core's
/// menu_run.rs runs them).</summary>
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

    /// <summary>The chart's right-click menu at p (menus.rs `chart`, from the session's "chartMenu": what's under the
    /// pointer), after Undo / Redo of your own changes.</summary>
    private MenuFlyout ChartMenu(Windows.Foundation.Point p)
    {
        var menu = new MenuFlyout();
        AddUndoItems(menu);
        var items = Cmd(new { cmd = "chartMenu", x = p.X, y = p.Y })?["items"];
        if (menu.Items.Count > 0 && items is JsonArray { Count: > 0 }) menu.Items.Add(new MenuFlyoutSeparator());
        AddCoreItems(menu.Items, items, id => RunMenu(id));
        return menu;
    }

    /// <summary>Runs an item of the chart's menu, a legend line's (`key`) or the indicator picker by its id (the core's
    /// menu_run.rs), and saves, loads and shows what it changed.</summary>
    private void RunMenu(string id, string key = "")
    {
        var r = Cmd(new { cmd = "runMenu", id, key });
        if ((string?)r?["open"] is { } page) { OpenChartSettings(page == "ma" ? 1 : 0, page); return; }
        if (r?["view"] is JsonObject view) { AfterPointer(view); return; }
        if (r?["prefs"] is JsonObject prefs) SetFilePrefs((JsonObject)prefs.DeepClone());
        if ((bool?)r?["save"] == true) SaveChartSettings();
        if ((bool?)r?["extras"] == true) LoadExtras();
        SyncHeader();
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
