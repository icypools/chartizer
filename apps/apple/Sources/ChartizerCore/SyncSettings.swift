import SwiftUI
import UniformTypeIdentifiers

/// "Sync via iCloud Drive" in Settings (Mac and iPhone), with export / import as the fallback.
struct SyncSettingsSection: View {
    @StateVar private var on = CloudSync.shared.enabled
    @StateVar private var status = ""
    @StateVar private var pickFolder = false
    @StateVar private var exporting = false
    @StateVar private var importing = false
    @StateVar private var exportDoc: SettingsDocument?

    var body: some View {
        Toggle("Sync via iCloud Drive", isOn: $on)
            .onChange(of: on) { _, v in
                CloudSync.shared.setEnabled(v)
                #if os(iOS)
                if v, CloudSync.shared.folder == nil { pickFolder = true }
                #endif
                refresh()
            }
            .help("Keeps watchlists, layouts, option strategies and settings the same on your Mac and iPhone through iCloud Drive/Chartizer. What each screen shows (symbol, timeframe, window sizes) stays per device.")
        #if os(iOS)
        if on {
            Button(CloudSync.shared.folder == nil ? "Choose the iCloud Drive/Chartizer folder…" : "Change folder…") { pickFolder = true }
        }
        #endif
        if on { Text(status).font(.caption).foregroundStyle(.secondary) }
        HStack {
            Button("Export Settings…") {
                if let d = try? CloudSync.shared.exportBundle() { exportDoc = SettingsDocument(data: d); exporting = true }
            }
            Button("Import…") { importing = true }
        }
        .fileExporter(isPresented: $exporting, document: exportDoc, contentType: .json, defaultFilename: "Chartizer settings") { _ in }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json]) { r in
            guard case .success(let u) = r else { return }
            let ok = u.startAccessingSecurityScopedResource(); defer { if ok { u.stopAccessingSecurityScopedResource() } }
            if let d = try? Data(contentsOf: u) {
                do { let c = try CloudSync.shared.importBundle(d); status = c.isEmpty ? "Nothing new to import" : "Imported: " + c.joined(separator: ", ") }
                catch { status = error.localizedDescription }
            }
        }
        #if os(iOS)
        .fileImporter(isPresented: $pickFolder, allowedContentTypes: [.folder]) { r in
            if case .success(let u) = r { CloudSync.shared.setFolder(u); refresh() }
        }
        #endif
        .onAppear(perform: refresh)
        .task { while !Task.isCancelled { try? await Task.sleep(for: .seconds(3)); refresh() } }
    }

    private func refresh() {
        let s = CloudSync.shared
        switch s.state {
        case .off: status = ""
        case .needsFolder: status = "Choose the iCloud Drive folder to sync with."
        case .error: status = "Sync error: \(s.lastError ?? "unknown")"
        case .syncing, .idle:
            status = s.lastSync.map { "Synced \($0.formatted(date: .omitted, time: .shortened))" + (s.lastChanges.isEmpty ? "" : " · last: " + s.lastChanges.joined(separator: ", ")) } ?? "Syncing…"
        }
    }
}

struct SettingsDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.json] }
    var data: Data
    init(data: Data) { self.data = data }
    init(configuration: ReadConfiguration) throws { data = configuration.file.regularFileContents ?? Data() }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: data) }
}
