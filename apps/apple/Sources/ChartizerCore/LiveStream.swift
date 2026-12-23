import ChartizerFFI
import Foundation

/// Live prices: the core keeps the symbols shown live (chartizer-data stream.rs: which to ask when, the exchanges'
/// trades, the bad-price guard, flashes). This hands it what is on screen, waits for its answers off the main thread
/// and gives them to the Store.
enum LiveStream {
    struct Answer: @unchecked Sendable {
        var quotes: [String: Quote] = [:]
        /// Why a shown symbol will never have a quote.
        var missing: [String: String] = [:]
        /// The chart symbols whose price changed, with the size traded on their stream so far.
        var charts: [String: Double] = [:]
        /// Symbol → up or down.
        var flash: [String: Bool] = [:]
        var style: TickFlash.Style?
    }

    /// Setting what is shown can load the brokers' credentials: in order, off the main thread.
    private static let queue = DispatchQueue(label: "chartizer.live", qos: .userInitiated)
    @MainActor private static var receive: ((Answer) -> Void)?
    @MainActor private static var waiting = false

    /// The symbols shown now (`charts`: those on charts, kept live whether or not a list shows them).
    @MainActor static func show(_ symbols: [String], charts: [String], active: Bool, visible: Bool, receive: @escaping (Answer) -> Void) {
        self.receive = receive
        let flash = TickFlash.enabled
        queue.async {
            _ = RustData.ready
            _ = LiveSockets.ready
            var a = RustRoute.args(brokers: true)
            a["symbols"] = symbols
            a["charts"] = charts
            a["active"] = active
            a["visible"] = visible
            a["flash"] = flash
            _ = RustCore.call("liveSet", a)
        }
        guard !waiting else { return }
        waiting = true
        // A thread of its own: it sleeps in the core until something changes.
        let t = Thread {
            while true { autoreleasepool { wait() } }
        }
        t.name = "chartizer.live.wait"
        t.qualityOfService = .userInitiated
        t.start()
        Platform.wakeCenter.addObserver(forName: Platform.didWake, object: nil, queue: nil) { _ in
            queue.async { _ = RustCore.call("liveWoke", [:]) }
        }
    }

    /// Asks for every symbol again now.
    static func refresh() { queue.async { _ = RustCore.call("streamRefresh", [:]) } }

    private static func wait() {
        guard let r = RustCore.call("liveWait", ["ms": 60_000]) else { Thread.sleep(forTimeInterval: 1); return }
        RustRoute.apply(r, brokers: true)
        var a = Answer()
        a.quotes = RustRoute.quotes(r["quotes"])
        a.missing = r["missing"] as? [String: String] ?? [:]
        for (s, v) in (r["traded"] as? [String: Any]) ?? [:] { a.charts[s] = RustCore.num(v) ?? 0 }
        for (s, v) in (r["flash"] as? [String: String]) ?? [:] { a.flash[s] = v == "up" }
        a.style = (r["style"] as? [String: Any]).flatMap(TickFlash.Style.init)
        let answer = a
        DispatchQueue.main.async { MainActor.assumeIsolated { receive?(answer) } }
    }
}

/// The exchanges' websockets on URLSession, one per venue, doing what the core says (stream.rs `Link` has the rules).
private final class LiveSockets: @unchecked Sendable {
    static let ready: Bool = {
        cz_set_sockets { venue, op, id, text in
            guard let venue, let text else { return }
            shared.carry(String(cString: venue), op, id, String(cString: text))
        }
        return true
    }()

    private static let shared = LiveSockets()
    private let session = URLSession(configuration: .ephemeral)
    private let lock = NSLock()
    private var open: [String: (id: UInt64, task: URLSessionWebSocketTask)] = [:]

    private func carry(_ venue: String, _ op: Int32, _ id: UInt64, _ text: String) {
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
