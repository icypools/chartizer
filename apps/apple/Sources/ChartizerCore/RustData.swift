import Foundation
import ChartizerFFI

/// The data feeds that run on chartizer-data (core/chartizer-ffi/src/swift_data.rs): the request plans, paging,
/// caches and parsing are the core's; the bytes travel through URLSession (`cz_set_http`: some sites, FRED among
/// them, drop connections whose TLS handshake isn't a browser's or Apple's, and URLSession follows the system's proxy,
/// VPN and cellular rules). Each call blocks on the network, so it runs on a background queue, never the main thread
/// or Swift's cooperative pool.
enum RustData {
    private static let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral   // no disk cache
        c.timeoutIntervalForRequest = 15
        c.httpMaximumConnectionsPerHost = 6
        c.urlCache = nil
        return URLSession(configuration: c)
    }()

    private static let queue = DispatchQueue(label: "chartizer.data", qos: .userInitiated, attributes: .concurrent)

    /// Named sessions that keep cookies (Yahoo's anonymous crumb session), each in its own in-memory jar; the core
    /// names one with the X-Chartizer-Session header and asks for a fresh one with X-Chartizer-Session-Reset.
    private static let sessionsLock = NSLock()
    nonisolated(unsafe) private static var sessions: [String: URLSession] = [:]

    private static func session(named name: String, reset: Bool) -> URLSession {
        sessionsLock.withLock {
            if !reset, let s = sessions[name] { return s }
            sessions[name]?.invalidateAndCancel()
            let c = URLSessionConfiguration.ephemeral          // cookies in memory only
            c.timeoutIntervalForRequest = 15
            c.httpCookieAcceptPolicy = .always
            c.urlCache = nil
            let s = URLSession(configuration: c)
            sessions[name] = s
            return s
        }
    }

    /// Installs the transport and the cache folder once (Platform.cacheDir: a hidden test copy keeps its own).
    static let ready: Bool = {
        cz_set_http { slot, request in RustData.perform(slot, request) }
        _ = RustCore.call("dataInit", ["cacheDir": Platform.cacheDir.path])
        return true
    }()

    private final class Reply: @unchecked Sendable {
        var status: Int32 = -1
        var data = Data()
        var error: String?
    }

    /// One request from the core, performed synchronously (the core's calls run on `queue`).
    private static func perform(_ slot: UnsafeMutableRawPointer?, _ request: UnsafePointer<CChar>?) {
        let reply = Reply()
        let text = request.map { String(cString: $0) } ?? ""
        guard let obj = (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any],
              let urlText = obj["url"] as? String, let url = URL(string: urlText) else {
            cz_http_reply(slot, -1, nil, 0, "bad request")
            return
        }
        let timeout: Double = (obj["timeout"] as? NSNumber)?.doubleValue ?? 15
        var req = URLRequest(url: url, timeoutInterval: timeout)
        req.httpMethod = (obj["method"] as? String) ?? "GET"
        var headers = (obj["headers"] as? [String: String]) ?? [:]
        let named = headers.removeValue(forKey: "X-Chartizer-Session")
        let reset = headers.removeValue(forKey: "X-Chartizer-Session-Reset") != nil
        for (k, v) in headers { req.setValue(v, forHTTPHeaderField: k) }
        let session = named.map { Self.session(named: $0, reset: reset) } ?? Self.session
        if let b = obj["body"] as? String { req.httpBody = Data(base64Encoded: b) }
        let done = DispatchSemaphore(value: 0)
        session.dataTask(with: req) { data, resp, error in
            if let http = resp as? HTTPURLResponse {
                reply.status = Int32(http.statusCode)
                reply.data = data ?? Data()
            } else {
                reply.error = error?.localizedDescription ?? "No response"
            }
            done.signal()
        }.resume()
        done.wait()
        if reply.status < 0 {
            cz_http_reply(slot, -1, nil, 0, reply.error ?? "network error")
            return
        }
        reply.data.withUnsafeBytes { raw in
            cz_http_reply(slot, reply.status, raw.baseAddress?.assumingMemoryBound(to: UInt8.self), raw.count, nil)
        }
    }

    /// A data call's reply text, made on the data queue.
    private static func text(_ fn: String, _ args: [String: Any]) async -> String? {
        _ = ready
        var req = args
        req["fn"] = "swift." + fn
        guard let data = try? JSONSerialization.data(withJSONObject: req), let json = String(data: data, encoding: .utf8) else { return nil }
        return await withCheckedContinuation { (c: CheckedContinuation<String?, Never>) in
            queue.async {
                guard let p = json.withCString({ cz_swift_call($0) }) else { c.resume(returning: nil); return }
                let s = String(cString: p)
                cz_free(p)
                c.resume(returning: s)
            }
        }
    }

    /// An AI-control request run by the core (`cz_control` without a chart: its data commands), on the data queue.
    static func control(_ json: String) async -> String? {
        _ = ready
        return await withCheckedContinuation { (c: CheckedContinuation<String?, Never>) in
            queue.async {
                guard let p = json.withCString({ cz_control(nil, $0) }) else { c.resume(returning: nil); return }
                let s = String(cString: p)
                cz_free(p)
                c.resume(returning: s)
            }
        }
    }

    /// A data call's whole reply, failures included (nil: no answer).
    static func reply(_ fn: String, _ args: [String: Any]) async -> [String: Any]? {
        guard let s = await text(fn, args) else { return nil }
        return (try? JSONSerialization.jsonObject(with: Data(s.utf8))) as? [String: Any]
    }

    /// A data call's reply; a source's own failure (`failed`) is thrown as it worded it.
    static func call(_ fn: String, _ args: [String: Any]) async throws -> [String: Any] {
        guard let s = await text(fn, args), let obj = (try? JSONSerialization.jsonObject(with: Data(s.utf8))) as? [String: Any] else {
            throw DataError.badResponse("Unexpected response")
        }
        if let e = obj["error"] as? String { throw DataError.badResponse(e) }
        if let e = obj["failed"] as? String { throw DataError.badResponse(e) }
        return obj
    }
}

