import Foundation
import CoreGraphics
import ChartizerFFI
@testable import Chartizer

/// The chart's frame mapping and the legend's numbers (ChartView). The axes and crosshair are the core's draw list
/// (core/chartizer-core/src/axis.rs); the tests call them through `cz_chart_axes` (ChartWrappers.swift).
enum ChartAxes {
    /// The frame's mapping (ChartView.Frame).
    struct View {
        let start: Int, end: Int
        let lastIndexF: Double
        let perBar: CGFloat
        let lo: Double, hi: Double
        let plot: CGRect
        let base: Double
        let log: Bool, percent: Bool, inverted: Bool
    }

    /// A time-axis label: the bar, its level (4 year, 3 month, 2 day, 1 hour, 0 minute) and its x.
    struct TimeLabel: Equatable {
        let index: Int, level: Int
        let x: CGFloat
    }

    /// The frame's mapping as the C calls take it.
    typealias View11 = (Double, Double, Double, Double, Double, Double, Double, Double, Double, Double, Double)

    /// The legend's numbers: the bar it reads (under the pointer while it is left of the price axis and, with `needY`,
    /// not above the chart; else the latest), its change and change in percent from the close before, and each compare
    /// line's value there (NaN: none; in percent mode the percent from its first value in view). Nil without bars or
    /// when the Rust call fails.
    struct Legend {
        let index: Int
        let change: Double, changePct: Double
        let compares: [Double]
    }

    static func legend(bars: [Bar], view v: View, hover: CGPoint?, needY: Bool, compares: [[Double]]) -> Legend? {
        var flags: Int32 = needY ? 8 : 0
        if v.log { flags |= 1 }
        if v.percent { flags |= 2 }
        if v.inverted { flags |= 4 }
        var view: View11 = (Double(v.start), Double(v.end), v.lastIndexF, Double(v.perBar), v.lo, v.hi,
                            Double(v.plot.minX), Double(v.plot.minY), Double(v.plot.width), Double(v.plot.height), v.base)
        var pointer: (Double, Double) = (hover.map { Double($0.x) } ?? .nan, hover.map { Double($0.y) } ?? .nan)
        let lens: [Int] = compares.map { (l: [Double]) -> Int in l.count }
        let all: [Double] = compares.count == 1 ? compares[0] : compares.flatMap { $0 }
        var out = [Double](repeating: .nan, count: 3 + compares.count)
        let n = bars.count
        let rc: Int32 = RustCore.withBars(bars) { (b: UnsafePointer<Double>?) -> Int32 in
            withUnsafePointer(to: &view) { (vt: UnsafePointer<View11>) -> Int32 in
                withUnsafePointer(to: &pointer) { (pt: UnsafePointer<(Double, Double)>) -> Int32 in
                    let vp = UnsafeRawPointer(vt).assumingMemoryBound(to: Double.self)
                    let hp = UnsafeRawPointer(pt).assumingMemoryBound(to: Double.self)
                    return all.withUnsafeBufferPointer { (c: UnsafeBufferPointer<Double>) -> Int32 in
                        lens.withUnsafeBufferPointer { (l: UnsafeBufferPointer<Int>) -> Int32 in
                            out.withUnsafeMutableBufferPointer { (o: inout UnsafeMutableBufferPointer<Double>) -> Int32 in
                                cz_legend_values(b, n, vp, flags, hp, c.baseAddress, l.baseAddress, compares.count, o.baseAddress)
                            }
                        }
                    }
                }
            }
        }
        guard rc == 1 else { return nil }
        return Legend(index: Int(out[0]), change: out[1], changePct: out[2], compares: Array(out[3...]))
    }
}
