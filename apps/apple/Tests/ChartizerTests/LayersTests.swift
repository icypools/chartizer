import XCTest
@testable import Chartizer

final class LayersTests: XCTestCase {
    func testShippedOrderAndMoves() {
        let vp = Study(.vpVisible), bb = Study(.bb)
        let studies = [bb, vp]
        let present = Layers.present(studies: studies, hasAverages: true, compares: ["MSFT"])
        XCTAssertEqual(present, ["volume", "st:\(vp.id)", "price", "ma", "st:\(bb.id)", "cmp:MSFT", "drawings"])
        // Volume profile to the front.
        let o = Layers.moved([], key: "st:\(vp.id)", .front, present: present, studies: studies)!
        XCTAssertEqual(o.last, "st:\(vp.id)")
        // Already at the back: no move.
        XCTAssertNil(Layers.moved([], key: "volume", .back, present: present, studies: studies))
        // Price one step back swaps with the profile.
        let p = Layers.moved([], key: "price", .backward, present: present, studies: studies)!
        XCTAssertEqual(Array(p.prefix(3)), ["volume", "price", "st:\(vp.id)"])
    }

    func testNewItemsTakeTheirShippedPlace() {
        let vp = Study(.vpVisible)
        // Saved order without the moving averages and with price at the back; averages come back after price.
        let r = Layers.resolve(["price", "volume", "drawings"], present: ["volume", "price", "ma", "drawings"], studies: [vp])
        XCTAssertEqual(r, ["price", "volume", "ma", "drawings"])
    }

    /// The wrappers remember their last answer: a changed input (a study's kind, a compare) gives a new one.
    func testMemoFollowsInputs() {
        var vp = Study(.vpVisible)
        let a = Layers.present(studies: [vp], hasAverages: false, compares: [])
        XCTAssertEqual(a, ["volume", "st:\(vp.id)", "price", "drawings"])
        vp.kind = .bb
        XCTAssertEqual(Layers.present(studies: [vp], hasAverages: false, compares: []), ["volume", "price", "st:\(vp.id)", "drawings"])
        XCTAssertEqual(Layers.present(studies: [vp], hasAverages: false, compares: ["X"]).last, "drawings")
        XCTAssertEqual(Layers.present(studies: [vp], hasAverages: false, compares: ["X"]).dropLast().last, "cmp:X")
        let p = ["volume", "price", "drawings"]
        XCTAssertEqual(Layers.resolve(["price", "volume"], present: p, studies: []), ["price", "volume", "drawings"])
        XCTAssertEqual(Layers.resolve([], present: p, studies: []), p)
    }
}
