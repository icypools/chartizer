import Foundation

// Options: chains, greeks and multi-leg strategies.
//
// Chains come from Yahoo (US stocks, ETFs and indices such as ^SPX; 15-minute delayed) and Deribit (BTC and ETH
// options, live). Greeks and implied volatility are computed here, from the mid price: Black-Scholes-Merton with a
// dividend yield for stocks, Black-76 on the expiry's forward for Deribit. There is no free source for futures
// options chains; for futures the strategy builder prices legs from a volatility you set (Black-76).

enum OptionRight: String, Codable, CaseIterable, Sendable {
    case call = "C", put = "P"
    var name: String { self == .call ? "Call" : "Put" }
}

struct OptionGreeks: Codable, Hashable, Sendable {
    var delta = 0.0, gamma = 0.0
    var theta = 0.0      // per calendar day
    var vega = 0.0       // per volatility point (1%)
    var rho = 0.0        // per 1% rate change
    static func + (a: Self, b: Self) -> Self {
        Self(delta: a.delta + b.delta, gamma: a.gamma + b.gamma, theta: a.theta + b.theta, vega: a.vega + b.vega, rho: a.rho + b.rho)
    }
    static func * (a: Self, k: Double) -> Self {
        Self(delta: a.delta * k, gamma: a.gamma * k, theta: a.theta * k, vega: a.vega * k, rho: a.rho * k)
    }
}

// MARK: - Pricing

/// Black-Scholes-Merton (Black-76 on a forward F is the same formula with spot = F and yield = rate), with a bisection
/// IV solver: the Rust core's (option_math.rs), straight C calls.
enum OptionMath {
    static func ncdf(_ x: Double) -> Double { RustCore.scalar(3, x) ?? .nan }
    static func npdf(_ x: Double) -> Double { RustCore.scalar(4, x) ?? .nan }

    static func price(_ right: OptionRight, s: Double, k: Double, t: Double, r: Double, q: Double, vol: Double) -> Double {
        RustCore.price(right, s: s, k: k, t: t, r: r, q: q, vol: vol) ?? .nan
    }

    static func intrinsic(_ right: OptionRight, s: Double, k: Double) -> Double { RustCore.intrinsic(right, s: s, k: k) ?? .nan }

    static func greeks(_ right: OptionRight, s: Double, k: Double, t: Double, r: Double, q: Double, vol: Double) -> OptionGreeks {
        RustCore.greeks(right, s: s, k: k, t: t, r: r, q: q, vol: vol) ?? OptionGreeks()
    }

    /// Volatility that gives `target` (nil when the price is outside what any volatility gives).
    static func impliedVol(_ right: OptionRight, price target: Double, s: Double, k: Double, t: Double, r: Double, q: Double) -> Double? {
        RustCore.impliedVol(right, price: target, s: s, k: k, t: t, r: r, q: q) ?? nil
    }

    /// Years from `now` to `expiry`.
    static func years(_ expiry: Date, from now: Date = Date()) -> Double {
        RustCore.scalar(5, expiry.timeIntervalSince1970, now.timeIntervalSince1970) ?? 0
    }
}

// MARK: - Chain

struct OptionContract: Codable, Hashable, Identifiable, Sendable {
    var id: String              // contract symbol, e.g. AAPL261218C00200000
    var right: OptionRight
    var strike: Double
    var expiry: Date
    var bid: Double?, ask: Double?, last: Double?, change: Double?
    var volume: Int?, openInterest: Int?
    var sourceIV: Double?
    // Computed from the mid price (OptionChain.price()).
    var iv: Double?
    var greeks: OptionGreeks?
    var theo: Double?

    /// Mid of bid and ask; the last trade when there is no two-sided market.
    var mid: Double? {
        if let b = bid, let a = ask, b > 0, a > 0, a >= b { return (a + b) / 2 }
        if let a = ask, a > 0, (bid ?? 0) == 0 { return last.map { min($0, a) } ?? a / 2 }
        return last
    }
}

enum OptionModel: String, Codable, Sendable { case bsm, black76 }

struct OptionChain: Sendable {
    var symbol: String
    var underlying: Double          // spot (stocks) or the expiry's forward (Deribit)
    var expiries: [Date]
    var expiry: Date
    var calls: [OptionContract]
    var puts: [OptionContract]
    var source: String
    var asOf: Date
    var rate: Double
    var yield: Double
    var model: OptionModel
    var multiplier: Double          // 100 for US equity options, 1 for Deribit (one coin)
    var currency = "USD"

    var strikes: [Double] { Array(Set(calls.map(\.strike) + puts.map(\.strike))).sorted() }
    var carry: Double { model == .black76 ? rate : yield }

    func call(_ k: Double) -> OptionContract? { calls.first { $0.strike == k } }
    func put(_ k: Double) -> OptionContract? { puts.first { $0.strike == k } }
    func contract(_ r: OptionRight, _ k: Double) -> OptionContract? { r == .call ? call(k) : put(k) }

    /// Implied volatility, greeks and theoretical value for every contract (option_chain.rs).
    mutating func price(now: Date = Date()) {
        let all = calls + puts
        let rows = all.map { (c: OptionContract) -> [Any] in
            [c.right == .call ? "C" : "P", RustCore.hex(c.strike), RustCore.hex(c.expiry.timeIntervalSince1970),
             Self.opt(c.bid), Self.opt(c.ask), Self.opt(c.last), Self.opt(c.sourceIV)]
        }
        var a: [String: Any] = ["underlying": RustCore.hex(underlying), "rate": RustCore.hex(rate), "carry": RustCore.hex(carry)]
        a["t"] = RustCore.hex(now.timeIntervalSince1970)
        a["contracts"] = rows
        guard let out = RustCore.call("optPrice", a)?["r"] as? [[Any]], out.count == all.count else { return }
        func fill(_ c: inout OptionContract, _ r: [Any]) {
            c.iv = RustCore.num(r[0])
            if let d = RustCore.num(r[1]), let g = RustCore.num(r[2]), let th = RustCore.num(r[3]), let v = RustCore.num(r[4]),
               let rho = RustCore.num(r[5]) {
                c.greeks = OptionGreeks(delta: d, gamma: g, theta: th, vega: v, rho: rho)
            }
            if let t = RustCore.num(r[6]) { c.theo = t }
        }
        for i in calls.indices { fill(&calls[i], out[i]) }
        for i in puts.indices { fill(&puts[i], out[calls.count + i]) }
    }

