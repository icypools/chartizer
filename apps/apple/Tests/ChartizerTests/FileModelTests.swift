import XCTest
@testable import Chartizer

/// The saved-file models (watchlists, layouts, portfolios, themes, strategies, sync merge) run in the Rust core. Each
/// area's answers on broad inputs (the existing fixtures, edge cases: unknown keys, empty and missing files, odd names)
/// must equal what the Swift code gave before it was deleted, recorded as digests in fixtures/file-models.
/// `RECORD_FILE_MODELS=1` with FileModelsLegacyTests (the Swift code, while it existed) wrote them.
protocol WatchlistEngine {
    func load(_ text: String) -> String
    func save(_ lists: [Watchlist], _ selected: UUID?) -> String
    func edit(_ list: Watchlist, _ op: [String: Any]) -> [String]
    func apply(_ lists: inout [Watchlist], _ selected: inout UUID?, _ op: [String: Any]) -> String?
}

struct RustWatchlists: WatchlistEngine {
    func load(_ text: String) -> String {
        guard let l = LocalWatchlists.decode(Data(text.utf8)) else { return "nil" }
        return save(l.lists, l.selected)
    }
    func save(_ lists: [Watchlist], _ selected: UUID?) -> String { LocalWatchlists.text(lists, selected: selected) ?? "?" }
    func edit(_ list: Watchlist, _ op: [String: Any]) -> [String] { var w = list; w.apply(op); return w.symbols }
    func apply(_ lists: inout [Watchlist], _ selected: inout UUID?, _ op: [String: Any]) -> String? {
        Watchlist.apply(op, lists: &lists, selected: &selected)
    }
}

enum WatchlistCases {
    static func describe(_ lists: [Watchlist], _ selected: UUID?) -> String {
        lists.map { "\($0.id.uuidString)|\($0.name)|\($0.symbols.joined(separator: "\u{1F}"))" }.joined(separator: "\n") + "\nsel=\(selected?.uuidString ?? "nil")"
    }

