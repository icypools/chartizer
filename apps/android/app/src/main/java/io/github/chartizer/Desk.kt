package io.github.chartizer

import androidx.compose.runtime.*
import org.json.JSONObject

/**
 * A sheet's desk in the core (`optionsDo`, `portfolioDo`, `screenerDo`): its last answer, and the steps on it. The core
 * does what a step means for the chart, the lists and the files, fetches what it needs and says when to look again.
 * `key`: the answer's key of the big table (`body`), which an answer leaves out while it is the same.
 */
class Desk(val model: ChartModel, private val fn: String, private val name: String, private val files: List<String>, private val key: String = "", private val body: String = "") {
    var page by mutableStateOf(JSONObject())
        private set
    var table by mutableStateOf<JSONObject?>(null)
        private set

    /** One step and its answer ("": only look). */
    fun act(op: String, vararg args: Pair<String, Any?>): JSONObject {
        val r = model.here(fn, "op" to op, "have" to page.text(key).ifEmpty { null }, *args)
        if (r.text(key).isEmpty()) table = null else r.optJSONObject(body)?.let { table = it }
        page = r
        return r
    }

    fun set(key: String, v: Any) { act("set", key to v) }

    /** Looks again when the core has news for it, until the sheet closes. */
    @Composable
    fun Follow() {
        LaunchedEffect(model.page(name), files.map(model::revision)) { act("") }
        DisposableEffect(Unit) { onDispose { act("close") } }
    }
}
