import XCTest
@testable import Chartizer

/// Where the app writes: the installed app's folders must not move; a test copy (CHARTIZER_DATA_DIR) keeps everything
/// in its data folder.
final class PlatformPathsTests: XCTestCase {
    private let home: String = FileManager.default.homeDirectoryForCurrentUser.path

    func testInstalledAppPathsUnchanged() {
        let env: [String: String] = [:]
        XCTAssertNil(Platform.dataDir(env: env))
        XCTAssertFalse(Platform.isTestCopy(env: env))
        XCTAssertEqual(Platform.supportDir(env: env, bundleID: "local.chartizer").path, home + "/Library/Application Support/Chartizer")
        XCTAssertEqual(Platform.cacheDir(env: env, bundleID: "local.chartizer").path, home + "/Library/Caches/Chartizer")
        XCTAssertEqual(Platform.socketPath(env: env, bundleID: "local.chartizer"),
                       home + "/Library/Application Support/Chartizer/control.sock")
        // Another bundle id without env vars: its own support folder, as before.
        XCTAssertEqual(Platform.supportDir(env: env, bundleID: "local.chartizer.x").path, home + "/Library/Application Support/local.chartizer.x")
    }

    func testDataDirMovesEverything() {
        let env: [String: String] = ["CHARTIZER_DATA_DIR": "/tmp/tc/data", "CHARTIZER_HIDDEN": "1"]
        XCTAssertTrue(Platform.isTestCopy(env: env))
        XCTAssertEqual(Platform.supportDir(env: env, bundleID: "local.chartizer.tc-a").path, "/tmp/tc/data")
        XCTAssertEqual(Platform.cacheDir(env: env, bundleID: "local.chartizer.tc-a").path, "/tmp/tc/data/Caches")
        XCTAssertEqual(Platform.socketPath(env: env, bundleID: "local.chartizer.tc-a"), "/tmp/tc/data/control.sock")
        var withCache = env; withCache["CHARTIZER_CACHE_DIR"] = "/tmp/tc/cache"
        XCTAssertEqual(Platform.cacheDir(env: withCache, bundleID: "local.chartizer.tc-a").path, "/tmp/tc/cache")
        var withSocket = env; withSocket["CHARTIZER_SOCKET"] = "/tmp/tc.sock"
        XCTAssertEqual(Platform.socketPath(env: withSocket, bundleID: "local.chartizer.tc-a"), "/tmp/tc.sock")
    }

    /// The test process itself runs without the env vars: the live values are the installed app's rules.
    func testLiveValuesWithoutEnv() throws {
        let env = ProcessInfo.processInfo.environment
        try XCTSkipIf(env["CHARTIZER_DATA_DIR"] != nil || env["CHARTIZER_HIDDEN"] != nil || env["CHARTIZER_CACHE_DIR"] != nil)
        XCTAssertNil(Platform.dataDir)
        XCTAssertTrue(Platform.defaults === UserDefaults.standard)
        XCTAssertEqual(LocalWatchlists.url.deletingLastPathComponent(), Platform.supportDir)
    }

    /// With CHARTIZER_DATA_DIR set for the test run (`CHARTIZER_DATA_DIR=<dir> swift test --filter PlatformPathsTests`):
    /// nothing under ~/Library.
    func testLiveValuesWithDataDir() throws {
        let env = ProcessInfo.processInfo.environment
        let dir: String = env["CHARTIZER_DATA_DIR"] ?? ""
        try XCTSkipIf(dir.isEmpty, "run with CHARTIZER_DATA_DIR")
        let d = URL(fileURLWithPath: dir, isDirectory: true).standardizedFileURL.path
        XCTAssertEqual(Platform.supportDir.path, d)
        XCTAssertEqual(LocalPrefs.url.deletingLastPathComponent().path, d)
        XCTAssertFalse(Platform.defaults === UserDefaults.standard)
        if env["CHARTIZER_CACHE_DIR"] == nil { XCTAssertEqual(Platform.cacheDir.path, d + "/Caches") }
    }
}
