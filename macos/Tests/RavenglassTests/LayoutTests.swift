import RavenglassRust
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

/// A text of so many lines with these changes in it, without the core.
private final class Sample: Document, @unchecked Sendable {
    private var count = 0, hunks: [Change] = []

    convenience init(lines: Int, changes: [Change]) {
        self.init(noHandle: NoHandle())
        (count, hunks) = (lines, changes)
    }

    private func pack(_ n: [Int]) -> Data { n.map(UInt32.init).withUnsafeBytes { Data($0) } }

    override func id() -> UInt64 { 1 }
    override func kind() -> DocumentKind { .text }
    override func note() -> DocumentNote { .none }
    override func text(old: Bool) -> Data { Data(repeating: 120, count: count) }
    override func lines(old: Bool) -> Data { pack((0..<count).flatMap { [$0, $0 + 1, 1] }) }
    override func colours(old: Bool) -> Data { Data() }
    override func words(old: Bool) -> Data { Data() }
    override func blocks(old: Bool) -> Data { Data() }
    override func changes() -> Data { pack(hunks.flatMap { [$0.old.lowerBound, $0.old.upperBound, $0.new.lowerBound, $0.new.upperBound] }) }
}

final class AsideTests: XCTestCase {
    private func layout(_ lines: Int, _ changes: [Change], fold: Bool, open: Set<Int> = [], aside: [Int: Int]) -> Layout {
        Layout(doc: Doc(Sample(lines: lines, changes: changes), status: .modified), width: 80, fold: fold, old: [], open: open, closed: [], aside: aside, shapes: Shapes())
    }

    func testChangesOfAnotherBlockAreOneRow() {
        let changes = [Change(old: 10..<10, new: 10..<12), Change(old: 15..<16, new: 17..<18), Change(old: 60..<60, new: 62..<64)]
        let whole = layout(100, changes, fold: false, aside: [0: 1, 1: 1])
        XCTAssertEqual(whole.gaps, [whole.key(away: 0): 10..<18])
        XCTAssertEqual(whole.away(gap: whole.key(away: 0))?.changes, 0...1)
        XCTAssertNotNil(whole.index(of: .new, 62))
        // Only the changes: what is round them goes with them.
        let few = layout(100, changes, fold: true, aside: [0: 1, 1: 1])
        XCTAssertEqual(few.gaps[few.key(away: 0)], 0..<59)
        XCTAssertEqual(few.gaps[3], 67..<100)
    }

    /// Whatever is folded, each line is either on the screen or in one gap,
    /// and what is this block's own is on the screen.
    func testNoLineIsLost() {
        var random = SystemRandomNumberGenerator()
        for _ in 0..<3000 {
            var changes: [Change] = [], line = 0, old = 0
            for _ in 0..<Int.random(in: 1...7, using: &random) {
                let far = Int.random(in: changes.isEmpty ? 0...12 : 1...12, using: &random), added = Int.random(in: 0...3, using: &random), gone = Int.random(in: (added == 0 ? 1 : 0)...3, using: &random)
                (line, old) = (line + far, old + far)
                changes.append(Change(old: old..<old + gone, new: line..<line + added))
                (line, old) = (line + added, old + gone)
            }
            let count = line + Int.random(in: 0...12, using: &random), fold = Bool.random(using: &random)
            let aside = Dictionary(uniqueKeysWithValues: changes.indices.filter { _ in Bool.random(using: &random) }.map { ($0, 1) })
            let open = Set((0...changes.count).filter { _ in Int.random(in: 0..<4, using: &random) == 0 })
            let l = layout(count, changes, fold: fold, open: open, aside: aside)
            let what = "\(changes) of \(count), fold \(fold), open \(open), aside \(aside)"
            for i in 0..<count {
                let seen = l.index(of: .new, i) != nil, folded = l.gaps.values.filter { $0.contains(i) }.count
                XCTAssertEqual((seen ? 1 : 0) + folded, 1, "line \(i) of \(what)")
            }
            for (i, c) in changes.enumerated() where aside[i] == nil { for n in c.new { XCTAssertNotNil(l.index(of: .new, n), what) } }
            for i in aside.keys { XCTAssertEqual(l.aways.values.filter { $0.changes.contains(i) }.count, 1, what) }
            XCTAssertEqual(l.items.map(\.top), l.items.indices.map { n in l.items[..<n].reduce(0) { $0 + $1.rows } }, what)
        }
    }
}