extension RustCore {
    /// The bad-tick guard's decision for one price (chartizer-data stream.rs `tick_guard`): take it or not, whether it
    /// was out of line, and the prices held back after it.
    static func tickGuard(_ p: Double, reference: Double?, crypto: Bool, held: [Double]) -> (ok: Bool, outOfLine: Bool, held: [Double])? {
        var a: [String: Any] = ["p": hex(p), "crypto": crypto, "held": held.map(hex)]
        if let reference { a["ref"] = hex(reference) }
        guard let r = call("tickGuard", a), let ok = r["ok"] as? Bool, let out = r["out"] as? Bool else { return nil }
        return (ok, out, ((r["held"] as? [Any]) ?? []).compactMap { RustCore.num($0) })
    }

    /// The symbols whose quotes are due now by the core's pace (pace.rs), counted as asked, and the seconds until the
    /// next of the others is due (infinity for none).
    static func paceDue(_ symbols: [String], charts: [String] = [], active: Bool) -> ([String], Double) {
        guard let r = call("paceDue", ["symbols": symbols, "charts": charts, "active": active]) else { return (symbols, 5) }
        let due = (r["due"] as? [String]) ?? symbols
        let next = (r["nextMs"] as? NSNumber).map { $0.doubleValue / 1000 } ?? .infinity
        return (due, next)
    }

    /// Whether bars loaded `age` seconds ago can't have changed: the market was closed all along (pace.rs `bars_final`).
    static func barsFinal(_ symbol: String, age: Double) -> Bool {
        call("barsFinal", ["symbol": symbol, "age": max(age, 0)])?["final"] as? Bool ?? false
    }

    /// Seconds until a chart's bars are loaded again, 0 when due, nil when they aren't (pace.rs `bars_due`).
    static func barsDue(_ symbol: String, _ interval: Interval, age: Double) -> Double? {
        call("barsDue", ["symbol": symbol, "interval": interval.rawValue, "age": min(max(age, 0), 1e9)])?["in"] as? Double
    }
}
