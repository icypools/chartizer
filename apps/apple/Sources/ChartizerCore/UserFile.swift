import SwiftUI

/// The user's own files (watchlists, layouts, settings, prefs.json, portfolios, strategies, themes, the grid), read
/// and written by the core's one rule (chartizer_core::userfile): a file that doesn't read is moved aside next to
/// itself (`<name>-damaged-<date and time>.json`), never written over, and the user is told; saves are whole (a
/// temporary file renamed over the old one). A synced file that didn't read comes back from the sync folder's copy
/// when that one reads ("restored from your sync folder"). The same rule runs on Linux, Windows and Android.
enum UserFile {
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
        RustCore.call("userFileSave", ["path": url.path, "text": String(decoding: d, as: UTF8.self)]).map { $0["error"] == nil } ?? false
    }

    /// What happened to the user's files since the last call (a damaged file moved aside, a save that failed).
    /// Waits for them on a thread of its own (the core's `syncWait`, which also answers when a sync is due: none then).
    static func notices() async -> [String] {
        await withCheckedContinuation { c in
            DispatchQueue.global(qos: .utility).async { c.resume(returning: RustCore.call("syncWait", [:])?["notices"] as? [String] ?? []) }
        }
    }
}

/// Shows `UserFile.notices` as they come, in a banner over the top of the window that
/// stays until closed. A banner rather than an alert: nothing is presented (no presentation modifier on the root
/// view, whose menus and sheets stay as they were) until there is something to say.
struct UserFileNotices: ViewModifier {
    @StateVar private var shown: [String] = []

    func body(content: Content) -> some View {
        content
            .task {
                while !Task.isCancelled {
                    shown += await UserFile.notices()
                }
            }
            .overlay(alignment: .top) {
                if !shown.isEmpty {
                    HStack(alignment: .top, spacing: 10) {
                        Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                        VStack(alignment: .leading, spacing: 6) {
                            Text(W("yourFiles")).font(.headline)
                            Text(shown.joined(separator: "\n\n")).font(.callout).fixedSize(horizontal: false, vertical: true)
                        }
                        Spacer(minLength: 0)
                        Button { shown = [] } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary) }
                            .buttonStyle(.plain)
                            .accessibilityLabel(W("close"))
                    }
                    .padding(12)
                    .frame(maxWidth: 520)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
                    .shadow(radius: 6)
                    .padding(.horizontal, 12)
                    .padding(.top, 8)
                }
            }
    }
}
