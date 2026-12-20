import Foundation

// E*TRADE (Morgan Stanley) market data, read-only: quotes, option chains with greeks, symbol lookup.
//
// OAuth 1.0a with the person's own consumer key and secret (developer.etrade.com). Sign-in: Chartizer asks E*TRADE for a
// request token, opens E*TRADE's authorize page in the browser, where the person signs in and gets a short verifier
// code, which they paste back; that is exchanged for an access token. E*TRADE ends the access token at midnight US
// Eastern time and after two hours without a request; the core renews it before that (the last use is saved in the
// Keychain) and, when E*TRADE answers that the sign-in has ended, shows one Reconnect prompt (BrokerReconnect.swift). The API has no candle history, so charts stay on Yahoo.
// The core signs and builds the requests and reads the answers (swift_broker.rs); this file keeps the Keychain writes.
// Written against E*TRADE's API reference and recorded responses (BrokerRecordTests); in use with a live account.

enum ETradeClient {
    /// Step 1: a request token (saved), and the page where the person approves it and gets a verifier code.
    static func startSignIn(consumerKey: String, consumerSecret: String, sandbox: Bool,
                            transport: any HTTPTransport = URLSessionTransport()) async throws -> URL {
        let r = try await RustBroker.run("brokerEtradeStart", ["consumerKey": consumerKey, "consumerSecret": consumerSecret, "sandbox": sandbox],
                                         transport: transport)
        guard let tok = r["requestToken"] as? String, let sec = r["requestSecret"] as? String,
              let url = (r["authorizeUrl"] as? String).flatMap(URL.init(string:)) else {
            throw BrokerError.auth("E*TRADE didn't accept the consumer key and secret")
        }
        var c = BrokerCredentials()
        c["consumerKey"] = consumerKey; c["consumerSecret"] = consumerSecret; c["sandbox"] = sandbox ? "1" : nil
        c["requestToken"] = tok; c["requestSecret"] = sec
        c.save(.etrade)
        return url
    }

    /// Step 2: the verifier code from E*TRADE's page → an access token for today (saved).
    static func finishSignIn(verifier: String, transport: any HTTPTransport = URLSessionTransport()) async throws {
        var c = BrokerCredentials.load(.etrade)
        let r = try await RustBroker.run("brokerEtradeFinish", ["credential": c.values, "verifier": verifier], transport: transport)
        for k in ["token", "tokenSecret", "tokenDay", "lastUse"] { c[k] = r[k] as? String }
        c["requestToken"] = nil; c["requestSecret"] = nil
        c.save(.etrade)
        // No end time: E*TRADE's own answers say when the sign-in has ended (the core's broker/reconnect.rs).
        BrokerHub.shared.setStatus(.etrade, .connected(until: nil))
    }
}
