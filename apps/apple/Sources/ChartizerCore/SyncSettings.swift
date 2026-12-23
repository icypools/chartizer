import SwiftUI
import UniformTypeIdentifiers

/// Settings, Sync (Mac and iPhone): the switch, what to sync with, the status, and export / import to a file. What it says
/// and offers is the core's (sync_call.rs).
struct SyncSettingsSection: View {
    @StateVar private var exporting = false
    @StateVar private var importing = false
    /// What the file window is open for (SwiftUI shows only one importer and one exporter a page): the core's "ask" for the
    /// sync's place; empty: the settings' own export and import.
    @StateVar private var ask: [String: Any] = [:]
    @StateVar private var choosing = false
    @StateVar private var exportDoc: SettingsDocument?
    /// What came of the last export or import.
    @StateVar private var result: (text: String, failed: Bool)?

    private func set(_ what: [String: Any]) { took(RustCore.answer("syncSet", what)) }
    private func choose(_ id: String) { took(RustCore.answer("syncChoose", ["id": id])) }
    /// Shows what changed, and the window the answer asks for.
    private func took(_ r: [String: Any]) {
        Core.shared.turned("sync")
        guard let a = r["ask"] as? [String: Any] else { return }
        ask = a
        switch a.text("kind") {
        case "choices": choosing = true
        case "newFile": export()
        #if os(macOS)
        case "folder": pickFolder(a)
        #endif
        default: importing = true
        }
    }
    private func pick(_ u: URL) {
        guard let n = SharedPlace.name(u) else { return }
        // (On the iPhone what was picked is a bookmark: the system knows its name.)
        set(Platform.isMac ? ["folder": n] : ["folder": n, "name": u.lastPathComponent])
    }
    private func export() {
        exportDoc = SettingsDocument(RustCore.answer("syncExport").text("text"))
        exporting = true
    }

    private var choices: some View { CoreMenuItems(items: RustCore.answer("syncChoices").list("items"), run: choose) }

    var body: some View {
        let _ = Core.shared.turn("sync")
        let s = RustCore.answer("syncStatus")
        Toggle(W("sync.on"), isOn: Binding(get: { s.on("enabled") }, set: { set(["enabled": $0]) }))
            .help(W("sync.footer"))
            .confirmationDialog(W("sync.folder"), isPresented: $choosing) { choices }
        if s.on("enabled") {
            LabeledContent(W("sync.folder")) {
                HStack {
                    Text(s.text("folderText")).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle).help(s.text("folderTip"))
                    Menu(W("sync.choose")) { choices }.fixedSize().disabled(s.on("envFolder"))
                }
            }
            HStack {
                Text(s.text("text")).font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button(W("sync.now")) { Task { await RustCore.later("syncNow"); Core.shared.turned("sync") } }.disabled(!s.on("canSync"))
            }
        }
        HStack {
            Button(W("sync.export")) { ask = [:]; export() }
            Button(W("sync.import")) { ask = [:]; importing = true }
        }
        .fileExporter(isPresented: $exporting, document: exportDoc, contentType: .json, defaultFilename: ask.isEmpty ? W("sync.fileName") : ask.name) { r in
            switch r {
            case .success(let u): if ask.isEmpty { result = (W("sync.exported"), false) } else { pick(u) }
            case .failure: result = (W("sync.exportFailed"), true)
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [ask.text("kind") == "folder" ? .folder : .json]) { r in
            guard case .success(let u) = r else { return }
            guard ask.isEmpty else { return pick(u) }
            let ok = u.startAccessingSecurityScopedResource(); defer { if ok { u.stopAccessingSecurityScopedResource() } }
            guard let d = try? Data(contentsOf: u) else { result = (W("sync.importFailed"), true); return }
            let r = RustCore.answer("syncImport", ["text": String(decoding: d, as: UTF8.self)])
            result = (r["error"] as? String ?? r.text("text"), r["error"] != nil)
        }
        if let result { Text(result.text).font(.caption).foregroundStyle(result.failed ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary)) }
        Text(W("sync.fileFooter")).font(.caption).foregroundStyle(.secondary)
    }

    #if os(macOS)
    private func pickFolder(_ a: [String: Any]) {
        let p = NSOpenPanel()
        p.canChooseDirectories = true; p.canChooseFiles = false; p.canCreateDirectories = true
        p.message = a.title; p.directoryURL = (a["at"] as? String).map { URL(fileURLWithPath: $0) }
        if p.runModal() == .OK, let u = p.url { pick(u) }
    }
    #endif
}

/// A text file to export.
struct SettingsDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.json] }
    let text: String
    init(_ text: String) { self.text = text }
    init(configuration: ReadConfiguration) throws { text = String(decoding: configuration.file.regularFileContents ?? Data(), as: UTF8.self) }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { FileWrapper(regularFileWithContents: Data(text.utf8)) }
}
