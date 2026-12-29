// The open file as the core gives it: texts as bytes, everything about their
// lines as numbers. Nothing is made for a line until it is on the screen.

import Foundation
import RavenglassRust

extension Data {
    /// The 32-bit numbers it is made of.
    var numbers: [UInt32] {
        [UInt32](unsafeUninitializedCapacity: count / 4) { buffer, n in
            _ = copyBytes(to: buffer)
            n = count / 4
        }
    }
}

/// The marks of every line: `ravenglass_ffi::packed::spans`.
struct Marks {
    private let numbers: [UInt32]
    private let lines: Int

    init(_ data: Data) {
        numbers = data.numbers
        lines = Int(numbers.first ?? 0)
    }

    func each(_ line: Int, _ body: (_ start: Int, _ length: Int, _ kind: Int) -> Void) {
        guard line >= 0, line + 1 < lines else { return }
        let base = 1 + lines
        for i in Int(numbers[1 + line])..<Int(numbers[2 + line]) {
            body(Int(numbers[base + i * 3]), Int(numbers[base + i * 3 + 1]), Int(numbers[base + i * 3 + 2]))
        }
    }
}

/// What can be folded: `ravenglass_ffi::packed::blocks`.
struct Blocks {
    struct Block {
        let head, end, indent: Int
        /// The one it is in, -1: none.
        let outer: Int
    }

    private let all: [Block]

    init(_ data: Data) {
        let n = data.numbers
        var out: [Block] = [], open: [Int] = []
        out.reserveCapacity(n.count / 3)
        for i in stride(from: 0, to: n.count, by: 3) {
            let head = Int(n[i])
            while let last = open.last, out[last].end <= head { open.removeLast() }
            out.append(Block(head: head, end: Int(n[i + 1]), indent: Int(n[i + 2]), outer: open.last ?? -1))
            open.append(out.count - 1)
        }
        all = out
    }

    /// The last block that begins at a line or before it.
    private func last(_ line: Int) -> Int {
        var (a, b) = (0, all.count)
        while a < b {
            let m = (a + b) / 2
            if all[m].head <= line { a = m + 1 } else { b = m }
        }
        return a - 1
    }

    func beginning(_ line: Int) -> Block? {
        let i = last(line)
        return i >= 0 && all[i].head == line ? all[i] : nil
    }

    /// The blocks a line is in, not those it begins, from the smallest.
    func each(around line: Int, _ body: (Block) -> Void) {
        var i = last(line - 1)
        while i >= 0 {
            if all[i].end > line { body(all[i]) }
            i = all[i].outer
        }
    }
}

/// One of the two texts.
final class Side {
    private let bytes: Data
    private let lines: [UInt32]
    let colours, words: Marks
    let blocks: Blocks

    init(_ d: Document, old: Bool) {
        bytes = d.text(old: old)
        let numbers = d.lines(old: old).numbers
        lines = numbers
        longest = Int(stride(from: 2, to: numbers.count, by: 3).reduce(0) { max($0, numbers[$1]) })
        colours = Marks(d.colours(old: old))
        words = Marks(d.words(old: old))
        blocks = Blocks(d.blocks(old: old))
    }

    var count: Int { lines.count / 3 }
    /// The width of the longest line, in cells.
    let longest: Int
    /// Width in cells.
    func cells(_ line: Int) -> Int { Int(lines[line * 3 + 2]) }

    /// Cells before a line's text; an empty one has room for any.
    func lead(_ shape: Shape) -> Int { shape.units.firstIndex { $0 != 32 && $0 != 9 }.map(shape.cell) ?? .max }

    func string(_ line: Int) -> String {
        guard line >= 0, line < count else { return "" }
        let start = bytes.startIndex
        return String(decoding: bytes[start + Int(lines[line * 3])..<start + Int(lines[line * 3 + 1])], as: UTF8.self)
    }
}

struct Change {
    let old, new: Range<Int>
}

final class Doc {
    let core: Document
    let id: UInt64
    let kind: DocumentKind
    let note: DocumentNote
    let old, new: Side
    let changes: [Change]
    /// The whole file came or went: its lines aren't told from others.
    let isNew, isGone: Bool

    init(_ d: Document, status: FileStatus?) {
        core = d
        (id, kind, note) = (d.id(), d.kind(), d.note())
        (old, new) = (Side(d, old: true), Side(d, old: false))
        let n = d.changes().numbers
        changes = stride(from: 0, to: n.count, by: 4).map { Change(old: Int(n[$0])..<Int(n[$0 + 1]), new: Int(n[$0 + 2])..<Int(n[$0 + 3])) }
        isNew = status == .added
        isGone = new.count == 0 && old.count > 0
    }

    /// The width of the longest line, in cells.
    var longest: Int { max(old.longest, new.longest) }

    /// The change a line belongs to, or the first one after it.
    func change(at line: Int) -> Int {
        var (a, b) = (0, changes.count)
        while a < b {
            let m = (a + b) / 2
            if changes[m].new.upperBound <= line { a = m + 1 } else { b = m }
        }
        return a
    }
}
