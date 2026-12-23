import Foundation

/// States a tap would reach, for the captures and the UI tests: they run only when their variables are set
/// (docs/dev.md). `start` once the app's window is there.
@MainActor enum Hooks {
    private static var started = false
    static func start() {
        if started { return }
        started = true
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
                    p["paints"] = ChartFrames.drawn
                    p["listFlashes"] = store.listPanel.list("rows").prefix(8).map { Core.shared.cell($0.symbol).flash.seq }.reduce(0, +)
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
        switch act {
        case "invert": store.edit(["cmd": "setScale", "inverted": true])
        case "magnet": store.edit(["cmd": "magnet", "on": true])
        case "tool": store.pick(tool: DrawingTool.all.first { $0.name.lowercased().hasPrefix(arg) }?.name)
        case "strategy":
            // After the options sheet loaded its chain (CHARTIZER_SHEET=options).
            try? await Task.sleep(for: .seconds(2))
            store.here("optionsDo", ["op": "preset", "name": arg])
        default: break
        }
    }
}

/// The chart frames drawn on the screen, for scripts/mac-gestures.py; when the first came (seconds since 1970) goes to
/// CHARTIZER_PAINT_LOG (scripts/resource-check.sh).
@MainActor enum ChartFrames {
    static private(set) var drawn = 0
    static func count() {
        drawn += 1
        if drawn == 1, let p = Platform.debug("PAINT_LOG") { try? "\(Date().timeIntervalSince1970)\n".write(toFile: p, atomically: true, encoding: .utf8) }
    }
}
