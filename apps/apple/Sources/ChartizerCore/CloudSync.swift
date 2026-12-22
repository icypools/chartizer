import SwiftUI

// Sync of the config files through a place the devices share. The core does the sync (chartizer_core::sync: what
// changed where, the three-way merge, the one-file copy, which cloud folders this Mac has); this file keeps what only
// Apple's side can: where the place is (a Mac's folder, iCloud Drive/Chartizer unless another is chosen; on the iPhone a
// folder or the one file picked in the Files picker, remembered as a bookmark) and NSFileCoordinator's reads and
// writes. No CloudKit, so no paid developer account. The app keeps working on its local files, offline too; before a
// shared copy is overwritten it is kept as <name>.bak.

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

    /// The shared folder, or on the iPhone the one shared file (`fileOnly`); nil until one is picked there.
    var folder: URL? { scopedURL ?? { scopedURL = Self.place(); return scopedURL }() }

    /// Only the one file is shared (its folder can't be read).
    var fileOnly: Bool { folder.map(Self.isFile) ?? false }
    nonisolated private static func isFile(_ u: URL) -> Bool { !((try? u.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? u.hasDirectoryPath) }

    /// CHARTIZER_SYNC_DIR sets the place, so it can't be chosen.
    static let isSet = ProcessInfo.processInfo.environment["CHARTIZER_SYNC_DIR"] != nil

    /// CHARTIZER_SYNC_DIR (tests), what the person picked, a test copy's own folder, the Mac's iCloud Drive/Chartizer.
    /// Test copies (another bundle id) use "Chartizer (test copy)" so they never touch the real files.
    nonisolated private static func place() -> URL? {
        if let p = ProcessInfo.processInfo.environment["CHARTIZER_SYNC_DIR"] { return URL(fileURLWithPath: p, isDirectory: true) }
        #if os(macOS)
        if let p = LocalPrefs.shared.optionalString("sync.folder"), !p.isEmpty { return URL(fileURLWithPath: p, isDirectory: true) }
        if let d = Platform.dataDir { return d.appendingPathComponent("SyncFolder", isDirectory: true) }
        let name = Bundle.main.bundleIdentifier == "local.chartizer" ? "Chartizer" : "Chartizer (test copy)"
        return FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Mobile Documents/com~apple~CloudDocs", isDirectory: true)
            .appendingPathComponent(name, isDirectory: true)
        #else
        if let d = Platform.dataDir { return d.appendingPathComponent("SyncFolder", isDirectory: true) }
        guard let s = LocalPrefs.shared.optionalString("sync.bookmark"), let d = Data(base64Encoded: s) else { return nil }
        var stale = false
        guard let u = try? URL(resolvingBookmarkData: d, options: [], relativeTo: nil, bookmarkDataIsStale: &stale) else { return nil }
        _ = u.startAccessingSecurityScopedResource()
        return u
        #endif
    }

    /// The shared copy of `name` when sync is on (UserFile restores a damaged local file from it; the core checks it).
    /// Not for prefs.json, which holds the sync switch itself.
    nonisolated static func folderCopy(_ name: String) -> String? {
        guard LocalPrefs.shared.bool("sync.enabled"), let u = place() else { return nil }
        let text = { (at: URL) in coordinatedRead(at).map { String(decoding: $0, as: UTF8.self) } }
        guard isFile(u) else { return text(u.appendingPathComponent(name)) }
        return text(u).flatMap { RustCore.call("syncFromFile", ["text": $0, "name": name])?["text"] as? String }
    }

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

    /// The folder (or the iPhone's one file) to sync with from now on. The core forgets what was synced with the place
    /// before, so the first pass merges both sides.
    func setPlace(_ url: URL) {
        #if os(macOS)
        // iCloud Drive/Chartizer is the shipped choice (a test copy's own folder in its place).
        let isDefault = url.path.hasSuffix("com~apple~CloudDocs/Chartizer")
        LocalPrefs.shared.set(isDefault ? "" : url.path, forKey: "sync.folder")
        #else
        _ = url.startAccessingSecurityScopedResource()
        if let b = try? url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil) {
            LocalPrefs.shared.set(b.base64EncodedString(), forKey: "sync.bookmark")
        }
        #endif
        scopedURL = nil
        seen = nil
        if enabled { begin() }
    }

    #if os(macOS)
    /// The cloud folders this Mac has (sync.rs `cloud_places`); `pick`: the person says where in it.
    static func places() -> [(title: String, url: URL, pick: Bool)] {
        let r = RustCore.call("syncPlaces", ["platform": "mac", "home": FileManager.default.homeDirectoryForCurrentUser.path])
        return (r?["places"] as? [[String: Any]] ?? []).compactMap { p in
            guard let t = p["title"] as? String, let u = p["path"] as? String else { return nil }
            return (t, URL(fileURLWithPath: u, isDirectory: true), p["pick"] as? Bool ?? false)
        }
    }
    #endif

    // MARK: Syncing

    /// The files' times after the last pass that left nothing to do: while they are the same there is nothing to read.
    private var seen: [Date]?

    /// One pass over every file. Returns what changed.
    @discardableResult func syncNow() -> [String] {
        guard enabled, let at = folder else { state = enabled ? .needsFolder : .off; return [] }
        let times = Self.times(local: localDir, place: at)
        if state == .idle, lastError == nil, times == seen { lastSync = Date(); return [] }
        state = .syncing
        var changed: [String] = [], reload: Set<String> = []
        do {
            (changed, reload) = try Self.pass(local: localDir, folder: at, base: baseDir)
            state = .idle; lastError = nil; lastSync = Date()
            seen = changed.isEmpty ? times : nil
        } catch {
            state = .error; lastError = error.localizedDescription
        }
        if !changed.isEmpty { lastChanges = changed }
        if !reload.isEmpty { store?.reloadSynced(reload) }
        return changed
    }

    private static func times(local: URL, place: URL) -> [Date] {
        let shared = isFile(place) ? [place] : (files.map(\.name) + [bundle]).map(place.appendingPathComponent)
        for u in shared { try? FileManager.default.startDownloadingUbiquitousItem(at: u) }
        return (files.map { local.appendingPathComponent($0.name) } + shared).map(modified)
    }

    /// The one file with the whole sync in it (sync.rs `BUNDLE`).
    static let bundle = CoreSettings.sync("bundle")

    /// One pass between this device's folder `local` and the shared place: the core compares, merges and writes this
    /// device's side (sync.rs `sync_shared`); the shared side is read and written here (iCloud Drive's file
    /// coordination). `base` holds the last synced versions. Returns what changed and the local files to reload.
    static func pass(local localDir: URL, folder at: URL, base baseDir: URL) throws -> (changed: [String], reload: Set<String>) {
        let one = isFile(at)
        if !one { try coordinatedCreate(at) }
        let url = { (n: String) in one ? at : at.appendingPathComponent(n) }
        var remote: [String: Any] = [:]
        for n in one ? [bundle] : files.map(\.name) + [bundle] {
            guard let d = coordinatedRead(url(n)) else { continue }
            remote[n] = ["text": String(decoding: d, as: UTF8.self), "modified": max(0, modified(url(n)).timeIntervalSince1970 * 1000)] as [String: Any]
        }
        let fail = { (t: String) in NSError(domain: "Chartizer", code: 2, userInfo: [NSLocalizedDescriptionKey: t]) }
        guard let p = RustCore.call("syncPass", ["local": localDir.path, "base": baseDir.path, "place": at.path, "remote": remote, "fileOnly": one]) else {
            throw fail("The files can't be merged")
        }
        for (n, t) in p["writeRemote"] as? [String: String] ?? [:] { try coordinatedWrite(Data(t.utf8), to: url(n), alone: one) }
        if let e = RustCore.call("syncPassDone", ["base": baseDir.path])?["failed"] as? String ?? p["failed"] as? String { throw fail(e) }
        return (p["changes"] as? [String] ?? [], Set(p["reload"] as? [String] ?? []))
    }

    nonisolated private static func modified(_ u: URL) -> Date {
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

    private static func coordinatedWrite(_ d: Data, to u: URL, alone: Bool) throws {
        var err: NSError?, thrown: Error?
        NSFileCoordinator().coordinate(writingItemAt: u, options: .forReplacing, error: &err) { url in
            do {
                // A picked file is all the app may touch there: written in place, no temporary file or .bak beside it.
                if alone { return try d.write(to: url) }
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
        ["enabled": enabled, "state": state.rawValue, "folder": folder?.path ?? NSNull(), "one_file": fileOnly,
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
