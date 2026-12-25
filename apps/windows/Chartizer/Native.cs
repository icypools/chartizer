using System.Runtime.InteropServices;

namespace Chartizer;

/// <summary>The Rust core (core/chartizer-ffi). Strings returned are UTF-8 and freed with cz_free; a chart is its number in
/// the window's view (windows.rs). The core locks itself: any of these can be called from any thread.</summary>
internal static partial class Native
{
    private const string Lib = "chartizer_ffi";

    [LibraryImport(Lib)] private static partial void cz_free(IntPtr p);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_call(string json);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_chart_command(ulong chart, string json);
    [LibraryImport(Lib)] private static partial IntPtr cz_chart_draw(ulong chart, double width, double height);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] private static partial IntPtr cz_drawlist_from_ops(string ops);
    [LibraryImport(Lib)] private static partial IntPtr cz_drawlist_nums(IntPtr list, out nuint n);
    [LibraryImport(Lib)] private static partial IntPtr cz_drawlist_text(IntPtr list, out nuint n);
    [LibraryImport(Lib)] private static partial void cz_drawlist_free(IntPtr list);

    [LibraryImport(Lib)] private static unsafe partial void cz_set_text_measure(delegate* unmanaged[Cdecl]<byte*, ulong, double, int, int, double*, void> measure);

    /// <summary>The core places labels by the size their text has here (ChartPainter.Measure), from any thread. Once,
    /// at start.</summary>
    internal static unsafe void SetTextMeasure() => cz_set_text_measure(&Measure);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    private static unsafe void Measure(byte* text, ulong length, double size, int weight, int face, double* into) =>
        (into[0], into[1]) = ChartPainter.Measure(System.Text.Encoding.UTF8.GetString(text, (int)length), (float)size, weight >= 2, face == 2);

    private static string? Take(IntPtr p)
    {
        if (p == IntPtr.Zero) return null;
        var s = Marshal.PtrToStringUTF8(p);
        cz_free(p);
        return s;
    }

    /// <summary>A call by its "fn", JSON in and out (lib.rs `call`).</summary>
    internal static string Call(string json) => Take(cz_call(json)) ?? "null";
    /// <summary>A command for a chart by its "cmd" (session.rs), which the core follows up: loaded, saved, a step to
    /// undo.</summary>
    internal static string Command(ulong chart, string json) => Take(cz_chart_command(chart, json)) ?? "null";
    /// <summary>A chart as it is drawn at a size.</summary>
    internal static DrawList Draw(ulong chart, double width, double height) => new(cz_chart_draw(chart, width, height));
    /// <summary>A page's chart, from the "ops" its call answered.</summary>
    internal static DrawList Draw(string ops) => new(cz_drawlist_from_ops(ops));

    /// <summary>A draw list of the core's (draw_list.rs), read where it is until Dispose frees it.</summary>
    internal readonly unsafe struct DrawList(IntPtr list) : IDisposable
    {
        private readonly IntPtr list = list;
        internal ReadOnlySpan<double> Numbers => new((void*)cz_drawlist_nums(list, out var n), (int)n);
        internal ReadOnlySpan<byte> Text => new((void*)cz_drawlist_text(list, out var n), (int)n);
        public void Dispose() => cz_drawlist_free(list);
    }
}
