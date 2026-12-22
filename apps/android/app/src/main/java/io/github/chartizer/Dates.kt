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

// A typed date with a calendar and quick dates (DateField.swift): type it in the locale's or a common written form,
// pick it from the calendar, or take a preset (start of this year, 1, 3, 5 or 10 years ago). Days only.

/** (short label, date, menu title), as DateField.presetList: the core's list (datePresets) in the device's zone. */
fun datePresets(): List<Triple<String, LocalDate, String>> {
    val zone = ZoneId.systemDefault()
    val list = call(org.json.JSONObject().put("fn", "datePresets").put("zone", zone.id).put("offset", zone.rules.getOffset(Instant.now()).totalSeconds))
        ?.let { runCatching { org.json.JSONArray(it) }.getOrNull() } ?: return emptyList()
    return (0 until list.length()).mapNotNull { i -> list.optJSONObject(i) }.map {
        Triple(it.optString("short"), Instant.ofEpochSecond(it.optLong("date")).atZone(zone).toLocalDate(), it.optString("title"))
    }
}

private val locale get() = Locale.getDefault()

fun formatDate(d: LocalDate): String = d.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale))

/** Whether this region writes the day before the month. */
private val dayFirst get() = java.time.format.DateTimeFormatterBuilder.getLocalizedDateTimePattern(FormatStyle.SHORT, null, java.time.chrono.IsoChronology.INSTANCE, locale).let { p -> p.indexOf('d') < p.indexOf('M') && !p.startsWith("y") }

/** A typed date and its minutes into the day (the core's date_presets.rs `parse`); null when it isn't a date. */
fun parseDateTime(raw: String): Pair<LocalDate, Int>? =
    callJson(org.json.JSONObject().put("fn", "dateParse").put("text", raw).put("dayFirst", dayFirst))
        ?.let { LocalDate.of(it.getInt("y"), it.getInt("m"), it.getInt("d")) to it.getInt("minutes") }

fun parseDate(raw: String): LocalDate? = parseDateTime(raw)?.first

/** A date field: text (sent with Done or on leaving it), calendar and quick dates. `min` and `max` are the first and last dates allowed (any, and today, by default); `at`, the minutes
 *  into the day, asks for a time too (`onPick`'s second value, else 0). `live`: a whole date is sent as it is typed too. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DateField(label: String, date: LocalDate, modifier: Modifier = Modifier, min: LocalDate = LocalDate.MIN, max: LocalDate = LocalDate.now(), presets: Boolean = true, at: Int? = null, live: Boolean = false, onPick: (LocalDate, Int) -> Unit) {
    // What is typed, until it is sent; one that isn't a date stays to be put right.
    var draft by remember { mutableStateOf<String?>(null) }
    val text = draft ?: (formatDate(date) + (at?.let { " %02d:%02d".format(it / 60, it % 60) } ?: ""))
    val wrong = text.isNotBlank() && parseDate(text) == null
    val focus = LocalFocusManager.current
    var calendar by remember { mutableStateOf(false) }
    var quick by remember { mutableStateOf(false) }
    fun set(d: LocalDate, minutes: Int = at ?: 0) {
        val c = if (d.isAfter(max)) max else if (d.isBefore(min)) min else d
        draft = null
        if (c != date || minutes != (at ?: 0)) onPick(c, minutes)
    }
    fun commit() {
        val t = draft ?: return
        if (t.isBlank()) draft = null else parseDateTime(t)?.let { (d, minutes) -> set(d, if (at == null) 0 else minutes) }
    }
    // Closed while it is typed in.
    val leave by rememberUpdatedState(::commit)
    DisposableEffect(Unit) { onDispose { leave() } }
    Row(modifier, verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
        OutlinedTextField(
            text, { t ->
                draft = t
                if (live) parseDate(t)?.takeIf { it.year > 1900 && !it.isAfter(max) && !it.isBefore(min) && it != date }?.let { onPick(it, 0) }
            }, label = { Text(label) }, placeholder = { Text(w(if (at == null) "dateHint" else "dateTimeHint")) }, singleLine = true, isError = wrong,
            supportingText = if (wrong) { { Text(w("notADate")) } } else null,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }),
            modifier = Modifier.weight(1f).onFocusChanged { if (!it.isFocused) commit() },
        )
        IconButton(onClick = { calendar = true }) { Icon(Icons.Filled.CalendarMonth, w("calendar")) }
        if (presets) Box {
            IconButton(onClick = { quick = true }) { Icon(Icons.Filled.History, w("quickDates")) }
            DropdownMenu(expanded = quick, onDismissRequest = { quick = false }) {
                datePresets().forEach { (_, d, title) -> DropdownMenuItem(text = { Text(title) }, onClick = { quick = false; set(d) }) }
            }
        }
    }
    if (calendar) {
        val state = rememberDatePickerState(
            initialSelectedDateMillis = date.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli(),
            selectableDates = object : SelectableDates {
                override fun isSelectableDate(utcTimeMillis: Long) = Instant.ofEpochMilli(utcTimeMillis).atZone(ZoneOffset.UTC).toLocalDate() in min..max
            },
        )
        DatePickerDialog(
            onDismissRequest = { calendar = false },
            confirmButton = {
                TextButton(onClick = {
                    calendar = false
                    state.selectedDateMillis?.let { set(Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate()) }
                }) { Text(w("ok")) }
            },
            dismissButton = { TextButton(onClick = { calendar = false }) { Text(w("cancel")) } },
        ) {
            DatePicker(state)
            if (presets) Row(Modifier.padding(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                datePresets().forEach { (short, d, _) -> AssistChip(onClick = { calendar = false; set(d) }, label = { Text(short) }) }
            }
        }
    }
}

/** Seconds since 1970 of a day's start on this device (as the Mac's Calendar.current.startOfDay). */
fun LocalDate.startSeconds(): Long = atStartOfDay(ZoneId.systemDefault()).toEpochSecond()

fun localDateOf(seconds: Double): LocalDate = Instant.ofEpochSecond(seconds.toLong()).atZone(ZoneId.systemDefault()).toLocalDate()

/** The minutes into its day of a time, on this device's clock. */
fun minutesOf(seconds: Double): Int = Instant.ofEpochSecond(seconds.toLong()).atZone(ZoneId.systemDefault()).let { it.hour * 60 + it.minute }