    private static func opt(_ x: Double?) -> Any { x.map(RustCore.hex) ?? NSNull() }

    /// Strike nearest the underlying.
    var atmStrike: Double? { strikes.min { abs($0 - underlying) < abs($1 - underlying) } }

    /// Volatility at the money (average of the call and put there).
    var atmIV: Double? {
        guard let k = atmStrike else { return nil }
        let v = [call(k)?.iv, put(k)?.iv].compactMap { $0 }
        return v.isEmpty ? nil : v.reduce(0, +) / Double(v.count)
    }
}

/// Which venue serves options for a chart symbol.
enum OptionVenue: Equatable {
    case yahoo(String)          // Yahoo ticker
    case deribit(String)        // BTC, ETH
    case futures(String)        // no chain; theoretical only
    case none

    /// option_chain.rs, with the base the crypto directory gives (it comes first).
    static func of(_ raw: String) -> OptionVenue {
        var a = RustCore.clock(Date())
        a["raw"] = raw
        a["dir"] = CryptoDirectory.shared.resolve(raw)?.base ?? NSNull()
        guard let r = RustCore.call("optVenue", a) else { return .none }
        let v = (r["value"] as? String) ?? ""
        switch r["kind"] as? String {
        case "yahoo": return .yahoo(v)
        case "deribit": return .deribit(v)
        case "futures": return .futures(v)
        default: return .none
        }
    }
}

actor OptionsProvider {
    static let shared = OptionsProvider()
    private var cache: [String: (Date, OptionChain)] = [:]

    /// The chain for one expiry (the nearest when nil). Cached for 60 seconds.
    func chain(_ symbol: String, expiry: Date?, rate: Double, maxAge: TimeInterval = 60) async throws -> OptionChain {
        let key = "\(symbol)|\(expiry.map { Int($0.timeIntervalSince1970) } ?? 0)"
        if let (t, c) = cache[key], Date().timeIntervalSince(t) < maxAge { return c }
        var c: OptionChain
        switch OptionVenue.of(symbol) {
        case .yahoo(let y):
            // A connected broker's chain (real-time, Settings → Data sources) first; Yahoo's otherwise.
            if let b = await BrokerHub.shared.optionChain(symbol, expiry: expiry, rate: rate) { cache[key] = (Date(), b); return b }
            c = try await yahoo(symbol, y, expiry: expiry, rate: rate)
        case .deribit(let cur): c = try await deribitChain(symbol, cur, expiry: expiry)
        case .futures:
            throw DataError.badResponse("No free source has futures options chains. Use Strategy to price legs from a volatility you set.")
        case .none: throw DataError.badResponse("\(SymbolMap.display(symbol)) has no listed options")
        }
        c.price()
        cache[key] = (Date(), c)
        return c
    }

    // MARK: Yahoo

    private func yahoo(_ symbol: String, _ y: String, expiry: Date?, rate: Double) async throws -> OptionChain {
        var comps = URLComponents(string: "https://query2.finance.yahoo.com/v7/finance/options/\(y)")!
        // Yahoo dates an expiry at 00:00 UTC of its day.
        if let e = expiry { comps.queryItems = [.init(name: "date", value: String(Int(Self.utcDay(e).timeIntervalSince1970)))] }
        let d = try await FinancialsProvider.shared.yahooData(comps)
        return try Self.parseYahoo(d, symbol: symbol, rate: rate, now: Date())
    }

    /// A Yahoo v7 options answer to a chain (not priced yet; option_chain.rs).
    static func parseYahoo(_ data: Data, symbol: String, rate: Double, now: Date) throws -> OptionChain {
        let a: [String: Any] = ["body": data.base64EncodedString(), "symbol": symbol, "rate": RustCore.hex(rate),
                                "t": RustCore.hex(now.timeIntervalSince1970)]
        return try RustOptions.chain(RustCore.call("optYahoo", a))
    }

    /// US equity options stop trading at 16:00 New York time on their expiry day (`utcMidnight`'s UTC date).
    static func closeOf(_ utcMidnight: Date) -> Date { RustOptions.day("closeOf", utcMidnight) }

    /// 16:00 New York on the New York day of `d`.
    static func closeOf(nyDay d: Date) -> Date { RustOptions.day("closeOfNy", d) }

    /// 00:00 UTC of the New York day of `d` (what Yahoo's `date` parameter wants).
    static func utcDay(_ d: Date) -> Date { RustOptions.day("utcDay", d) }

    // MARK: Deribit

    private func deribitChain(_ symbol: String, _ cur: String, expiry: Date?) async throws -> OptionChain {
        // chartizer-data's fetch (deribit_rows, kept 30 seconds there).
        let r = try await RustData.call("deribitBook", ["cur": cur])
        guard let body = (r["body"] as? String).flatMap({ Data(base64Encoded: $0) }) else { throw DataError.badResponse("Deribit options didn't load") }
        return try Self.parseDeribit(body, symbol: symbol, cur: cur, expiry: expiry, now: Date())
    }

    /// Deribit's book summary (`{"result": [rows]}`) to the chain of the expiry nearest `expiry` (the first one ahead
    /// of `now` when nil; option_chain.rs).
    static func parseDeribit(_ data: Data, symbol: String, cur: String, expiry: Date?, now: Date) throws -> OptionChain {
        var a: [String: Any] = ["body": data.base64EncodedString(), "symbol": symbol, "cur": cur, "t": RustCore.hex(now.timeIntervalSince1970)]
        a["expiry"] = expiry.map { RustCore.hex($0.timeIntervalSince1970) } ?? NSNull()
        return try RustOptions.chain(RustCore.call("optDeribit", a))
    }
}

