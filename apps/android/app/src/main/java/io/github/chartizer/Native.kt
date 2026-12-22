package io.github.chartizer

import com.sun.jna.Library
import com.sun.jna.Native as Jna
import com.sun.jna.Pointer

/** The Rust core (core/chartizer-ffi) through its C ABI. Strings returned are UTF-8 and freed with cz_free. */
@Suppress("FunctionName")
interface CoreLib : Library {
    fun cz_free(p: Pointer?)
    fun cz_chart_new(dark: Int): Pointer
    fun cz_chart_free(h: Pointer)
    fun cz_chart_set_dark(h: Pointer, dark: Int)
    fun cz_chart_events_wait(h: Pointer): Int
    fun cz_chart_events_apply(h: Pointer): Int
    fun cz_chart_set_type(h: Pointer, index: Int)
    fun cz_chart_set_studies(h: Pointer, shorts: String)
    fun cz_chart_pan(h: Pointer, dx: Double)
    fun cz_chart_zoom(h: Pointer, factor: Double)
    fun cz_chart_reset_view(h: Pointer)
    fun cz_chart_hover(h: Pointer, x: Double, y: Double)
    fun cz_chart_symbol(h: Pointer): Pointer?
    fun cz_chart_render(h: Pointer, width: Double, height: Double): Pointer?
    fun cz_catalog(): Pointer?
    fun cz_quotes(symbols: String): Pointer?
    fun cz_display(symbol: String): Pointer?
    fun cz_format_price(v: Double): Pointer?
    fun cz_watchlists(json: String, seed: String): Pointer?
    fun cz_chart_command(h: Pointer, json: String): Pointer?
    fun cz_grid_sync(charts: Array<Pointer>, n: com.sun.jna.NativeLong, active: com.sun.jna.NativeLong, crosshair: Int, time: Int): Double
    fun cz_watchlist_apply(json: String, op: String): Pointer?
    fun cz_call(json: String): Pointer?
    fun cz_control(h: Pointer?, json: String): Pointer?
    fun cz_search(query: String, watchlist: String, online: Int): Pointer?
    fun cz_uuid(seed: String): Pointer?
}

object Core {
    val lib: CoreLib by lazy {
        System.setProperty("jna.encoding", "UTF-8")
        Jna.load("chartizer_ffi", CoreLib::class.java)
    }

    fun take(p: Pointer?): String? {
        if (p == null) return null
        val s = p.getString(0, "UTF-8")
        lib.cz_free(p)
        return s
    }
}