    static func fileTexts(_ r: inout SeededRNG) -> [String] {
        let a = UUID(uuidString: "11111111-2222-4333-8444-555555555555")!
        var out = [
            "", "{}", "[]", "null", "not json", "{\"version\":1,\"watchlists\":[]}",
            "{\"version\":1,\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"One\",\"symbols\":[\"SPY\"]}]}",
            "{\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"No version\",\"symbols\":[]}]}",
            "{\"version\":\"1\",\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"x\",\"symbols\":[]}]}",
            "{\"version\":1.0,\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"x\",\"symbols\":[]}]}",
            "{\"version\":2,\"extra\":{\"k\":[1,2]},\"watchlists\":[{\"id\":\"\(a.uuidString.lowercased())\",\"name\":\"lower id\",\"symbols\":[\"A\"],\"color\":\"red\"}],\"selectedListID\":\"\(a.uuidString.lowercased())\"}",
            "{\"version\":1,\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"x\",\"symbols\":[]}],\"selectedListID\":null}",
            "{\"version\":1,\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"x\",\"symbols\":[]}],\"selectedListID\":\"bogus\"}",
            "{\"version\":1,\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"x\",\"symbols\":[]}],\"selectedListID\":5}",
            "{\"version\":1,\"watchlists\":[{\"id\":\"L1\",\"name\":\"bad id\",\"symbols\":[]}]}",
            "{\"version\":1,\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"symbols\":[]}]}",
            "{\"version\":1,\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"x\",\"symbols\":[1]}]}",
            "{\"version\":1,\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"x\",\"symbols\":null}]}",
            "{\"version\":true,\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"x\",\"symbols\":[]}]}",
            "{\"version\":1,\"watchlists\":[{\"id\":\"\(a.uuidString)\",\"name\":\"esc \\u00e9 \\/ \\\"\",\"symbols\":[\"\\u0001\"]}]}",
        ]
        if let d = try? Data(contentsOf: URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../../core/golden/sync.json")),
           let s = String(data: d, encoding: .utf8) { out.append(s) }
        for _ in 0..<60 {
            let lists = FileFixtures.watchlists(&r)
            let enc = JSONEncoder(); enc.outputFormatting = Bool.random(using: &r) ? [.prettyPrinted] : [.sortedKeys]
            struct F: Codable { var version = 1; var watchlists: [Watchlist]; var selectedListID: UUID? }
            let sel: UUID? = [nil, lists.first?.id, FileFixtures.uuid(&r)].randomElement(using: &r)!
            if let d = try? enc.encode(F(watchlists: lists, selectedListID: sel)) { out.append(String(decoding: d, as: UTF8.self)) }
        }
        return out
    }

    static func ops(_ lists: [Watchlist], _ r: inout SeededRNG) -> [String: Any] {
        let names = FileFixtures.oddNames, ticks = FileFixtures.tickers
        let ids = lists.map(\.id.uuidString) + [Watchlist.portfoliosID.uuidString, UUID(uuidString: "00000000-0000-4000-8000-000000000000")!.uuidString]
        let syms = lists.flatMap(\.symbols) + ticks
        let secs = lists.flatMap { $0.symbols.filter { $0.hasPrefix("###") }.map { String($0.dropFirst(3)) } } + ["STOCKS", "NOPE", ""]
        switch Int.random(in: 0..<17, using: &r) {
        case 0: return ["op": "addSymbol", "raw": syms.randomElement(using: &r)!]
        case 1: return ["op": "add", "raw": syms.randomElement(using: &r)!, "section": Bool.random(using: &r) ? secs.randomElement(using: &r)! : NSNull()]
        case 2: return ["op": "addToList", "raw": syms.randomElement(using: &r)!, "list": ids.randomElement(using: &r)!, "section": Bool.random(using: &r) ? secs.randomElement(using: &r)! : NSNull()]
        case 3: return ["op": "remove", "symbol": syms.randomElement(using: &r)!]
        case 4: return ["op": "moveRows", "from": (0..<Int.random(in: 0...3, using: &r)).map { _ in Int.random(in: 0...9, using: &r) }, "to": Int.random(in: 0...9, using: &r)]
        case 5: return ["op": "addList", "name": names.randomElement(using: &r)!, "id": FileFixtures.uuid(&r).uuidString]
        case 6: return ["op": "moveList", "id": ids.randomElement(using: &r)!, "by": Int.random(in: -2...2, using: &r)]
        case 7: return ["op": "renameList", "id": ids.randomElement(using: &r)!, "name": names.randomElement(using: &r)!]
        case 8: return ["op": "deleteList", "id": ids.randomElement(using: &r)!]
        case 9: return ["op": "deleteCurrentList"]
        case 10: return ["op": "syncPortfolios", "symbols": Bool.random(using: &r) ? [] : ["PF:A", "PF:B"].shuffled(using: &r)]
        default: return ["op": "edit", "edit": sectionOp(lists.first?.symbols ?? [], &r)]
        }
    }

    static func sectionOp(_ symbols: [String], _ r: inout SeededRNG) -> [String: Any] {
        let names = FileFixtures.oddNames + ["STOCKS", "CRYPTO", "macro"]
        let syms = symbols + FileFixtures.tickers
        let secs = symbols.filter { $0.hasPrefix("###") }.map { String($0.dropFirst(3)) } + ["STOCKS", "NOPE", ""]
        switch Int.random(in: 0..<6, using: &r) {
        case 0: return ["op": "add", "symbol": syms.randomElement(using: &r)!, "section": Bool.random(using: &r) ? secs.randomElement(using: &r)! : NSNull()]
        case 1: return ["op": "move", "symbol": syms.randomElement(using: &r)!, "section": Bool.random(using: &r) ? secs.randomElement(using: &r)! : NSNull()]
        case 2: return ["op": "addSection", "name": names.randomElement(using: &r)!, "before": Bool.random(using: &r) ? syms.randomElement(using: &r)! : NSNull()]
        case 3: return ["op": "renameSection", "old": secs.randomElement(using: &r)!, "name": names.randomElement(using: &r)!]
        case 4: return ["op": "removeSection", "name": secs.randomElement(using: &r)!]
        default: return ["op": "deleteSection", "name": secs.randomElement(using: &r)!]
        }
    }

    /// Every case's answer with `e`.
    static func answers(_ e: WatchlistEngine) -> [String: String] {
        var out: [String: String] = [:]
        var r = SeededRNG(1)
        for (k, t) in fileTexts(&r).enumerated() { out["load.\(k)"] = e.load(t) }
        r = SeededRNG(2)
        for k in 0..<150 {
            var lists = FileFixtures.watchlists(&r)
            var sel: UUID? = [nil, lists.first?.id, lists.last?.id, FileFixtures.uuid(&r)].randomElement(using: &r)!
            out["save.\(k)"] = e.save(lists, sel)
            var log = ""
            for j in 0..<12 {
                let op = ops(lists, &r)
                let shown = e.apply(&lists, &sel, op)
                log += "#\(j) \(shown ?? "-")\n" + describe(lists, sel) + "\n"
            }
            out["apply.\(k)"] = log
            if let l = lists.first {
                var log2 = ""
                var w = l
                for _ in 0..<10 { w.symbols = e.edit(w, sectionOp(w.symbols, &r)); log2 += w.symbols.joined(separator: "\u{1F}") + "\n" }
                out["edit.\(k)"] = log2
            }
        }
        return out
    }
}

protocol SyncEngine {
    func merge(_ b: String?, _ l: String, _ r: String, _ newer: Bool, _ lo: Set<String>) -> String
    func pass(local: URL, folder: URL, base: URL) -> String
    func export(_ dir: URL) -> String
    func importBundle(_ data: String, _ dir: URL) -> String
}

struct RustSync: SyncEngine {
    func merge(_ b: String?, _ l: String, _ r: String, _ newer: Bool, _ lo: Set<String>) -> String {
        MainActor.assumeIsolated {
            (try? CloudSync.mergeJSON(base: b.map { Data($0.utf8) }, local: Data(l.utf8), remote: Data(r.utf8), localNewer: newer, localOnly: lo))
                .map { String(decoding: $0, as: UTF8.self) } ?? "throws"
        }
    }
    func pass(local: URL, folder: URL, base: URL) -> String {
        MainActor.assumeIsolated {
            do { let r = try CloudSync.pass(local: local, folder: folder, base: base); return "\(r.changed.map { $0.replacingOccurrences(of: "folder", with: "iCloud") })|\(r.reload.sorted())" } catch { return "throws" }
        }
    }
    func export(_ dir: URL) -> String {
        MainActor.assumeIsolated { (try? CloudSync.exportBundle(localDir: dir)).map { String(decoding: $0, as: UTF8.self) } ?? "throws" }
    }
    func importBundle(_ data: String, _ dir: URL) -> String {
        MainActor.assumeIsolated { (try? CloudSync.importBundle(Data(data.utf8), localDir: dir)).map { "\($0)" } ?? "throws" }
    }
}

enum SyncCases {
    static func value(_ r: inout SeededRNG, depth: Int = 0) -> Any {
        let k = Int.random(in: 0..<(depth > 2 ? 6 : 10), using: &r)
        switch k {
        case 0: return Int.random(in: -3...3, using: &r)
        case 1: return [0.1, 1.5, 1e-7, 2.0, 0.30000000000000004, 12345.678, -0.25, 1e21][Int.random(in: 0..<8, using: &r)]
        case 2: return Bool.random(using: &r)
        case 3: return NSNull()
        case 4, 5: return ["SPY", "QQQ", "a/b", "é", "", "Watchlist", "x\"y"][Int.random(in: 0..<7, using: &r)]
        case 6: return (0..<Int.random(in: 0...4, using: &r)).map { _ in ["SPY", "QQQ", "AAPL", "MSFT", "###X", "BTC"][Int.random(in: 0..<6, using: &r)] }
        case 7: return (0..<Int.random(in: 0...3, using: &r)).map { _ in
            var d: [String: Any] = ["id": ["A", "B", "C", "D"][Int.random(in: 0..<4, using: &r)]]
            if Bool.random(using: &r) { d["name"] = ["Main", "Crypto", "Watchlist"][Int.random(in: 0..<3, using: &r)] }
            d["v"] = value(&r, depth: depth + 1)
            return d
        }
        case 8: return (0..<Int.random(in: 0...3, using: &r)).map { _ in value(&r, depth: depth + 1) }
        default:
            var d: [String: Any] = [:]
            for _ in 0..<Int.random(in: 0...4, using: &r) {
                d[["selectedListID", "current", "watchlists", "b10", "b2", "Zed", "a_b", "a.b", "chart.hidden", "watchlist.colWidths", "watchlist.collapsed"][Int.random(in: 0..<11, using: &r)]] = value(&r, depth: depth + 1)
            }
            return d
        }
    }

