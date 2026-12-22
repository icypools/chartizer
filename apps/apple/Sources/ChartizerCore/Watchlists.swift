import Foundation

/// Watchlists live in the user's own config, never in the source tree:
/// ~/Library/Application Support/Chartizer/watchlists.json (same structure as in memory; "###NAME" rows are section
/// headers). The Rust core reads and writes the file (watchlist.rs, FileModels.swift).
enum LocalWatchlists {
    /// In the support folder (Platform.supportDir): a copy with another bundle id or CHARTIZER_DATA_DIR keeps its own.
    static var url: URL { Platform.supportDir.appendingPathComponent("watchlists.json") }

    static func load() -> (lists: [Watchlist], selected: UUID?)? {
        UserFile.read(url).flatMap(decode)
    }

    static func save(_ lists: [Watchlist], selected: UUID?) {
        guard let t = text(lists, selected: selected) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(t.utf8), to: url)
    }

    /// First-run default when there is no saved watchlist (watchlist.rs `defaults`).
    static let defaults: [Watchlist] = RustCore.call("wlDefaults", ["id": UUID().uuidString]).flatMap(RustCore.lists)?.lists
        ?? [Watchlist(name: W("watchlist"), symbols: [])]
}
