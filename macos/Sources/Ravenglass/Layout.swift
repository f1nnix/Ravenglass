// What is in the code's column, from top to bottom, for one state of the
// file: whole or folded, with old code opened here and there. Heights are
// counted in rows; a folded place takes two.

import Foundation
import RavenglassRust

/// A row that keeps its identity while the column changes round it.
struct RowKey: Hashable {
    enum Kind: UInt8 {
        /// Lines, a folded place, a box under a line.
        case new, old, gap, box
        var isLine: Bool { self == .new || self == .old }
    }
    var kind: Kind
    /// A line; of a gap, the number of the change after it; of a box, its
    /// own number.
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
    struct Run {
        var kind: RowKey.Kind
        var change: Int
        var top, rows: Int
        var first: Int
    }

    /// Room under a line: for a thread, or for a comment that is written.
    struct Box: Equatable {
        /// `nil`: the one that is written.
        var thread: String?
        var isOld: Bool
        var line, rows: Int
    }

    /// Changes that are the business of other blocks of the guide: one after
    /// another, folded together.
    struct Away {
        var changes: ClosedRange<Int>
        /// None, if they only took lines away.
        var lines: Range<Int>
    }

    /// Lines left round a change when the rest is folded.
    static let context = 3
    /// In a whole file such changes with fewer lines between them are folded
    /// together.
    static let near = 6
    /// Fewer lines aren't worth folding.
    static let least = 4

    let doc: Doc
    /// Cells in a row; `.max`: long lines aren't broken.
    let width: Int
    private(set) var items: [Item] = []
    private(set) var runs: [Run] = []
    /// Changes that only took lines away, and where.
    private(set) var cuts: [(change: Int, top: Int)] = []
    /// Folded lines by the change after them; where changes are folded, by
    /// `key(away:)`.
    private(set) var gaps: [Int: Range<Int>] = [:]
    /// The latter, by their first changes.
    private(set) var aways: [Int: Away] = [:]
    /// Lines of folded blocks by the line the block begins with, which is
    /// seen. A block whose first line isn't seen isn't folded.
    private(set) var shut: [Int: Range<Int>] = [:]
    private(set) var rows = 0
    /// Those of one line stand in this order.
    let boxes: [Box]
    /// Their items. One whose line isn't seen isn't seen either.
    private(set) var boxItems: [Int: Int] = [:]
    private var boxesByLine: [LineItem: [Int]]
    private var newItem: [Int32]
    private var oldItem: [Int: Int32] = [:]
    /// Lines in folded blocks; empty if there are none.
    private var isHidden: [Bool] = []
    let shapes: Shapes

    init(doc: Doc, width: Int, fold: Bool, old: Set<Int>, open: Set<Int>, closed: Set<Int>, aside: [Int: Int] = [:], boxes: [Box] = [], shapes: Shapes) {
        (self.doc, self.width, self.shapes, self.boxes) = (doc, width, shapes, boxes)
        boxesByLine = Dictionary(grouping: boxes.indices) { LineItem(old: boxes[$0].isOld, line: UInt32(boxes[$0].line)) }
        let count = doc.new.count, changes = doc.changes
        newItem = [Int32](repeating: -1, count: count)
        items.reserveCapacity(count + 16)
        let folds = fold && !changes.isEmpty && !doc.isGone
        /// The lines between two changes that are too far from both.
        let far = { (i: Int) -> Range<Int>? in
            // What is round the changes of another block is folded with them.
            if !open.contains(i), aside[i] != nil || aside[i - 1] != nil { return nil }
            let from = i == 0 ? 0 : changes[i - 1].new.upperBound + Layout.context, to = i == changes.count ? count : changes[i].new.lowerBound - Layout.context
            return folds && to - from >= Layout.least ? from..<to : nil
        }
        if !aside.isEmpty { putAway(aside, folds ? open : nil) }
        if !closed.isEmpty { hide(closed, but: (0...changes.count).filter { !open.contains($0) }.compactMap(far) + aways.values.map(\.lines)) }
        var line = 0, i = 0
        while i <= changes.count {
            defer { i += 1 }
            let away = aways[i]
            let next = away?.lines.lowerBound ?? (i < changes.count ? changes[i].new.lowerBound : count)
            if let far = far(i) {
                add(line..<far.lowerBound, -1)
                if open.contains(i) {
                    add(far, -1)
                } else if let first = far.first(where: { !isShut($0) }) {
                    gaps[i] = first..<far.upperBound
                    push(.gap, i, -1, 2)
                }
                add(far.upperBound..<next, -1)
            } else {
                add(line..<max(line, next), -1)
            }
            guard i < changes.count else { break }
            if let away {
                if let first = away.lines.isEmpty ? next : away.lines.first(where: { !isShut($0) }), !isShut(first) {
                    let key = key(away: i)
                    gaps[key] = first..<away.lines.upperBound
                    push(.gap, key, -1, 2)
                }
                (line, i) = (away.lines.upperBound, away.changes.upperBound)
                continue
            }
            let c = changes[i]
            // What was there before stands over the change, and is folded with it.
            if isShut(c.new.lowerBound) {
            } else if !c.old.isEmpty, old.contains(i) || doc.isGone {
                let top = rows
                for l in c.old {
                    oldItem[l] = Int32(items.count)
                    push(.old, l, i, shapes.rows(doc.old, true, l, width))
                }
                runs.append(Run(kind: .old, change: i, top: top, rows: rows - top, first: c.old.lowerBound))
            } else if c.new.isEmpty {
                cuts.append((i, rows))
            }
            let top = rows
            add(c.new, i)
            if rows > top { runs.append(Run(kind: .new, change: i, top: top, rows: rows - top, first: c.new.lowerBound)) }
            line = c.new.upperBound
        }
    }