    static func mutate(_ v: Any, _ r: inout SeededRNG) -> Any {
        if Int.random(in: 0..<3, using: &r) == 0 { return value(&r, depth: 1) }
        if var d = v as? [String: Any] {
            if let k = d.keys.sorted().randomElement(using: &r) { d[k] = Bool.random(using: &r) ? mutate(d[k]!, &r) : nil }
            if Bool.random(using: &r) { d[["new", "current", "b2"][Int.random(in: 0..<3, using: &r)]] = value(&r, depth: 2) }
            return d
        }
        if var a = v as? [Any] {
            if !a.isEmpty, Bool.random(using: &r) { let i = Int.random(in: 0..<a.count, using: &r); a[i] = mutate(a[i], &r) }
            if Bool.random(using: &r) { a.append(value(&r, depth: 2)) } else if !a.isEmpty { a.removeFirst() }
            return a
        }
        return value(&r, depth: 1)
    }

    static func text(_ v: Any, _ r: inout SeededRNG) -> String {
        let opts: JSONSerialization.WritingOptions = Bool.random(using: &r) ? [.fragmentsAllowed, .sortedKeys] : [.fragmentsAllowed, .prettyPrinted, .sortedKeys]
        return (try? JSONSerialization.data(withJSONObject: v, options: opts)).map { String(decoding: $0, as: UTF8.self) } ?? "null"
    }

    static func dump(_ dir: URL) -> String {
        let fm = FileManager.default
        // The recording is from before the one-file copy (sync.rs `BUNDLE`) and its last synced versions.
        let later = { (n: String) in n.contains("Chartizer Sync.json") || n.contains(".sync-base/file") || n.hasSuffix(".sync-base/place.txt") }
        let names = ((try? fm.subpathsOfDirectory(atPath: dir.path)) ?? []).filter { !later($0) }.sorted()
        return names.map { n -> String in
            let u = dir.appendingPathComponent(n)
            var isDir: ObjCBool = false
            fm.fileExists(atPath: u.path, isDirectory: &isDir)
            return isDir.boolValue ? "\(n)/" : "\(n)=\((try? String(contentsOf: u, encoding: .utf8)) ?? "?")"
        }.joined(separator: "\n")
    }

    static func answers(_ e: SyncEngine) -> [String: String] {
        var out: [String: String] = [:]
        // The recorded golden merges (core/golden/sync.json) and random ones.
        let g = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../../core/golden/sync.json")
        if let d = try? Data(contentsOf: g), let o = try? JSONSerialization.jsonObject(with: d) as? [String: Any], let cases = o["cases"] as? [[String: Any]] {
            for (k, c) in cases.enumerated() {
                out["golden.\(k)"] = e.merge(c["base"] as? String, c["local"] as! String, c["remote"] as! String, c["local_newer"] as! Bool, Set(c["local_only"] as! [String]))
            }
        }
        var r = SeededRNG(7)
        for k in 0..<400 {
            let base = value(&r)
            let l = mutate(base, &r), rv = mutate(base, &r)
            let lo: Set<String> = Bool.random(using: &r) ? ["selectedListID", "current"] : []
            let bt: String? = Int.random(in: 0..<5, using: &r) == 0 ? nil : text(base, &r)
            let lt = Int.random(in: 0..<40, using: &r) == 0 ? "not json" : text(l, &r)
            out["merge.\(k)"] = e.merge(bt, lt, text(rv, &r), Bool.random(using: &r), lo)
        }
        // Passes between two devices and a folder, on random edits of the synced files.
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("chartizer-filemodels-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let names = ["watchlists.json", "layouts.json", "prefs.json", "settings.json", "themes.json"]
        for k in 0..<40 {
            let dir = root.appendingPathComponent("\(k)")
            for d in ["a", "b", "folder"] { try? FileManager.default.createDirectory(at: dir.appendingPathComponent(d), withIntermediateDirectories: true) }
            var log = ""
            var docs: [String: Any] = [:]
            for n in names { docs[n] = value(&r, depth: 1) }
            for step in 0..<6 {
                for dev in ["a", "b"] {
                    if Bool.random(using: &r) {
                        let n = names.randomElement(using: &r)!
                        docs[n] = mutate(docs[n]!, &r)
                        try? Data(text(docs[n]!, &r).utf8).write(to: dir.appendingPathComponent(dev).appendingPathComponent(n))
                    }
                    let res = e.pass(local: dir.appendingPathComponent(dev), folder: dir.appendingPathComponent("folder"),
                                     base: dir.appendingPathComponent(dev).appendingPathComponent(".sync-base"))
                    // File times decide which side is newer; equal times make the local side win, so each step is spaced.
                    log += "\(step)\(dev): \(res)\n"
                    for d in ["a", "b", "folder"] {
                        let u = dir.appendingPathComponent(d)
                        for f in (try? FileManager.default.contentsOfDirectory(atPath: u.path)) ?? [] where !f.hasPrefix(".") {
                            try? FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSince1970: 1_700_000_000 + Double(step * 10 + (dev == "a" ? 0 : 5)))], ofItemAtPath: u.appendingPathComponent(f).path)
                        }
                    }
                }
            }
            out["pass.\(k)"] = log + dump(dir)
            out["export.\(k)"] = e.export(dir.appendingPathComponent("a"))
            let imp = dir.appendingPathComponent("imp")
            try? FileManager.default.createDirectory(at: imp, withIntermediateDirectories: true)
            try? Data(text(docs["prefs.json"]!, &r).utf8).write(to: imp.appendingPathComponent("prefs.json"))
            out["import.\(k)"] = e.importBundle(out["export.\(k)"]!, imp) + "\n" + dump(imp)
        }
        out["import.bad"] = e.importBundle("{\"nofiles\":1}", root)
        return out
    }
}

protocol LayoutEngine {
    func same(_ a: ChartLayout, _ b: ChartLayout) -> Bool
    func text(_ c: LayoutFile.Contents) -> String
    func apply(_ op: [String: Any], _ layouts: inout [ChartLayout], _ current: inout UUID)
    func normalized(_ v: [Double], _ n: Int) -> [Double]
    func moved(_ v: [Double], _ k: Int, _ d: Double) -> [Double]
    func equal(_ p: GridPreset) -> (outer: [Double], inner: [[Double]])
    func name(_ p: GridPreset) -> String
    var presets: [(Int, [GridPreset])] { get }
}