/// Chains from the Rust core's answers (swift_options.rs: numbers as bit patterns).
enum RustOptions {
    static func day(_ op: String, _ d: Date) -> Date {
        let r = RustCore.call("optDay", ["op": op, "t": RustCore.hex(d.timeIntervalSince1970)])
        return RustCore.num(r?["r"]).map { Date(timeIntervalSince1970: $0) } ?? d
    }

    private static func date(_ v: Any?) -> Date { Date(timeIntervalSince1970: RustCore.num(v) ?? 0) }

    private static func contract(_ d: [String: Any]) -> OptionContract {
        OptionContract(id: (d["id"] as? String) ?? "", right: (d["right"] as? String) == "C" ? .call : .put,
                       strike: RustCore.num(d["strike"]) ?? 0, expiry: date(d["expiry"]),
                       bid: RustCore.num(d["bid"]), ask: RustCore.num(d["ask"]), last: RustCore.num(d["last"]),
                       change: RustCore.num(d["change"]), volume: (d["volume"] as? NSNumber)?.intValue,
                       openInterest: (d["openInterest"] as? NSNumber)?.intValue, sourceIV: RustCore.num(d["sourceIV"]))
    }

    /// `{"chain"}` or `{"failed"}` (thrown as the data error it is).
    static func chain(_ r: [String: Any]?) throws -> OptionChain {
        guard let r else { throw DataError.badResponse("Options didn't load") }
        guard let c = r["chain"] as? [String: Any] else { throw DataError.badResponse((r["failed"] as? String) ?? "Options didn't load") }
        let calls = ((c["calls"] as? [[String: Any]]) ?? []).map(contract)
        let puts = ((c["puts"] as? [[String: Any]]) ?? []).map(contract)
        let expiries = ((c["expiries"] as? [Any]) ?? []).map(date)
        return OptionChain(symbol: (c["symbol"] as? String) ?? "", underlying: RustCore.num(c["underlying"]) ?? 0, expiries: expiries,
                           expiry: date(c["expiry"]), calls: calls, puts: puts, source: (c["source"] as? String) ?? "",
                           asOf: date(c["asOf"]), rate: RustCore.num(c["rate"]) ?? 0, yield: RustCore.num(c["yield"]) ?? 0,
                           model: (c["model"] as? String) == "black76" ? .black76 : .bsm, multiplier: RustCore.num(c["multiplier"]) ?? 1)
    }
}

// MARK: - Strategies

enum LegKind: String, Codable, CaseIterable, Sendable {
    case call = "C", put = "P", underlying = "U"
    var right: OptionRight? { self == .call ? .call : self == .put ? .put : nil }
    var name: String { self == .call ? "Call" : self == .put ? "Put" : "Shares" }
}

struct OptionLeg: Codable, Hashable, Identifiable, Sendable {
    var id = UUID()
    var kind: LegKind
    var quantity: Int               // + long, − short (contracts; shares for the underlying)
    var strike: Double              // the entry price for the underlying
    var expiry: Date
    var price: Double               // paid (long) or received (short), per share / coin
    var iv: Double
}

/// The payoff chart's zoom: the price range shown, and the P&L range when the user scaled that axis (else it fits).
struct PayoffView: Codable, Hashable, Sendable {
    var lo: Double
    var hi: Double
    var pnlLo: Double?
    var pnlHi: Double?

    /// At least 0.5% of spot wide, at most 20× spot, never below zero (options.rs).
    static func clamped(_ lo: Double, _ hi: Double, spot: Double, pnlLo: Double? = nil, pnlHi: Double? = nil) -> PayoffView {
        let o: (Double?) -> Any = { $0.map(RustCore.hex) ?? NSNull() }
        let a: [String: Any] = ["op": "clamped", "lo": RustCore.hex(lo), "hi": RustCore.hex(hi), "spot": RustCore.hex(spot), "pl": o(pnlLo), "ph": o(pnlHi)]
        return PayoffMath.view(RustCore.call("optPayoff", a)) ?? PayoffView(lo: lo, hi: hi, pnlLo: pnlLo, pnlHi: pnlHi)
    }
}

struct OptionStrategy: Codable, Hashable, Identifiable, Sendable {
    var id = UUID()
    /// Payoff chart zoom (nil: fit the strikes and spot). Saved with the strategy.
    var view: PayoffView?
    var name = "Strategy"
    var symbol: String
    var legs: [OptionLeg] = []
    var multiplier = 100.0
    var model: OptionModel = .bsm
    var rate = Defaults.optionRate
    var yield = 0.0
    var created = Date()
}

struct StrategyAnalysis: Sendable {
    var cost: Double                // > 0 debit, < 0 credit
    var maxProfit: Double?          // nil: unlimited
    var maxLoss: Double?            // nil: unlimited (as a negative number otherwise)
    var breakevens: [Double]
    var probProfit: Double?
    var greeks: OptionGreeks        // position greeks (× multiplier and quantity)
    var expiry: Date?               // first option expiry: "at expiry" is valued there
    var prices: [Double]
    var atExpiry: [Double]
    var atDate: [Double]
    /// The builder's figures (title, value, color) and the line under them, as the core writes them.
    var rows: [Row] = []
    var note = ""
    struct Row: Hashable, Sendable { var title: String, value: String, color: String? }
}

