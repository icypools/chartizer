using System.Runtime.InteropServices;

namespace Chartizer;

/// <summary>The Rust core (core/chartizer-ffi). Strings returned are UTF-8 and freed with cz_free.</summary>
internal static partial class Native
{
    private const string Lib = "chartizer_ffi";

    [LibraryImport(Lib)] private static partial void cz_free(IntPtr p);
    [LibraryImport(Lib)] internal static partial IntPtr cz_chart_new(int dark);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_call(string json);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_control(IntPtr h, string json);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_search(string query, string watchlist, int online);
    [LibraryImport(Lib)] internal static partial void cz_chart_free(IntPtr h);
    [LibraryImport(Lib)] internal static partial void cz_chart_set_dark(IntPtr h, int dark);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    private static partial IntPtr cz_chart_load(IntPtr h, string symbol, string interval, int demo);
    [LibraryImport(Lib)] private static partial int cz_chart_events_wait(IntPtr h);
    [LibraryImport(Lib)] private static partial int cz_chart_events_apply(IntPtr h);
    [LibraryImport(Lib)] internal static partial void cz_chart_set_type(IntPtr h, uint index);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] internal static partial void cz_chart_set_studies(IntPtr h, string shorts);
    [LibraryImport(Lib)] internal static partial void cz_chart_pan(IntPtr h, double dx);
    [LibraryImport(Lib)] internal static partial void cz_chart_zoom(IntPtr h, double factor);
    [LibraryImport(Lib)] internal static partial void cz_chart_reset_view(IntPtr h);
    [LibraryImport(Lib)] internal static partial void cz_chart_hover(IntPtr h, double x, double y);
    [LibraryImport(Lib)] private static partial IntPtr cz_chart_legend(IntPtr h);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_chart_command(IntPtr h, string json);
    [LibraryImport(Lib)] private static partial IntPtr cz_chart_symbol(IntPtr h);
    [LibraryImport(Lib)] private static partial IntPtr cz_chart_interval(IntPtr h);
    [LibraryImport(Lib)] private static partial IntPtr cz_chart_render(IntPtr h, double width, double height);
    [LibraryImport(Lib)] private static partial IntPtr cz_catalog();
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_display(string symbol);
    [LibraryImport(Lib)] private static partial IntPtr cz_format_price(double v);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_watchlists(string json, string seed);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_watchlist_apply(string json, string op);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_uuid(string seed);

    private static string? Take(IntPtr p)
    {
        if (p == IntPtr.Zero) return null;
        var s = Marshal.PtrToStringUTF8(p);
        cz_free(p);
        return s;
    }

    internal static string? Load(IntPtr h, string symbol, string interval, bool demo) => Take(cz_chart_load(h, symbol, interval, demo ? 1 : 0));
    /// <summary>Waits (off the chart's lock) for the events a load left loading; true when there are some to apply.</summary>
    internal static bool EventsWait(IntPtr h) => cz_chart_events_wait(h) != 0;
    /// <summary>Shows them (under the chart's lock); true when the chart changed.</summary>
    internal static bool EventsApply(IntPtr h) => cz_chart_events_apply(h) != 0;
    internal static string Legend(IntPtr h) => Take(cz_chart_legend(h)) ?? "";
    /// <summary>A JSON command for the chart (Session::command in the core); returns its JSON answer.</summary>
    internal static string Command(IntPtr h, string json) => Take(cz_chart_command(h, json)) ?? "null";
    internal static string Symbol(IntPtr h) => Take(cz_chart_symbol(h)) ?? "";
    internal static string Interval(IntPtr h) => Take(cz_chart_interval(h)) ?? "";
    internal static string Render(IntPtr h, double w, double hgt) => Take(cz_chart_render(h, w, hgt)) ?? "[]";
    internal static string Catalog() => Take(cz_catalog()) ?? "{}";
    internal static string Display(string symbol) => Take(cz_display(symbol)) ?? symbol;
    internal static string FormatPrice(double v) => Take(cz_format_price(v)) ?? v.ToString("0.00");
    internal static string Watchlists(string json, string seed) => Take(cz_watchlists(json, seed)) ?? "";
    /// <summary>Stateless core helpers, JSON in and out (grid presets and frames, layouts.json edits).</summary>
    internal static string Call(string json) => Take(cz_call(json)) ?? "null";
    /// <summary>AI control (core control module): a command on the chart h, or IntPtr.Zero for data commands run off the UI thread.</summary>
    internal static string Control(IntPtr h, string json) => Take(cz_control(h, json)) ?? "{\"ok\":false}";
    /// <summary>Symbol search hits as JSON; online false is the instant offline part (built-ins, the watchlists).</summary>
    internal static string Search(string query, string watchlistSymbols, bool online) => Take(cz_search(query, watchlistSymbols, online ? 1 : 0)) ?? "[]";
    /// <summary>The edited watchlists.json, or null when the edit changed nothing.</summary>
    internal static string? WatchlistApply(string json, string op) => Take(cz_watchlist_apply(json, op));
    internal static string NewId() => Take(cz_uuid(Convert.ToHexString(Guid.NewGuid().ToByteArray()))) ?? Guid.NewGuid().ToString().ToUpperInvariant();
}