struct RustLayouts: LayoutEngine {
    func same(_ a: ChartLayout, _ b: ChartLayout) -> Bool { a.sameSetup(as: b) }
    func text(_ c: LayoutFile.Contents) -> String { LayoutFile.text(c) ?? "?" }
    func apply(_ op: [String: Any], _ layouts: inout [ChartLayout], _ current: inout UUID) {
        var o = op
        if let id = op["id"] as? UUID { o["id"] = id.uuidString }
        if let l = op["layout"] as? ChartLayout { o["layout"] = RustCore.encoded(l) }
        let r = RustCore.call("layoutsApply", ["layouts": RustCore.encoded(layouts)!, "current": current.uuidString, "op": o])!
        layouts = try! JSONDecoder().decode([ChartLayout].self, from: Data((r["layouts"] as! String).utf8))
        current = UUID(uuidString: r["current"] as! String)!
    }
    func normalized(_ v: [Double], _ n: Int) -> [Double] { ChartGridView.normalized(v, n) }
    func moved(_ v: [Double], _ k: Int, _ d: Double) -> [Double] { ChartGridView.moved(v, at: k, by: d) }
    func equal(_ p: GridPreset) -> (outer: [Double], inner: [[Double]]) { ChartWindowState.equalShares(p) }
    func name(_ p: GridPreset) -> String { p.name }
    var presets: [(Int, [GridPreset])] { GridPreset.presets }
}

enum LayoutCases {
    static let doubles: [Double] = [0.1, 0.7, 1, 1.5, 2.5e-7, 12345.678, 0.30000000000000004, 3, 1e16, 0.0001]

    static func layout(_ r: inout SeededRNG) -> ChartLayout {
        var l = ChartLayout.withAverageSet
        l.id = FileFixtures.uuid(&r)
        l.name = FileFixtures.oddNames.randomElement(using: &r)!
        if Bool.random(using: &r) { l.interval = Interval.allCases.randomElement(using: &r)! }
        if Bool.random(using: &r) { l.chartStyle.type = ChartType.allCases.randomElement(using: &r)! }
        if Bool.random(using: &r) { l.chartStyle.thickness = doubles.randomElement(using: &r)! }
        if Int.random(in: 0..<4, using: &r) == 0 { l.chartStyle.upColor = "#123456" }
        l.studies = l.studies.filter { _ in Int.random(in: 0..<4, using: &r) > 0 }.map { st in
            var x = st
            x.id = FileFixtures.uuid(&r)
            if Int.random(in: 0..<4, using: &r) == 0, !x.params.isEmpty { x.params[0] = doubles.randomElement(using: &r)! }
            if Int.random(in: 0..<5, using: &r) == 0 { x.paneHeight = doubles.randomElement(using: &r)! }
            return x
        }
        l.movingAverages = l.movingAverages.map { m in
            var x = m
            x.id = FileFixtures.uuid(&r)
            if Int.random(in: 0..<5, using: &r) == 0 { x.length += 1 }
            if Int.random(in: 0..<6, using: &r) == 0 { x.width = doubles.randomElement(using: &r)! }
            return x
        }
        l.hidden = ["MA1", "VOL", "RSI", "x"].filter { _ in Bool.random(using: &r) }.shuffled(using: &r)
        if Int.random(in: 0..<3, using: &r) == 0 { l.logScale.toggle() }
        if Int.random(in: 0..<4, using: &r) == 0 { l.inverted.toggle() }
        if Int.random(in: 0..<4, using: &r) == 0 { l.extendedHours.toggle() }
        if Bool.random(using: &r) { l.symbol = ["SPY", "AAPL", "PF:X"].randomElement(using: &r)! }
        if Bool.random(using: &r) { l.compares = [["QQQ"], [], ["QQQ", "IWM"]].randomElement(using: &r)! }
        l.layers = [nil, [], ["profiles", "drawings"], ["drawings", "profiles"]].randomElement(using: &r)!
        if Int.random(in: 0..<4, using: &r) == 0 {
            let p = GridPreset(groups: [2, 1])
            var cell = ChartLayout.withAverageSet; cell.id = FileFixtures.uuid(&r)
            for i in cell.movingAverages.indices { cell.movingAverages[i].id = FileFixtures.uuid(&r) }
            for i in cell.studies.indices { cell.studies[i].id = FileFixtures.uuid(&r) }
            l.grid = GridSnapshot(preset: p, cells: [cell, cell, cell], active: 1, outer: [0.6, 0.4], inner: [[0.5, 0.5], [1]],
                                  sync: GridSync(), sharedInterval: Bool.random(using: &r) ? .h1 : nil, ownInterval: Bool.random(using: &r) ? [2] : nil)
        }
        return l
    }

    static func answers(_ e: LayoutEngine) -> [String: String] {
        var out: [String: String] = [:]
        var r = SeededRNG(11)
        for k in 0..<300 {
            let a = layout(&r)
            var b = Bool.random(using: &r) ? a : layout(&r)
            if Bool.random(using: &r) { b.id = FileFixtures.uuid(&r); b.name = "other"; b.hidden = b.hidden.reversed(); b.grid = nil }
            if Bool.random(using: &r) { for i in b.movingAverages.indices { b.movingAverages[i].id = FileFixtures.uuid(&r) } }
            out["same.\(k)"] = "\(e.same(a, b)) \(e.same(b, a)) \(e.same(a, a))"
        }
        out["same.default"] = "\(e.same(.builtInDefault, .builtInDefault))"
        for k in 0..<60 {
            var layouts = (0..<Int.random(in: 0...3, using: &r)).map { _ in layout(&r) }
            var current = [ChartLayout.defaultID, layouts.first?.id ?? ChartLayout.defaultID, FileFixtures.uuid(&r)].randomElement(using: &r)!
            out["text.\(k)"] = e.text(.init(layouts: layouts, current: Bool.random(using: &r) ? current : nil, includeSymbol: [nil, true, false].randomElement(using: &r)!))
            var log = ""
            for _ in 0..<8 {
                let ids = layouts.map(\.id) + [ChartLayout.defaultID, FileFixtures.uuid(&r)]
                let op: [String: Any]
                switch Int.random(in: 0..<5, using: &r) {
                case 0: op = ["op": "saveAs", "layout": layout(&r)]
                case 1: var l = layout(&r); l.id = ChartLayout.defaultID; l.name = ""; op = ["op": "save", "layout": l]
                case 2: op = ["op": "rename", "id": ids.randomElement(using: &r)!, "name": FileFixtures.oddNames.randomElement(using: &r)!]
                case 3: op = ["op": "delete", "id": ids.randomElement(using: &r)!]
                default: op = ["op": "select", "id": ids.randomElement(using: &r)!]
                }
                e.apply(op, &layouts, &current)
                log += e.text(.init(layouts: layouts, current: current, includeSymbol: true)) + "\n"
            }
            out["apply.\(k)"] = log
        }
        let vs: [[Double]] = [[], [1], [0.5, 0.5], [0.7, 0.3], [2, 1, 1], [0, 1], [-1, 2], [0.1, 0.2, 0.3], [1e-9, 1], [.infinity, 1], [.nan, 1], [0.08, 0.92], [0.3, 0.3, 0.4]]
        for (i, v) in vs.enumerated() {
            for n in 0...4 { out["norm.\(i).\(n)"] = e.normalized(v, n).map { String($0.bitPattern, radix: 16) }.joined(separator: ",") }
            for k in 1..<max(v.count, 1) where v.count > 1 {
                for d in [-1, -0.1, -0.0123456789, 0, 0.05, 0.3, 2, Double.nan] {
                    out["moved.\(i).\(k).\(d)"] = e.moved(v, k, d).map { String($0.bitPattern, radix: 16) }.joined(separator: ",")
                }
            }
        }
        var all: [GridPreset] = e.presets.flatMap(\.1) + [GridPreset(groups: [5, 2]), GridPreset(groups: [3, 3], columns: true), GridPreset(groups: [7])]
        all += (1...4).flatMap { rr in (1...4).map { GridPreset.custom(rows: rr, cols: $0) } }
        out["presets"] = e.presets.map { "\($0.0):" + $0.1.map { "\($0.groups)\($0.columns)" }.joined(separator: ";") }.joined(separator: "|")
        for (i, p) in all.enumerated() {
            let q = e.equal(p)
            out["grid.\(i)"] = e.name(p) + " " + q.outer.map { String($0.bitPattern, radix: 16) }.joined(separator: ",") + " "
                + q.inner.map { $0.map { String($0.bitPattern, radix: 16) }.joined(separator: ",") }.joined(separator: ";")
        }
        return out
    }
}