/// The Options window's words (options_view.rs `words`).
enum OptionWords {
    private static let table = RustCore.call("optWords", ["phone": Platform.phoneIdiom]) ?? [:]
    static func w(_ k: String) -> String { table[k] as? String ?? k }
    /// The Add Leg menu: title, kind, quantity (shares: one contract's worth).
    static func addLegs(multiplier: Double) -> [(title: String, kind: LegKind, quantity: Int)] {
        let items = RustCore.call("optWords", ["multiplier": multiplier])?["addLegItems"] as? [[Any]] ?? []
        return items.compactMap { i in
            guard i.count == 4, let t = i[1] as? String, let k = (i[2] as? String).flatMap(LegKind.init(rawValue:)), let q = i[3] as? Int else { return nil }
            return (t, k, q)
        }
    }
    static func strikes(_ n: Int) -> String { RustCore.call("optText", ["strikes": n])?["r"] as? String ?? "" }
    static func shift(_ v: Double) -> String { RustCore.call("optText", ["shift": v])?["r"] as? String ?? "" }
}

extension OptionStrategy {
    var firstExpiry: Date? { legs.filter { $0.kind != .underlying }.map(\.expiry).min() }

    /// Value of the position per unit at underlying `s` on `date` (legs past expiry at intrinsic value).
    func value(at s: Double, on date: Date, ivShift: Double = 0) -> Double {
        RustCore.num(RustCore.strategyEval(self, "value", s: s, date: date, shift: ivShift)) ?? .nan
    }

    var entryCost: Double { RustCore.num(RustCore.strategyEval(self, "entryCost")) ?? .nan }

    func pnl(at s: Double, on date: Date, ivShift: Double = 0) -> Double {
        RustCore.num(RustCore.strategyEval(self, "pnl", s: s, date: date, shift: ivShift)) ?? .nan
    }

    /// Position greeks now (or on `date`) at `spot`.
    func greeks(spot: Double, on date: Date = Date(), ivShift: Double = 0) -> OptionGreeks {
        guard let g = RustCore.strategyEval(self, "greeks", s: spot, date: date, shift: ivShift) as? [Any], g.count == 5 else { return OptionGreeks() }
        let v = g.compactMap(RustCore.num)
        return v.count == 5 ? OptionGreeks(delta: v[0], gamma: v[1], theta: v[2], vega: v[3], rho: v[4]) : OptionGreeks()
    }

    /// P&L curves at the first expiry and on `date`, max profit / loss, breakevens and the chance of a profit at
    /// expiry (log-normal at the legs' average volatility).
    func analyze(spot: Double, date: Date = Date(), ivShift: Double = 0, range: ClosedRange<Double>? = nil, points: Int = 241) -> StrategyAnalysis {
        RustCore.analyze(self, spot: spot, date: date, ivShift: ivShift, range: range, points: points)
            ?? StrategyAnalysis(cost: 0, maxProfit: nil, maxLoss: nil, breakevens: [], probProfit: nil, greeks: OptionGreeks(),
                                expiry: firstExpiry, prices: [], atExpiry: [], atDate: [])
    }
}

/// Ready-made strategies built around the money of a chain, in groups (the Strategies menu and `list_strategy_presets`).
enum StrategyPreset: String, CaseIterable, Identifiable {
    // Single legs
    case longCall = "Long Call", longPut = "Long Put", shortCall = "Short Call", shortPut = "Short Put (Cash-Secured)"
    // With shares
    case coveredCall = "Covered Call", protectivePut = "Protective Put", collar = "Collar"
    // Vertical spreads
    case bullCall = "Bull Call Spread", bearPut = "Bear Put Spread", bullPut = "Bull Put Spread (Credit)", bearCall = "Bear Call Spread (Credit)"
    // Volatility
    case straddle = "Long Straddle", strangle = "Long Strangle", shortStraddle = "Short Straddle", shortStrangle = "Short Strangle"
    case strip = "Strip", strap = "Strap"
    // Butterflies and condors
    case ironCondor = "Iron Condor", reverseIronCondor = "Reverse Iron Condor", ironButterfly = "Iron Butterfly"
    case butterfly = "Call Butterfly", putButterfly = "Put Butterfly", brokenWing = "Broken-Wing Butterfly", condor = "Call Condor"
    // Ratios
    case callRatio = "Call Ratio Spread", putRatio = "Put Ratio Spread", callBackspread = "Call Backspread", putBackspread = "Put Backspread"
    // Synthetics and combos
    case syntheticLong = "Synthetic Long", syntheticShort = "Synthetic Short", riskReversal = "Risk Reversal", jadeLizard = "Jade Lizard"
    // Time spreads
    case calendar = "Call Calendar", putCalendar = "Put Calendar", diagonal = "Call Diagonal"
    var id: String { rawValue }

    /// The core's table (presets.rs), read once.
    private struct Row { let group: String, view: String, blurb: String, legs: [(LegKind, Int, Int, Bool, Double?)] }
    private static let table: (rows: [String: Row], order: [String], groups: [String]) = {
        guard let r = RustCore.call("optPresets", [:]), let list = r["presets"] as? [[String: Any]] else { return ([:], [], []) }
        var rows: [String: Row] = [:]
        var order: [String] = []
        for p in list {
            guard let name = p["name"] as? String, let raw = p["legs"] as? [[Any]] else { continue }
            let legs = raw.compactMap { (l: [Any]) -> (LegKind, Int, Int, Bool, Double?)? in
                guard l.count == 5, let k = (l[0] as? String).flatMap(LegKind.init(rawValue:)), let q = l[1] as? Int, let off = l[2] as? Int,
                      let later = l[3] as? Bool else { return nil }
                return (k, q, off, later, RustCore.num(l[4]))
            }
            rows[name] = Row(group: (p["group"] as? String) ?? "", view: (p["view"] as? String) ?? "", blurb: (p["blurb"] as? String) ?? "", legs: legs)
            order.append(name)
        }
        return (rows, order, (r["groups"] as? [String]) ?? [])
    }()
    private var row: Row? { Self.table.rows[rawValue] }

