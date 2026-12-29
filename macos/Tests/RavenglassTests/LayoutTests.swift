import XCTest
@testable import Ravenglass

final class ShapeTests: XCTestCase {
    func testAShortLineIsOneRow() {
        let s = Shape("let a = 1", width: 80)
        XCTAssertEqual(s.breaks, [0])
        XCTAssertEqual(s.x(4, inRow: 0), 4)
    }

    func testALongLineBreaksAfterWordsAndIsMovedIn() {
        let s = Shape("    one two three four five six seven", width: 20)
        XCTAssertEqual(s.breaks.map { String(decoding: s.units[$0...].prefix(4), as: UTF16.self) }, ["    ", "four", "seve"])
        XCTAssertEqual(s.indent, 6)
        XCTAssertEqual(s.x(s.breaks[1], inRow: 1), 6)
        XCTAssertEqual(s.row(s.breaks[2]), 2)
    }

    func testAWordWithoutEndIsCut() {
        let s = Shape(String(repeating: "x", count: 50), width: 20)
        XCTAssertEqual(s.breaks, [0, 20, 38])
    }

    func testOfAWholeLineOnlyWhatIsSeenIsDrawnUpToTheEndsOfItsWords() {
        let s = Shape("one two three four five", width: .max)
        XCTAssertEqual(s.breaks, [0])
        XCTAssertEqual(s.units(ofRow: 0, from: 5, to: 10), 4..<13)
        XCTAssertEqual(s.units(ofRow: 0, from: 0, to: 100), 0..<23)
        XCTAssertEqual(s.units(ofRow: 0, from: 90, to: 100), 19..<23)
        XCTAssertEqual(Shape("", width: .max).units(ofRow: 0, from: 5, to: 10), 0..<0)
        // A word without end isn't drawn whole, nor is a face cut in two.
        let long = Shape(String(repeating: "\u{1F600}", count: 500), width: .max).units(ofRow: 0, from: 400, to: 500)
        XCTAssertLessThan(long.count, 240)
        XCTAssertEqual(long.lowerBound % 2, 0)
        XCTAssertEqual(long.upperBound % 2, 0)
    }

    func testTabsWideLettersAndMarksHaveTheirCells() {
        let s = Shape("\ta漢\u{1F600}e\u{301}z", width: 80)
        // tab 4, a, two of 漢, two of the face, e with its mark, z
        XCTAssertEqual((0...s.units.count).map(s.cell), [0, 4, 5, 7, 7, 9, 10, 10, 11])
        XCTAssertEqual(s.unit(atX: 7.2, inRow: 0), 3)
        XCTAssertEqual(s.unit(atX: 8.6, inRow: 0), 5)
    }

    func testAFaceIsNeverCutInHalf() {
        let s = Shape(String(repeating: "\u{1F600}", count: 30), width: 21)
        for b in s.breaks { XCTAssertEqual(b % 2, 0) }
    }

    func testWords() {
        let u = Array("let foo_bar = x+1".utf16)
        XCTAssertEqual(CodeView.word(u, 6), 4..<11)
        XCTAssertEqual(CodeView.word(u, 12), 12..<13)
    }
}
