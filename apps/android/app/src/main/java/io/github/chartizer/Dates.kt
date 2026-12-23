package io.github.chartizer

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CalendarMonth
import androidx.compose.material.icons.filled.History
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import org.json.JSONObject

// A typed date with a calendar and quick dates (DateField.swift): type it in the locale's or a common written form,
// pick it from the calendar, or take a preset (start of this year, 1, 3, 5 or 10 years ago).

private val locale get() = Locale.getDefault()

private fun formatDate(d: LocalDate): String = d.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale))

/** Whether this region writes the day before the month. */
private val dayFirst get() = java.time.format.DateTimeFormatterBuilder.getLocalizedDateTimePattern(FormatStyle.SHORT, null, java.time.chrono.IsoChronology.INSTANCE, locale).let { p -> p.indexOf('d') < p.indexOf('M') && !p.startsWith("y") }

/** The core's row of a date (date_presets.rs `row`): text (sent with Done or on leaving it), calendar and quick dates; what
 *  each means is the core's `dateChange`. `live`: a whole date is sent as it is typed too. `set` gets Unix seconds. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DateField(row: JSONObject, modifier: Modifier = Modifier, live: Boolean = false, set: (Long) -> Unit) {
    // What is typed, until it is sent; one that isn't a date stays to be put right.
    var draft by remember { mutableStateOf<String?>(null) }
    val zone = ZoneId.systemDefault()
    fun dayOf(key: String) = Instant.ofEpochSecond(row.optLong(key)).atZone(zone)
    val (at, time) = dayOf("value") to row.optBoolean("time")
    val clock = android.text.format.DateFormat.getTimeFormat(androidx.compose.ui.platform.LocalContext.current)
    val shown = formatDate(at.toLocalDate()) + if (time) " " + clock.format(java.util.Date.from(at.toInstant())) else ""
    /** The date that makes (null: it isn't one). */
    fun change(what: Pair<String, Any>): Long? = core("dateChange", "row" to row, what, "dayFirst" to dayFirst).takeIf { it.has("value") }?.optLong("value")
    fun take(to: Long?) { draft = null; if (to != null && to != row.optLong("value")) set(to) }
    val typed = remember(draft, row.toString()) { draft?.takeIf { it.isNotBlank() }?.let { change("text" to it) } }
    val wrong = !draft.isNullOrBlank() && typed == null
    val focus = LocalFocusManager.current
    var calendar by remember { mutableStateOf(false) }
    var quick by remember { mutableStateOf(false) }
    fun commit() { if (draft != null && !wrong) take(typed) }
    // Closed while it is typed in.
    val leave by rememberUpdatedState(::commit)
    DisposableEffect(Unit) { onDispose { leave() } }
    val presets = remember { coreList("datePresets") }
    Row(modifier, verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
        OutlinedTextField(
            draft ?: shown, { t ->
                draft = t
                if (live) change("text" to t)?.takeIf { it != row.optLong("value") }?.let(set)
            }, label = { Text(row.text("label")) }, placeholder = { Text(w(if (time) "dateTimeHint" else "dateHint")) }, singleLine = true, isError = wrong,
            supportingText = if (wrong) { { Text(w("notADate")) } } else null,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }),
            modifier = Modifier.weight(1f).onFocusChanged { if (!it.isFocused) commit() },
        )
        IconButton(onClick = { calendar = true }) { Icon(Icons.Filled.CalendarMonth, w("calendar")) }
        Box {
            IconButton(onClick = { quick = true }) { Icon(Icons.Filled.History, w("quickDates")) }
            DropdownMenu(expanded = quick, onDismissRequest = { quick = false }) {
                presets.forEach { p -> DropdownMenuItem(text = { Text(p.text("title")) }, onClick = { quick = false; take(change("to" to p.optLong("date"))) }) }
            }
        }
    }
    if (calendar) {
        val state = rememberDatePickerState(
            initialSelectedDateMillis = at.toLocalDate().atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli(),
            selectableDates = object : SelectableDates {
                private val first = if (row.isNull("min")) LocalDate.MIN else dayOf("min").toLocalDate()
                private val last = dayOf("max").toLocalDate()
                override fun isSelectableDate(utcTimeMillis: Long) = Instant.ofEpochMilli(utcTimeMillis).atZone(ZoneOffset.UTC).toLocalDate() in first..last
            },
        )
        DatePickerDialog(
            onDismissRequest = { calendar = false },
            confirmButton = {
                TextButton(onClick = {
                    calendar = false
                    // (A day alone keeps the time.)
                    state.selectedDateMillis?.let { take(change("text" to Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate().toString())) }
                }) { Text(w("ok")) }
            },
            dismissButton = { TextButton(onClick = { calendar = false }) { Text(w("cancel")) } },
        ) {
            DatePicker(state)
            Row(Modifier.padding(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                presets.forEach { p -> AssistChip(onClick = { calendar = false; take(change("to" to p.optLong("date"))) }, label = { Text(p.text("short")) }) }
            }
        }
    }
}

