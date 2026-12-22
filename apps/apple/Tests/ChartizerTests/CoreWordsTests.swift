import XCTest
@testable import Chartizer

/// Where Swift still spells out what the core also knows, the two must agree.
final class CoreWordsTests: XCTestCase {
    func testChartStyleDefaults() { XCTAssertEqual(Defaults.chartStyle, ChartStyle()) }

    /// The enums' raw values the core checks settings.json against are the Swift enums' cases.
    func testEnumValues() {
        guard let e = RustCore.call("uiEnums", [:]) else { return XCTFail("no answer") }
        func eq(_ k: String, _ v: [String]) { XCTAssertEqual(e[k] as? [String], v, k) }
        eq("StudyKind", StudyKind.allCases.map(\.rawValue)); eq("MovingAverage.Kind", MovingAverage.Kind.allCases.map(\.rawValue))
        eq("PriceSource", PriceSource.allCases.map(\.rawValue)); eq("DrawingTool", DrawingTool.allCases.map(\.rawValue))
        eq("ChartType", ChartType.allCases.map(\.rawValue)); eq("Interval", Interval.allCases.map(\.rawValue))
        eq("ProviderKind", ProviderKind.allCases.map(\.rawValue)); eq("AppearanceMode", AppearanceMode.allCases.map(\.rawValue))
        eq("VPStyle", VPStyle.allCases.map(\.rawValue)); eq("NetVolumeOptions.Mode", NetVolumeOptions.Mode.allCases.map(\.rawValue))
    }
}
