import XCTest
@testable import Chartizer

/// Typed dates: the region's order is the app's to tell; what the text means is the core's (date_presets.rs).
final class DateFieldTests: XCTestCase {
    func testTheRegionsOrder() {
        XCTAssertFalse(DateField.dayFirst(Locale(identifier: "en_US")))
        for l in ["de_DE", "en_GB", "it_IT"] { XCTAssertTrue(DateField.dayFirst(Locale(identifier: l)), l) }
    }

    func testTypedDate() {
        let row: [String: Any] = ["kind": "date", "value": 1_700_000_000.0, "min": NSNull(), "max": 4_000_000_000.0, "time": false]
        let r = RustCore.answer("dateChange", ["row": row, "text": "15/1/2024", "dayFirst": true])
        XCTAssertEqual(r.text("text"), "2024-01-15")
        XCTAssertFalse(RustCore.answer("dateChange", ["row": row, "text": "13/45/2024", "dayFirst": true])["value"] is Double)
    }
}
