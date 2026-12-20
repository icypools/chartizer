import SwiftUI

// Sync of the config files through a shared folder: iCloud Drive (Mac: ~/Library/Mobile Documents/com~apple~CloudDocs/
// Chartizer; iPhone: the same folder, picked once in the Files picker). No CloudKit, so no paid developer account.
//
// The app keeps working on its local files (offline too). Every few seconds the engine compares each local file, its
// copy in the folder and the version both had at the last sync (the "base", kept locally), and merges three-way:
// item by item (a watchlist, a layout, a strategy, a setting), symbols added or removed on either side both count,
// and when both sides changed the same item the newer file wins. Nothing is lost for a deletion on one side and an
// edit on the other: the edit is kept. Before the folder's copy is overwritten it is kept as <name>.bak.

@MainActor final class CloudSync {
    static let shared = CloudSync()

    /// Files that sync, with the keys that stay per device (what this screen shows, panel widths, the sync switch):
    /// sync.rs `FILES`.
    static let files: [(name: String, localOnly: Set<String>)] = ((RustCore.call("syncFiles", [:])?["files"] as? [[Any]]) ?? []).compactMap { f in
        guard f.count == 2, let n = f[0] as? String, let lo = f[1] as? [String] else { return nil }
        return (n, Set(lo))
    }

    enum State: String { case off, idle, syncing, error, needsFolder }
    private(set) var state: State = .off
    private(set) var lastSync: Date?
    private(set) var lastError: String?
    private(set) var lastChanges: [String] = []
    weak var store: Store?
    private var timer: Task<Void, Never>?
    private var scopedURL: URL?

    var enabled: Bool { LocalPrefs.shared.bool("sync.enabled") }

    /// The synced folder: CHARTIZER_SYNC_DIR (tests), the picked folder on iPhone, iCloud Drive/Chartizer on the Mac.
    /// Test copies (another bundle id) use "Chartizer (test copy)" so they never touch the real files; with
    /// CHARTIZER_DATA_DIR, <dir>/SyncFolder.
    var folder: URL? {
        #if os(macOS)
        return Self.fixedFolder
        #else
        return Self.fixedFolder ?? scopedURL ?? resolveBookmark()
        #endif
    }

    /// The folder when it isn't a picked one: CHARTIZER_SYNC_DIR, a test copy's, the Mac's iCloud Drive/Chartizer.
    nonisolated private static var fixedFolder: URL? {
        if let p = ProcessInfo.processInfo.environment["CHARTIZER_SYNC_DIR"] { return URL(fileURLWithPath: p, isDirectory: true) }
        // A test copy with its own data folder never writes into iCloud Drive.
        if let d = Platform.dataDir { return d.appendingPathComponent("SyncFolder", isDirectory: true) }
        #if os(macOS)
        let name = Bundle.main.bundleIdentifier == "local.chartizer" ? "Chartizer" : "Chartizer (test copy)"
        return FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Mobile Documents/com~apple~CloudDocs", isDirectory: true)
            .appendingPathComponent(name, isDirectory: true)
        #else
        return nil
        #endif
    }

    /// The sync folder's copy of `name` when sync is on (UserFile restores a damaged local file from it; the core
    /// checks it). Not for prefs.json, which holds the sync switch itself.
    nonisolated static func folderCopy(_ name: String) -> String? {
        guard LocalPrefs.shared.bool("sync.enabled") else { return nil }
        #if os(macOS)
        guard let dir = fixedFolder else { return nil }
        #else
        guard let dir = fixedFolder ?? bookmarkedFolder() else { return nil }
        #endif
        return coordinatedRead(dir.appendingPathComponent(name)).map { String(decoding: $0, as: UTF8.self) }
    }

    #if os(iOS)
    nonisolated private static func bookmarkedFolder() -> URL? {
        guard let s = LocalPrefs.shared.optionalString("sync.bookmark"), let d = Data(base64Encoded: s) else { return nil }
        var stale = false
        guard let u = try? URL(resolvingBookmarkData: d, options: [], relativeTo: nil, bookmarkDataIsStale: &stale) else { return nil }
        _ = u.startAccessingSecurityScopedResource()
        return u
    }
    #endif

    private var localDir: URL { LocalWatchlists.url.deletingLastPathComponent() }
    private var baseDir: URL { localDir.appendingPathComponent(".sync-base", isDirectory: true) }

