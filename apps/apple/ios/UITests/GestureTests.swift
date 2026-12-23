import XCTest

/// The touch-only rows of docs/parity.md, exercised in the running iOS app: long-presses, menus, pinches, drags and
/// double-taps. Each test reads what its gesture changed from the app's state probe (debug hook CHARTIZER_UITEST,
/// UITestProbe.swift) and attaches screenshots. Run with scripts/ios-ui-tests.sh (a fresh throwaway simulator).
final class GestureTests: XCTestCase {
    var app: XCUIApplication!
    var probePath = ""

    override func setUp() {
        continueAfterFailure = false
        probePath = "/tmp/chartizer-uitest-\(UUID().uuidString).json"
    }

    override func tearDown() {
        try? FileManager.default.removeItem(atPath: probePath)
        app?.terminate()
    }

    // MARK: Helpers

    func launch(_ env: [String: String] = [:]) {
        app = XCUIApplication()
        app.launchEnvironment = env.merging(["CHARTIZER_UITEST": probePath]) { a, _ in a }
        app.launch()
        XCTAssertTrue(wait("the app's state probe") { !$0.isEmpty }, "No state from the app")
    }

    func probe() -> [String: Any] {
        guard let d = FileManager.default.contents(atPath: probePath),
              let o = try? JSONSerialization.jsonObject(with: d) as? [String: Any] else { return [:] }
        return o
    }

    @discardableResult
    func wait(_ what: String, timeout: TimeInterval = 15, _ ok: ([String: Any]) -> Bool) -> Bool {
        let end = Date().addingTimeInterval(timeout)
        while Date() < end {
            if ok(probe()) { return true }
            RunLoop.current.run(until: Date().addingTimeInterval(0.25))
        }
        XCTFail("Timed out waiting for \(what); state: \(probe())")
        return false
    }

    func shot(_ name: String) {
        let a = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        a.name = name; a.lifetime = .keepAlways
        add(a)
    }

    func element(_ q: XCUIElementQuery, labelStarts s: String) -> XCUIElement {
        q.matching(NSPredicate(format: "label BEGINSWITH %@", s)).firstMatch
    }

    /// Taps the menu item whose label is `label`, or starts with it when `prefix` (labels that carry a state).
    func tapMenuItem(_ label: String, prefix: Bool = false, timeout: TimeInterval = 5) {
        let pred = prefix ? NSPredicate(format: "label BEGINSWITH %@", label) : NSPredicate(format: "label == %@", label)
        let b = app.buttons.matching(pred).firstMatch
        if b.waitForExistence(timeout: timeout) { b.tap(); return }
        let any = app.descendants(matching: .any).matching(pred).firstMatch
        XCTAssertTrue(any.waitForExistence(timeout: 2), "No menu item \(label)")
        any.tap()
    }

