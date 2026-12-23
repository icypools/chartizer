package io.github.chartizer

import android.os.SystemClock
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicInteger

/**
 * When the app has settled, for CI captures that used to wait a fixed time: background work ([io], [counted]) and the debug hooks' delays ([delay]) are
 * counted, and the app is settled once the chart has its data ([loaded], after the start's debug hooks) and nothing
 * counted has been pending for a while. Debug extra ci_ready=<tag>: "ready <tag>" logged under the tag ChartizerCI once
 * settled (apps/android/ci/wait-ready.sh waits for it before the screenshot).
 */
object Ci {
    private val busy = AtomicInteger(0)
    @Volatile var loaded = false

    suspend fun <T> counted(block: suspend () -> T): T {
        busy.incrementAndGet()
        try { return block() } finally { busy.decrementAndGet() }
    }

    suspend fun <T> io(block: suspend CoroutineScope.() -> T): T = counted { withContext(Dispatchers.IO, block) }

    suspend fun delay(ms: Long) = counted { kotlinx.coroutines.delay(ms) }

    /** Logs "ready <tag>" once settled: loaded and nothing counted pending for [quietMs], or after [limitMs] regardless. */
    suspend fun announceWhenSettled(tag: String, quietMs: Long = 2000, limitMs: Long = 45_000) {
        val start = SystemClock.uptimeMillis()
        var since = -1L
        while (true) {
            val now = SystemClock.uptimeMillis()
            since = if (loaded && busy.get() == 0) (if (since < 0) now else since) else -1L
            val settled = since >= 0 && now - since >= quietMs
            if (settled || now - start >= limitMs) {
                Log.i("ChartizerCI", if (settled) "ready $tag" else "ready $tag (not settled after ${limitMs / 1000} s)")
                return
            }
            kotlinx.coroutines.delay(100)
        }
    }
}
