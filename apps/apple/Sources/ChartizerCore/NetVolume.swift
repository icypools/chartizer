import Foundation

// Net Dollar Volume: an indicator pane with the traded value behind a symbol or a portfolio. Volume is turned into
// dollars (volume × typical price, in the portfolio's base currency) so different assets add up. For a portfolio the
// default is signed by side: Σ long dollar volume − Σ short dollar volume; "gross" adds both sides, "by holding" draws a
// line per holding.
//
// Crypto trades on many venues, so a coin's volume can be summed across every exchange Chartizer reads (Coinbase,
// Kraken, Binance, OKX, Hyperliquid; perpetuals optional). Wash trading inflates a venue's volume without moving its
// price, so the filter drops a venue's bar when its volume per unit of price range is an outlier against the other
// venues at that time (more than 3 robust standard deviations above their median, on a log scale; needs at least three
// venues). Venues can also be left out by hand. The legend says which venues were counted and which were filtered.

struct NetVolumeOptions: Codable, Hashable, Sendable {
    enum Mode: String, Codable, CaseIterable, Identifiable, Sendable {
        case net, gross, holdings
        var id: String { rawValue }
        var title: String { switch self { case .net: "Net (long − short)"; case .gross: "Gross"; case .holdings: "By Holding" } }
    }
    var mode: Mode = .net
    /// Crypto: sum every venue's volume (off: the chart's own feed only).
    var allVenues = true
    var perps = false
    var dropOutliers = true
    var excluded: [String] = Defaults.excludedVenues
}
