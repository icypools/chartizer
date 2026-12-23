import Foundation

/// The place the devices share for the settings sync: a Mac's folder (iCloud Drive/Chartizer unless another is chosen),
/// on the iPhone a folder or the one file picked in the Files picker, remembered as a bookmark. When to look, what changed
/// where and the merge are the core's (sync_call.rs, watch.rs), which can't use NSFileCoordinator: iCloud Drive may be
/// writing the same file. No CloudKit, so no paid developer account.
enum SharedPlace {
    /// Where it is until another is picked: a test copy's own folder, the Mac's iCloud Drive (another bundle id has its
    /// own folder there, so it never touches the real files); on the iPhone nowhere.
    static var shipped: String? {
        if let d = Platform.dataDir { return d.appendingPathComponent("SyncFolder").path }
        #if os(macOS)
        return NSHomeDirectory() + "/Library/Mobile Documents/com~apple~CloudDocs/" + (Bundle.main.bundleIdentifier == "local.chartizer" ? "Chartizer" : "Chartizer (test copy)")
        #else
        return nil
        #endif
    }

    private static let bookmark = "bookmark:"

    /// What was picked, as the core remembers it.
    static func name(_ u: URL) -> String? {
        #if os(macOS)
        return u.path
        #else
        _ = u.startAccessingSecurityScopedResource()
        return (try? u.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil)).map { bookmark + $0.base64EncodedString() }
        #endif
    }

    static func url(_ name: String) -> URL? {
        guard name.hasPrefix(bookmark) else { return URL(fileURLWithPath: name) }
        var stale = false
        guard let d = Data(base64Encoded: String(name.dropFirst(bookmark.count))),
              let u = try? URL(resolvingBookmarkData: d, options: [], relativeTo: nil, bookmarkDataIsStale: &stale) else { return nil }
        _ = u.startAccessingSecurityScopedResource()
        return u
    }

    /// Only the one file is shared (its folder can't be read).
    private static func isFile(_ u: URL) -> Bool { !((try? u.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? true) }

    /// Files here that didn't read, from the shared place's copies ("place", "names").
    static func restore(_ ask: [String: Any]) {
        for name in ask.texts("names") {
            var text: String?
            if let u = url(ask.text("place")) {
                text = isFile(u) ? read(u).flatMap { RustCore.answer("syncFromFile", ["text": $0, "name": name])["text"] as? String } : read(u.appendingPathComponent(name))
            }
            RustCore.answer("restore", ["name": name, "text": text ?? NSNull()])
        }
    }

    /// What the core wants to know of the place: when its files changed ("times"), else what is in them, for a pass whose
    /// changes are then written here.
    static func look(_ ask: [String: Any]) {
        guard let at = url(ask.text("read")) else {
            if !ask.on("times") { RustCore.answer("syncCommit", ["error": W("cantRead", W("syncFolder"))]) }
            return
        }
        let one = isFile(at), names = ask.texts("names")
        let files = one ? names.suffix(1).map { ($0, at) } : names.map { ($0, at.appendingPathComponent($0)) }
        // iCloud Drive brings another device's files when it is asked for them.
        for (_, u) in files { try? FileManager.default.startDownloadingUbiquitousItem(at: u) }
        if ask.on("times") {
            let times = files.compactMap { n, u in modified(u).map { (n, $0) } }
            RustCore.answer("syncTimes", ["times": Dictionary(uniqueKeysWithValues: times)])
            return
        }
        var failed: String?
        do {
            if !one { try coordinated(at) { try FileManager.default.createDirectory(at: $0, withIntermediateDirectories: true) } }
            var remote: [String: Any] = [:]
            for (n, u) in files {
                if let t = read(u) { remote[n] = ["text": t, "modified": modified(u) ?? 0] as [String: Any] }
                // There, but not to be read now (not downloaded and offline): left alone, not taken for missing.
                else if exists(u) { remote[n] = ["unread": true] }
            }
            let r = RustCore.answer("syncNow", ["remote": remote, "fileOnly": one])
            for (n, t) in r["writeRemote"] as? [String: String] ?? [:] { try write(t, to: one ? at : at.appendingPathComponent(n), alone: one) }
        } catch { failed = error.localizedDescription }
        RustCore.answer("syncCommit", ["error": failed ?? NSNull()])
    }

    private static func exists(_ u: URL) -> Bool {
        let placeholder = u.deletingLastPathComponent().appendingPathComponent(".\(u.lastPathComponent).icloud")
        return [u, placeholder].contains { FileManager.default.fileExists(atPath: $0.path) }
    }

    /// When it changed, in milliseconds.
    private static func modified(_ u: URL) -> Double? {
        (try? u.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate).map { max(0, $0.timeIntervalSince1970 * 1000) }
    }

    private static func read(_ u: URL) -> String? {
        var out: Data?, err: NSError?
        NSFileCoordinator().coordinate(readingItemAt: u, options: [], error: &err) { out = try? Data(contentsOf: $0) }
        return out.map { String(decoding: $0, as: UTF8.self) }
    }

    private static func coordinated(_ u: URL, _ options: NSFileCoordinator.WritingOptions = [], _ run: (URL) throws -> Void) throws {
        var err: NSError?, thrown: Error?
        NSFileCoordinator().coordinate(writingItemAt: u, options: options, error: &err) { do { try run($0) } catch { thrown = error } }
        if let e = err ?? thrown { throw e }
    }

    /// The copy written over is kept as <name>.bak; a picked file is all the app may touch there (`alone`): written in place.
    private static func write(_ text: String, to u: URL, alone: Bool) throws {
        let d = Data(text.utf8), fm = FileManager.default
        try coordinated(u, .forReplacing) { at in
            if alone { return try d.write(to: at) }
            if fm.fileExists(atPath: at.path) {
                let bak = at.appendingPathExtension("bak")
                try? fm.removeItem(at: bak); try? fm.copyItem(at: at, to: bak)
            }
            try d.write(to: at, options: .atomic)
        }
    }
}
