package io.github.chartizer

import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import org.json.JSONObject

// A future's contract menu (the core's "contractChoices"): the front, next and third month, then the dated contracts,
// the symbol's own marked. The chart's top bar switches the chart; a watchlist row menu's Contract changes that row in
// place (and the chart when it shows that row).

data class ContractChoice(val symbol: String, val label: String, val detail: String?, val continuous: Boolean, val current: Boolean) {
    /** "Next Month · Apr 2027 (GC2!)", "Feb 2027 (GCG27)". */
    val title: String get() = label + (detail?.let { " · $it" } ?: "") + " ($symbol)"
}

/** Empty for anything that isn't a future with other contracts. */
fun contractChoices(symbol: String): List<ContractChoice> {
    val a = call(JSONObject().put("fn", "contractChoices").put("symbol", symbol))?.let { runCatching { JSONObject(it) }.getOrNull() }?.optJSONArray("choices") ?: return emptyList()
    return (0 until a.length()).mapNotNull { a.optJSONObject(it) }.map {
        ContractChoice(it.optString("symbol"), it.optString("label"), it.optString("detail").takeIf { d -> d.isNotEmpty() && !it.isNull("detail") }, it.optBoolean("continuous"), it.optBoolean("current"))
    }
}

@Composable
fun ContractMenuItems(choices: List<ContractChoice>, onPick: (String) -> Unit) {
    choices.filter { it.continuous }.forEach { c ->
        DropdownMenuItem(text = { Text(c.title) }, leadingIcon = { CheckMark(c.current) }, onClick = { onPick(c.symbol) })
    }
    HorizontalDivider()
    choices.filter { !it.continuous }.forEach { c ->
        DropdownMenuItem(text = { Text(c.title) }, leadingIcon = { CheckMark(c.current) }, onClick = { onPick(c.symbol) })
    }
}
