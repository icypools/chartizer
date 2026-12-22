import SwiftUI
import UniformTypeIdentifiers

/// Settings, Sync (Mac and iPhone): the switch, what to sync with, the status, and export / import to a file.
struct SyncSettingsSection: View {
    @StateVar private var on = CloudSync.shared.enabled
    @StateVar private var status = ""
    @StateVar private var place = ""
    @StateVar private var exporting = false
    @StateVar private var importing = false
    /// What the file window is open for: SwiftUI shows only one importer and one exporter a page.
    enum Ask { case settings, folder, syncFile }
    @StateVar private var ask = Ask.settings
    @StateVar private var exportDoc: SettingsDocument?
    /// What came of the last export or import.
    @StateVar private var result: (text: String, failed: Bool)?

    var body: some View {
        Toggle(CoreSettings.sync("on"), isOn: $on)
            .onChange(of: on) { _, v in
                CloudSync.shared.setEnabled(v)
                refresh()
            }
            .help(CoreSettings.sync("footer"))
        if on { placeRow }
        if on {
            HStack {
                Text(status).font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button(CoreSettings.sync("now")) { Task { await CloudSync.shared.syncNow(); refresh() } }.disabled(CloudSync.shared.folder == nil)
            }
        }
        HStack {
            Button(CoreSettings.sync("export")) {
                do { exportDoc = SettingsDocument(data: try CloudSync.shared.exportBundle()); ask = .settings; exporting = true }
                catch { result = (CoreSettings.sync("exportFailed"), true) }
            }
            Button(CoreSettings.sync("import")) { ask = .settings; importing = true }
        }
        .fileExporter(isPresented: $exporting, document: exportDoc, contentType: .json, defaultFilename: ask == .syncFile ? CloudSync.bundle : CoreSettings.sync("fileName")) { r in
            switch r {
            case .success(let u):
                if ask == .syncFile { CloudSync.shared.setPlace(u); refresh() } else { result = (CoreSettings.sync("exported"), false) }
            case .failure: result = (CoreSettings.sync("exportFailed"), true)
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [ask == .folder ? .folder : .json]) { r in
            guard case .success(let u) = r else { return }
            guard ask == .settings else { CloudSync.shared.setPlace(u); refresh(); return }
            let ok = u.startAccessingSecurityScopedResource(); defer { if ok { u.stopAccessingSecurityScopedResource() } }
            guard let d = try? Data(contentsOf: u) else { result = (CoreSettings.sync("importFailed"), true); return }
            do { result = (try CloudSync.shared.importBundle(d).text, false) }
            catch { result = (error.localizedDescription, true) }
        }
        if let result { Text(result.text).font(.caption).foregroundStyle(result.failed ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary)) }
        Text(CoreSettings.sync("fileFooter")).font(.caption).foregroundStyle(.secondary)
        .onAppear(perform: refresh)
        .task { while !Task.isCancelled { try? await Task.sleep(for: .seconds(3)); refresh() } }
    }

    /// "Folder: …" with the menu that chooses it: on the Mac the cloud services' folders and any other, on the iPhone a
    /// folder, the one file, or a new one.
    private var placeRow: some View {
        LabeledContent(CoreSettings.sync("folder")) {
            HStack {
                Text(place).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle).help(CloudSync.shared.folder?.path ?? "")
                Menu(CoreSettings.sync("choose")) {
                    #if os(macOS)
                    ForEach(CloudSync.places(), id: \.url) { p in
                        Button(p.title) { if p.pick { choose(at: p.url) } else { CloudSync.shared.setPlace(p.url); refresh() } }
                    }
                    Divider()
                    Button(CoreSettings.sync("otherFolder")) { choose(at: nil) }
                    #else
                    Button(CoreSettings.sync("chooseFolder")) { ask = .folder; importing = true }
                    Button(CoreSettings.sync("chooseFile")) { ask = .syncFile; importing = true }
                    Button(CoreSettings.sync("newFile")) { exportDoc = (try? CloudSync.shared.exportBundle()).map(SettingsDocument.init(data:)); ask = .syncFile; exporting = true }
                    #endif
                }
                .fixedSize().disabled(CloudSync.isSet).help(CloudSync.isSet ? CoreSettings.sync("envFolder") : "")
            }
        }
    }

    #if os(macOS)
    private func choose(at start: URL?) {
        let p = NSOpenPanel()
        p.canChooseDirectories = true; p.canChooseFiles = false; p.canCreateDirectories = true
        p.message = CoreSettings.sync("pickTitle"); p.directoryURL = start
        guard p.runModal() == .OK, let u = p.url else { return }
        CloudSync.shared.setPlace(u); refresh()
    }
    #endif

    private func refresh() {
        let s = CloudSync.shared
        place = s.folder.map { u in
            if let r = u.path.range(of: "com~apple~CloudDocs") { return "iCloud Drive" + u.path[r.upperBound...] }
            #if os(iOS)
            return u.lastPathComponent  // the path is the system's own, of no use to the person
            #else
            return (u.path as NSString).abbreviatingWithTildeInPath
            #endif
        } ?? CoreSettings.sync("noFolder")
        let t = RustCore.call("syncStatusText", ["state": s.state.rawValue, "synced": s.lastSync != nil, "changes": s.lastChanges, "error": s.lastError ?? "unknown"])?["text"] as? String ?? ""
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
