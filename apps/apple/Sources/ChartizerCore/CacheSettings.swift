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
                    Text(CoreSettings.data("cached"))
                    Text(text).font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                Button(CoreSettings.data("clearCache"), role: .destructive) {
                    Task { await AppCache.clear(); text = await AppCache.status() }
                }
                .help(CoreSettings.data("clearCacheTip"))
            }
            // Damaged files kept aside (userfile.rs): shown while any is left; "Clear Cache" doesn't touch them.
            if !aside.isEmpty {
                HStack {
                    Text(aside).font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    Button(CoreSettings.data("asideRemove"), role: .destructive) { confirm = true }
                        .help(CoreSettings.data("asideTip"))
                }
                .confirmationDialog(CoreSettings.data("asideAsk"), isPresented: $confirm, titleVisibility: .visible) {
                    Button(CoreSettings.data("remove"), role: .destructive) { aside = DamagedFiles.remove() }
                } message: {
                    Text(CoreSettings.data("asideDetail"))
                }
            }
        } header: {
            Text(CoreSettings.data("cache"))
        } footer: {
            Text(CoreSettings.data("cacheFooter"))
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
