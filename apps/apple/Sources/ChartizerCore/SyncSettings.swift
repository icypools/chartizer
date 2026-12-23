import SwiftUI
import UniformTypeIdentifiers

/// Settings, Sync (Mac and iPhone): the switch, what to sync with, the status, and export / import to a file. What it says
/// is the core's (sync_call.rs `syncStatus`).
struct SyncSettingsSection: View {
    @StateVar private var exporting = false
    @StateVar private var importing = false
    /// What the file window is open for: SwiftUI shows only one importer and one exporter a page.
    enum Ask { case settings, folder, syncFile }
    @StateVar private var ask = Ask.settings
    @StateVar private var exportDoc: SettingsDocument?
    /// What came of the last export or import.
    @StateVar private var result: (text: String, failed: Bool)?

    private func set(_ what: [String: Any]) {
        RustCore.answer("syncSet", what)
        Core.shared.changed(["sync"])
    }
    private func pick(_ u: URL) { if let n = SharedPlace.name(u) { set(["folder": n]) } }
    private func export(_ to: Ask) {
        exportDoc = SettingsDocument(RustCore.answer("syncExport").text("text"))
        ask = to; exporting = true
    }

    var body: some View {
        let _ = Core.shared.turn("sync")
        let s = RustCore.answer("syncStatus")
        Toggle(CoreSettings.sync("on"), isOn: Binding(get: { s.on("enabled") }, set: { set(["enabled": $0]) }))
            .help(CoreSettings.sync("footer"))
        if s.on("enabled") {
            placeRow(s)
            HStack {
                let at = (s["lastSync"] as? Double).map { Date(timeIntervalSince1970: $0).formatted(date: .omitted, time: .shortened) } ?? ""
                Text(s.text("text").replacingOccurrences(of: "{time}", with: at)).font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button(CoreSettings.sync("now")) { Task { await RustCore.later("syncNow"); Core.shared.changed(["sync"]) } }.disabled(!s.on("canSync"))
            }
        }
        HStack {
            Button(CoreSettings.sync("export")) { export(.settings) }
            Button(CoreSettings.sync("import")) { ask = .settings; importing = true }
        }
        .fileExporter(isPresented: $exporting, document: exportDoc, contentType: .json, defaultFilename: ask == .syncFile ? s.text("bundle") : CoreSettings.sync("fileName")) { r in
            switch r {
            case .success(let u): if ask == .syncFile { pick(u) } else { result = (CoreSettings.sync("exported"), false) }
            case .failure: result = (CoreSettings.sync("exportFailed"), true)
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [ask == .folder ? .folder : .json]) { r in
            guard case .success(let u) = r else { return }
            guard ask == .settings else { return pick(u) }
            let ok = u.startAccessingSecurityScopedResource(); defer { if ok { u.stopAccessingSecurityScopedResource() } }
            guard let d = try? Data(contentsOf: u) else { result = (CoreSettings.sync("importFailed"), true); return }
            let r = RustCore.answer("syncImport", ["text": String(decoding: d, as: UTF8.self)])
            result = (r["error"] as? String ?? r.text("text"), r["error"] != nil)
        }
        if let result { Text(result.text).font(.caption).foregroundStyle(result.failed ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary)) }
        Text(CoreSettings.sync("fileFooter")).font(.caption).foregroundStyle(.secondary)
    }

    /// "Folder: …" with the menu that chooses it: on the Mac the cloud services' folders and any other, on the iPhone a
    /// folder, the one file, or a new one.
    private func placeRow(_ s: [String: Any]) -> some View {
        LabeledContent(CoreSettings.sync("folder")) {
            HStack {
                #if os(macOS)
                Text(s.text("folderText")).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle).help(s.text("folder"))
                #else
                // (What was picked is a bookmark there: the system knows its name.)
                Text((s["folder"] as? String).flatMap(SharedPlace.url)?.lastPathComponent ?? s.text("folderText")).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                #endif
                Menu(CoreSettings.sync("choose")) {
                    #if os(macOS)
                    ForEach(RustCore.answer("syncPlaces", ["platform": Platform.name, "home": NSHomeDirectory()]).list("places"), id: \.path) { p in
                        Button(p.text("title")) { if p.on("pick") { choose(at: p.path) } else { set(["folder": p.path]) } }
                    }
                    Divider()
                    Button(CoreSettings.sync("otherFolder")) { choose(at: nil) }
                    #else
                    Button(CoreSettings.sync("chooseFolder")) { ask = .folder; importing = true }
                    Button(CoreSettings.sync("chooseFile")) { ask = .syncFile; importing = true }
                    Button(CoreSettings.sync("newFile")) { export(.syncFile) }
                    #endif
                }
                .fixedSize().disabled(s.on("envFolder")).help(s.on("envFolder") ? CoreSettings.sync("envFolder") : "")
            }
        }
    }

    #if os(macOS)
    private func choose(at start: String?) {
        let p = NSOpenPanel()
        p.canChooseDirectories = true; p.canChooseFiles = false; p.canCreateDirectories = true
        p.message = CoreSettings.sync("pickTitle"); p.directoryURL = start.map { URL(fileURLWithPath: $0) }
        if p.runModal() == .OK, let u = p.url { pick(u) }
    }
    #endif
}

private extension [String: Any] { var path: String { text("path") } }

/// A text file to export.
struct SettingsDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.json] }
    let text: String
    init(_ text: String) { self.text = text }
    init(configuration: ReadConfiguration) throws { text = String(decoding: configuration.file.regularFileContents ?? Data(), as: UTF8.self) }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: Data(text.utf8)) }
}
