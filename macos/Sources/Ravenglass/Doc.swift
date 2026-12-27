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

/// One of the two texts.
final class Side {
    private let bytes: Data
    private let lines: [UInt32]
    let colours, words: Marks

    init(_ d: Document, old: Bool) {
        bytes = d.text(old: old)
        lines = d.lines(old: old).numbers
        colours = Marks(d.colours(old: old))
        words = Marks(d.words(old: old))
    }

    var count: Int { lines.count / 3 }
    /// Width in cells.
    func cells(_ line: Int) -> Int { Int(lines[line * 3 + 2]) }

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