protocol FilesEngine {
    func strategiesLoad(_ text: String) -> [OptionStrategy]
    func strategiesText(_ s: [OptionStrategy]) -> String
    func saveStrategy(_ saved: inout [OptionStrategy], _ s: OptionStrategy, _ name: String, _ created: Date, _ id: UUID) -> OptionStrategy?
    func portfoliosLoad(_ text: String) -> [Portfolio]
    func portfoliosText(_ p: [Portfolio]) -> String
    func newName(_ p: [Portfolio], _ base: String) -> String
    func copyName(_ p: [Portfolio], _ of: Portfolio) -> String
    func themesText(_ f: [CustomTheme]) -> String
    func uniqueName(_ f: [CustomTheme], _ base: String) -> String
    func normalize(_ t: CustomTheme) -> CustomTheme
    func export(_ t: CustomTheme) -> String
}

struct RustFiles: FilesEngine {
    func strategiesLoad(_ text: String) -> [OptionStrategy] { StrategiesFile.decode(Data(text.utf8)) }
    func strategiesText(_ s: [OptionStrategy]) -> String { StrategiesFile.text(s) ?? "?" }
    func saveStrategy(_ saved: inout [OptionStrategy], _ s: OptionStrategy, _ name: String, _ created: Date, _ id: UUID) -> OptionStrategy? {
        StrategiesFile.save(s, name: name, created: created, id: id, in: &saved)
    }
    func portfoliosLoad(_ text: String) -> [Portfolio] { PortfoliosFile.decode(Data(text.utf8)) }
    func portfoliosText(_ p: [Portfolio]) -> String { PortfoliosFile.text(p) ?? "?" }
    func newName(_ p: [Portfolio], _ base: String) -> String { PortfoliosFile.name(base, among: p) }
    func copyName(_ p: [Portfolio], _ of: Portfolio) -> String { PortfoliosFile.name(of.name, copyOf: of.name, among: p) }
    func themesText(_ f: [CustomTheme]) -> String { CustomThemes.text(f) ?? "?" }
    func uniqueName(_ f: [CustomTheme], _ base: String) -> String {
        RustCore.call("themeUniqueName", ["names": f.map(\.name), "base": base])?["r"] as? String ?? base
    }
    func normalize(_ t: CustomTheme) -> CustomTheme { var x = t; x.normalize(); return x }
    func export(_ t: CustomTheme) -> String { String(decoding: CustomThemes.export(t), as: UTF8.self) }
}

enum FilesCases {
    static let dates: [Date] = [Date(timeIntervalSince1970: 1_700_000_000), Date(timeIntervalSince1970: 1_710_000_123.75), Date(timeIntervalSince1970: 0), Date(timeIntervalSince1970: 2_000_000_000.4)]

    static func strategy(_ r: inout SeededRNG) -> OptionStrategy {
        var s = OptionStrategy(symbol: ["SPY", "BTC", "DERIBIT:ETH", "a/b"].randomElement(using: &r)!)
        s.id = FileFixtures.uuid(&r)
        s.name = FileFixtures.oddNames.randomElement(using: &r)!
        s.created = dates.randomElement(using: &r)!
        s.multiplier = [100, 1, 0.1].randomElement(using: &r)!
        s.model = Bool.random(using: &r) ? .bsm : .black76
        s.rate = LayoutCases.doubles.randomElement(using: &r)!
        s.yield = [0, 0.013, 1e-7].randomElement(using: &r)!
        if Bool.random(using: &r) { s.view = PayoffView(lo: 1.5, hi: 600.25, pnlLo: Bool.random(using: &r) ? -12.5 : nil, pnlHi: Bool.random(using: &r) ? 0.1 : nil) }
        s.legs = (0..<Int.random(in: 0...4, using: &r)).map { _ in
            OptionLeg(id: FileFixtures.uuid(&r), kind: LegKind.allCases.randomElement(using: &r)!, quantity: Int.random(in: -5...5, using: &r),
                      strike: LayoutCases.doubles.randomElement(using: &r)! * 100, expiry: dates.randomElement(using: &r)!,
                      price: LayoutCases.doubles.randomElement(using: &r)!, iv: [0.25, 0.3333333333333333, 1.2].randomElement(using: &r)!)
        }
        return s
    }

    static func portfolio(_ r: inout SeededRNG) -> Portfolio {
        var p = Portfolio(name: FileFixtures.oddNames.randomElement(using: &r)!)
        p.id = FileFixtures.uuid(&r)
        p.start = dates.randomElement(using: &r)!
        p.startValue = [10000, 1e6, 12345.678].randomElement(using: &r)!
        p.rebalance = Rebalance.allCases.randomElement(using: &r)!
        p.dividends = Bool.random(using: &r)
        p.base = ["USD", "EUR", "", "gbp"].randomElement(using: &r)!
        p.holdings = (0..<Int.random(in: 0...4, using: &r)).map { _ in
            Holding(id: FileFixtures.uuid(&r), symbol: FileFixtures.tickers.randomElement(using: &r)!, weight: LayoutCases.doubles.randomElement(using: &r)!,
                    short: Bool.random(using: &r), currency: [nil, "EUR", "", "JPY"].randomElement(using: &r)!)
        }
        return p
    }

