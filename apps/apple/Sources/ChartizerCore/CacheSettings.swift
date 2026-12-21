import SwiftUI

/// Settings > Data Sources > Cache: the cache folder's size and "Clear Cache" (chartizer-data cache.rs: financials,
/// chart events, SEC series, logos, market lists in Platform.cacheDir, capped at 200 MB with the least recently used
/// removed first). Settings, layouts and watchlists aren't in it. The same on Linux, Windows and Android.
struct CacheSettings: View {
    @StateVar private var text = ""
    @StateVar private var aside = ""
    @StateVar private var confirm = false

    var body: some View {
        Section {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Cached Data")
                    Text(text).font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                Button("Clear Cache", role: .destructive) {
                    Task { await AppCache.clear(); text = await AppCache.status() }
                }
                .help("Removes downloaded financials, chart events, SEC filings, logos and market lists; they load again when needed")
            }
            // Damaged files kept aside (userfile.rs): shown while any is left; "Clear Cache" doesn't touch them.
            if !aside.isEmpty {
                HStack {
                    Text(aside).font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    Button("Remove…", role: .destructive) { confirm = true }
                        .help("Deletes the damaged copies of your files that Chartizer kept aside")
                }
                .confirmationDialog("Remove the damaged files kept aside?", isPresented: $confirm, titleVisibility: .visible) {
                    Button("Remove", role: .destructive) { aside = DamagedFiles.remove() }
                } message: {
                    Text("They are copies of files that couldn't be read. This can't be undone.")
                }
            }
        } header: {
            Text("Cache")
        } footer: {
            Text("Financials, chart events, SEC filings, logos and market lists are kept to load faster. The cache is capped in size; the least recently used go first.")
        }
        .task { text = await AppCache.status(); aside = DamagedFiles.line() }
    }
}

/// Damaged copies of the user's files kept aside in the support folder (the core's userfile.rs: only the newest per
/// file, gone after 30 days): Settings' line and Remove. Not in AI control (removing them is destructive).
enum DamagedFiles {
    /// "1 damaged file kept aside"; empty for none.
    static func line() -> String {
        RustCore.call("userFilesAside", ["dir": Platform.supportDir.path])?["text"] as? String ?? ""
    }

    /// Deletes them (after the person confirmed); the line afterwards.
    static func remove() -> String {
        RustCore.call("userFilesAsideRemove", ["dir": Platform.supportDir.path])?["text"] as? String ?? ""
    }
}

/// The core's cache folder from Swift: its size, and clearing it with the in-memory copies.
enum AppCache {
    /// "12.3 MB in 245 files (limit 200 MB)".
    static func status() async -> String {
        ((try? await RustData.call("cacheStatus", [:]))?["text"] as? String) ?? ""
    }

    static func clear() async {
        _ = try? await RustData.call("cacheClear", [:])
        await FinancialsProvider.shared.forget()
        await LogoStore.shared.forget()
    }
}
