using System.Runtime.InteropServices;
using System.Text.Json.Nodes;

namespace Chartizer;

/// <summary>The Rust core (core/chartizer-ffi). Strings returned are UTF-8 and freed with cz_free.</summary>
internal static partial class Native
{
    private const string Lib = "chartizer_ffi";

    [LibraryImport(Lib)] private static partial void cz_free(IntPtr p);
    [LibraryImport(Lib)] internal static partial IntPtr cz_chart_new(int dark);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_call(string json);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_control(IntPtr h, string json);
    [LibraryImport(Lib)] internal static partial void cz_chart_free(IntPtr h);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_window([In, Out] IntPtr[] charts, ref int n, string request);
    [LibraryImport(Lib)] internal static partial void cz_chart_set_dark(IntPtr h, int dark);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] internal static partial void cz_chart_set_studies(IntPtr h, string shorts);
    [LibraryImport(Lib)] internal static partial void cz_chart_hover(IntPtr h, double x, double y);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_chart_command(IntPtr h, string json);
    [LibraryImport(Lib)] private static partial double cz_grid_sync(IntPtr[] charts, nuint n, nuint active, int crosshair, int time);
    [LibraryImport(Lib)] private static partial IntPtr cz_chart_symbol(IntPtr h);
    [LibraryImport(Lib)] private static partial IntPtr cz_chart_interval(IntPtr h);
    [LibraryImport(Lib)] private static partial IntPtr cz_chart_render(IntPtr h, double width, double height);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_display(string symbol);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_watchlists(string json, string seed);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_watchlist_apply(string json, string op);

    [LibraryImport(Lib)] private static unsafe partial void cz_set_text_measure(delegate* unmanaged[Cdecl]<byte*, nuint, double, int, int, double*, void> measure);

    /// <summary>The core places labels by the size their text has here (ChartPainter.Measure), from any thread. Once, at start.</summary>
    internal static unsafe void SetTextMeasure() => cz_set_text_measure(&Measure);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    private static unsafe void Measure(byte* text, nuint length, double size, int weight, int face, double* into) =>
        (into[0], into[1]) = ChartPainter.Measure(System.Text.Encoding.UTF8.GetString(text, (int)length), (float)size, weight >= 2, face == 2);

    private static string? Take(IntPtr p)
    {
        if (p == IntPtr.Zero) return null;
        var s = Marshal.PtrToStringUTF8(p);
        cz_free(p);
        return s;
    }

    /// <summary>What one step of a load did. Stale: the chart moved on meanwhile (or there was nothing to do) and nothing
    /// changed. More: a later part to run <see cref="More"/> for. Bars: it brought bars, or in Error why not.</summary>
    internal record struct Loaded(bool Stale, string? Error, JsonNode? More, bool Bars = false);

    /// <summary>Loads a chart in the core's three steps (load.rs): its lock <paramref name="gate"/> is held only to ask what
    /// to fetch and to take it, never while the network answers. <paramref name="only"/>: "compares" or "extras", the ones
    /// not loaded yet; "due", the bars when their time has come. Blocks: call it off the UI thread.</summary>
    internal static Loaded Load(object gate, IntPtr h, string symbol, string interval, bool demo, string only = "")
    {
        JsonNode? plan;
        lock (gate) plan = JsonNode.Parse(Command(h, new JsonObject { ["cmd"] = "loadPlan", ["symbol"] = symbol, ["interval"] = interval, ["demo"] = demo, ["only"] = only }.ToJsonString()));
        if (plan is not JsonObject || plan["error"] != null || (bool?)plan["empty"] == true) return new(true, null, null);
        return Step(gate, h, "plan", plan);
    }

    /// <summary>The next part of a load: the bars an older copy stood in for, a new symbol's events. Blocks.</summary>
    internal static Loaded More(object gate, IntPtr h, JsonNode more) => Step(gate, h, "more", more);

    private static Loaded Step(object gate, IntPtr h, string key, JsonNode what)
    {
        var got = JsonNode.Parse(Call(new JsonObject { ["fn"] = "loadFetch", [key] = what.DeepClone() }.ToJsonString()));
        JsonNode? taken;
        lock (gate) taken = JsonNode.Parse(Command(h, new JsonObject { ["cmd"] = "loadTake", ["ticket"] = got?["ticket"]?.DeepClone() }.ToJsonString()));
        return new((bool?)taken?["stale"] == true, (string?)taken?["error"], taken?["more"], taken is JsonObject o && o.ContainsKey("error"));
    }

    /// <summary>A JSON command for the chart (Session::command in the core); returns its JSON answer.</summary>
    internal static string Command(IntPtr h, string json) => Take(cz_chart_command(h, json)) ?? "null";
    /// <summary>Crosshair and time-range sync of a grid's charts before they are drawn (the core's sync_grid): the time under
    /// the pointer the others show, or null.</summary>
    internal static double? GridSync(IntPtr[] charts, int active, bool crosshair, bool time)
    {
        var t = cz_grid_sync(charts, (nuint)charts.Length, (nuint)active, crosshair ? 1 : 0, time ? 1 : 0);
        return double.IsNaN(t) ? null : t;
    }
    /// <summary>A window's edit or read on its charts (cz_window): the core makes and frees the charts that come and go, and
    /// <paramref name="charts"/> is the list as it left it.</summary>
    internal static string Window(List<IntPtr> charts, string request)
    {
        var all = new IntPtr[32];
        charts.CopyTo(all);
        var n = charts.Count;
        var r = Take(cz_window(all, ref n, request)) ?? "{}";
        charts.Clear();
        charts.AddRange(all.Take(n));
        return r;
    }
    internal static string Symbol(IntPtr h) => Take(cz_chart_symbol(h)) ?? "";
    internal static string Interval(IntPtr h) => Take(cz_chart_interval(h)) ?? "";
    internal static string Render(IntPtr h, double w, double hgt) => Take(cz_chart_render(h, w, hgt)) ?? "[]";
    /// <summary>Seconds a timer waits when the core didn't say (a call that failed): it must not spin. No setting.</summary>
    internal const double Pause = 60;
    internal static string Display(string symbol) => Take(cz_display(symbol)) ?? symbol;
    internal static string Watchlists(string json, string seed) => Take(cz_watchlists(json, seed)) ?? "";
    /// <summary>Stateless core helpers, JSON in and out (grid presets and frames, layouts.json edits).</summary>
    internal static string Call(string json) => Take(cz_call(json)) ?? "null";
    /// <summary>AI control (core control module): a command on the chart h, or IntPtr.Zero for data commands run off the UI thread.</summary>
    internal static string Control(IntPtr h, string json) => Take(cz_control(h, json)) ?? "{\"ok\":false}";
    /// <summary>The edited watchlists.json, or null when the edit changed nothing.</summary>
    internal static string? WatchlistApply(string json, string op) => Take(cz_watchlist_apply(json, op));
}