    static func theme(_ r: inout SeededRNG) -> CustomTheme {
        let f = ChartTheme.builtInFamilies.randomElement(using: &r)!
        var t = CustomTheme(id: "custom-" + String(FileFixtures.uuid(&r).uuidString.prefix(8)).lowercased(), name: FileFixtures.oddNames.randomElement(using: &r)!,
                            light: f.light, dark: f.dark)
        if Bool.random(using: &r) { t.light.background = "#ABCDEF"; t.dark.movingAverages = Array(t.dark.movingAverages.prefix(3)) }
        if Bool.random(using: &r) { t.light.monospaced.toggle() }
        return t
    }

    static func answers(_ e: FilesEngine) -> [String: String] {
        var out: [String: String] = [:]
        var r = SeededRNG(23)
        let id = "11111111-2222-4333-8444-555555555555"
        let fixed = [
            "", "[]", "{}", "null", "[{}]",
            "[{\"created\":\"2024-01-02T03:04:05+01:00\",\"id\":\"\(id.lowercased())\",\"legs\":[],\"model\":\"bsm\",\"multiplier\":100,\"name\":\"x\",\"rate\":0.045,\"symbol\":\"SPY\",\"yield\":0,\"extra\":[1]}]",
            "[{\"created\":\"2024-01-02T03:04:05.5Z\",\"id\":\"\(id)\",\"legs\":[],\"model\":\"bsm\",\"multiplier\":100,\"name\":\"x\",\"rate\":0.045,\"symbol\":\"SPY\",\"yield\":0}]",
            "[{\"created\":\"2024-01-02T03:04:05Z\",\"id\":\"\(id)\",\"legs\":[],\"model\":\"heston\",\"multiplier\":100,\"name\":\"x\",\"rate\":0.045,\"symbol\":\"SPY\",\"yield\":0}]",
            "[{\"created\":\"2024-01-02T03:04:05Z\",\"id\":\"\(id)\",\"legs\":[],\"model\":\"bsm\",\"multiplier\":100,\"rate\":0.045,\"symbol\":\"SPY\",\"yield\":0}]",
            "[{\"created\":\"2024-01-02T03:04:05Z\",\"id\":\"\(id)\",\"legs\":[{\"expiry\":\"2024-03-15T20:00:00Z\",\"id\":\"\(id)\",\"iv\":0.2,\"kind\":\"C\",\"price\":1,\"quantity\":1.0,\"strike\":5}],\"model\":\"black76\",\"multiplier\":1,\"name\":\"x\",\"rate\":0,\"symbol\":\"SPY\",\"view\":{\"hi\":2,\"lo\":1,\"pnlLo\":null},\"yield\":0}]",
            "[{\"created\":\"2024-01-02T03:04:05Z\",\"id\":\"\(id)\",\"legs\":[{\"expiry\":\"2024-03-15T20:00:00Z\",\"id\":\"\(id)\",\"iv\":0.2,\"kind\":\"X\",\"price\":1,\"quantity\":1,\"strike\":5}],\"model\":\"bsm\",\"multiplier\":1,\"name\":\"x\",\"rate\":0,\"symbol\":\"SPY\",\"yield\":0}]",
            "[{\"created\":\"2024-01-02T03:04:05Z\",\"id\":\"\(id)\",\"legs\":[],\"model\":\"bsm\",\"multiplier\":100,\"name\":\"x\",\"rate\":0.045,\"symbol\":\"SPY\",\"yield\":0,\"view\":{\"lo\":1}}]",
        ]
        for (k, t) in fixed.enumerated() { out["stratLoad.\(k)"] = e.strategiesText(e.strategiesLoad(t)) }
        let pfixed = [
            "", "[]", "{}", "[{}]",
            "[{\"base\":\"USD\",\"dividends\":false,\"holdings\":[{\"id\":\"\(id)\",\"short\":false,\"symbol\":\"SPY\",\"weight\":60}],\"id\":\"\(id.lowercased())\",\"name\":\"Growth\",\"rebalance\":\"monthly\",\"start\":\"2024-01-02T00:00:00-05:00\",\"startValue\":10000,\"x\":1}]",
            "[{\"base\":\"USD\",\"dividends\":false,\"holdings\":[],\"id\":\"\(id)\",\"name\":\"G\",\"rebalance\":\"weekly\",\"start\":\"2024-01-02T00:00:00Z\",\"startValue\":10000}]",
            "[{\"base\":\"USD\",\"dividends\":false,\"id\":\"\(id)\",\"name\":\"G\",\"rebalance\":\"never\",\"start\":\"2024-01-02T00:00:00Z\",\"startValue\":10000}]",
            "[{\"base\":\"USD\",\"dividends\":false,\"holdings\":[{\"id\":\"\(id)\",\"symbol\":\"SPY\",\"weight\":60}],\"id\":\"\(id)\",\"name\":\"G\",\"rebalance\":\"never\",\"start\":\"2024-01-02T00:00:00Z\",\"startValue\":10000}]",
            "[{\"base\":\"USD\",\"dividends\":false,\"holdings\":[{\"currency\":null,\"id\":\"\(id)\",\"short\":true,\"symbol\":\"SPY\",\"weight\":1e-7}],\"id\":\"\(id)\",\"name\":\"G\",\"rebalance\":\"yearly\",\"start\":\"2024-01-02\",\"startValue\":10000}]",
        ]
        for (k, t) in pfixed.enumerated() { out["pfLoad.\(k)"] = e.portfoliosText(e.portfoliosLoad(t)) }
        for k in 0..<80 {
            var saved = (0..<Int.random(in: 0...3, using: &r)).map { _ in strategy(&r) }
            let text = e.strategiesText(saved)
            out["strat.\(k)"] = text + "\n" + e.strategiesText(e.strategiesLoad(text))
            var log = ""
            for _ in 0..<4 {
                var s = strategy(&r)
                if let o = saved.randomElement(using: &r), Bool.random(using: &r) { s.symbol = o.symbol }
                let name = Bool.random(using: &r) ? (saved.randomElement(using: &r)?.name ?? "n") : FileFixtures.oddNames.randomElement(using: &r)!
                let st = e.saveStrategy(&saved, s, name, dates.randomElement(using: &r)!, FileFixtures.uuid(&r))
                log += e.strategiesText(st.map { [$0] } ?? []) + e.strategiesText(saved) + "\n"
            }
            out["stratSave.\(k)"] = log
            let ps = (0..<Int.random(in: 0...3, using: &r)).map { _ in portfolio(&r) }
            let pt = e.portfoliosText(ps)
            out["pf.\(k)"] = pt + "\n" + e.portfoliosText(e.portfoliosLoad(pt))
            var names = ""
            for b in ["Portfolio", "Growth", "Ünïcødé", "e\u{301}x", "a-b", "", "🇫🇷 flag"] { names += e.newName(ps, b) + "|" }
            // Names whose symbol is 24 characters or more never become unique (the Swift code looped forever too).
            for p in ps where Portfolio.symbolName(p.name).count < 20 { names += e.copyName(ps, p) + "|" }
            out["pfNames.\(k)"] = names
            let ts = (0..<Int.random(in: 0...3, using: &r)).map { _ in theme(&r) }
            out["themes.\(k)"] = e.themesText(ts)
            var tlog = ""
            for b in ["My theme", "paper", "Paper", "Ocean (colorblind)", "ÉCLAIR", "x"] + ts.map(\.name) { tlog += e.uniqueName(ts, b) + "|" }
            for t in ts { tlog += e.themesText([e.normalize(t)]) + e.export(t) }
            out["themeOps.\(k)"] = tlog
        }
        return out
    }
}

