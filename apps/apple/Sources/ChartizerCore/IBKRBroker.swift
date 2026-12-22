import Foundation

// Interactive Brokers through the Client Portal Gateway (IBKR's Web API for individual accounts): the person runs
// IBKR's gateway on this Mac and signs in to it in the browser at https://localhost:5000; Chartizer then reads market
// data from that local gateway. Read-only: only market-data and contract-search endpoints are called (the core's
// chartizer_data::broker::ibkr; the one account endpoint is /iserver/accounts, which IBKR requires once before
// snapshots). The gateway's certificate is self-signed, so it's trusted for localhost only. Mac only.

/// HTTPS to the local gateway: its self-signed certificate is accepted for localhost and 127.0.0.1 only.
struct LocalGatewayTransport: HTTPTransport {
    final class Trust: NSObject, URLSessionDelegate {
        func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge) async
            -> (URLSession.AuthChallengeDisposition, URLCredential?) {
            let host = challenge.protectionSpace.host
            guard challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
                  ["localhost", "127.0.0.1", "::1"].contains(host), let t = challenge.protectionSpace.serverTrust
            else { return (.performDefaultHandling, nil) }
            return (.useCredential, URLCredential(trust: t))
        }
    }
    static let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 15; c.urlCache = nil
        c.httpCookieStorage = HTTPCookieStorage.shared
        return URLSession(configuration: c, delegate: Trust(), delegateQueue: nil)
    }()
    func data(for request: URLRequest) async throws -> (Data, URLResponse) { try await Self.session.data(for: request) }
}
