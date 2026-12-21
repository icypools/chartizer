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
        Toggle(CoreSettings.sync("on"), isOn: $on)
            .onChange(of: on) { _, v in
                CloudSync.shared.setEnabled(v)
                #if os(iOS)
                if v, CloudSync.shared.folder == nil { pickFolder = true }
                #endif
                refresh()
            }
            .help(CoreSettings.sync("footer"))
        #if os(iOS)
        if on {
            Button(CoreSettings.sync(CloudSync.shared.folder == nil ? "chooseCloud" : "changeFolder")) { pickFolder = true }
        }
        #endif
        if on { Text(status).font(.caption).foregroundStyle(.secondary) }
        HStack {
            Button(CoreSettings.sync("export")) {
                if let d = try? CloudSync.shared.exportBundle() { exportDoc = SettingsDocument(data: d); exporting = true }
            }
            Button(CoreSettings.sync("import")) { importing = true }
        }
        .fileExporter(isPresented: $exporting, document: exportDoc, contentType: .json, defaultFilename: CoreSettings.sync("fileName")) { _ in }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json]) { r in
            guard case .success(let u) = r else { return }
            let ok = u.startAccessingSecurityScopedResource(); defer { if ok { u.stopAccessingSecurityScopedResource() } }
            if let d = try? Data(contentsOf: u) {
                do { let c = try CloudSync.shared.importBundle(d); status = c.isEmpty ? CoreSettings.sync("nothingNew") : CoreSettings.sync("imported") + c.joined(separator: ", ") }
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
        let state = switch s.state { case .off: "off"; case .needsFolder: "needsFolder"; case .error: "error"; case .syncing, .idle: "syncing" }
        let t = RustCore.call("syncStatusText", ["state": state, "synced": s.lastSync != nil, "changes": s.lastChanges, "error": s.lastError ?? "unknown"])?["text"] as? String ?? ""
        status = t.replacingOccurrences(of: "{time}", with: s.lastSync?.formatted(date: .omitted, time: .shortened) ?? "")
    }
}

struct SettingsDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.json] }
    var data: Data
    init(data: Data) { self.data = data }
    init(configuration: ReadConfiguration) throws { data = configuration.file.regularFileContents ?? Data() }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: data) }
}