    // MARK: Switching on and off

    func start(store: Store) {
        self.store = store
        if enabled { begin() } else { state = .off }
    }

    func setEnabled(_ on: Bool) {
        LocalPrefs.shared.set(on, forKey: "sync.enabled")
        if on { begin() } else { stop() }
    }

    private func begin() {
        guard folder != nil else { state = .needsFolder; return }
        timer?.cancel()
        syncNow()
        // Every 5 s while the app is in front; in the background every 2 minutes, and at once when it comes back.
        timer = Task { @MainActor in
            while !Task.isCancelled {
                await Platform.pause(active: 5, inactive: 120)
                guard !Task.isCancelled else { return }
                _ = CloudSync.shared.syncNow()
            }
        }
    }

    private func stop() {
        timer?.cancel(); timer = nil
        state = .off
    }

    #if os(iOS)
    /// The folder picked in the Files picker (iCloud Drive/Chartizer), remembered as a security-scoped bookmark.
    func setFolder(_ url: URL) {
        _ = url.startAccessingSecurityScopedResource()
        scopedURL = url
        if let b = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) {
            LocalPrefs.shared.set(b.base64EncodedString(), forKey: "sync.bookmark")
        }
        if enabled { begin() }
    }

    private func resolveBookmark() -> URL? {
        guard let s = LocalPrefs.shared.optionalString("sync.bookmark"), let d = Data(base64Encoded: s) else { return nil }
        var stale = false
        guard let u = try? URL(resolvingBookmarkData: d, options: [], relativeTo: nil, bookmarkDataIsStale: &stale) else { return nil }
        _ = u.startAccessingSecurityScopedResource()
        scopedURL = u
        return u
    }
    #endif

    // MARK: Syncing

    /// One pass over every file. Returns the files that changed here (reloaded) or there (written).
    @discardableResult func syncNow() -> [String] {
        guard enabled, let dir = folder else { state = enabled ? .needsFolder : .off; return [] }
        state = .syncing
        var changed: [String] = [], reload: Set<String> = []
        do {
            (changed, reload) = try Self.pass(local: localDir, folder: dir, base: baseDir)
            state = .idle; lastError = nil; lastSync = Date()
        } catch {
            state = .error; lastError = error.localizedDescription
        }
        if !changed.isEmpty { lastChanges = changed }
        if !reload.isEmpty { store?.reloadSynced(reload) }
        return changed
    }

    /// One pass over every file between this device's folder `local`, the shared `folder` and the last synced versions
    /// in `base`. Returns what changed and the local files to reload. What to write is sync.rs `plan` (the three-way
    /// comparison and merge); the reads and writes stay here (iCloud Drive's file coordination).
    ///
    /// Files are compared without this device's own keys (`localOnly`): two devices that differ only there (each has
    /// another watchlist selected, say) are in sync. Comparing whole files made them rewrite the folder in turn on
    /// every pass, each putting back its own keys.
    static func pass(local localDir: URL, folder dir: URL, base baseDir: URL) throws -> (changed: [String], reload: Set<String>) {
        var changed: [String] = [], reload: Set<String> = []
        try coordinatedCreate(dir)
        try FileManager.default.createDirectory(at: baseDir, withIntermediateDirectories: true)
        for (name, _) in files {
            let lURL = localDir.appendingPathComponent(name), rURL = dir.appendingPathComponent(name)
            let bURL = baseDir.appendingPathComponent(name)
            let text = { (d: Data?) -> Any in d.map { String(decoding: $0, as: UTF8.self) } ?? NSNull() }
            let L = try? Data(contentsOf: lURL), R = coordinatedRead(rURL), B = try? Data(contentsOf: bURL)
            let req: [String: Any] = ["name": name, "local": text(L), "remote": text(R), "base": text(B),
                                      "localNewer": L != nil && R != nil && modified(lURL) >= modified(rURL)]
            guard let p = RustCore.call("syncPlan", req) else {
                throw NSError(domain: "Chartizer", code: 2, userInfo: [NSLocalizedDescriptionKey: "\(name) can't be merged"])
            }
            let data = { (k: String) in (p[k] as? String).map { Data($0.utf8) } }
            let toLocal = data("local"), toRemote = data("remote"), toBase = data("base")
            switch p["change"] as? String {
            case "← folder":
                if let d = toLocal { try d.write(to: lURL, options: .atomic) }
                if let d = toBase { try d.write(to: bURL, options: .atomic) }
                if let d = toRemote { try coordinatedWrite(d, to: rURL) }
                changed.append("\(name) ← iCloud")
            case "→ folder":
                if let d = toRemote { try coordinatedWrite(d, to: rURL) }
                if let d = toBase { try d.write(to: bURL, options: .atomic) }
                changed.append("\(name) → iCloud")
            default:
                if let d = toLocal { try d.write(to: lURL, options: .atomic) }
                if let d = toRemote { try coordinatedWrite(d, to: rURL) }
                if let d = toBase { try d.write(to: bURL, options: .atomic) }
                if p["change"] as? String == "merged" { changed.append("\(name) merged") }
            }
            if toLocal != nil { reload.insert(name) }
        }
        return (changed, reload)
    }

    private static func modified(_ u: URL) -> Date {
        (try? u.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
    }

    // MARK: File coordination (iCloud Drive may be writing the same file)

    nonisolated private static func coordinatedRead(_ u: URL) -> Data? {
        #if os(macOS) || os(iOS)
        try? FileManager.default.startDownloadingUbiquitousItem(at: u)
        #endif
        var out: Data?, err: NSError?
        NSFileCoordinator().coordinate(readingItemAt: u, options: [], error: &err) { out = try? Data(contentsOf: $0) }
        return out
    }

    private static func coordinatedWrite(_ d: Data, to u: URL) throws {
        var err: NSError?, thrown: Error?
        NSFileCoordinator().coordinate(writingItemAt: u, options: .forReplacing, error: &err) { url in
            do {
                let fm = FileManager.default
                if fm.fileExists(atPath: url.path) {
                    let bak = url.appendingPathExtension("bak")
                    try? fm.removeItem(at: bak); try? fm.copyItem(at: url, to: bak)
                }
                try d.write(to: url, options: .atomic)
            } catch { thrown = error }
        }
        if let e = err ?? thrown { throw e }
    }

    private static func coordinatedCreate(_ dir: URL) throws {
        var err: NSError?, thrown: Error?
        NSFileCoordinator().coordinate(writingItemAt: dir, options: [], error: &err) {
            do { try FileManager.default.createDirectory(at: $0, withIntermediateDirectories: true) } catch { thrown = error }
        }
        if let e = err ?? thrown { throw e }
    }

    // MARK: Three-way JSON merge (sync.rs)

    static func mergeJSON(base: Data?, local: Data, remote: Data, localNewer: Bool, localOnly: Set<String> = []) throws -> Data {
        let req: [String: Any] = ["base": base.map { String(decoding: $0, as: UTF8.self) } ?? NSNull(), "local": String(decoding: local, as: UTF8.self),
                                  "remote": String(decoding: remote, as: UTF8.self), "localNewer": localNewer, "localOnly": localOnly.sorted()]
        guard let t = RustCore.call("syncMerge", req)?["text"] as? String else {
            throw NSError(domain: "Chartizer", code: 3, userInfo: [NSLocalizedDescriptionKey: "Not JSON"])
        }
        return Data(t.utf8)
    }

    // MARK: Export / import (without iCloud)

    /// Every synced file in one JSON document (sync.rs `export_bundle`).
    func exportBundle() throws -> Data { try Self.exportBundle(localDir: localDir) }

    static func exportBundle(localDir: URL) throws -> Data {
        let files: [[String]] = Self.files.compactMap { f in
            (try? Data(contentsOf: localDir.appendingPathComponent(f.name))).map { [f.name, String(decoding: $0, as: UTF8.self)] }
        }
        guard let t = RustCore.call("syncExport", ["files": files])?["text"] as? String else { throw CocoaError(.fileWriteUnknown) }
        return Data(t.utf8)
    }

    /// Merges an exported document into this device's files (nothing here is dropped). Returns the files changed.
    @discardableResult func importBundle(_ data: Data) throws -> [String] {
        let changed = try Self.importBundle(data, localDir: localDir)
        if !changed.isEmpty { store?.reloadSynced(Set(changed)) }
        return changed
    }

    static func importBundle(_ data: Data, localDir: URL) throws -> [String] {
        guard let files = RustCore.call("syncImport", ["text": String(decoding: data, as: UTF8.self)])?["files"] as? [[String]] else {
            throw NSError(domain: "Chartizer", code: 1, userInfo: [NSLocalizedDescriptionKey: "Not a Chartizer settings file"])
        }
        var changed: [String] = []
        let files0 = Self.files
        for f in files where f.count == 2 {
            let name = f[0]
            guard files0.contains(where: { $0.name == name }) else { continue }
            let u = localDir.appendingPathComponent(name)
            // The core merges and says whether anything changes (the same JSON however it's written: sync::import_file).
            var req: [String: Any] = ["name": name, "remote": f[1]]
            if let ld = try? Data(contentsOf: u) { req["local"] = String(decoding: ld, as: UTF8.self) }
            guard let r = RustCore.call("syncImportFile", req) else {
                throw NSError(domain: "Chartizer", code: 3, userInfo: [NSLocalizedDescriptionKey: "\(name) isn't JSON"])
            }
            guard let merged = r["text"] as? String else { continue }
            try FileManager.default.createDirectory(at: localDir, withIntermediateDirectories: true)
            try Data(merged.utf8).write(to: u, options: .atomic)
            changed.append(name)
        }
        return changed
    }

    var status: [String: Any] {
        ["enabled": enabled, "state": state.rawValue, "folder": folder?.path ?? NSNull(),
         "last_sync": lastSync.map { ISO8601DateFormatter().string(from: $0) } ?? NSNull(),
         "last_changes": lastChanges, "error": lastError ?? NSNull(), "files": Self.files.map(\.name)]
    }
}

