package io.github.chartizer

import android.graphics.Canvas
import android.graphics.DashPathEffect
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import android.graphics.Typeface

/** Paints the core's draw list (draw_list.rs has its layout) on an Android canvas; one chart point is `scale` pixels. */
object ChartPainter {
    /** The list's numbers, one after the other. */
    private class Reader(private val numbers: DoubleArray) {
        private var at = 0
        val more get() = at < numbers.size
        fun next() = numbers[at++].toFloat()
        fun int() = numbers[at++].toInt()
        private fun part() = (numbers[at++] * 255 + 0.5).toInt()
        fun color(): Int { val r = part(); val g = part(); val b = part(); return android.graphics.Color.argb(part(), r, g, b) }

        /** A box by its place and size, given as its edges. */
        fun <T> box(use: (Float, Float, Float, Float) -> T): T {
            val x = next(); val y = next()
            return use(x, y, x + maxOf(0f, next()), y + maxOf(0f, next()))
        }

        fun path() = Path().apply {
            repeat(int()) {
                when (int()) {
                    1 -> moveTo(next(), next())
                    2 -> lineTo(next(), next())
                    3 -> box { l, t, r, b -> addRect(l, t, r, b, Path.Direction.CW) }
                    4 -> box { l, t, r, b -> addOval(l, t, r, b, Path.Direction.CW) }
                    6 -> box { l, t, r, b -> next().let { addRoundRect(l, t, r, b, it, it, Path.Direction.CW) } }
                    else -> close()
                }
            }
        }
    }

    /** The core's text style on a paint: `weight` 0 regular to 3 bold, `face` 0 plain, 1 even-width digits, 2 monospaced. */
    private fun style(p: Paint, size: Float, weight: Int, face: Int) {
        p.textSize = size
        p.typeface = Typeface.create(if (face == 2) Typeface.MONOSPACE else Typeface.SANS_SERIF, 400 + 100 * weight, false)
        p.fontFeatureSettings = if (face == 1) "tnum" else null
    }

    /** A text's width and height as `paint` draws it. */
    fun measure(text: String, size: Double, weight: Int, face: Int): DoubleArray {
        val p = Paint(Paint.ANTI_ALIAS_FLAG or Paint.LINEAR_TEXT_FLAG or Paint.SUBPIXEL_TEXT_FLAG)
        style(p, size.toFloat(), weight, face)
        return doubleArrayOf(p.measureText(text).toDouble(), p.fontMetrics.let { it.descent - it.ascent }.toDouble())
    }

    fun paint(canvas: Canvas, list: DrawList?, scale: Float) {
        val n = Reader(list?.numbers ?: return)
        val whole = canvas.save()
        canvas.scale(scale, scale)
        val fill = Paint(Paint.ANTI_ALIAS_FLAG)
        val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.BUTT }
        val text = Paint(Paint.ANTI_ALIAS_FLAG)
        while (n.more) when (n.int()) {
            1 -> { fill.color = n.color(); canvas.drawPath(n.path(), fill) }
            2 -> {
                stroke.color = n.color()
                stroke.strokeWidth = n.next()
                val dash = FloatArray(n.int()) { n.next() }
                stroke.pathEffect = if (dash.isEmpty()) null else DashPathEffect(dash, 0f)
                canvas.drawPath(n.path(), stroke)
            }
            3 -> {
                val top = n.color(); val bottom = n.color()
                fill.color = android.graphics.Color.BLACK
                fill.shader = LinearGradient(0f, n.next(), 0f, n.next(), top, bottom, Shader.TileMode.CLAMP)
                canvas.drawPath(n.path(), fill)
                fill.shader = null
            }
            4 -> {
                text.color = n.color()
                val x = n.next(); val y = n.next(); val across = n.next(); val down = n.next()
                style(text, n.next(), n.int(), n.int())
                text.textAlign = when (across) { 0f -> Paint.Align.LEFT; 1f -> Paint.Align.RIGHT; else -> Paint.Align.CENTER }
                val f = text.fontMetrics
                canvas.drawText(String(list.text, n.int(), n.int(), Charsets.UTF_8), x, y - f.ascent - (f.descent - f.ascent) * down, text)
            }
            5 -> { canvas.save(); n.box { l, t, r, b -> canvas.clipRect(l, t, r, b) } }
            else -> if (canvas.saveCount > whole + 1) canvas.restore()
        }
        canvas.restoreToCount(whole)
    }
}
