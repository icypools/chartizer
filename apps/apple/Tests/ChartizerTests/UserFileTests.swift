import XCTest
@testable import Chartizer

/// The Swift apps read and write their own files through the core's rule (UserFile.swift, userfile.rs).
final class UserFileTests: XCTestCase {
    func testDamagedFileIsMovedAsideAndNotWrittenOver() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("cz-userfile-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let u = dir.appendingPathComponent("layouts.json")
        XCTAssertNil(UserFile.read(u))
        XCTAssertTrue(UserFile.write(Data("{\"layouts\":[]}".utf8), to: u))
        XCTAssertEqual(UserFile.read(u), Data("{\"layouts\":[]}".utf8))
        try Data("{\"layouts\":[{\"na".utf8).write(to: u)
        XCTAssertNil(UserFile.read(u), "a cut-short file reads as missing")
        let kept = try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0.hasPrefix("layouts-damaged-") }
        XCTAssertEqual(kept.count, 1)
        let said = await UserFile.wait(place: nil).notices
        XCTAssertTrue(said.contains { $0.contains(kept[0]) })
        XCTAssertTrue(UserFile.write(Data("{}".utf8), to: u))
        XCTAssertEqual(try String(contentsOf: dir.appendingPathComponent(kept[0]), encoding: .utf8), "{\"layouts\":[{\"na")
    }

    /// Only the newest damaged copy of a file is kept, and Settings' line and Remove (DamagedFiles) list and delete them.
    func testOnlyTheNewestDamagedCopyIsKeptAndRemoveDeletesThem() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("cz-userfile-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let u = dir.appendingPathComponent("layouts.json")
        for k in 0..<3 {
            try Data("{\"layouts\":[\(k)".utf8).write(to: u)
            XCTAssertNil(UserFile.read(u))
        }
        _ = await UserFile.wait(place: nil).notices
        let kept = try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0.hasPrefix("layouts-damaged-") }
        XCTAssertEqual(kept.count, 1)
        XCTAssertEqual(try String(contentsOf: dir.appendingPathComponent(kept[0]), encoding: .utf8), "{\"layouts\":[2")
        XCTAssertEqual(RustCore.call("userFilesAside", ["dir": dir.path])?["text"] as? String, "1 damaged file kept aside")
        XCTAssertEqual(RustCore.call("userFilesAsideRemove", ["dir": dir.path])?["text"] as? String, "")
        XCTAssertTrue(try FileManager.default.contentsOfDirectory(atPath: dir.path).filter { $0.contains("-damaged-") }.isEmpty)
    }

    /// The Apple apps read iCloud Drive themselves: a damaged synced file asks for the folder's copy, and the core
    /// restores from it (what UserFile.read does with CloudSync.folderCopy) and gives the notice.
    func testDamagedSyncedFileIsRestoredFromTheCopyHandedIn() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("cz-userfile-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let u = dir.appendingPathComponent("watchlists.json")
        try Data("{\"version\":1,\"watch".utf8).write(to: u)
        let r = RustCore.call("userFileRead", ["path": u.path, "shellRestore": true])
        XCTAssertEqual(r?["restore"] as? String, "watchlists.json")
        let copy = "{\"version\":1,\"watchlists\":[],\"selectedListID\":null}"
        let t = RustCore.call("userFileRestore", ["path": u.path, "text": copy])?["text"] as? String
        XCTAssertNotNil(t)
        XCTAssertEqual(try String(contentsOf: u, encoding: .utf8), t)
        let said = await UserFile.wait(place: nil).notices
        XCTAssertTrue(said.contains { $0.contains("restored it from your sync folder") })
    }
}
