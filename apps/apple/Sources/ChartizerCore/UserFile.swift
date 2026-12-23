import SwiftUI

/// The user's own files (watchlists, layouts, settings, prefs.json, portfolios, strategies, themes, the grid), read
/// and written by the core's one rule (chartizer_core::userfile): a file that doesn't read is moved aside next to
/// itself (`<name>-damaged-<date and time>.json`), never written over, and the user is told; saves are whole (a
/// temporary file renamed over the old one). A synced file that didn't read comes back from the sync folder's copy
/// when that one reads ("restored from your sync folder"). The same rule runs on Linux, Windows and Android.
enum UserFile {
    /// One of the app's files, beside the watchlists (Platform.supportDir).
    static func url(_ name: String) -> URL { Platform.supportDir.appendingPathComponent(name) }
    /// Its text; empty when it is missing or didn't read.
    static func text(_ name: String) -> String { read(url(name)).map { String(decoding: $0, as: UTF8.self) } ?? "" }
    static func save(_ text: String, _ name: String) { write(Data(text.utf8), to: url(name)) }

    /// The file's bytes; nil when it is missing, or didn't read and was moved aside. A synced file that didn't read is
    /// restored from the sync folder's copy when sync is on and that copy reads (the core checks it and gives the
    /// notice). prefs.json isn't: it holds the sync switch.
    static func read(_ url: URL) -> Data? {
        let shell = url.lastPathComponent != "prefs.json"
        guard let r = RustCore.call("userFileRead", ["path": url.path, "shellRestore": shell]) else { return nil }
        if let t = r["text"] as? String { return Data(t.utf8) }
        guard let name = r["restore"] as? String else { return nil }
        let copy: Any = CloudSync.folderCopy(name) ?? NSNull()
        return (RustCore.call("userFileRestore", ["path": url.path, "text": copy])?["text"] as? String).map { Data($0.utf8) }
    }

    /// Saves the file whole; false when it couldn't be (told through `notices` too).
    @discardableResult static func write(_ d: Data, to url: URL) -> Bool {
        RustCore.answer("userFileSave", ["path": url.path, "text": String(decoding: d, as: UTF8.self)])["error"] == nil
    }

    /// Waits (on a thread of its own) for the core's `syncWait`: what happened to the user's files since the last call (a
    /// damaged file moved aside, a save that failed), or that a sync is due.
    static func wait(place: String?) async -> (notices: [String], due: Bool) {
        await withCheckedContinuation { c in
            DispatchQueue.global(qos: .utility).async {
                let r = RustCore.call("syncWait", ["place": place ?? NSNull()])
                c.resume(returning: (r?["notices"] as? [String] ?? [], r?["due"] != nil))
            }
        }
    }
}

/// What the app has to say over the top of the live window: what happened to the user's files, a compare the core
/// refused, a broker's sign-in that has ended. One for the app, whichever windows are open.
@MainActor @Observable
final class NoticeBoard {
    var files: [String] = []
    var problem: String?
    /// The core's `brokerPrompt`: which broker, what to say.
    private(set) var broker: [String: Any]?
    private(set) var steps = BrokerSteps()
    @ObservationIgnored private var started = false

    /// Starts waiting for notices and for the syncs that are due, and the brokers' keep-alive.
    func start() {
        guard !started else { return }
        started = true
        BrokerHub.shared.startKeepAlive()
        NotificationCenter.default.addObserver(forName: BrokerHub.changed, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { _ = self?.refreshBroker() }
        }
        Task {
            while true {
                let r = await UserFile.wait(place: CloudSync.shared.watched)
                if !r.notices.isEmpty { files += r.notices }
                if r.due, CloudSync.shared.enabled { await CloudSync.shared.syncNow() }
            }
        }
        Task {
            while true { try? await Task.sleep(for: .seconds(refreshBroker())) }
        }
    }

    /// Asks the core for the prompt; the seconds until it is to be asked again.
    @discardableResult func refreshBroker() -> Double {
        let r = BrokerHub.shared.ask("brokerPrompt")
        let p = r["prompt"] as? [String: Any]
        if p?.text("broker") != broker?.text("broker") { steps = BrokerSteps() }
        if (p as NSDictionary?) != (broker as NSDictionary?) { broker = p }
        return r["nextPoll"] as? Double ?? RustCore.pause
    }
}

/// The notices, one under the other, each until it is closed. Banners rather than alerts: nothing is presented (the
/// root view's menus and sheets stay as they were).
struct Notices: View {
    @Environment(Store.self) private var store

    var body: some View {
        let n = store.notices
        VStack(spacing: 8) {
            if !n.files.isEmpty {
                NoticeBanner { n.files = [] } content: {
                    Text(W("yourFiles")).font(.headline)
                    Text(n.files.joined(separator: "\n\n")).font(.callout).fixedSize(horizontal: false, vertical: true)
                }
            }
            if let p = n.problem {
                NoticeBanner { n.problem = nil } content: { Text(p).font(.callout).fixedSize(horizontal: false, vertical: true) }
            }
            if let p = n.broker { BrokerPrompt(prompt: p, steps: n.steps) }
        }
        .padding(.horizontal, 12)
        .padding(.top, 8)
    }
}

struct NoticeBanner<Content: View>: View {
    var icon = "exclamationmark.triangle.fill"
    var closeHelp = W("close")
    let close: () -> Void
    @ViewBuilder let content: Content

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: icon).foregroundStyle(Color.warn)
            VStack(alignment: .leading, spacing: 6) { content }
            Spacer(minLength: 0)
            Button(action: close) { Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary) }
                .buttonStyle(.plain)
                .accessibilityLabel(W("close"))
                .tip(closeHelp)
        }
        .padding(12)
        .frame(maxWidth: 520)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
        .shadow(radius: 6)
    }
}
