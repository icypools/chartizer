import SwiftUI

// MARK: - Data
//
// earnings view. Sources (all free):
//  • Yahoo fundamentals-timeseries: reported revenue and GAAP diluted EPS, quarterly and annual (no login needed).
//  • Yahoo quoteSummary (needs a cookie + "crumb", fetched anonymously): market cap, trailing/forward P/E,
//    analyst EPS/revenue estimates (avg/high/low/# analysts) for this and next quarter and year,
//    and adjusted EPS actual vs. estimate for the last 4 quarters; its "earnings" module has revenue from the
//    latest earnings releases, which fills quarters reported before the 10-Q/10-K is filed.
//  • Nasdaq analyst forecasts: consensus EPS for the next ~5 quarters and 2 fiscal years (adds the periods Yahoo
//    doesn't have).

struct Estimate: Sendable { var avg: Double?, high: Double?, low: Double?, count: Int? }

struct FinPeriod: Identifiable, Sendable {
    var id: String { key }
    let key: String          // "yyyy-MM" of the period end
    let end: Date
    var isEstimate = false
    var epsActual: Double?   // adjusted EPS, as analysts report it
    var epsGAAP: Double?     // GAAP diluted EPS from filings
    var epsEst: Estimate?
    var revenue: Double?
    var revEst: Estimate?
    /// Revenue taken from the earnings release because the quarterly filing isn't out yet.
    var revenueFromRelease = false
    var eps: Double? { epsActual ?? epsGAAP }
}

struct Financials: Sendable {
    var name: String?
    var currency: String?
    var marketCap: Double?
    var trailingPE: Double?
    var forwardPE: Double?
    var trailingEPS: Double?
    var forwardEPS: Double?
    var nextEarnings: Date?
    var nextEarningsIsEstimate = false
    var dividendYield: Double?      // fraction, e.g. 0.0052
    var dividendRate: Double?       // annual $ per share
    var exDividendDate: Date?
    var dividendPayDate: Date?
    var payoutRatio: Double?        // fraction of earnings paid as dividends
    var quarterly: [FinPeriod] = []
    var annual: [FinPeriod] = []
    /// Reported line items by series name ("quarterlyTotalRevenue", "annualNetIncome", …), oldest first.
    var statements: [String: [FinPoint]] = [:]
    var fromSEC = false
    /// Revenue per quarter from Yahoo's earnings module (latest releases), oldest first.
    var releaseRevenue: [Double] = []
    /// Where forward estimates came from ("Yahoo", "Nasdaq").
    var estimateSources: [String] = []
}

struct FinPoint: Sendable { let date: Date; let value: Double }