    static let groups: [(String, [StrategyPreset])] = table.groups.map { g in
        (g, table.order.compactMap { n in table.rows[n]?.group == g ? StrategyPreset(rawValue: n) : nil })
    }
    var group: String { row?.group ?? "" }

    /// Market view, for the menu icon.
    var icon: String {
        switch row?.view {
        case "Bullish": "arrow.up.right"
        case "Bearish": "arrow.down.right"
        case "BigMove": "arrow.up.and.down"
        case "Range": "arrow.left.and.right"
        case "Hedge": "shield"
        default: "calendar"
        }
    }

    /// One line: what it is for.
    var blurb: String { row?.blurb ?? "" }

    /// Legs: kind, quantity, strike offset in strike steps from the money, use a later expiry, and the target delta
    /// (absolute) used to pick the strike instead of the offset when the chain has greeks and width is 1.
    var legs: [(LegKind, Int, Int, Bool, Double?)] { row?.legs ?? [] }
    /// Without the target deltas (older callers).
    var shape: [(LegKind, Int, Int, Bool)] { legs.map { ($0.0, $0.1, $0.2, $0.3) } }

    /// By name: exact ("Iron Condor", "iron_condor"), then a prefix, then without "long " (presets.rs).
    static func named(_ s: String) -> StrategyPreset? {
        (RustCore.call("optNamed", ["s": s])?["r"] as? String).flatMap(StrategyPreset.init(rawValue:))
    }
}

// MARK: - Saved strategies (strategies.json)

/// The file's model is strategies.rs in the Rust core: it reads the file as Swift's decoder did and writes the text.
enum StrategiesFile {
    static var url: URL { LocalWatchlists.url.deletingLastPathComponent().appendingPathComponent("strategies.json") }
    static func load() -> [OptionStrategy] { UserFile.read(url).map(decode) ?? [] }

    /// The strategies in a file's contents (none when it can't be read).
    static func decode(_ d: Data) -> [OptionStrategy] {
        guard let t = RustCore.call("strategiesLoad", ["text": String(decoding: d, as: UTF8.self)])?["text"] as? String else { return [] }
        return list(t) ?? []
    }

    static func list(_ text: String) -> [OptionStrategy]? {
        let dec = JSONDecoder(); dec.dateDecodingStrategy = .iso8601
        return try? dec.decode([OptionStrategy].self, from: Data(text.utf8))
    }

    static func encoded<T: Encodable>(_ v: T) -> String? {
        let enc = JSONEncoder(); enc.dateEncodingStrategy = .iso8601
        return (try? enc.encode(v)).map { String(decoding: $0, as: UTF8.self) }
    }

    static func text(_ s: [OptionStrategy]) -> String? {
        encoded(s).flatMap { RustCore.call("strategiesText", ["list": $0])?["text"] as? String }
    }

    static func save(_ s: [OptionStrategy]) {
        guard let t = text(s) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        UserFile.write(Data(t.utf8), to: url)
    }

    /// Store.saveStrategy's change to `saved` (strategies.rs `save_as`): replaces the one with that name and symbol
    /// (keeping its id) or adds it with `id`. Returns the strategy as saved.
    static func save(_ strategy: OptionStrategy, name: String, created: Date, id: UUID, in saved: inout [OptionStrategy]) -> OptionStrategy? {
        guard let l = encoded(saved), let s = encoded(strategy), let c = encoded([created]).map({ String($0.dropFirst(2).dropLast(2)) }),
              let r = RustCore.call("strategySave", ["list": l, "strategy": s, "name": name, "created": c, "id": id.uuidString]),
              let nl = (r["list"] as? String).flatMap(list), let st = (r["strategy"] as? String).flatMap({ list("[" + $0 + "]") })?.first else { return nil }
        saved = nl
        return st
    }
}

// MARK: - Store

/// Option columns of the chain, in the user's order (prefs.json "options.columns").
enum OptionColumn: String, CaseIterable, Identifiable, Codable {
    case bid, ask, mid, last, change, volume, openInterest = "oi", iv, delta, gamma, theta, vega, rho, theo
    var id: String { rawValue }
    var title: String { Self.titles[rawValue] ?? rawValue }
    private static let titles = RustCore.call("optWords", [:])?["columnTitles"] as? [String: String] ?? [:]
}

@MainActor @Observable
final class OptionsState {
    var chain: OptionChain?
    var expiry: Date?
    var loading = false
    var error: String?
    var strategy = OptionStrategy(symbol: "")
    var saved: [OptionStrategy] = StrategiesFile.load()
    var daysForward = 0.0            // the "now" curve's date, in days from today
    var ivShift = 0.0                // −0.5…+0.5
    var spotOverride: Double?        // futures: no chain, the chart's last price
    var defaultIV = 0.3
    /// Phone: the chain shows the greeks instead of the prices.
    var phoneGreeks = false

