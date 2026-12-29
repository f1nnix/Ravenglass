// A line of code on a grid of equal cells: which cell every character is in,
// and where the line breaks if it is too long.

import Foundation

struct Shape {
    let units: [UInt16]
    /// The cell each UTF-16 unit begins in, and one more for the end; empty
    /// if it is the unit's own number.
    private let at: [Int32]
    /// The unit every row begins with; the first is 0.
    let breaks: [Int]
    /// How far the rows after the first are moved in.
    let indent: Int

    static let tab = 4

    /// `width`: cells in a row.
    init(_ line: String, width: Int) {
        units = Array(line.utf16)
        at = units.contains(where: { $0 >= 0x300 || $0 == 9 || $0 == 0 }) ? Shape.places(units) : []
        let end = at.isEmpty ? units.count : Int(at[units.count])
        guard end > width, width > 8 else { (breaks, indent) = ([0], 0); return }
        let lead = units.firstIndex { $0 != 32 && $0 != 9 } ?? 0
        indent = min((at.isEmpty ? lead : Int(at[lead])) + 2, width / 2)
        breaks = Shape.breaks(units, at, width, indent, lead)
    }

    func cell(_ unit: Int) -> Int { at.isEmpty ? unit : Int(at[unit]) }

    /// The row a unit is in.
    func row(_ unit: Int) -> Int {
        var (a, b) = (0, breaks.count)
        while b - a > 1 {
            let m = (a + b) / 2
            if breaks[m] <= unit { a = m } else { b = m }
        }
        return a
    }

    func units(ofRow r: Int) -> Range<Int> { breaks[r]..<(r + 1 < breaks.count ? breaks[r + 1] : units.count) }

    /// Cells from the left edge of the text to a unit in row `r`.
    func x(_ unit: Int, inRow r: Int) -> Int { cell(unit) - cell(breaks[r]) + (r == 0 ? 0 : indent) }

    /// The unit whose left edge is the closest to `x` cells in row `r`.
    func unit(atX x: Double, inRow r: Int) -> Int {
        let range = units(ofRow: r)
        var best = range.lowerBound
        var (a, b) = (range.lowerBound, range.upperBound)
        while a <= b {
            let m = (a + b) / 2
            if Double(self.x(m, inRow: r)) <= x { (best, a) = (m, m + 1) } else { b = m - 1 }
        }
        if best < range.upperBound {
            var next = best + 1
            while next < range.upperBound, cell(next) == cell(best) || Shape.isLow(units[next]) { next += 1 }
            let (left, right) = (Double(self.x(best, inRow: r)), Double(self.x(next, inRow: r)))
            if x > (left + right) / 2 { best = next }
        }
        while best > range.lowerBound, best < units.count, Shape.isLow(units[best]) { best -= 1 }
        return best
    }

    /// The units of row `r` that are seen between these cells, and the rest of
    /// the words at both ends: a letter may take its shape from the next one.
    func units(ofRow r: Int, from: Double, to: Double) -> Range<Int> {
        let all = units(ofRow: r)
        var (a, b) = (unit(atX: from, inRow: r), unit(atX: to, inRow: r))
        let (first, last) = (max(all.lowerBound, a - 64), min(all.upperBound, b + 64))
        while a > first, units[a - 1] != 32 { a -= 1 }
        while b < last, units[b] != 32 { b += 1 }
        while a > all.lowerBound, a < units.count, Shape.isLow(units[a]) { a -= 1 }
        while b < all.upperBound, Shape.isLow(units[b]) { b += 1 }
        return a..<max(a, b)
    }

    static func isLow(_ u: UInt16) -> Bool { u & 0xFC00 == 0xDC00 }

    /// The same widths as the core's `lines::cells`.
    static func cells(_ c: UInt32) -> Int {
        switch c {
        case 0..<0x300: 1
        case 0x300...0x36F, 0x200B...0x200F, 0xFE00...0xFE0F: 0
        case 0x1100...0x115F, 0x2E80...0xA4CF, 0xAC00...0xD7A3, 0xF900...0xFAFF, 0xFE30...0xFE6F, 0xFF00...0xFF60, 0xFFE0...0xFFE6, 0x1F300...0x1FAFF, 0x20000...0x3FFFD: 2
        default: 1
        }
    }

    private static func places(_ units: [UInt16]) -> [Int32] {
        var out = [Int32](repeating: 0, count: units.count + 1)
        var x = 0, i = 0
        while i < units.count {
            out[i] = Int32(x)
            let u = units[i]
            if u == 9 {
                x += tab - x % tab
            } else if u & 0xFC00 == 0xD800, i + 1 < units.count, isLow(units[i + 1]) {
                i += 1
                out[i] = Int32(x)
                x += cells(0x10000 + (UInt32(u & 0x3FF) << 10 | UInt32(units[i] & 0x3FF)))
            } else {
                x += cells(UInt32(u))
            }
            i += 1
        }
        out[units.count] = Int32(x)
        return out
    }

    /// After spaces and marks if there is one in the second half of the row,
    /// else in the middle of a word.
    private static func breaks(_ units: [UInt16], _ at: [Int32], _ width: Int, _ indent: Int, _ lead: Int) -> [Int] {
        func cell(_ i: Int) -> Int { at.isEmpty ? i : Int(at[i]) }
        var out = [0], start = 0, room = width, good = 0
        var i = 0
        while i < units.count {
            let u = units[i]
            if cell(i + 1) - cell(start) > room, i > start, u != 32, !isLow(u) {
                start = good > start && cell(good) - cell(start) > room / 2 ? good : i
                out.append(start)
                (room, good) = (width - indent, start)
                i = start
                continue
            }
            if i >= lead, u == 32 || u == 0x2C || u == 0x3B || u == 0x28 || u == 0x7B || u == 0x5B || u == 0x2F || u == 0x7C || u == 0x26 { good = i + 1 }
            i += 1
        }
        return out
    }
}
