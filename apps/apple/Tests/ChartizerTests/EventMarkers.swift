import Foundation
import ChartizerFFI
@testable import Chartizer

/// The chart's E / D bubbles along the bottom of the price plot: their colors and rows (events.rs). Bubbles that
/// would overlap (same bar, or bars a few pixels apart at this zoom) stack upwards, each still centered on its own bar.
enum EventMarkers {
    enum Kind: Equatable { case earnings, upcoming, dividend }
    struct Item {
        let x: Double
        let kind: EventMarkers.Kind
        let value: Double?
        let estimate: Double?
        let time: Date
    }

    /// Dividends blue; earnings green on a beat, red on a miss, grey without an estimate; the next earnings date guide.
    enum Tone: Int { case blue = 0, up, down, gray, guide }

    struct Spot: Equatable {
        /// Into the items given.
        let index: Int
        let y: Double
        let tone: Tone
    }

    /// Left to right, earnings before dividends on the same bar, each in the lowest row with room. An earnings
    /// bubble without its own numbers takes those of the quarter it reports (`Financials.quarter(reportedOn:)`).
    /// Called every frame: a direct C call.
    static func layout(_ items: [Item], quarterly: [FinPeriod], plotMaxY: Double, r: Double) -> [Spot] {
        guard !items.isEmpty else { return [] }
        var ins = [Double]()
        ins.reserveCapacity(items.count * 7)
        for e in items {
            var kind: Double = 0
            if e.kind == .dividend { kind = 1 } else if e.kind == .upcoming { kind = 2 }
            ins.append(e.x)
            ins.append(kind)
            optional(e.value, into: &ins)
            optional(e.estimate, into: &ins)
            ins.append(e.time.timeIntervalSince1970)
        }
        var qs = [Double]()
        qs.reserveCapacity(quarterly.count * 6)
        for p in quarterly {
            qs.append(p.end.timeIntervalSince1970)
            qs.append(p.isEstimate ? 1 : 0)
            optional(p.eps, into: &qs)
            optional(p.epsEst?.avg, into: &qs)
        }
        var out = [Double](repeating: 0, count: items.count * 3)
        let rc = ins.withUnsafeBufferPointer { (i: UnsafeBufferPointer<Double>) -> Int32 in
            qs.withUnsafeBufferPointer { (q: UnsafeBufferPointer<Double>) -> Int32 in
                out.withUnsafeMutableBufferPointer { (o: inout UnsafeMutableBufferPointer<Double>) -> Int32 in
                    cz_marker_layout(i.baseAddress, items.count, q.baseAddress, quarterly.count, plotMaxY, r, o.baseAddress)
                }
            }
        }
        guard rc == 1 else { return [] }
        return (0..<items.count).map { (k: Int) -> Spot in
            Spot(index: Int(out[3 * k]), y: out[3 * k + 1], tone: Tone(rawValue: Int(out[3 * k + 2])) ?? .gray)
        }
    }

    /// A flag (has a value) then the value.
    private static func optional(_ v: Double?, into a: inout [Double]) {
        a.append(v == nil ? 0 : 1)
        a.append(v ?? 0)
    }

    /// The bubble nearest `p` within `reach` (the first of equals), by index.
    static func hit(_ spots: [(x: Double, y: Double)], _ p: (x: Double, y: Double), reach: Double) -> Int? {
        let xy = spots.flatMap { (s: (x: Double, y: Double)) -> [Double] in [s.x, s.y] }
        let i = xy.withUnsafeBufferPointer { (b: UnsafeBufferPointer<Double>) -> Int64 in
            cz_marker_hit(b.baseAddress, spots.count, p.x, p.y, reach)
        }
        return i >= 0 && Int(i) < spots.count ? Int(i) : nil
    }
}
