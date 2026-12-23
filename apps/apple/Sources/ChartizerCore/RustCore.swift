import Foundation
import ChartizerFFI

/// The Rust core (core/, through chartizer-ffi's C ABI): the app's platform-neutral logic. The calls are JSON
/// (`cz_swift_call`, `{"fn":"swift.<name>"}`, swift_call.rs), where bars and exact numbers never go through decimal text:
/// scalars cross as their bit pattern (16 hex digits), arrays as base64 of their bytes. A chart's bars and draw list
/// cross as plain memory (ChartDrawList.swift).
enum RustCore {
    /// Seconds a timer waits when the core didn't say (a call that failed): it must not spin. No setting.
    static let pause = 60.0

    // MARK: Transport

    /// `f` with the bars' storage as doubles (nil for none): six a bar, the time as `Date`'s seconds since 2001.
    @inline(__always) static func withBars<R>(_ b: [Bar], _ f: (UnsafePointer<Double>?) -> R) -> R {
        b.withUnsafeBytes { f($0.baseAddress?.assumingMemoryBound(to: Double.self)) }
    }

    /// The core's answer; nil when it is a failure.
    static func call(_ fn: String, _ args: [String: Any]) -> [String: Any]? {
        let r = answer(fn, args)
        return r.isEmpty || r["error"] != nil ? nil : r
    }

    /// The same with a failure's "error" kept for the person to read.
    static func answer(_ fn: String, _ args: [String: Any]) -> [String: Any] {
        var req = args
        req["fn"] = "swift." + fn
        return text(req).flatMap { t in object(t.withCString { cz_swift_call($0) }) } ?? [:]
    }

    /// A request to the core's AI-control commands (`cz_control`) without a chart: the whole reply.
    static func control(_ req: [String: Any]) -> [String: Any]? {
        text(req).flatMap { t in object(t.withCString { cz_control(nil, $0) }) }
    }

    /// JSON text of an object or a list.
    static func text(_ v: Any) -> String? {
        (try? JSONSerialization.data(withJSONObject: v)).map { String(decoding: $0, as: UTF8.self) }
    }
    static func object(_ text: String?) -> [String: Any]? {
        text.flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) } as? [String: Any]
    }
    /// The core's reply text as an object; the text is freed.
    private static func object(_ p: UnsafeMutablePointer<CChar>?) -> [String: Any]? {
        guard let p else { return nil }
        defer { cz_free(p) }
        return (try? JSONSerialization.jsonObject(with: Data(bytesNoCopy: p, count: strlen(p), deallocator: .none))) as? [String: Any]
    }
    /// The core's reply text; freed.
    static func taken(_ p: UnsafeMutablePointer<CChar>?) -> String? {
        guard let p else { return nil }
        defer { cz_free(p) }
        return String(cString: p)
    }

    static func num(_ v: Any?) -> Double? {
        if let s = v as? String, s.count == 16, let b = UInt64(s, radix: 16) { return Double(bitPattern: b) }
        return (v as? NSNumber)?.doubleValue
    }

    static func enc(_ x: [Double]) -> String {
        x.withUnsafeBufferPointer { Data(buffer: $0) }.base64EncodedString()
    }

    static func dec(_ v: Any?) -> [Double]? {
        guard let s = v as? String, let d = Data(base64Encoded: s), d.count % 8 == 0 else { return nil }
        return d.withUnsafeBytes { raw in (0..<d.count / 8).map { raw.loadUnaligned(fromByteOffset: $0 * 8, as: Double.self) } }
    }

    static func enc(_ b: [Bar]) -> String {
        var x = [Double]()
        x.reserveCapacity(b.count * 6)
        for bar in b { x += [bar.time.timeIntervalSince1970, bar.open, bar.high, bar.low, bar.close, bar.volume] }
        return enc(x)
    }

    static func bars(_ v: Any?) -> [Bar]? {
        guard let x = dec(v), x.count % 6 == 0 else { return nil }
        return stride(from: 0, to: x.count, by: 6).map {
            Bar(time: Date(timeIntervalSince1970: x[$0]), open: x[$0 + 1], high: x[$0 + 2], low: x[$0 + 3], close: x[$0 + 4], volume: x[$0 + 5])
        }
    }

    private static let nameLock = NSLock()
    nonisolated(unsafe) private static var names: [String: String] = [:]

    /// A symbol's short name, kept: the charts ask for the same few on every redraw.
    static func symbolName(_ raw: String) -> String {
        nameLock.lock(); defer { nameLock.unlock() }
        if let hit = names[raw] { return hit }
        guard let p = raw.withCString({ cz_symbol_name($0) }) else { return raw }
        defer { cz_free(p) }
        if names.count >= 4096 { names.removeAll(keepingCapacity: true) }
        let name = String(cString: p)
        names[raw] = name
        return name
    }
}