actor FinancialsProvider {
    static let shared = FinancialsProvider()
    private var cache: [String: (Date, Financials)] = [:]
    /// Loads under way, by Yahoo symbol: a chart opening and its window asking at once share one.
    private var inflight: [String: Task<Financials, Error>] = [:]

    /// A Yahoo API answer fetched in chartizer-data's crumb session (yahoo_crumb_bytes), as the bytes it came as.
    /// Also used by the options chain.
    func yahooData(_ comps: URLComponents) async throws -> Data {
        guard let url = comps.url else { throw DataError.badResponse("Unexpected request") }
        let r = try await RustData.call("yahooCrumbData", ["url": url.absoluteString])
        guard let b = (r["body"] as? String).flatMap({ Data(base64Encoded: $0) }) else { throw DataError.badResponse("Unexpected response") }
        return b
    }

    /// The financials last loaded, from the core's disk copy (no network): the window shows them at once while
    /// `load` refreshes. Nil without one.
    func cached(_ raw: String) async -> Financials? {
        if let (_, f) = cache[SymbolMap.yahoo(raw)] { return f }
        guard let r = try? await RustData.call("finCached", ["symbol": raw]),
              let o = r["r"] as? [String: Any] else { return nil }
        return RustFinancials.financials(o)
    }

    /// "Clear Cache": the copies kept in memory go too.
    func forget() { cache.removeAll() }

    func load(_ raw: String) async throws -> Financials {
        let sym = SymbolMap.yahoo(raw)
        if let (t, f) = cache[sym], Date().timeIntervalSince(t) < 30 * 60 { return f }
        if let t = inflight[sym] { return try await t.value }
        // Fetched and merged by chartizer-data (financials(): Yahoo in its crumb session, SEC filings kept a day on
        // disk, Nasdaq).
        let t = Task { () async throws -> Financials in
            let r = try await RustData.call("finLoad", ["symbol": raw])
            guard let o = r["r"] as? [String: Any] else { throw DataError.badResponse("No financial data for \(SymbolMap.display(raw))") }
            return RustFinancials.financials(o)
        }
        inflight[sym] = t
        defer { inflight[sym] = nil }
        let f = try await t.value
        // Only what `load` would still answer from memory is kept (older ones come back from the core's disk copy).
        let now = Date()
        cache = cache.filter { now.timeIntervalSince($0.value.0) < 30 * 60 }
        cache[sym] = (now, f)
        return f
    }

    /// The next earnings date already known for a symbol (the copy in memory, else the core's disk copy), without the
    /// network: what a chart opens with when its financials aren't fresh yet.
    func knownNextEarnings(_ raw: String) async -> Date? { await cached(raw)?.nextEarnings }

    /// The financials from what was fetched (each nil when its fetch failed): Yahoo's timeseries and quoteSummary
    /// answers, the SEC series (`SECFacts.parse`) and Nasdaq's forecasts. Nil when there is nothing at all.
    static func assemble(timeseries: Data?, summary: Data?, sec: [String: [(Date, Double)]], nasdaq: Data?) -> Financials? {
        var a: [String: Any] = ["sec": RustFinancials.encode(sec)]
        if let timeseries { a["timeseries"] = timeseries.base64EncodedString() }
        if let summary { a["summary"] = summary.base64EncodedString() }
        if let nasdaq { a["nasdaq"] = nasdaq.base64EncodedString() }
        guard let reply = RustCore.call("finAssemble", a) else { return nil }
        return (reply["r"] as? [String: Any]).map(RustFinancials.financials)
    }

    /// Whether a quoteSummary answer has a result (financials.rs; chartizer-data asks again with a new session if not).
    static func hasSummary(_ d: Data?) -> Bool {
        guard let d else { return false }
        return (RustCore.r("finSummaryOK", ["summary": d.base64EncodedString()]) as? Bool) == true
    }

    /// A period's key, "yyyy-MM" of the month end nearest its end (fiscal periods end on slightly different days).
    static func key(_ d: Date) -> String { RustCore.finKey(d) ?? "" }
}

// MARK: - E / D marker popovers

extension Financials {
    /// The reported quarter an earnings release on `date` belongs to: the latest period ending within ~100 days before it.
    func quarter(reportedOn date: Date) -> FinPeriod? {
        let a: [String: Any] = ["fin": RustFinancials.json(self), "t": RustCore.hex(date.timeIntervalSince1970)]
        return quarterAt(RustCore.call("finQuarterOf", a)?["r"])
    }
    /// Consensus for the upcoming report: the first estimate period ending within ~100 days before the next date.
    func upcomingQuarter() -> FinPeriod? {
        quarterAt(RustCore.call("finUpcoming", ["fin": RustFinancials.json(self)])?["r"])
    }
    private func quarterAt(_ v: Any?) -> FinPeriod? {
        guard let i = (v as? NSNumber)?.intValue, i >= 0, i < quarterly.count else { return nil }
        return quarterly[i]
    }
}

/// "Q3 2026": the calendar quarter of the month a fiscal quarter ends in (e.g. Sep 26 for "September").
func quarterLabel(_ end: Date) -> String { RustCore.quarterLabel(end) ?? "" }

/// Date-only values (ex-dividend, payment dates) arrive as UTC midnight; show that calendar day, not the local one.
func utcDay(_ d: Date) -> String {
    var s = Date.FormatStyle(date: .abbreviated, time: .omitted)
    s.timeZone = TimeZone(identifier: "UTC")!
    return d.formatted(s)
}

