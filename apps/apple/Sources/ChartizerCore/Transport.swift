import Foundation
import ChartizerFFI

/// The core's requests on URLSession: some sites (FRED among them) drop connections whose TLS handshake isn't a
/// browser's or Apple's, and it follows the system's proxy, VPN and cellular rules. What to ask, when and how often, and
/// what an answer means is the core's.
enum Transport {
    /// Once, before anything is asked of the core.
    static func install() {
        cz_set_http { slot, request in Transport.perform(slot, request) }
        cz_broker_set_http(brokerRequest)
        cz_set_sockets { venue, op, id, text in
            guard let venue, let text else { return }
            Sockets.shared.carry(String(cString: venue), op, id, String(cString: text))
        }
    }

    /// Nothing kept on disk; `cookies`: a session of its own that keeps them in memory.
    fileprivate static func session(cookies: Bool = false, delegate: URLSessionDelegate? = nil) -> URLSession {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 15
        c.httpMaximumConnectionsPerHost = 6
        c.urlCache = nil
        if cookies { c.httpCookieAcceptPolicy = .always }
        return URLSession(configuration: c, delegate: delegate, delegateQueue: nil)
    }

    private static let plain = session()
    private static let lock = NSLock()
    /// Sessions that keep cookies (Yahoo's anonymous crumb session), each in its own jar; the core names one with the
    /// X-Chartizer-Session header and asks for a fresh one with X-Chartizer-Session-Reset.
    nonisolated(unsafe) private static var named: [String: URLSession] = [:]

    private static func session(named name: String, reset: Bool) -> URLSession {
        lock.withLock {
            if !reset, let s = named[name] { return s }
            named[name]?.invalidateAndCancel()
            let s = session(cookies: true)
            named[name] = s
            return s
        }
    }

    private final class Reply: @unchecked Sendable {
        var status: Int32 = -1
        var data = Data()
        var error: String?
    }

    /// One request, answered before this returns (the core calls from threads of its own).
    private static func perform(_ slot: UnsafeMutableRawPointer?, _ request: UnsafePointer<CChar>?) {
        let ask = request.flatMap { try? JSONSerialization.jsonObject(with: Data(bytes: $0, count: strlen($0))) } as? [String: Any] ?? [:]
        guard let url = URL(string: ask.text("url")) else { return cz_http_reply(slot, -1, nil, 0, W("badAnswer")) }
        var req = URLRequest(url: url)
        if let t = (ask["timeout"] as? NSNumber)?.doubleValue { req.timeoutInterval = t }
        req.httpMethod = ask["method"] as? String
        var headers = ask["headers"] as? [String: String] ?? [:]
        let name = headers.removeValue(forKey: "X-Chartizer-Session")
        let reset = headers.removeValue(forKey: "X-Chartizer-Session-Reset") != nil
        for (k, v) in headers { req.setValue(v, forHTTPHeaderField: k) }
        req.httpBody = (ask["body"] as? String).flatMap { Data(base64Encoded: $0) }
        let reply = Reply(), done = DispatchSemaphore(value: 0)
        (name.map { session(named: $0, reset: reset) } ?? plain).dataTask(with: req) { data, resp, error in
            if let http = resp as? HTTPURLResponse {
                reply.status = Int32(http.statusCode)
                reply.data = data ?? Data()
            } else {
                reply.error = error?.localizedDescription
            }
            done.signal()
        }.resume()
        done.wait()
        guard reply.status >= 0 else { return cz_http_reply(slot, -1, nil, 0, reply.error ?? W("noAnswer")) }
        reply.data.withUnsafeBytes { raw in
            cz_http_reply(slot, reply.status, raw.baseAddress?.assumingMemoryBound(to: UInt8.self), raw.count, nil)
        }
    }

    // MARK: The brokers' requests