extension Store {
    /// Reads synced files back in after a merge brought in changes from another device.
    func reloadSynced(_ names: Set<String>) {
        if names.contains("watchlists.json"), let w = LocalWatchlists.load() {
            if watchlists != w.lists { watchlists = w.lists }
            if let id = selectedListID, !w.lists.contains(where: { $0.id == id }) { selectedListID = w.lists.first?.id }
            syncPortfoliosList()
        }
        if names.contains("layouts.json") { loadLayouts() }
        if names.contains("strategies.json") { options.saved = StrategiesFile.load() }
        if names.contains("portfolios.json") { let p = PortfoliosFile.load(); if p != portfolios { portfolios = p } }
        if names.contains("themes.json") { CustomThemes.shared.reload(); dropMissingCustomThemes() }
        if names.contains("prefs.json") {
            LocalPrefs.shared.reload()
            favoriteIntervals = Interval.ordered(LocalPrefs.shared.strings("tf.favorites").compactMap(Interval.init(rawValue:)))
            let own: [Interval] = Interval.ordered(LocalPrefs.shared.strings("tf.custom").compactMap(Interval.init(rawValue:)).filter(\.isCustom))
            if own != customIntervals { customIntervals = own }
            let folded: Set<String> = Set(LocalPrefs.shared.strings("tf.collapsed"))
            if folded != collapsedTimeframeGroups { collapsedTimeframeGroups = folded }
            hiddenSeries = Set(LocalPrefs.shared.strings("chart.hidden"))
            let lo = LocalPrefs.shared.strings("chart.layers")
            if lo != layerOrder { layerOrder = lo }
            let tz = LocalPrefs.shared.string("chart.timeZone")
            if tz != chartTimeZone { chartTimeZone = tz }
            let sl = LocalPrefs.shared.bool("chart.showLocalTime")
            if sl != showLocalTime { showLocalTime = sl }
            let ep = LocalPrefs.shared.bool("chart.extPriceLine")
            if ep != extPriceLine { extPriceLine = ep }
            let ev = LocalPrefs.shared.bool("chart.events")
            if ev != showEvents { showEvents = ev }
            let rm = LocalPrefs.shared.int("chart.rightMargin")
            if rm != rightMargin { rightMargin = rm }
            collapsedSections = Set(LocalPrefs.shared.strings("watchlist.collapsed"))
            let fc = LocalPrefs.shared.strings("watchlist.flagColors")
            if fc != flagColors { flagColors = fc }
            let fl = LocalPrefs.shared.stringMap("watchlist.flags")
            if fl != flags { flags = fl }
            let sc = LocalPrefs.shared.strings("screener.screens")
            if sc != screens { screens = sc }
        }
        if names.contains("settings.json") { reloadSharedUIState() }
    }
}
