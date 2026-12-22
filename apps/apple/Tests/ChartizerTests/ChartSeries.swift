import Foundation
import CoreGraphics
import ChartizerFFI
@testable import Chartizer

/// Compare lines and event markers on the chart's bars (ChartView): a compare series lined up with the main bars, a
/// compare line's scaling in a frame (its percent-mode base, its last-value tag), and which bar each event marks. The
/// rules are the Rust core's (core/chartizer-core/src/chart.rs, events.rs, which the other platforms use too), called
/// directly (`cz_compare_align`, `cz_compare_line`, `cz_event_index`).
enum ChartSeries {
    /// The last close of `other` at or before each of `bars` (12 hours of slack on daily bars), NaN before its first.
    static func align(_ other: [Bar], to bars: [Bar], intraday: Bool) -> [Double] {
        var out = [Double](repeating: .nan, count: bars.count)
        let rc: Int32 = RustCore.withBars(bars) { (b: UnsafePointer<Double>?) -> Int32 in
            RustCore.withBars(other) { (o: UnsafePointer<Double>?) -> Int32 in
                out.withUnsafeMutableBufferPointer { (p: inout UnsafeMutableBufferPointer<Double>) -> Int32 in
                    cz_compare_align(b, bars.count, o, other.count, intraday ? 1 : 0, p.baseAddress)
                }
            }
        }
        return rc == 1 ? out : [Double](repeating: .nan, count: bars.count)
    }

    /// A compare line in a frame: its first value in view (percent mode's base), and its last-value tag (y and the value
    /// shown: the value, or in percent mode the percent from its base) when inside the plot.
    struct Scaling {
        let base: Double?
        let tag: (y: CGFloat, value: Double)?
    }

    static func scaling(_ lines: [[Double]], view v: ChartAxes.View) -> [Scaling] {
        lines.map { (l: [Double]) -> Scaling in scaling(l, view: v) }
    }

    /// One compare line in a frame. Its storage crosses as is; the frame and the answer go through a stack buffer.
    static func scaling(_ line: [Double], view v: ChartAxes.View) -> Scaling {
        var flags: Int32 = 0
        if v.log { flags |= 1 }
        if v.percent { flags |= 2 }
        if v.inverted { flags |= 4 }
        return withUnsafeTemporaryAllocation(of: Double.self, capacity: 14) { (buf: UnsafeMutableBufferPointer<Double>) -> Scaling in
            let p = buf.baseAddress!
            p[0] = Double(v.start); p[1] = Double(v.end); p[2] = v.lastIndexF; p[3] = Double(v.perBar); p[4] = v.lo; p[5] = v.hi
            p[6] = Double(v.plot.minX); p[7] = Double(v.plot.minY); p[8] = Double(v.plot.width); p[9] = Double(v.plot.height); p[10] = v.base
            let rc: Int32 = line.withUnsafeBufferPointer { (c: UnsafeBufferPointer<Double>) -> Int32 in
                cz_compare_line(p, flags, c.baseAddress, c.count, p + 11)
            }
            guard rc == 1 else { return Scaling(base: nil, tag: nil) }
            return Scaling(base: p[11].isNaN ? nil : p[11], tag: p[12].isNaN ? nil : (CGFloat(p[12]), p[13]))
        }
    }
}
