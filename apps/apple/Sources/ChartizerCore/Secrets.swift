import Foundation

/// Where the brokers' secrets and the FRED key are kept, under the names the core gives them (watch.rs): the Keychain, never
/// a settings file, the shared folder or a log.
enum Secrets {
    /// The stored ones into the core. In a test copy CHARTIZER_FAKE_ENDED=<broker id>[:dismissed] shows a sign-in the broker
    /// ended (dummy values).
    static func load() {
        var stored: [String: String] = [:]
        for a in RustCore.answer("brokerStores").texts("accounts") { stored[a] = Keychain.read(a) }
        let fake = Platform.dataDir == nil ? nil : Platform.debug("FAKE_ENDED")
        RustCore.answer("brokerLoad", ["stored": stored, "fakeEnded": fake ?? NSNull()])
    }

    /// Those the core changed; it is told of one that couldn't be kept.
    static func keep(_ secrets: [[String: Any]]) {
        for s in secrets {
            if let why = Keychain.write(s.text("account"), s.text("secret")) { RustCore.answer("secretFailed", ["account": s.text("account"), "reason": why]) }
        }
    }
}

enum Keychain {
    /// A test copy with CHARTIZER_DATA_DIR keeps its secrets in <dir>/keychain.json: it never reads, replaces or
    /// deletes the installed app's keychain items.
    private static var testFile: URL? { Platform.dataDir?.appendingPathComponent("keychain.json") }
    private static func testItems(_ f: URL) -> [String: String] {
        guard let d = try? Data(contentsOf: f), let o = try? JSONSerialization.jsonObject(with: d) as? [String: String] else { return [:] }
        return o
    }

    static func read(_ key: String, remaking: Bool = true) -> String? {
        if let f = testFile { return testItems(f)[key] }
        let q: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "Chartizer",
                                kSecAttrAccount as String: key, kSecReturnData as String: true]
        var out: AnyObject?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data,
              let value = String(data: d, encoding: .utf8) else { return nil }
        if remaking { remake(key, value) }
        return value
    }

    /// An item trusts the signature of the build that saved it. Saved again by the first build with a new signature
    /// (apps/apple/build.sh: an Apple Development certificate, whose Team ID every build keeps, else a self-signed one),
    /// it trusts that one: once per item and signature (docs/build.md).
    private static func remake(_ key: String, _ value: String) {
        #if os(macOS)
        guard let req = ownRequirement, req.contains("certificate leaf") else { return }
        var done = Platform.defaults.dictionary(forKey: "keychain.remade") as? [String: String] ?? [:]
        guard done[key] != req else { return }
        write(key, value)
        if read(key, remaking: false) == value {
            done[key] = req
            Platform.defaults.set(done, forKey: "keychain.remade")
        }
        #endif
    }

    #if os(macOS)
    /// The running app's designated requirement, as codesign prints it.
    private static let ownRequirement: String? = {
        var code: SecCode?
        var staticCode: SecStaticCode?
        var req: SecRequirement?
        var text: CFString?
        guard SecCodeCopySelf([], &code) == errSecSuccess, let code,
              SecCodeCopyStaticCode(code, [], &staticCode) == errSecSuccess, let staticCode,
              SecCodeCopyDesignatedRequirement(staticCode, [], &req) == errSecSuccess, let req,
              SecRequirementCopyString(req, [], &text) == errSecSuccess else { return nil }
        return text as String?
    }()
    #endif

    /// "" deletes the item. Why it couldn't be saved, or nil.
    @discardableResult static func write(_ key: String, _ value: String) -> String? {
        if let f = testFile {
            var items: [String: String] = testItems(f)
            items[key] = value.isEmpty ? nil : value
            try? FileManager.default.createDirectory(at: f.deletingLastPathComponent(), withIntermediateDirectories: true)
            if let d = try? JSONSerialization.data(withJSONObject: items) { try? d.write(to: f, options: .atomic) }
            return nil
        }
        let q: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "Chartizer",
                                kSecAttrAccount as String: key]
        SecItemDelete(q as CFDictionary)
        guard !value.isEmpty else { return nil }
        var add = q
        add[kSecValueData as String] = Data(value.utf8)
        let status = SecItemAdd(add as CFDictionary, nil)
        return status == errSecSuccess ? nil : SecCopyErrorMessageString(status, nil) as String? ?? "\(status)"
    }
}
