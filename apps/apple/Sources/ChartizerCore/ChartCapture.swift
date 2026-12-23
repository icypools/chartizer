import SwiftUI
import CoreGraphics
import ImageIO

/// The charts on screen, each able to draw its canvas offscreen (ImageRenderer over the same `draw` the Canvas runs).
/// Window captures that leave the chart canvas blank (the MCP screenshot renders the window's layer tree) paint these
/// over it. Debug hook `CHARTIZER_CHART_PNG=<dir>`: each capture also writes every chart's canvas there as
/// `chart-<n>.png` (left to right, top to bottom), for pixel comparisons between builds. With
/// `CHARTIZER_FRAME_BENCH=<n>` too, each chart is also drawn offscreen n more times and `chart-<n>.txt` gets the median
/// time of its `draw` (ms) and the median of the frames drawn on screen since the last capture (live ticks; each with
/// all the work its new data cost: the core session's recompute in the draw, ChartView's `recompute` before it).
@MainActor final class ChartCaptures {
    static let shared = ChartCaptures()

    /// One chart: its canvas at `scale` and where it sits in its window (points, top-left origin).
    typealias Render = @MainActor (_ scale: CGFloat) -> (image: CGImage, frame: CGRect)?

    private struct Entry {
        weak var owner: AnyObject?
        let chart: String
        let render: Render
    }
    private var entries: [ObjectIdentifier: Entry] = [:]

    /// `CHARTIZER_FRAME_BENCH`: how many timed offscreen draws per chart (0: off).
    static let benchRuns = Int(ProcessInfo.processInfo.environment["CHARTIZER_FRAME_BENCH"] ?? "") ?? 0
    /// Draw times (ms) while benchmarking: offscreen ones, and the ones on screen.
    var offscreenTimes: [Double] = []
    var screenTimes: [Double] = []
    private var offscreen = false

    /// Times one chart draw (only while benchmarking).
    func timed(_ f: () -> Void) {
        guard Self.benchRuns > 0 else { f(); return }
        let t = DispatchTime.now().uptimeNanoseconds
        f()
        let ms = Double(DispatchTime.now().uptimeNanoseconds - t) / 1e6
        if offscreen { offscreenTimes.append(ms) } else { screenTimes.append(ms + dataTime); dataTime = 0 }
    }

    /// Debug hook `CHARTIZER_PAINT_LOG=<file>`: the time (seconds since 1970) of the first chart frame drawn on screen
    /// with bars, written once (scripts/resource-check.sh's launch time).
    private static let paintLog = ProcessInfo.processInfo.environment["CHARTIZER_PAINT_LOG"]
    private var painted = false

    func notePaint() {
        guard let p = Self.paintLog, !painted, !offscreen else { return }
        painted = true
        try? String(format: "%.3f\n", Date().timeIntervalSince1970).write(toFile: p, atomically: true, encoding: .utf8)
    }

    /// Data work (ms) since the last frame on screen, counted into that frame.
    private var dataTime = 0.0

    /// Times work a chart does on new data outside its draw (ChartView's `recompute`), counted into the next frame on
    /// screen: a frame's time is then all the work a tick costs.
    func timedData(_ f: () -> Void) {
        guard Self.benchRuns > 0 else { f(); return }
        let t = DispatchTime.now().uptimeNanoseconds
        f()
        dataTime += Double(DispatchTime.now().uptimeNanoseconds - t) / 1e6
    }

    private static func median(_ v: [Double]) -> Double { v.isEmpty ? .nan : v.sorted()[v.count / 2] }

    func set(_ owner: AnyObject, chart: String, _ render: @escaping Render) {
        entries[ObjectIdentifier(owner)] = Entry(owner: owner, chart: chart, render: render)
    }

    func remove(_ owner: AnyObject) {
        entries[ObjectIdentifier(owner)] = nil
    }

    /// The canvases of these charts (one window's, by ChartView's `chartID`), in reading order.
    func images(scale: CGFloat, charts: [String]) -> [(image: CGImage, frame: CGRect)] {
        entries = entries.filter { $0.value.owner != nil }
        offscreen = true
        defer { offscreen = false }
        var out: [(image: CGImage, frame: CGRect, bench: String?)] = []
        for e in entries.values where charts.contains(e.chart) {
            var bench: String?
            if Self.benchRuns > 0 {
                offscreenTimes = []
                for _ in 0..<Self.benchRuns { _ = e.render(scale) }
                bench = String(format: "draw %.3f ms (median of %d), on screen %.3f ms (median of %d)\n", Self.median(offscreenTimes),
                               offscreenTimes.count, Self.median(screenTimes), screenTimes.count)
            }
            if let r = e.render(scale) { out.append((r.image, r.frame, bench)) }
        }
        screenTimes = []
        out.sort { (a: (image: CGImage, frame: CGRect, bench: String?), b: (image: CGImage, frame: CGRect, bench: String?)) -> Bool in
            a.frame.minY != b.frame.minY ? a.frame.minY < b.frame.minY : a.frame.minX < b.frame.minX
        }
        if let dir = ProcessInfo.processInfo.environment["CHARTIZER_CHART_PNG"] {
            let url = URL(fileURLWithPath: dir)
            try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            for (k, c) in out.enumerated() {
                Self.writePNG(c.image, to: url.appendingPathComponent("chart-\(k).png"))
                if let b = c.bench { try? b.write(to: url.appendingPathComponent("chart-\(k).txt"), atomically: true, encoding: .utf8) }
            }
        }
        return out.map { (c: (image: CGImage, frame: CGRect, bench: String?)) -> (image: CGImage, frame: CGRect) in (c.image, c.frame) }
    }

    static func writePNG(_ image: CGImage, to url: URL) {
        guard let d = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil) else { return }
        CGImageDestinationAddImage(d, image, nil)
        CGImageDestinationFinalize(d)
    }
}