    /// Types into the alert's text field, replacing what's there.
    func replaceAlertText(_ text: String) {
        let f = app.alerts.textFields.firstMatch
        XCTAssertTrue(f.waitForExistence(timeout: 5))
        f.tap()
        let left = (f.value as? String) ?? ""
        if !left.isEmpty && left != f.placeholderValue {
            f.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: left.count + 2))
        }
        f.typeText(text)
    }

    func sections() -> [String: [String]] { probe()["sections"] as? [String: [String]] ?? [:] }
    func zoom() -> [String: Double] { probe()["zoom"] as? [String: Double] ?? [:] }

    var chart: XCUIElement { app.descendants(matching: .any)["chart"].firstMatch }

    func openChartMenu() {
        let m = app.buttons["Chart menu"].firstMatch
        XCTAssertTrue(m.waitForExistence(timeout: 10))
        m.tap()
    }

    // MARK: Row 11: rename list or section, move a symbol between sections

    func testWatchlistRenameAndMove() {
        launch()
        let header = element(app.buttons, labelStarts: "INDICES")
        XCTAssertTrue(header.waitForExistence(timeout: 10))
        header.press(forDuration: 1.2)
        shot("section menu")
        tapMenuItem("Rename…")
        replaceAlertText("Benchmarks")
        shot("rename section alert")
        app.alerts.buttons["Save"].tap()
        wait("the renamed section") { _ in self.sections().keys.contains { $0.uppercased() == "BENCHMARKS" } }

        let spy = element(app.buttons, labelStarts: "SPY")
        XCTAssertTrue(spy.waitForExistence(timeout: 5))
        spy.press(forDuration: 1.2)
        shot("ticker menu")
        tapMenuItem("Move to Section")
        shot("move to section submenu")
        tapMenuItem("Stocks")
        wait("SPY in STOCKS") { _ in self.sections()["STOCKS"]?.contains("SPY") == true }

        let more = app.navigationBars.buttons["Lists and sections"].firstMatch
        XCTAssertTrue(more.waitForExistence(timeout: 5))
        more.tap()
        tapMenuItem("Rename", prefix: true)
        replaceAlertText("Core")
        app.alerts.buttons["Save"].tap()
        wait("the renamed list") { ($0["list"] as? String) == "Core" }
        shot("after renames and move")
    }

    // MARK: Row 30: layouts save, load, rename. Row 48: menus mark the current choice

    func testLayoutsAndMenuCheckmarks() {
        launch(["CHARTIZER_TAB": "chart", "CHARTIZER_SYMBOL": "AAPL"])
        openChartMenu()
        tapMenuItem("Layout: Default", prefix: true)
        shot("layout menu, Default checked")
        tapMenuItem("Save As…")
        replaceAlertText("Swing")
        app.alerts.buttons["Save"].tap()
        wait("the saved layout") { ($0["layout"] as? String) == "Swing" && ($0["layouts"] as? [String])?.contains("Swing") == true }

        openChartMenu()
        tapMenuItem("Layout: Swing", prefix: true)
        tapMenuItem("Rename…")
        replaceAlertText("Swing 2")
        app.alerts.buttons["Save"].tap()
        wait("the renamed layout") { ($0["layout"] as? String) == "Swing 2" }

        openChartMenu()
        tapMenuItem("Layout: Swing 2", prefix: true)
        tapMenuItem("Default")
        wait("Default loaded") { ($0["layout"] as? String) == "Default" }
        openChartMenu()
        tapMenuItem("Layout: Default", prefix: true)
        shot("layout menu after switching back")
        tapMenuItem("Swing 2")
        wait("Swing 2 loaded") { ($0["layout"] as? String) == "Swing 2" }

        // Checkmarks (row 48): the layout menu above, the grid menu here; the screenshots show them.
        openChartMenu()
        tapMenuItem("Charts", prefix: true)
        XCTAssertTrue(app.buttons["1 Chart"].firstMatch.waitForExistence(timeout: 3) || app.switches["1 Chart"].firstMatch.exists)
        shot("grid menu, 1 Chart checked")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.95)).tap()
    }

    // MARK: Row 26: drawing tools and magnet

    func testDrawingToolsAndMagnet() {
        launch(["CHARTIZER_TAB": "chart", "CHARTIZER_SYMBOL": "AAPL"])
        wait("bars") { ($0["bars"] as? Int ?? 0) > 50 }
        app.buttons["Drawing tools"].firstMatch.tap()
        let magnetBefore = probe()["magnet"] as? Bool ?? false
        app.buttons["Magnet: snap points to the nearest high, low, open or close"].firstMatch.tap()
        wait("magnet toggled") { ($0["magnet"] as? Bool) == !magnetBefore }
        app.buttons["Trend Line"].firstMatch.tap()
        wait("trend line tool") { ($0["tool"] as? String) == "Trend line" }
        shot("trend line picked")
        XCTAssertTrue(chart.waitForExistence(timeout: 5))
        chart.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.45)).tap()
        RunLoop.current.run(until: Date().addingTimeInterval(0.6))
        chart.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: 0.35)).tap()
        wait("a drawing") { ($0["drawings"] as? Int) == 1 }
        shot("trend line drawn")
        // A tap on the line's middle selects it: the bar gets Delete.
        let del = app.buttons["Delete Drawing"].firstMatch
        if !del.exists { chart.coordinate(withNormalizedOffset: CGVector(dx: 0.45, dy: 0.40)).tap() }
        XCTAssertTrue(del.waitForExistence(timeout: 3), "No Delete Drawing for the selected line")
        shot("drawing selected")
        del.tap()
        wait("drawing deleted") { ($0["drawings"] as? Int) == 0 }
        // Magnet back as it was.
        app.buttons["Magnet: snap points to the nearest high, low, open or close"].firstMatch.tap()
    }

    // MARK: A long press: the crosshair, and the chart menu at it

    func testCrosshairAnchorsVWAP() {
        launch(["CHARTIZER_TAB": "chart", "CHARTIZER_SYMBOL": "AAPL"])
        wait("bars") { ($0["bars"] as? Int ?? 0) > 50 }
        XCTAssertTrue(chart.waitForExistence(timeout: 5))
        let before = probe()["studies"] as? [String] ?? []
        chart.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45)).press(forDuration: 1)
        shot("crosshair after a long press")
        openChartMenu()
        tapMenuItem("Anchor VWAP Here", prefix: true)
        wait("a VWAP anchored at the crosshair") { ($0["studies"] as? [String] ?? []).count == before.count + 1 }
        shot("anchored VWAP")
    }

    // MARK: Row 21: zoom out past a short history

    func testZoomPastHistory() {
        launch(["CHARTIZER_TAB": "chart", "CHARTIZER_SYMBOL": "COINBASE:SOLUSD", "CHARTIZER_INTERVAL": "M"])
        wait("bars") { ($0["bars"] as? Int ?? 0) > 5 }
        XCTAssertTrue(chart.waitForExistence(timeout: 5))
        let bars = Double(probe()["bars"] as? Int ?? 0)
        for _ in 0..<4 { chart.pinch(withScale: 0.4, velocity: -1.5) }
        RunLoop.current.run(until: Date().addingTimeInterval(1))
        let w = zoom()["*|w"] ?? 99
        shot("zoomed out past the history")
        XCTAssertLessThan(w * bars, Double(chart.frame.width) * 0.9,
                          "\(Int(bars)) bars at \(w) pt each should leave empty room in a \(Int(chart.frame.width)) pt chart")
    }

    // MARK: Row 79: a legend line's menu (hide, settings, remove: the buttons the desktops show under the pointer)

    func testLegendLines() {
        launch(["CHARTIZER_TAB": "chart", "CHARTIZER_SYMBOL": "AAPL", "CHARTIZER_STUDIES": "RSI", "CHARTIZER_COMPARE": "QQQ"])
        wait("bars") { ($0["bars"] as? Int ?? 0) > 50 }
        for (line, remove) in [("RSI 14", "Remove RSI"), ("QQQ", "Remove Compare QQQ")] {
            let row = app.staticTexts[line].firstMatch
            XCTAssertTrue(row.waitForExistence(timeout: 10), "No legend line \(line)")
            row.press(forDuration: 1)
            tapMenuItem("Hide")
            RunLoop.current.run(until: Date().addingTimeInterval(1))
            shot("\(line) hidden")
            row.press(forDuration: 1)
            tapMenuItem("Show")
            RunLoop.current.run(until: Date().addingTimeInterval(1))
            if line == "RSI 14" {
                row.tap()
                XCTAssertTrue(app.buttons["Done"].firstMatch.waitForExistence(timeout: 5), "A tap should open the settings")
                shot("\(line) settings")
                app.buttons["Done"].firstMatch.tap()
                RunLoop.current.run(until: Date().addingTimeInterval(1))
            }
            row.press(forDuration: 1)
            tapMenuItem(remove)
            XCTAssertTrue(row.waitForNonExistence(timeout: 5), "\(line) should be gone")
        }
        shot("both removed")
    }

    // MARK: Row 46: stretch the price axis by dragging it, double-tap to fit

    func testPriceAxisStretch() {
        launch(["CHARTIZER_TAB": "chart", "CHARTIZER_SYMBOL": "AAPL"])
        wait("bars") { ($0["bars"] as? Int ?? 0) > 50 }
        XCTAssertTrue(chart.waitForExistence(timeout: 5))
        let start = chart.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.35))
        start.press(forDuration: 0.05, thenDragTo: chart.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.15)))
        wait("a stretched price scale") { _ in self.zoom().keys.contains { $0.hasSuffix("|ps") } }
        shot("price axis stretched")
        chart.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.35)).doubleTap()
        wait("the scale back on auto") { _ in !self.zoom().keys.contains { $0.hasSuffix("|ps") } }
        shot("price axis fitted again")
    }

    // MARK: Row 36: payoff chart zoom

    func testPayoffZoom() {
        launch(["CHARTIZER_TAB": "chart", "CHARTIZER_SYMBOL": "AAPL", "CHARTIZER_SHEET": "options", "CHARTIZER_OPTIONS_PAGE": "strategy",
                "CHARTIZER_DO": "strategy:iron_condor"])
        wait("four legs", timeout: 30) { ($0["legs"] as? Int) == 4 }
        let payoff = app.descendants(matching: .any)["payoffChart"].firstMatch
        XCTAssertTrue(payoff.waitForExistence(timeout: 10))
        payoff.pinch(withScale: 2.5, velocity: 2)
        wait("a payoff zoom") { (($0["payoff"] as? [String: Double]) ?? [:])["lo"] != nil }
        let z = probe()["payoff"] as? [String: Double] ?? [:]
        shot("payoff zoomed in")
        let mid = payoff.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        mid.press(forDuration: 0.05, thenDragTo: payoff.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5)))
        wait("the payoff panned") { (($0["payoff"] as? [String: Double]) ?? [:])["lo"] != z["lo"] }
        shot("payoff panned")
        payoff.doubleTap()
        wait("the payoff fitted") { (($0["payoff"] as? [String: Double]) ?? [:]).isEmpty }
        shot("payoff fitted")
    }

    // MARK: Row 64: broker setup help

    func testBrokerHelp() {
        launch(["CHARTIZER_TAB": "settings", "CHARTIZER_SETTINGS_PAGE": "data"])
        let help = app.buttons.matching(NSPredicate(format: "label ENDSWITH 'setup help'")).firstMatch
        XCTAssertTrue(help.waitForExistence(timeout: 10), "No broker help button")
        help.tap()
        let text = app.staticTexts.matching(NSPredicate(format: "label CONTAINS[c] 'API' OR label CONTAINS[c] 'key'")).firstMatch
        XCTAssertTrue(text.waitForExistence(timeout: 5), "The help didn't open")
        shot("broker help")
    }

    // MARK: Rows 15 and 66: tick flash (watchlist and toolbar price), with fake ticks

    func testTickFlash() {
        launch(["CHARTIZER_FAKE_TICKS": "1"])
        let before = probe()["listFlashes"] as? Int ?? 0
        wait("watchlist flashes", timeout: 30) { ($0["listFlashes"] as? Int ?? 0) >= before + 4 }
        for i in 0..<6 { shot("watchlist flash \(i)"); RunLoop.current.run(until: Date().addingTimeInterval(0.11)) }
        app.tabBars.buttons["Chart"].tap()
        let f = probe()["flash"] as? Int ?? 0
        wait("toolbar price flashes", timeout: 20) { ($0["flash"] as? Int ?? 0) >= f + 2 }
        for i in 0..<6 { shot("toolbar flash \(i)"); RunLoop.current.run(until: Date().addingTimeInterval(0.11)) }
    }
}