struct EventDetailView: View {
    /// The bubble (events.rs Spot::to_json).
    let spot: [String: Any]
    let symbol: String
    /// The card's words and numbers (fin_view.rs event_card): what is known at once, then with the financials loaded.
    @StateVar private var card: [String: Any] = [:]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text(card["title"] as? String ?? "").font(.headline).foregroundStyle(Color(hex: spot["color"] as? String ?? "#787B86"))
                if let side = card["side"] as? String { Text(side).font(.headline).foregroundStyle(.secondary) }
            }
            if let sub = card["subtitle"] as? String { Text(sub).font(.caption).foregroundStyle(.secondary) }
            ForEach(Array(ChartView.rows(card["sections"]).enumerated()), id: \.offset) { _, s in
                Divider()
                if let h = s["heading"] as? String { Text(h).font(.subheadline.weight(.semibold)) }
                ForEach(Array((s["rows"] as? [[Any]] ?? []).enumerated()), id: \.offset) { _, r in
                    HStack {
                        Text(r.first as? String ?? "").foregroundStyle(.secondary)
                        Spacer()
                        Text(r.count > 1 ? r[1] as? String ?? "" : "").monospacedDigit()
                            .foregroundStyle((r.last as? String).flatMap { r.count > 2 ? Color(hex: $0) : nil } ?? .primary)
                    }
                }
            }
            if card["loading"] as? Bool == true { ProgressView().controlSize(.small) }
            ForEach(card["notes"] as? [String] ?? [], id: \.self) { Text($0).font(.caption2).foregroundStyle(.secondary) }
        }
        .font(.system(size: 12))
        .padding(12)
        .frame(width: 270, alignment: .leading)
        .onAppear { card = RustCore.call("eventDetail", ["spot": spot, "symbol": symbol]) ?? [:] }
        .task {
            if let c = await RustData.reply("eventDetail", ["spot": spot, "symbol": symbol, "load": true]) { card = c }
        }
    }
}


// MARK: - SEC EDGAR company facts (XBRL from 10-Q / 10-K filings)

/// Reported revenue, GAAP diluted EPS, gross profit, operating and net income from SEC filings (fetched and kept by
/// chartizer-data's sec_series). Quarterly values are 3-month facts; Q4 (not filed on its own) is fiscal year minus Q1–Q3.
enum SECFacts {
    /// companyfacts JSON to the quarterly and annual series (financials.rs); nil when it has no us-gaap facts.
    static func parse(_ data: Data, now: Date) -> [String: [(Date, Double)]]? {
        let a: [String: Any] = ["body": data.base64EncodedString(), "t": RustCore.hex(now.timeIntervalSince1970)]
        guard let reply = RustCore.call("finSec", a), let r = reply["r"] as? [String: Any] else { return nil }
        return RustFinancials.series(r)
    }
}

/// The financials model from the Rust core's answers (swift_fin.rs: numbers as bit patterns, series as base64).
enum RustFinancials {
    static func encode(_ s: [String: [(Date, Double)]]) -> [String: String] {
        s.mapValues { (pts: [(Date, Double)]) -> String in
            RustCore.enc(pts.flatMap { (p: (Date, Double)) -> [Double] in [p.0.timeIntervalSince1970, p.1] })
        }
    }

    static func series(_ d: [String: Any]) -> [String: [(Date, Double)]] {
        var out: [String: [(Date, Double)]] = [:]
        for (k, v) in d {
            let flat = RustCore.dec(v) ?? []
            out[k] = stride(from: 0, to: flat.count - 1, by: 2).map { (i: Int) -> (Date, Double) in
                (Date(timeIntervalSince1970: flat[i]), flat[i + 1])
            }
        }
        return out
    }

    private static func date(_ v: Any?) -> Date? { RustCore.num(v).map { Date(timeIntervalSince1970: $0) } }

    private static func estimate(_ v: Any?) -> Estimate? {
        guard let e = v as? [String: Any] else { return nil }
        return Estimate(avg: RustCore.num(e["avg"]), high: RustCore.num(e["high"]), low: RustCore.num(e["low"]),
                        count: (e["count"] as? NSNumber)?.intValue)
    }

