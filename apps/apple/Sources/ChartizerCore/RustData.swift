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
            cz_http_reply(slot, -1, nil, 0, W("badAnswer"))
            return
        }
        var req = URLRequest(url: url)
        if let t = (obj["timeout"] as? NSNumber)?.doubleValue { req.timeoutInterval = t }
        req.httpMethod = obj["method"] as? String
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
                reply.error = error?.localizedDescription ?? W("noAnswer")
            }
            done.signal()
        }.resume()
        done.wait()
        if reply.status < 0 {
            cz_http_reply(slot, -1, nil, 0, reply.error ?? W("noAnswer"))
            return
        }
        reply.data.withUnsafeBytes { raw in
            cz_http_reply(slot, reply.status, raw.baseAddress?.assumingMemoryBound(to: UInt8.self), raw.count, nil)
        }
    }

    /// A data call's reply, or an AI-control request's (`cz_control` without a chart: its data commands), made on the data queue.
    private static func ask(_ req: [String: Any], _ call: @escaping @Sendable (UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>?) async -> [String: Any]? {
        _ = ready
        guard let text = RustCore.text(req) else { return nil }
        let reply = await withCheckedContinuation { (c: CheckedContinuation<String?, Never>) in
            queue.async { c.resume(returning: RustCore.taken(text.withCString { call($0) })) }
        }
        return RustCore.object(reply)
    }
    static func control(_ req: [String: Any]) async -> [String: Any]? { await ask(req) { cz_control(nil, $0) } }

    /// A data call's whole reply, failures included (nil: no answer).
    static func reply(_ fn: String, _ args: [String: Any]) async -> [String: Any]? {
        await ask(args.merging(["fn": "swift." + fn]) { $1 }) { cz_swift_call($0) }
    }

    /// A data call's reply; a source's own failure (`failed`) is thrown as it worded it.
    static func call(_ fn: String, _ args: [String: Any]) async throws -> [String: Any] {
        guard let obj = await reply(fn, args) else { throw DataError.badResponse(W("badAnswer")) }
        if let e = (obj["error"] ?? obj["failed"]) as? String { throw DataError.badResponse(e) }
        return obj
    }
}

extension RustCore {
    /// Whether a chart's bars, asked for at `asked`, are loaded again now, and the seconds to sleep then (pace.rs `next_pass`).
    static func barsDue(_ symbol: String?, _ interval: Interval, asked: Date, others: Bool = false, showing: Bool = true) -> (due: Bool, next: Double) {
        let age = min(max(Date().timeIntervalSince(asked), 0), 1e9)
        let r = call("barsDue", ["symbol": symbol ?? "", "interval": interval.rawValue, "age": age, "others": others, "showing": showing])
        return (r?["due"] as? Bool ?? false, r?["next"] as? Double ?? pause)
    }
}