/// Built-in themes and theme colors by key, through the app's API (the Swift answers were recorded before the Rust core
/// took them over).
enum ThemeCases {
    static func text<T: Encodable>(_ v: T) -> String {
        let e = JSONEncoder(); e.outputFormatting = [.sortedKeys]
        return String(decoding: (try? e.encode(v)) ?? Data(), as: UTF8.self)
    }

    static func target(_ key: String) -> String {
        let k = key.lowercased()
        for p in ["series", "ma"] where k.hasPrefix(p) {
            if let i = Int(key.dropFirst(p.count)) { return "\(p)\(i)" }
        }
        return k
    }

    static func answers() -> [String: String] {
        var out: [String: String] = [:]
        out["builtIn"] = text(ChartTheme.builtIn)
        out["families"] = ChartTheme.builtInFamilies.map { "\($0.id)|\($0.name)|\(text($0.light))|\(text($0.dark))" }.joined(separator: "\n")
        out["named"] = ["paper", "PAPER", "Classic Dark", "midnight-light", "ocean", "x"].map { ChartTheme.named($0)?.id ?? "-" }.joined(separator: "|")
        let colorKeys = ["background", "text", "axis", "separator", "guide", "tag", "hover", "upBody", "downBody", "upBorder", "downBorder",
                         "upWick", "downWick", "line", "up", "down", "volUp", "volDown", "histUpSoft", "histDownSoft", "changeUp", "changeDown",
                         "profileUp", "profileDown", "profileOutline", "poc", "valueArea"]
        let keys = colorKeys + (1...9).map { "ma\($0)" } + (0...16).map { "series\($0)" }
            + ["MA3", "Series2", "ma+2", "ma02", "ma-1", "series", "ma", "nope", "Background", "UPBODY", "ma１", "séries1", ""]
        let values = ["#123456", "abc", " #a1B2c3 ", "#12345", "red", "", "#GGGGGG", "\t#FfF", "１２３"]
        var r = SeededRNG(20261213)
        for k in 0..<300 {
            var t = ChartTheme.builtIn.randomElement(using: &r)!
            if Bool.random(using: &r) { t.series = Array(t.series.prefix(Int.random(in: 0...15, using: &r))) }
            if Bool.random(using: &r) { t.movingAverages = Array(t.movingAverages.prefix(Int.random(in: 0...8, using: &r))) }
            var colors: [String: String] = [:]
            var targets = Set<String>()
            for _ in 0..<Int.random(in: 0...12, using: &r) {
                let key = keys.randomElement(using: &r)!
                // One key per color: Swift's dictionary order would decide between "ma3" and "MA3".
                guard targets.insert(target(key)).inserted else { continue }
                colors[key] = values.randomElement(using: &r)!
            }
            let unknown = CustomTheme.apply(colors, to: &t)
            out["apply.\(k)"] = text(t) + "\n" + unknown.sorted().joined(separator: "|") + "\n" + text(CustomTheme.colors(of: t))
        }
        return out
    }
}

/// The portfolio editor's figures and the lookups by symbol, through PortfolioEditor (the Swift answers were recorded
/// before the Rust core took them over).
enum PortfolioEditorCases {
    static let symbols = FileFixtures.tickers + ["  spy ", "\tqqq", "PF:X", "pfgeo:growth", "a-b", "", " ", "\u{a0}x", "aapl\n", "ß", "e\u{301}"]
    static let numbers: [Double] = [0, -0.0, 1, 40, 60, 99.99995, 100, 100.0001, 100.0002, -5, 1e-9, 12.25, 0.05, 0.15, 2.5, 33.333333,
                                    1e21, -1e-7, .nan, .infinity, -.infinity, 123456.785, 0.125]
    static func d(_ v: Double) -> String { v.bitPattern == (-0.0).bitPattern ? "-0" : "\(v)" }

    static func portfolio(_ r: inout SeededRNG) -> Portfolio {
        var p = Portfolio(name: (FileFixtures.oddNames + ["Growth", "growth!", "Very long portfolio name here"]).randomElement(using: &r)!)
        p.id = FileFixtures.uuid(&r)
        p.startValue = ([10000, 0, -1, 12345.678] + numbers).randomElement(using: &r)!
        p.base = ["USD", " eur ", "", "\tgbp", "GBp", "\n", "jpy\u{a0}", "usd\n"].randomElement(using: &r)!
        p.holdings = (0..<Int.random(in: 0...5, using: &r)).map { _ in
            Holding(id: FileFixtures.uuid(&r), symbol: symbols.randomElement(using: &r)!, weight: numbers.randomElement(using: &r)!,
                    short: Bool.random(using: &r), currency: [nil, "EUR", "", " ", " jpy ", "\tGBp"].randomElement(using: &r)!)
        }
        return p
    }

