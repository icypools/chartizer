import XCTest
@testable import Chartizer

/// Where Swift still spells out what the core also knows, the two must agree.
final class CoreWordsTests: XCTestCase {
    /// The enums' raw values the core checks settings.json against are the Swift enums' cases.
    func testEnumValues() {
        guard let e = RustCore.call("uiEnums", [:]) else { return XCTFail("no answer") }
        func eq(_ k: String, _ v: [String]) { XCTAssertEqual(e[k] as? [String], v, k) }
        eq("DrawingTool", DrawingTool.allCases.map(\.rawValue))
        eq("ChartType", ChartType.allCases.map(\.rawValue)); eq("Interval", Interval.allCases.map(\.rawValue))
        eq("ProviderKind", ProviderKind.allCases.map(\.rawValue)); eq("AppearanceMode", AppearanceMode.allCases.map(\.rawValue))
    }
}
