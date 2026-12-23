import SwiftUI

/// Settings > Data Sources > Cache: the cache folder's size and "Clear Cache" (chartizer-data cache.rs: financials,
/// chart events, SEC series, logos, market lists in Platform.cacheDir, capped at 200 MB with the least recently used
/// removed first). Settings, layouts and watchlists aren't in it. The same on Linux, Windows and Android.
struct CacheSettings: View {
    @StateVar private var text = ""
    @StateVar private var aside: [String: Any] = [:]
    @StateVar private var question: Question?

    var body: some View {
        Section {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(CoreSettings.data("cached"))
                    Text(text).font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                Button(CoreSettings.data("clearCache"), role: .destructive) {
                    Task { await RustCore.later("cacheClear"); await look() }
                }
                .help(CoreSettings.data("clearCacheTip"))
            }
            // Damaged files kept aside (userfile.rs): shown while any is left; "Clear Cache" doesn't touch them.
            if !aside.text("text").isEmpty {
                HStack {
                    Text(aside.text("text")).font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    Button(CoreSettings.data("asideRemove"), role: .destructive) { question = Question(aside["ask"]) { aside = RustCore.answer("userFilesAsideRemove") } }
                        .help(CoreSettings.data("asideTip"))
                }
                .question($question)
            }
        } header: {
            Text(CoreSettings.data("cache"))
        } footer: {
            Text(CoreSettings.data("cacheFooter"))
        }
        .task { aside = RustCore.answer("userFilesAside"); await look() }
    }

    private func look() async { text = await RustCore.later("cacheStatus").text("text") }
}