    var spot: Double { chain?.underlying ?? spotOverride ?? 0 }
    /// Phones get their own, shorter column set (three a side fit the screen).
    static let columnsKey = Platform.isPhone ? "options.columns.phone" : "options.columns"
    static let defaultColumns = Platform.isPhone ? Defaults.optionColumnsPhone : Defaults.optionColumns
    var columns: [OptionColumn] {
        get {
            if Platform.isPhone, phoneGreeks { return Defaults.optionColumnsPhoneGreeks }
            return LocalPrefs.shared.strings(Self.columnsKey).compactMap(OptionColumn.init(rawValue:))
        }
        set { LocalPrefs.shared.set(newValue.map(\.rawValue), forKey: Self.columnsKey); colsVersion += 1 }
    }
    var strikeCount: Int {
        get { _ = colsVersion; return LocalPrefs.shared.int("options.strikes") }
        set { LocalPrefs.shared.set(newValue, forKey: "options.strikes"); colsVersion += 1 }
    }
    var allStrikes: Bool {
        get { _ = colsVersion; return LocalPrefs.shared.bool("options.allStrikes") }
        set { LocalPrefs.shared.set(newValue, forKey: "options.allStrikes"); colsVersion += 1 }
    }
    var twoSidedOnly: Bool {
        get { _ = colsVersion; return LocalPrefs.shared.bool("options.twoSided") }
        set { LocalPrefs.shared.set(newValue, forKey: "options.twoSided"); colsVersion += 1 }
    }
    var strategyWidth: Double {
        get { _ = colsVersion; return LocalPrefs.shared.double("options.strategyWidth") }
        set { LocalPrefs.shared.set(newValue, forKey: "options.strategyWidth"); colsVersion += 1 }
    }
    /// Increases with each chain request: an answer that arrives after a newer request is dropped.
    var requestSeq = 0
    private var colsVersion = 0
    var evaluationDate: Date { Date().addingTimeInterval(daysForward * 86400) }

    func analysis() -> StrategyAnalysis? {
        guard !strategy.legs.isEmpty, spot > 0 else { return nil }
        return strategy.analyze(spot: spot, date: evaluationDate, ivShift: ivShift, range: strategy.view.map { $0.lo...$0.hi })
    }

    /// Sets the payoff zoom on the strategy, and on its saved copy (strategies.json) when it is a saved one.
    func setPayoffView(_ v: PayoffView?) {
        guard strategy.view != v else { return }
        strategy.view = v
        if let i = saved.firstIndex(where: { $0.id == strategy.id }) { saved[i].view = v; persistSoon() }
    }
    private var persistTask: Task<Void, Never>?
    private func persistSoon() {
        persistTask?.cancel()
        persistTask = Task { try? await Task.sleep(for: .milliseconds(500)); if !Task.isCancelled { persist() } }
    }

    func persist() { StrategiesFile.save(saved) }
}

extension Store {
    /// Annual risk-free rate: the 13-week T-bill (^IRX), else the default.
    func riskFreeRate() async -> Double {
        if let b = try? await BarCache.shared.bars("^IRX", .d1, maxAge: 3600, provider: dataProvider), let last = b.last?.close, last > 0, last < 20 {
            return last / 100
        }
        return Defaults.optionRate
    }

    /// Loads the chain of the chart's symbol (or `symbol`) for an expiry.
    func loadOptionChain(symbol: String? = nil, expiry: Date? = nil, force: Bool = false) async {
        let o = options
        guard let sym = symbol ?? selectedSymbol else { return }
        o.requestSeq += 1
        let seq = o.requestSeq
        o.loading = true; o.error = nil
        defer { if seq == o.requestSeq { o.loading = false } }
        // The expiry asked for is the chosen one from now on: its pill is marked at once, and a refresh that starts
        // while it loads asks for it too (a refresh used to ask for the old expiry and win, so the first click on a
        // pill seemed to do nothing).
        if let expiry { o.expiry = expiry }
        if o.strategy.symbol != sym { o.strategy = OptionStrategy(symbol: sym); o.daysForward = 0; o.ivShift = 0 }
        if case .futures = OptionVenue.of(sym) {
            o.chain = nil
            let b = try? await BarCache.shared.bars(sym, .d1, maxAge: 60, provider: dataProvider)
            o.spotOverride = b?.last?.close
            o.strategy.model = .black76; o.strategy.multiplier = SymbolMap.futuresMultiplier(sym)
            o.strategy.rate = await riskFreeRate()
            if let b, let hv = Self.realizedVol(b) { o.defaultIV = hv }
            o.error = OptionWords.w("noChain")
            return
        }
        do {
            let rate = await riskFreeRate()
            var want = expiry ?? o.expiry.flatMap { e in o.chain?.symbol == sym ? e : nil }
            var c = try await OptionsProvider.shared.chain(sym, expiry: want, rate: rate, maxAge: force ? 0 : 60)
            if want == nil, let target = c.expiries.min(by: { abs(OptionDays.dteValue($0) - Defaults.optionDays) < abs(OptionDays.dteValue($1) - Defaults.optionDays) }),
               target != c.expiry {
                // First look at a symbol: the expiry nearest a month out, not this week's.
                want = target
                c = try await OptionsProvider.shared.chain(sym, expiry: target, rate: rate, maxAge: force ? 0 : 60)
            }
            // A newer request (another expiry clicked meanwhile) wins.
            guard seq == o.requestSeq else { return }
            o.chain = c; o.expiry = c.expiry; o.spotOverride = nil
            o.strategy.model = c.model; o.strategy.multiplier = c.multiplier; o.strategy.rate = c.rate; o.strategy.yield = c.yield
            if let v = c.atmIV { o.defaultIV = v }
        } catch {
            guard seq == o.requestSeq else { return }
            o.chain = nil; o.error = error.localizedDescription
        }
    }

    /// Adds a leg from the chain: buy at the ask, sell at the bid (the mid when that side is empty).
    func addOptionLeg(_ c: OptionContract, quantity: Int) {
        let o = options
        o.strategy.legs = StrategyBuild.addingOptionLeg(o.strategy.legs, c, quantity: quantity, defaultIV: o.defaultIV)
    }

    /// A leg priced by the model (futures, or a strike or expiry not in the loaded chain).
    func addTheoreticalLeg(_ kind: LegKind, quantity: Int, strike: Double, expiry: Date, iv: Double? = nil) {
        let o = options
        o.strategy.legs = StrategyBuild.addingTheoreticalLeg(o.strategy, chain: o.chain, kind, quantity: quantity, strike: strike,
                                                             expiry: expiry, iv: iv, spot: o.spot, defaultIV: o.defaultIV, now: Date())
    }

