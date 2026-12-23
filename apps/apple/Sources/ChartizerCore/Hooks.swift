import Foundation

/// States a tap would reach, for the captures and the UI tests: they run only when their variables are set
/// (docs/dev.md). `start` once the app's window is there.
@MainActor enum Hooks {
    private static var started = false
    static func start() {
        if started { return }
        started = true
        for (hook, key) in [("FIN_TAB", "fin.tab"), ("CURVE_OVERLAYS", "curve.overlays")] {
            if let v = Platform.debug(hook) { Core.shared.setPrefs([key: v]) }
        }
        let store = Core.shared.front
        if let acts = Platform.debug("DO") {
            Task {
                try? await Task.sleep(for: .seconds(3))
                for a in acts.split(separator: ",") {
                    let p = a.split(separator: ":", maxSplits: 1).map(String.init)
                    await run(p[0], p.count > 1 ? p[1] : "", store)
                }
            }
        }
        if Platform.debug("FAKE_TICKS") == "1" {
            Task {
                var up = true
                while true {
                    try? await Task.sleep(for: .milliseconds(600))
                    store.here("fakeTicks", ["up": up])
                    up.toggle()
                }
            }
        }
        if let path = Platform.debug("UITEST") {
            Task {
                var last = ""
                while true {
                    var p = store.here("probe")
                    p["flash"] = store.head.flash.seq
                    p["listFlashes"] = store.listPanel.rows.prefix(8).map { Core.shared.cell($0.symbol).flash.seq }.reduce(0, +)
                    if let t = RustCore.text(p), t != last { try? t.write(toFile: path, atomically: true, encoding: .utf8); last = t }
                    try? await Task.sleep(for: .milliseconds(250))
                }
            }
        }
        if Platform.debug("SELFTEST") == "1", let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first {
            Task {
                try? await Task.sleep(for: .seconds(4))
                let d = try? JSONSerialization.data(withJSONObject: store.here("firstRun"), options: [.prettyPrinted, .sortedKeys])
                try? d?.write(to: dir.appendingPathComponent("selftest.json"), options: .atomic)
            }
        }
    }

    private static func run(_ act: String, _ arg: String, _ store: Store) async {
        func first(_ l: [[String: Any]], _ key: String) -> String? { l.first { $0.text(key).lowercased().hasPrefix(arg.lowercased()) }?.text(key) }
        switch act {
        case "type":
            let rows = store.chartAnswer(["cmd": "stylePage"]).list("rows")
            if let t = first(rows.first { $0.id == "type" }?.list("options") ?? [], "value") { store.runMenu("type:\(t)") }
        case "log": store.edit(["cmd": "setScale", "log": true])
        case "pct": store.edit(["cmd": "setScale", "percent": true])
        case "invert": store.edit(["cmd": "setScale", "inverted": true])
        case "noauto": store.edit(["cmd": "setScale", "autoScale": false])
        case "zoom": store.edit(["cmd": "setCandleWidth", "width": Double(arg) ?? 0])
        case "magnet": store.edit(["cmd": "magnet", "on": true])
        case "tool": store.pick(tool: first(DrawingTool.all.map { ["name": $0.name] }, "name"))
        case "cell": store.does("activate", ["cell": Int(arg) ?? 0])
        case "tf": store.interval = arg
        case "redo":
            store.edit(["cmd": "setScale", "autoScale": false])
            try? await Task.sleep(for: .seconds(1.2))
            store.undo()
        case "reset":
            try? await Task.sleep(for: .seconds(1))
            store.reset()
        case "sync":
            RustCore.answer("syncSet", ["enabled": true])
            _ = await RustCore.later("syncNow")
        case "strategy":
            // After the options sheet loaded its chain (CHARTIZER_SHEET=options).
            try? await Task.sleep(for: .seconds(2))
            store.here("optionsDo", ["op": "preset", "name": arg])
        default: break
        }
    }
}
