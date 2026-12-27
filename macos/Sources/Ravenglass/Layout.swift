// What is in the code's column, from top to bottom, for one state of the
// file: whole or folded, with old code opened here and there. Heights are
// counted in rows; a folded place takes two.

import Foundation

/// A row that keeps its identity while the column changes round it.
struct RowKey: Hashable {
    enum Kind: UInt8 { case new, old, gap }
    var kind: Kind
    /// A line; of a gap, the number of the change after it.
    var line: Int32
    /// Which row of a line that takes several.
    var part: Int32 = 0
}

final class Layout {
    struct Item {
        var kind: RowKey.Kind
        var line: Int32
        /// The change it belongs to, -1: none.
        var change: Int32
        var top: Int32
        var rows: Int32
    }

    /// The lines of a change that stand together.
    struct Block {
        var kind: RowKey.Kind
        var change: Int
        var top, rows: Int
        var first: Int
    }

    /// Lines left round a change when the rest is folded.
    static let context = 3
    /// Fewer lines aren't worth folding.
    static let least = 4

    let doc: Doc
    let width: Int
    private(set) var items: [Item] = []
    private(set) var blocks: [Block] = []
    /// Changes that only took lines away, and where.
    private(set) var cuts: [(change: Int, top: Int)] = []
    /// Folded lines by the change after them.
    private(set) var gaps: [Int: Range<Int>] = [:]
    private(set) var rows = 0
    private var newItem: [Int32]
    private var oldItem: [Int: Int32] = [:]
    let shapes: Shapes

    init(doc: Doc, width: Int, fold: Bool, old: Set<Int>, open: Set<Int>, shapes: Shapes) {
        (self.doc, self.width, self.shapes) = (doc, width, shapes)
        let count = doc.new.count, changes = doc.changes
        newItem = [Int32](repeating: -1, count: count)
        items.reserveCapacity(count + 16)
        let folds = fold && !changes.isEmpty && !doc.isGone
        var line = 0
        for i in 0...changes.count {
            let next = i < changes.count ? changes[i].new.lowerBound : count
            // The lines between two changes.
            let from = i == 0 ? 0 : line + Layout.context, to = i == changes.count ? count : next - Layout.context
            if folds, to - from >= Layout.least {
                add(line..<from, -1)
                if open.contains(i) {
                    add(from..<to, -1)
                } else {
                    gaps[i] = from..<to
                    push(.gap, i, -1, 2)
                }
                add(to..<next, -1)
            } else {
                add(line..<next, -1)
            }
            guard i < changes.count else { break }
            let c = changes[i]
            if !c.old.isEmpty, old.contains(i) || doc.isGone {
                let top = rows
                for l in c.old {
                    oldItem[l] = Int32(items.count)
                    push(.old, l, i, shapes.rows(doc.old, true, l, width))
                }
                blocks.append(Block(kind: .old, change: i, top: top, rows: rows - top, first: c.old.lowerBound))
            } else if c.new.isEmpty {
                cuts.append((i, rows))
            }
            if !c.new.isEmpty {
                let top = rows
                add(c.new, i)
                blocks.append(Block(kind: .new, change: i, top: top, rows: rows - top, first: c.new.lowerBound))
            }
            line = c.new.upperBound
        }
    }

    private func add(_ lines: Range<Int>, _ change: Int) {
        for l in lines {
            newItem[l] = Int32(items.count)
            push(.new, l, change, shapes.rows(doc.new, false, l, width))
        }
    }

    private func push(_ kind: RowKey.Kind, _ line: Int, _ change: Int, _ n: Int) {
        items.append(Item(kind: kind, line: Int32(line), change: Int32(change), top: Int32(rows), rows: Int32(n)))
        rows += n
    }

    /// The item that takes this row, or the closest one.
    func index(atRow row: Int) -> Int {
        var (a, b) = (0, items.count)
        while b - a > 1 {
            let m = (a + b) / 2
            if Int(items[m].top) <= row { a = m } else { b = m }
        }
        return a
    }

    func index(of kind: RowKey.Kind, _ line: Int) -> Int? {
        switch kind {
        case .new: line >= 0 && line < newItem.count && newItem[line] >= 0 ? Int(newItem[line]) : nil
        case .old: oldItem[line].map(Int.init)
        case .gap: gaps[line] == nil ? nil : items.indices.first { items[$0].kind == .gap && Int(items[$0].line) == line }
        }
    }

    /// Where a row is, if it is there.
    func top(of key: RowKey) -> Int? {
        guard let i = index(of: key.kind, Int(key.line)) else { return nil }
        return Int(items[i].top) + (key.kind == .gap ? 0 : min(Int(key.part), Int(items[i].rows) - 1))
    }

    func key(atRow row: Int) -> RowKey? {
        guard !items.isEmpty else { return nil }
        let i = items[index(atRow: min(max(row, 0), rows - 1))]
        return RowKey(kind: i.kind, line: i.line, part: i.kind == .gap ? 0 : Int32(min(max(row, 0), rows - 1)) - i.top)
    }

    /// The first row of a change and the one after its last.
    func extent(of change: Int) -> Range<Int>? {
        let own = blocks.filter { $0.change == change }
        if let a = own.first, let b = own.last { return a.top..<b.top + b.rows }
        return cuts.first { $0.change == change }.map { $0.top..<$0.top }
    }

    /// The line of the new text that is at a row, or would be.
    func line(atRow row: Int) -> Int {
        guard !items.isEmpty else { return 0 }
        let i = items[index(atRow: row)]
        switch i.kind {
        case .new: return Int(i.line)
        case .old: return doc.changes[Int(i.change)].new.lowerBound
        case .gap: return gaps[Int(i.line)]?.lowerBound ?? 0
        }
    }

    /// The gap a line is folded in.
    func gap(with line: Int) -> Int? { gaps.first { $0.value.contains(line) }?.key }
}

/// Lines that were shaped, for one width.
final class Shapes {
    private struct Key: Hashable { let old: Bool, line: Int }
    private var known: [Key: Shape] = [:]
    /// How many rows a long line takes.
    private var counts: [Key: Int] = [:]
    private var width = 0

    func of(_ side: Side, _ old: Bool, _ line: Int, _ width: Int) -> Shape {
        begin(width)
        let key = Key(old: old, line: line)
        if let s = known[key] { return s }
        if known.count > 4000 { known.removeAll(keepingCapacity: true) }
        let s = Shape(side.string(line), width: width)
        known[key] = s
        return s
    }

    func rows(_ side: Side, _ old: Bool, _ line: Int, _ width: Int) -> Int {
        guard side.cells(line) > width else { return 1 }
        begin(width)
        let key = Key(old: old, line: line)
        if let n = counts[key] { return n }
        let n = Shape(side.string(line), width: width).breaks.count
        counts[key] = n
        return n
    }

    private func begin(_ w: Int) {
        guard w != width else { return }
        (width, known, counts) = (w, [:], [:])
    }
}