    /// Builds a preset around the money of the loaded chain (or the futures price).
    func applyPreset(_ p: StrategyPreset, width: Int = 1) async {
        let o = options
        let sym = o.strategy.symbol.isEmpty ? (selectedSymbol ?? "") : o.strategy.symbol
        var s = OptionStrategy(symbol: sym)
        s.model = o.strategy.model; s.multiplier = o.strategy.multiplier; s.rate = o.strategy.rate; s.yield = o.strategy.yield
        s.name = p.rawValue
        o.strategy = s
        var nextChain: OptionChain?
        if let c = o.chain, let ne = StrategyBuild.laterExpiry(p, c) {
            nextChain = try? await OptionsProvider.shared.chain(sym, expiry: ne, rate: s.rate)
        }
        o.strategy.legs = StrategyBuild.presetLegs(p, s, chain: o.chain, next: nextChain, spot: o.spot, defaultIV: o.defaultIV,
                                                   width: width, now: Date())
    }

    /// Annualized volatility of the last 30 daily closes (the volatility futures legs start from).
    static func realizedVol(_ bars: [Bar]) -> Double? { StrategyBuild.realizedVol(bars.map(\.close)) }

    static func niceStep(_ x: Double) -> Double { StrategyBuild.niceStep(x) }

    func saveStrategy(name: String) {
        let o = options
        var saved = o.saved
        guard let s = StrategiesFile.save(o.strategy, name: name, created: Date(), id: UUID(), in: &saved) else { return }
        o.saved = saved
        o.strategy = s
        o.persist()
    }

    func deleteStrategy(_ id: UUID) {
        options.saved.removeAll { $0.id == id }; options.persist()
    }

    func loadStrategy(_ s: OptionStrategy) async {
        if selectedSymbol != s.symbol { selectedSymbol = s.symbol }
        let exp = s.legs.filter { $0.kind != .underlying }.map(\.expiry).min()
        await loadOptionChain(symbol: s.symbol, expiry: exp)
        options.strategy = s
    }
}

/// The strategy builder's logic: legs from the chain or the model, presets, strike lists (options_view.rs). Without an
/// answer from the core the legs stay as they were. "Same expiry" is the core's: the same New York day.
enum StrategyBuild {
    /// A contract as swift_options.rs reads it: right, strike, expiry, bid, ask, last, source IV, IV, greeks, theo,
    /// change, volume, open interest.
    static func contractRow(_ c: OptionContract) -> [Any] {
        let g: Any = c.greeks.map { [RustCore.hex($0.delta), RustCore.hex($0.gamma), RustCore.hex($0.theta), RustCore.hex($0.vega), RustCore.hex($0.rho)] } ?? NSNull()
        let o: (Double?) -> Any = { $0.map(RustCore.hex) ?? NSNull() }
        let i: (Int?) -> Any = { $0.map { $0 as Any } ?? NSNull() }
        return [c.right == .call ? "C" : "P", RustCore.hex(c.strike), RustCore.hex(c.expiry.timeIntervalSince1970), o(c.bid), o(c.ask), o(c.last),
                o(c.sourceIV), o(c.iv), g, o(c.theo), o(c.change), i(c.volume), i(c.openInterest)]
    }

    static func chainJSON(_ c: OptionChain?) -> Any {
        guard let c else { return NSNull() }
        var d: [String: Any] = ["symbol": c.symbol, "underlying": RustCore.hex(c.underlying), "expiry": RustCore.hex(c.expiry.timeIntervalSince1970)]
        d["expiries"] = c.expiries.map { RustCore.hex($0.timeIntervalSince1970) }
        d["calls"] = c.calls.map(contractRow)
        d["puts"] = c.puts.map(contractRow)
        d["rate"] = RustCore.hex(c.rate); d["yield"] = RustCore.hex(c.yield)
        d["model"] = c.model.rawValue; d["multiplier"] = RustCore.hex(c.multiplier)
        return d
    }

    private static func leg(_ v: Any?) -> OptionLeg? {
        guard let d = v as? [String: Any], let kind = (d["kind"] as? String).flatMap(LegKind.init(rawValue:)), let q = d["q"] as? Int,
              let k = RustCore.num(d["k"]), let e = RustCore.num(d["e"]), let p = RustCore.num(d["p"]), let iv = RustCore.num(d["iv"]) else { return nil }
        return OptionLeg(kind: kind, quantity: q, strike: k, expiry: Date(timeIntervalSince1970: e), price: p, iv: iv)
    }

    private static func legs(_ v: Any?) -> [OptionLeg]? {
        guard let list = v as? [Any] else { return nil }
        let out = list.compactMap(leg)
        return out.count == list.count ? out : nil
    }

    /// The core's legs after an edit, keeping the ids of the legs that were there.
    private static func edited(_ r: [String: Any]?, _ old: [OptionLeg]) -> [OptionLeg] {
        guard let r, var out = legs(r["legs"]), let e = r["edit"] as? [Any], let what = e.first as? String else { return old }
        var ids = old.map(\.id)
        if what == "removed", let i = e.last as? Int, ids.indices.contains(i) { ids.remove(at: i) }
        for i in out.indices where i < ids.count { out[i].id = ids[i] }
        return out
    }

    static func addingOptionLeg(_ legs0: [OptionLeg], _ c: OptionContract, quantity: Int, defaultIV: Double) -> [OptionLeg] {
        var s = OptionStrategy(symbol: "")
        s.legs = legs0
        let a: [String: Any] = ["strategy": RustCore.strategyJSON(s), "contract": contractRow(c), "q": quantity, "iv": RustCore.hex(defaultIV)]
        return edited(RustCore.call("optAddLeg", a), legs0)
    }

