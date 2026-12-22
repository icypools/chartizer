import Foundation

// Crypto market-cap series: TOTAL, TOTAL2, TOTAL3, OTHERS, dominance (BTC.D, ETH.D, USDT.D, USDC.D, OTHERS.D)
// and single-coin market caps (CRYPTOCAP:BTC, ETH, USDT, USDC).
// Sources (CoinMarketCap, DefiLlama, CoinGecko) and caching: core/chartizer-data/src/cap.rs.

enum CapSeries: String, CaseIterable {
    case total = "TOTAL", total2 = "TOTAL2", total3 = "TOTAL3", others = "OTHERS"
    case btcD = "BTC.D", ethD = "ETH.D", usdtD = "USDT.D", usdcD = "USDC.D", othersD = "OTHERS.D"
    case btc = "BTC", eth = "ETH", usdt = "USDT", usdc = "USDC"

    var isDominance: Bool { rawValue.hasSuffix(".D") }
    var name: String { RustCore.call("capName", ["id": rawValue])?["r"] as? String ?? rawValue }

    /// "CRYPTOCAP:TOTAL", "CRYPTOCAP:BTC.D", or the bare dominance / TOTAL names.
    static func of(_ raw: String) -> CapSeries? { (RustCore.optString("cap", raw) ?? nil).flatMap(CapSeries.init(rawValue:)) }
}