    static func answers() -> [String: String] {
        var out: [String: String] = [:]
        var r = SeededRNG(20261214)
        for k in 0..<400 {
            let all = (0..<Int.random(in: 0...4, using: &r)).map { _ in portfolio(&r) }
            var p = Bool.random(using: &r) && !all.isEmpty ? all.randomElement(using: &r)! : portfolio(&r)
            if Bool.random(using: &r), let o = all.randomElement(using: &r) { p.name = o.name }
            var log = PortfolioEditor.problems(p, among: all).joined(separator: "|") + "\n"
            let w = PortfolioEditor.weightSummary(p)
            log += w.text + " \(w.overLong) \(d(p.longWeight)) \(d(p.shortWeight)) \(d(p.cashWeight)) \(d(PortfolioEditor.newHoldingWeight(p)))\n"
            let n = PortfolioEditor.normalized(p)
            log += n.base + "|" + n.holdings.map { $0.symbol + ":" + ($0.currency ?? "nil") }.joined(separator: ",") + "\n"
            log += PortfolioEditor.symbols(p).joined(separator: ",") + "|" + symbols.map(PortfolioEditor.lookupSymbol).joined(separator: ",") + "\n"
            let wn = (0..<Int.random(in: 0...6, using: &r)).map { _ in numbers.randomElement(using: &r)! / 100 }
            let pnl = (0..<Int.random(in: 0...6, using: &r)).map { _ in numbers.randomElement(using: &r)! * (Bool.random(using: &r) ? -1 : 1) }
            log += PortfolioEditor.rows(p, weightsNow: wn, pnl: pnl).map { "\($0.start)/\($0.now)/\($0.pnl)/\($0.up)" }.joined(separator: ";") + "\n"
            let v = numbers.randomElement(using: &r)!, st = ([10000] + numbers).randomElement(using: &r)!
            log += PortfolioEditor.valueLine(v, start: st) + " " + (PortfolioEditor.gain(Bool.random(using: &r) ? v : nil, start: st).map(d) ?? "nil") + "\n"
            let queries = symbols + all.flatMap { [$0.symbol, $0.geoSymbol, $0.name, $0.id.uuidString, $0.id.uuidString.lowercased(), "pf:" + $0.name] }
            log += queries.map { (PortfolioEditor.bookName($0) ?? "nil") + "=" + (PortfolioEditor.find($0, in: all).map { "\($0)" } ?? "-") }.joined(separator: ",") + "\n"
            log += all.map { Portfolio.symbolName($0.name) + " " + $0.symbol + " " + $0.geoSymbol + " \(Portfolio.isPortfolio($0.name))" }.joined(separator: ",")
            out["editor.\(k)"] = log
        }
        return out
    }
}

final class FileModelTests: XCTestCase {
    func check(_ area: String, _ answers: [String: String]) {
        guard let rec = FileFixtures.load(area) else { return XCTFail("no recorded Swift answers for \(area)") }
        XCTAssertEqual(Set(rec.keys), Set(answers.keys), "\(area): cases")
        // Deliberate changes since the recording (fixtures/file-models/<area>.changed.json): per case the answer's digest
        // after the change, with why and the commit. Those answers are pinned as exactly as the recorded ones; a case
        // listed there that matches the recording again is a difference too.
        let changed = FileFixtures.changes(area)
        let bad = answers.filter { k, v in
            let h = FileFixtures.fnv(v)
            if let c = changed[k] { return c["h"] != h || rec[k] == h }
            return rec[k] != h
        }.map(\.key).sorted()
        // FILE_MODELS_DIFFS=<dir>: the differing cases' digests as <area>.json there, for declaring a deliberate change.
        if !bad.isEmpty, let d = ProcessInfo.processInfo.environment["FILE_MODELS_DIFFS"] {
            let o = Dictionary(uniqueKeysWithValues: bad.map { ($0, FileFixtures.fnv(answers[$0] ?? "")) })
            try? JSONSerialization.data(withJSONObject: o, options: [.sortedKeys]).write(to: URL(fileURLWithPath: d).appendingPathComponent("\(area).json"))
        }
        XCTAssertEqual(bad, [], "\(area): differs from the Swift answers")
    }

    func testWatchlists() { check("watchlists", WatchlistCases.answers(RustWatchlists())) }
    func testLayouts() { check("layouts", LayoutCases.answers(RustLayouts())) }
    func testFiles() { check("files", FilesCases.answers(RustFiles())) }
    func testSync() { check("sync", SyncCases.answers(RustSync())) }
    func testPortfolioEditor() {
        if ProcessInfo.processInfo.environment["RECORD_FILE_MODELS"] == "portfolio-editor" {
            FileFixtures.save("portfolio-editor", PortfolioEditorCases.answers().mapValues(FileFixtures.fnv))
        }
        check("portfolio-editor", PortfolioEditorCases.answers())
    }

    func testThemes() {
        if ProcessInfo.processInfo.environment["RECORD_FILE_MODELS"] == "themes" { FileFixtures.save("themes", ThemeCases.answers().mapValues(FileFixtures.fnv)) }
        check("themes", ThemeCases.answers())
    }

    /// A long name's symbol (24 characters) cut off the number, so "… copy k" never became free and the app hung.
    func testLongPortfolioNamesFinish() {
        let long = "Very long portfolio name here"
        var list = [Portfolio(name: long)]
        for _ in 0..<3 {
            let copy = PortfoliosFile.name(long, copyOf: long, among: list)
            XCTAssertFalse(list.contains { $0.symbol == Portfolio(name: copy).symbol }, copy)
            list.append(Portfolio(name: copy))
        }
        let fresh = PortfoliosFile.name(long, among: list)
        XCTAssertFalse(list.contains { $0.symbol == Portfolio(name: fresh).symbol }, fresh)
        XCTAssertEqual(PortfoliosFile.name("Growth", copyOf: "Growth", among: [Portfolio(name: "Growth"), Portfolio(name: "Growth Copy")]), "Growth Copy 2")
    }
}

extension ChartLayout {
    /// The default layout with the eight averages it shipped with until 2026-12-21: the recorded inputs were built
    /// from it (a new chart has none now, and "Moving Averages" adds one 50 SMA).
    static var withAverageSet: ChartLayout { var l = builtInDefault; l.movingAverages = MovingAverage.formerSet; return l }
}

extension MovingAverage {
    static var formerSet: [MovingAverage] {
        [(Kind.ema, 20, "#7FE85A"), (.ema, 50, "#EE8E3C"), (.ema, 100, "#80EFF2"), (.ema, 200, "#8E8E8E"),
         (.sma, 20, "#3A8A26"), (.sma, 50, "#DD3333"), (.sma, 100, "#14147F"), (.sma, 200, "#111111")]
            .map { MovingAverage(kind: $0.0, length: $0.1, colorHex: $0.2) }
    }
}
