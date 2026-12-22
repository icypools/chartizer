import Foundation

// MARK: - DXLink candles (tastytrade's market-data websocket)

/// Opens a DXLink session, sends the core's messages (setup, auth, channel, subscription), collects the FEED_DATA
/// messages until a second passes without new ones (or 20 seconds), and closes. The core reads the candles.
enum DXLinkCandles {
    static func fetch(url: URL, messages: [String]) async throws -> [String] {
        let ws = URLSessionTransport.session.webSocketTask(with: url)
        ws.resume()
        defer { ws.cancel(with: .normalClosure, reason: nil) }
        for m in messages { try await ws.send(.string(m)) }
        var feed: [String] = []
        let deadline = Date().addingTimeInterval(20)
        var lastData = Date()
        while Date() < deadline {
            let msg = try await withThrowingTaskGroup(of: URLSessionWebSocketTask.Message?.self) { g in
                g.addTask { try await ws.receive() }
                g.addTask { try await Task.sleep(for: .seconds(1)); return nil }
                let first = try await g.next() ?? nil
                g.cancelAll()
                return first
            }
            guard let msg else { if !feed.isEmpty && Date().timeIntervalSince(lastData) > 1 { break }; continue }
            guard case .string(let s) = msg, let o = try? JSONSerialization.jsonObject(with: Data(s.utf8)) as? [String: Any] else { continue }
            if o["type"] as? String == "AUTH_STATE", o["state"] as? String == "UNAUTHORIZED", feed.isEmpty, Date() > deadline.addingTimeInterval(-15) {
                throw BrokerError.auth("DXLink refused the quote token")
            }
            guard o["type"] as? String == "FEED_DATA" else { continue }
            feed.append(s)
            lastData = Date()
        }
        return feed
    }
}