    static func addingTheoreticalLeg(_ s: OptionStrategy, chain: OptionChain?, _ kind: LegKind, quantity: Int, strike: Double, expiry: Date,
                                     iv: Double?, spot: Double, defaultIV: Double, now: Date) -> [OptionLeg] {
        var a: [String: Any] = ["strategy": RustCore.strategyJSON(s), "chain": chainJSON(chain), "kind": kind.rawValue, "q": quantity]
        a["k"] = RustCore.hex(strike); a["e"] = RustCore.hex(expiry.timeIntervalSince1970)
        a["iv"] = iv.map(RustCore.hex) ?? NSNull()
        a["spot"] = RustCore.hex(spot); a["div"] = RustCore.hex(defaultIV)
        a["t"] = RustCore.hex(now.timeIntervalSince1970)
        return edited(RustCore.call("optTheoLeg", a), s.legs)
    }

    /// The expiry a preset's later legs (calendars, diagonals) use: two after the chain's (the last when fewer).
    static func laterExpiry(_ p: StrategyPreset, _ c: OptionChain) -> Date? {
        guard p.shape.contains(where: { $0.3 }) else { return nil }
        let r = RustCore.call("optLater", ["name": p.rawValue, "chain": chainJSON(c)])
        return RustCore.num(r?["r"]).map { Date(timeIntervalSince1970: $0) }
    }

    /// The legs of preset `p` around the money (`s`: the new strategy's pricing settings, no legs).
    static func presetLegs(_ p: StrategyPreset, _ s: OptionStrategy, chain: OptionChain?, next: OptionChain?, spot: Double,
                           defaultIV: Double, width: Int, now: Date) -> [OptionLeg] {
        var a: [String: Any] = ["name": p.rawValue, "strategy": RustCore.strategyJSON(s), "chain": chainJSON(chain), "next": chainJSON(next)]
        a["spot"] = RustCore.hex(spot); a["div"] = RustCore.hex(defaultIV); a["width"] = width
        a["t"] = RustCore.hex(now.timeIntervalSince1970)
        return legs(RustCore.call("optPresetLegs", a)?["legs"]) ?? s.legs
    }

    static func realizedVol(_ closes: [Double]) -> Double? {
        RustCore.num(RustCore.call("optNum", ["op": "realizedVol", "closes": RustCore.enc(closes)])?["r"])
    }

    static func niceStep(_ x: Double) -> Double {
        RustCore.num(RustCore.call("optNum", ["op": "niceStep", "x": RustCore.hex(x)])?["r"]) ?? 1
    }

    /// Round strikes around `k` for a leg without a chain (futures).
    static func roundStrikes(around k: Double, spot: Double) -> [Double] {
        let r = RustCore.call("optNum", ["op": "roundStrikes", "k": RustCore.hex(k), "spot": RustCore.hex(spot)])
        return RustCore.dec(r?["r"]) ?? []
    }

    /// Leg `l` moved to strike `k`: the chain's fill when it lists that contract, else the model's price.
    static func settingStrike(_ l: OptionLeg, _ k: Double, _ s0: OptionStrategy, chain: OptionChain?, spot: Double, now: Date) -> OptionLeg {
        var s = s0
        s.legs = [l]
        var a: [String: Any] = ["strategy": RustCore.strategyJSON(s), "k": RustCore.hex(k), "chain": chainJSON(chain), "spot": RustCore.hex(spot)]
        a["t"] = RustCore.hex(now.timeIntervalSince1970)
        guard var out = leg(RustCore.call("optSetStrike", a)?["leg"]) else { return l }
        out.id = l.id
        return out
    }

    /// A leg's quantity after the − / + buttons: steps of 100 shares or 1 contract, skipping 0.
    static func bumped(_ quantity: Int, _ kind: LegKind, by d: Int) -> Int {
        (RustCore.call("optNum", ["op": "bump", "q": quantity, "kind": kind.rawValue, "d": d])?["r"] as? Int) ?? quantity
    }

    /// Where "Add Leg" puts an at-the-money leg: the chain's ATM strike (round ~1% steps without one) and expiry.
    static func atmTarget(_ kind: LegKind, chain: OptionChain?, _ s: OptionStrategy, spot: Double, now: Date) -> (strike: Double, expiry: Date) {
        let a: [String: Any] = ["kind": kind.rawValue, "chain": chainJSON(chain), "strategy": RustCore.strategyJSON(s), "spot": RustCore.hex(spot),
                                "t": RustCore.hex(now.timeIntervalSince1970)]
        let r = RustCore.call("optAtm", a)
        let e = RustCore.num(r?["e"]) ?? now.addingTimeInterval(30 * 86400).timeIntervalSince1970
        return (RustCore.num(r?["k"]) ?? spot, Date(timeIntervalSince1970: e))
    }
}

/// Expiry dates as shown and passed around: YYYY-MM-DD in New York time, and days left.
enum OptionDays {
    static let nyDay: DateFormatter = {
        let f = DateFormatter(); f.dateFormat = "yyyy-MM-dd"; f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = TimeZone(identifier: "America/New_York"); return f
    }()

    static func day(_ d: Date) -> String { RustCore.optionDays("day", d) as? String ?? nyDay.string(from: d) }
    static func dteValue(_ d: Date) -> Double { d.timeIntervalSinceNow / 86400 }
    /// Days to expiry: calendar days from today to the expiry date, both in New York time (Dec 12 → Jan 8 is 27).
    static func dte(_ d: Date, from now: Date = Date()) -> Int { (RustCore.optionDays("dte", d, now: now) as? NSNumber)?.intValue ?? 0 }
    /// "Jan 8 '27": the expiry as shown in the app (always with the year, so contracts a year apart don't look alike).
    static func label(_ d: Date) -> String { RustCore.optionDays("label", d) as? String ?? day(d) }
    static func year(_ d: Date) -> Int { (RustCore.optionDays("year", d) as? NSNumber)?.intValue ?? 0 }
    /// "Same expiry": the same New York calendar day (the core's rule on every platform, whatever the device's zone).
    static func sameDay(_ a: Date, _ b: Date) -> Bool { day(a) == day(b) }
}
