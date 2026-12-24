import Foundation
import ChartizerFFI

/// The core's requests on URLSession: some sites (FRED among them) drop connections whose TLS handshake isn't a
/// browser's or Apple's, and it follows the system's proxy, VPN and cellular rules. What to ask, when and how often, and
/// what an answer means is the core's.
enum Transport {
    /// Once, before anything is asked of the core.
    static func install() {
        cz_set_http { slot, request in Transport.perform(slot, request) }
        cz_set_sockets { op, id, text in
            if let text { Sockets.shared.carry(op, id, String(cString: text)) }
        }
    }

    /// Nothing kept on disk; `cookies`: a session of its own that keeps them in memory.
    private static func session(cookies: Bool = false, delegate: URLSessionDelegate? = nil) -> URLSession {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 15
        c.httpMaximumConnectionsPerHost = 6
        c.urlCache = nil
        if cookies { c.httpCookieAcceptPolicy = .always }
        return URLSession(configuration: c, delegate: delegate, delegateQueue: nil)
    }

    private static let plain = session()
    private static let lock = NSLock()
    /// Sessions of their own, each with its own cookies (Yahoo's anonymous one, the brokers'); the core names one with the
    /// X-Chartizer-Session header and asks for a fresh one with X-Chartizer-Session-Reset.
    nonisolated(unsafe) private static var named: [String: URLSession] = [:]

    private static func session(named name: String, reset: Bool) -> URLSession {
        lock.withLock {
            if !reset, let s = named[name] { return s }
            named[name]?.invalidateAndCancel()
            let s = session(cookies: true, delegate: name == "gateway" ? Trust() : nil)
            named[name] = s
            return s
        }
    }

    /// The local gateway's (IBKR's) self-signed certificate is accepted, for this computer only.
    private final class Trust: NSObject, URLSessionDelegate {
        func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge) async
            -> (URLSession.AuthChallengeDisposition, URLCredential?) {
            guard challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
                  ["localhost", "127.0.0.1", "::1"].contains(challenge.protectionSpace.host), let t = challenge.protectionSpace.serverTrust
            else { return (.performDefaultHandling, nil) }
            return (.useCredential, URLCredential(trust: t))
        }
    }

    private final class Reply: @unchecked Sendable {
        var status: Int32 = -1
        var data = Data()
        var etag: String?
        var modified: String?
        var error: String?
    }

    /// One request, answered before this returns (the core calls from threads of its own).
    private static func perform(_ slot: UnsafeMutableRawPointer?, _ request: UnsafePointer<CChar>?) {
        let ask = request.flatMap { try? JSONSerialization.jsonObject(with: Data(bytes: $0, count: strlen($0))) } as? [String: Any] ?? [:]
        guard let url = URL(string: ask.text("url")) else { return cz_http_reply(slot, -1, nil, 0, nil, nil, W("badAnswer")) }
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
                reply.etag = http.value(forHTTPHeaderField: "ETag")
                reply.modified = http.value(forHTTPHeaderField: "Last-Modified")
            } else {
                reply.error = error?.localizedDescription
            }
            done.signal()
        }.resume()
        done.wait()
        guard reply.status >= 0 else { return cz_http_reply(slot, -1, nil, 0, nil, nil, reply.error ?? W("noAnswer")) }
        reply.data.withUnsafeBytes { raw in
            cz_http_reply(slot, reply.status, raw.baseAddress?.assumingMemoryBound(to: UInt8.self), raw.count, reply.etag, reply.modified, nil)
        }
    }
}

/// The core's websockets, each by its number, doing what the core says.
private final class Sockets: @unchecked Sendable {
    static let shared = Sockets()
    private let session = URLSession(configuration: .ephemeral)
    private let lock = NSLock()
    private var open: [UInt64: URLSessionWebSocketTask] = [:]

    func carry(_ op: Int32, _ id: UInt64, _ text: String) {
        if op == 0 {
            guard let url = URL(string: text) else { return Self.tell(id, 2) }
            let t = session.webSocketTask(with: url)
            lock.withLock { open[id] = t }
            t.resume()
            return read(t, id)
        }
        guard let t = lock.withLock({ open[id] }) else { return }
        switch op {
        case 1: t.send(.string(text)) { if $0 != nil { Self.tell(id, 2) } }
        case 2: t.sendPing { if $0 == nil { Self.tell(id, 1) } }
        default:
            lock.withLock { open[id] = nil }
            t.cancel(with: .normalClosure, reason: nil)
        }
    }

    private func read(_ t: URLSessionWebSocketTask, _ id: UInt64) {
        t.receive { [weak self] r in
            switch r {
            case .failure: Self.tell(id, 2)
            case .success(let m):
                switch m {
                case .string(let s): Self.tell(id, 0, s)
                case .data(let d): Self.tell(id, 0, String(decoding: d, as: UTF8.self))
                @unknown default: break
                }
                self?.read(t, id)
            }
        }
    }

    private static func tell(_ id: UInt64, _ kind: Int32, _ text: String = "") {
        text.withCString { cz_socket_event(id, kind, $0) }
    }
}