    /// The local gateway's (IBKR's) self-signed certificate is accepted for this computer only.
    private final class Trust: NSObject, URLSessionDelegate {
        func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge) async
            -> (URLSession.AuthChallengeDisposition, URLCredential?) {
            guard challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
                  ["localhost", "127.0.0.1", "::1"].contains(challenge.protectionSpace.host), let t = challenge.protectionSpace.serverTrust
            else { return (.performDefaultHandling, nil) }
            return (.useCredential, URLCredential(trust: t))
        }
    }
    private static let brokers = session(delegate: Trust())

    fileprivate static func send(_ req: [String: Any]) async -> [String: Any] {
        guard let url = URL(string: req.text("url")) else { return ["error": "bad request"] }
        do {
            if req.text("method") == "WEBSOCKET" { return try await candles(url, req.text("body")) }
            var r = URLRequest(url: url)
            r.httpMethod = req.text("method")
            for h in req["headers"] as? [[String]] ?? [] where h.count == 2 { r.setValue(h[1], forHTTPHeaderField: h[0]) }
            r.httpBody = (req["body"] as? String).map { Data($0.utf8) }
            let (d, resp) = try await brokers.data(for: r)
            return ["status": (resp as? HTTPURLResponse)?.statusCode ?? 0, "body": String(decoding: d, as: UTF8.self)]
        } catch {
            return ["error": error.localizedDescription]
        }
    }

    /// tastytrade's candle socket: sends the core's messages and keeps what comes back as the core says (`brokerSocket`).
    private static func candles(_ url: URL, _ messages: String) async throws -> [String: Any] {
        let ws = brokers.webSocketTask(with: url)
        ws.resume()
        defer { ws.cancel(with: .normalClosure, reason: nil) }
        for m in try JSONDecoder().decode([String].self, from: Data(messages.utf8)) { try await ws.send(.string(m)) }
        var kept: [String] = []
        let start = Date()
        var last = start
        while true {
            // Up to a second for the next message.
            let m = try await withThrowingTaskGroup(of: String?.self) { g in
                g.addTask { if case .string(let s) = try await ws.receive() { return s }; return "" }
                g.addTask { try await Task.sleep(for: .seconds(1)); return nil }
                defer { g.cancelAll() }
                return try await g.next() ?? nil
            }
            let s = RustCore.answer("brokerSocket", ["message": m ?? NSNull(), "since": Date().timeIntervalSince(start),
                                                     "quiet": Date().timeIntervalSince(last), "got": !kept.isEmpty])
            if let why = s["refused"] as? String { return ["status": 401, "body": why] }
            if s.on("keep"), let m { kept.append(m); last = Date() }
            if s.on("done") { break }
        }
        return ["status": 200, "body": RustCore.text(kept) ?? "[]"]
    }
}

/// Sends one of the brokers' requests (JSON) and answers `{"status","body"}` or `{"error"}` in a malloc'd string (the core
/// frees it).
private let brokerRequest: @convention(c) (UnsafePointer<CChar>?) -> UnsafeMutablePointer<CChar>? = { p in
    let box = RustCore.Carried(p.flatMap { try? JSONSerialization.jsonObject(with: Data(bytes: $0, count: strlen($0))) as? [String: Any] } ?? [:])
    let done = DispatchSemaphore(value: 0)
    Task.detached {
        box.value = await Transport.send(box.value)
        done.signal()
    }
    done.wait()
    return strdup(RustCore.text(box.value) ?? #"{"error":"answer"}"#)
}

/// The exchanges' websockets, one per venue, doing what the core says (stream.rs `Link` has the rules).
private final class Sockets: @unchecked Sendable {
    static let shared = Sockets()
    private let session = URLSession(configuration: .ephemeral)
    private let lock = NSLock()
    private var open: [String: (id: UInt64, task: URLSessionWebSocketTask)] = [:]

    func carry(_ venue: String, _ op: Int32, _ id: UInt64, _ text: String) {
        if op == 0 {
            guard let url = URL(string: text) else { return Self.tell(venue, id, 2) }
            let t = session.webSocketTask(with: url)
            let old = lock.withLock { () -> URLSessionWebSocketTask? in let o = open[venue]?.task; open[venue] = (id, t); return o }
            old?.cancel(with: .goingAway, reason: nil)
            t.resume()
            read(t, venue, id)
            return
        }
        guard let (id, t) = lock.withLock({ open[venue] }) else { return }
        switch op {
        case 1: t.send(.string(text)) { if $0 != nil { Self.tell(venue, id, 2) } }
        case 2: t.sendPing { if $0 == nil { Self.tell(venue, id, 1) } }
        default:
            lock.withLock { open[venue] = nil }
            t.cancel(with: .normalClosure, reason: nil)
        }
    }

    private func read(_ t: URLSessionWebSocketTask, _ venue: String, _ id: UInt64) {
        t.receive { [weak self] r in
            switch r {
            case .failure: Self.tell(venue, id, 2)
            case .success(let m):
                switch m {
                case .string(let s): Self.tell(venue, id, 0, s)
                case .data(let d): Self.tell(venue, id, 0, String(decoding: d, as: UTF8.self))
                @unknown default: break
                }
                self?.read(t, venue, id)
            }
        }
    }

    private static func tell(_ venue: String, _ id: UInt64, _ kind: Int32, _ text: String = "") {
        venue.withCString { v in text.withCString { cz_socket_event(v, id, kind, $0) } }
    }
}