    /// Which changes are folded together. `open`: the places between changes
    /// that were unfolded; `nil`: all of the file is seen.
    private func putAway(_ aside: [Int: Int], _ open: Set<Int>?) {
        let changes = doc.changes
        var i = 0
        while i < changes.count {
            defer { i += 1 }
            guard aside[i] != nil else { continue }
            var last = i
            while last + 1 < changes.count, aside[last + 1] != nil, open.map({ !$0.contains(last + 1) }) ?? (changes[last + 1].new.lowerBound - changes[last].new.upperBound <= Layout.near) { last += 1 }
            var from = changes[i].new.lowerBound, to = changes[last].new.upperBound
            if let open {
                if !open.contains(i) { from = i == 0 ? 0 : min(from, changes[i - 1].new.upperBound + Layout.context) }
                if !open.contains(last + 1) { to = last + 1 == changes.count ? doc.new.count : max(to, changes[last + 1].new.lowerBound - Layout.context) }
            }
            aways[i] = Away(changes: i...last, lines: from..<to)
            i = last
        }
    }

    /// The number of their gap: greater than that of any other.
    func key(away first: Int) -> Int { doc.changes.count + 1 + first }
    /// What is folded in a gap besides unchanged lines.
    func away(gap: Int) -> Away? { gap > doc.changes.count ? aways[gap - doc.changes.count - 1] : nil }

    /// What unfolds a gap.
    func opening(_ gap: Int) -> Input {
        away(gap: gap).map { .openAside(from: UInt32($0.changes.lowerBound), to: UInt32($0.changes.upperBound)) } ?? .openGap(change: UInt32(gap))
    }

    private func isShut(_ line: Int) -> Bool { line < isHidden.count && isHidden[line] }

    /// Folds these blocks, except those that begin in the folded places.
    private func hide(_ closed: Set<Int>, but gaps: [Range<Int>]) {
        isHidden = [Bool](repeating: false, count: doc.new.count)
        for head in closed.sorted() where !isShut(head) && !gaps.contains(where: { $0.contains(head) }) {
            guard let b = doc.new.blocks.beginning(head) else { continue }
            shut[head] = head + 1..<b.end
            for l in head + 1..<b.end { isHidden[l] = true }
        }
    }

    private func add(_ lines: Range<Int>, _ change: Int) {
        for l in lines where !isShut(l) {
            newItem[l] = Int32(items.count)
            push(.new, l, change, shapes.rows(doc.new, false, l, width))
        }
    }

    private func push(_ kind: RowKey.Kind, _ line: Int, _ change: Int, _ n: Int) {
        items.append(Item(kind: kind, line: Int32(line), change: Int32(change), top: Int32(rows), rows: Int32(n)))
        rows += n
        guard kind.isLine, !boxesByLine.isEmpty, let own = boxesByLine.removeValue(forKey: LineItem(old: kind == .old, line: UInt32(line))) else { return }
        for b in own {
            boxItems[b] = items.count
            push(.box, b, change, boxes[b].rows)
        }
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
        case .box: boxItems[line]
        }
    }

    /// Where a row is, if it is there.
    func top(of key: RowKey) -> Int? {
        guard let i = index(of: key.kind, Int(key.line)) else { return nil }
        return Int(items[i].top) + (key.kind == .gap ? 0 : min(Int(key.part), Int(items[i].rows) - 1))
    }

    /// The same, but `nil` if the line has fewer rows now.
    func row(of key: RowKey) -> Int? { top(of: key).flatMap { self.key(atRow: $0) == key ? $0 : nil } }

    func key(atRow row: Int) -> RowKey? {
        guard !items.isEmpty else { return nil }
        let i = items[index(atRow: min(max(row, 0), rows - 1))]
        return RowKey(kind: i.kind, line: i.line, part: i.kind == .gap ? 0 : Int32(min(max(row, 0), rows - 1)) - i.top)
    }

    /// The first row of a change and the one after its last.
    func extent(of change: Int) -> Range<Int>? {
        let own = runs.filter { $0.change == change }
        if let a = own.first, let b = own.last { return a.top..<b.top + b.rows }
        return cuts.first { $0.change == change }.map { $0.top..<$0.top }
    }

    /// The line of the new text that is at a row, or would be.
    func line(atRow row: Int) -> Int {
        guard !items.isEmpty else { return 0 }
        let i = items[index(atRow: row)]
        switch i.kind {
        case .box where !boxes[Int(i.line)].isOld: return boxes[Int(i.line)].line
        case .new: return Int(i.line)
        case .old, .box: return doc.changes[Int(i.change)].new.lowerBound
        case .gap: return gaps[Int(i.line)]?.lowerBound ?? 0
        }
    }

    /// The gap a line is folded in.
    func gap(with line: Int) -> Int? { gaps.first { $0.value.contains(line) }?.key }

    /// The beginning of the folded block a line is in.
    func block(with line: Int) -> Int? { isShut(line) ? shut.first { $0.value.contains(line) }?.key : nil }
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