    private static func period(_ p: [String: Any]) -> FinPeriod {
        var out = FinPeriod(key: (p["key"] as? String) ?? "", end: date(p["end"]) ?? Date(timeIntervalSince1970: 0),
                            isEstimate: (p["isEstimate"] as? Bool) ?? false)
        out.epsActual = RustCore.num(p["epsActual"])
        out.epsGAAP = RustCore.num(p["epsGAAP"])
        out.epsEst = estimate(p["epsEst"])
        out.revenue = RustCore.num(p["revenue"])
        out.revEst = estimate(p["revEst"])
        out.revenueFromRelease = (p["revenueFromRelease"] as? Bool) ?? false
        return out
    }

    static func financials(_ d: [String: Any]) -> Financials {
        var f = Financials()
        f.name = d["name"] as? String
        f.currency = d["currency"] as? String
        f.marketCap = RustCore.num(d["marketCap"])
        f.trailingPE = RustCore.num(d["trailingPE"])
        f.forwardPE = RustCore.num(d["forwardPE"])
        f.trailingEPS = RustCore.num(d["trailingEPS"])
        f.forwardEPS = RustCore.num(d["forwardEPS"])
        f.nextEarnings = date(d["nextEarnings"])
        f.nextEarningsIsEstimate = (d["nextEarningsIsEstimate"] as? Bool) ?? false
        f.dividendYield = RustCore.num(d["dividendYield"])
        f.dividendRate = RustCore.num(d["dividendRate"])
        f.exDividendDate = date(d["exDividendDate"])
        f.dividendPayDate = date(d["dividendPayDate"])
        f.payoutRatio = RustCore.num(d["payoutRatio"])
        f.quarterly = ((d["quarterly"] as? [[String: Any]]) ?? []).map(period)
        f.annual = ((d["annual"] as? [[String: Any]]) ?? []).map(period)
        f.statements = series((d["statements"] as? [String: Any]) ?? [:]).mapValues { (pts: [(Date, Double)]) -> [FinPoint] in
            pts.map { (p: (Date, Double)) -> FinPoint in FinPoint(date: p.0, value: p.1) }
        }
        f.fromSEC = (d["fromSEC"] as? Bool) ?? false
        f.releaseRevenue = RustCore.dec(d["releaseRevenue"]) ?? []
        f.estimateSources = (d["estimateSources"] as? [String]) ?? []
        return f
    }

    private static func opt(_ x: Double?) -> Any { x.map(RustCore.hex) ?? NSNull() }

    private static func json(_ e: Estimate?) -> Any {
        guard let e else { return NSNull() }
        return ["avg": opt(e.avg), "high": opt(e.high), "low": opt(e.low), "count": e.count.map { (c: Int) -> Any in c } ?? NSNull()] as [String: Any]
    }

    static func json(_ p: FinPeriod) -> [String: Any] {
        var d: [String: Any] = ["key": p.key, "end": RustCore.hex(p.end.timeIntervalSince1970), "isEstimate": p.isEstimate]
        d["epsActual"] = opt(p.epsActual)
        d["epsGAAP"] = opt(p.epsGAAP)
        d["epsEst"] = json(p.epsEst)
        d["revenue"] = opt(p.revenue)
        d["revEst"] = json(p.revEst)
        d["revenueFromRelease"] = p.revenueFromRelease
        return d
    }

    /// The parts of the model the sheet's logic reads (swift_fin.rs `fin_from`).
    static func json(_ f: Financials) -> [String: Any] {
        var d: [String: Any] = ["fromSEC": f.fromSEC, "estimateSources": f.estimateSources]
        d["quarterly"] = f.quarterly.map { (p: FinPeriod) -> [String: Any] in json(p) }
        d["annual"] = f.annual.map { (p: FinPeriod) -> [String: Any] in json(p) }
        d["releaseRevenue"] = RustCore.enc(f.releaseRevenue)
        d["nextEarnings"] = opt(f.nextEarnings?.timeIntervalSince1970)
        return d
    }
}
