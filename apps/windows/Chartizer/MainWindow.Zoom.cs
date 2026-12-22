using System.Globalization;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;

namespace Chartizer;

/// <summary>Each chart's zoom remembered as its candle width (Store.zoomWidth on the Mac): a wheel zoom keeps the points
/// per bar for that chart ("&lt;n&gt;|w", the chart's place in the grid; ui_state.rs `zoom_noted`) and for any chart without its own ("*|w");
/// after new bars load (another symbol or timeframe, a restart) the chart shows as many bars as fit at that width (the
/// core's candleWidth / setCandleWidth). Saved in chart.json "zoom" (the Mac's settings.json key; it stays on each
/// device when syncing). Debug hook: CHARTIZER_ZOOM_IN=n zooms the chart in n wheel steps once it shows (CI).</summary>
public sealed partial class MainWindow
{
    private JsonObject zoomWidths = new();
    private DispatcherTimer? zoomSave;

    private void LoadZoomWidths(JsonObject? z) => zoomWidths = z?.DeepClone().AsObject() ?? new();

    /// <summary>The "zoom" map to save: the file's own entries (another device's keys) with this one's widths over them.</summary>
    private JsonObject ZoomJson(string file)
    {
        JsonObject z;
        try { z = (JsonNode.Parse(file.Length > 0 ? file : "{}")?["zoom"] as JsonObject)?.DeepClone().AsObject() ?? new JsonObject(); }
        catch (System.Text.Json.JsonException) { z = new JsonObject(); }
        foreach (var (k, w) in zoomWidths) z[k] = w?.DeepClone();
        return z;
    }

    /// <summary>After a zoom on chart i: its candle width is kept (and saved a moment later).</summary>
    private void NoteZoom(int i)
    {
        if (i < 0 || i >= cells.Count) return;
        JsonNode? r;
        lock (chartLock) r = CommandOn(cells[i], new { cmd = "candleWidth", chart = i, zoom = zoomWidths });
        if (r?["zoom"] is not JsonObject z) return;
        zoomWidths = z.DeepClone().AsObject();
        zoomSave ??= NewZoomTimer();
        zoomSave.Stop();
        zoomSave.Start();
    }

    private DispatcherTimer? marginSave;

    /// <summary>Once a scroll has ended, the empty bars it left past the newest candle are the right margin of every
    /// chart (the core's keepMargin), saved in prefs.json. A scroll is no edit: it makes no undo step.</summary>
    private void NoteScroll()
    {
        if (marginSave == null)
        {
            marginSave = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(600) };
            marginSave.Tick += (_, _) =>
            {
                marginSave.Stop();
                if (Cmd(new { cmd = "keepMargin" })?["prefs"] is not JsonObject p) return;
                SetFilePrefs((JsonObject)p.DeepClone());
                ResetUndoBase();
            };
        }
        marginSave.Stop();
        marginSave.Start();
    }

    private DispatcherTimer NewZoomTimer()
    {
        var t = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        t.Tick += (_, _) => { t.Stop(); SaveChartSettings(); };
        return t;
    }

    /// <summary>Chart i takes its saved candle width at its next draw (after new bars).</summary>
    private void RestoreZoom(int i)
    {
        if (i < 0 || i >= cells.Count) return;
        lock (chartLock) CommandOn(cells[i], new { cmd = "setCandleWidth", chart = i, zoom = zoomWidths });
    }

    private void ZoomDebug()
    {
        if (!int.TryParse(Environment.GetEnvironmentVariable("CHARTIZER_ZOOM_IN"), NumberStyles.Integer, CultureInfo.InvariantCulture, out var n)) return;
        lock (chartLock) for (var k = 0; k < n; k++) Native.cz_chart_zoom(chart, 0.9);
        NoteZoom(active);
        SaveChartSettings();
        Canvas.Invalidate();
    }
}
