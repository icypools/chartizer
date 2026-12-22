using System.Globalization;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;

namespace Chartizer;

/// <summary>Each chart's zoom remembered as its candle width, with its hand-set price scale (ui_state.rs: "&lt;id&gt;|w",
/// the chart's id in its window, and "*|w" for any chart without its own): put back after new bars load (another symbol
/// or timeframe, a restart). Saved in chart.json "zoom" (the Mac's settings.json key; it stays on each device when
/// syncing). Debug hook: CHARTIZER_ZOOM_IN=n zooms the chart in n wheel steps once it shows (CI).</summary>
public sealed partial class MainWindow
{
    private JsonObject zoomWidths = new();
    /// <summary>The map as the last zoom made it, until it is saved.</summary>
    private JsonObject? zoomNoted;
    private DispatcherTimer? viewSave;

    private void LoadZoomWidths() => zoomWidths = FileZoom(ReadUser(ChartSettingsPath) ?? "");

    private static JsonObject FileZoom(string file)
    {
        try { return (JsonNode.Parse(file.Length > 0 ? file : "{}")?["zoom"] as JsonObject)?.DeepClone().AsObject() ?? new JsonObject(); }
        catch (System.Text.Json.JsonException) { return new JsonObject(); }
    }

    /// <summary>The "zoom" map to save: the file's (another window may have written it), or this window's new one.</summary>
    private JsonObject ZoomJson(string file) => zoomNoted?.DeepClone().AsObject() ?? FileZoom(file);

    /// <summary>Once the person has stopped zooming or scrolling: the active chart's zoom is saved, and the empty bars
    /// left past the newest candle become the right margin of every chart (the core's keepMargin, in prefs.json). A
    /// scroll is no edit: it makes no undo step.</summary>
    private void NoteView()
    {
        if (viewSave == null)
        {
            viewSave = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(600) };
            viewSave.Tick += (_, _) => { viewSave.Stop(); SaveView(); };
        }
        viewSave.Stop();
        viewSave.Start();
    }

    /// <summary>Saves a view still waiting now: before another chart becomes the active one.</summary>
    private void FlushView()
    {
        if (viewSave?.IsEnabled != true) return;
        viewSave.Stop();
        SaveView();
    }

    private void SaveView()
    {
        if (Cmd(new { cmd = "candleWidth", chart = ChartId(active), zoom = FileZoom(ReadUser(ChartSettingsPath) ?? "") })?["zoom"] is JsonObject z)
        {
            zoomWidths = z.DeepClone().AsObject();
            zoomNoted = zoomWidths;
            SaveChartSettings();
            zoomNoted = null;
        }
        if (Cmd(new { cmd = "keepMargin" })?["prefs"] is not JsonObject p) return;
        SetFilePrefs((JsonObject)p.DeepClone());
        ResetUndoBase();
    }

    /// <summary>Chart i takes its saved candle width at its next draw (after new bars).</summary>
    private void RestoreZoom(int i)
    {
        if (i < 0 || i >= cells.Count) return;
        lock (chartLock) CommandOn(cells[i], new { cmd = "setCandleWidth", chart = ChartId(i), zoom = zoomWidths });
    }

    private void ZoomDebug()
    {
        if (!int.TryParse(Environment.GetEnvironmentVariable("CHARTIZER_ZOOM_IN"), NumberStyles.Integer, CultureInfo.InvariantCulture, out var n)) return;
        for (var k = 0; k < n; k++) Cmd(new { cmd = "wheel", dy = 1 });
        SaveView();
        Canvas.Invalidate();
    }
}
