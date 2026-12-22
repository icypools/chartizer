import XCTest
@testable import Chartizer

/// The FRED API key on the Mac and iPhone: one secure-store item ("fred.key"), handed to the core, never handed back,
/// read-only for AI control. A fake key and the memory store only: no Keychain.
final class FREDKeyTests: XCTestCase {
    private let hub = BrokerHub.shared
    private var isSet: Bool { hub.ask("fredStatus")["hasKey"] as? Bool == true }

    override func tearDown() {
        BrokerSecrets.store = MemorySecretStore()
    }

    func testKeyLivesInTheSecureStoreOnly() {
        let store = MemorySecretStore()
        BrokerSecrets.store = store
        XCTAssertFalse(isSet)
        let fake = "fakefredkey0123456789abcdef012345"
        let st = hub.ask("fredSetKey", ["key": "  \(fake)\n"])
        XCTAssertEqual(store.read("fred.key"), fake, "trimmed, in the store")
        XCTAssertTrue(isSet)
        XCTAssertEqual(st["publicDownload"] as? Bool, true, "the Mac and iPhone try FRED's download first")
        XCTAssertFalse("\(hub.ask("fredStatus"))".contains("fakefredkey"), "the core never hands the key back")
        hub.ask("fredSetKey", ["key": ""])
        XCTAssertNil(store.read("fred.key"))
        XCTAssertFalse(isSet)
        // A store that already holds a key (the next launch): loaded into the core.
        BrokerSecrets.store = MemorySecretStore(["fred.key": fake])
        XCTAssertTrue(isSet)
    }
}
