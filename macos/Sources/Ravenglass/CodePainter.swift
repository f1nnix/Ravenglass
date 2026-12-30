// Draws one row of code. The font's cells are all the same, so glyphs are
// put on a grid by themselves, without laying a line out; only what the font
// doesn't have goes through Core Text.

import AppKit
import CoreText
import Islands

@MainActor final class CodePainter {
    let font: CTFont
    let small: CTFont
    let cell: CGFloat
    let row: CGFloat
    private let baseline: CGFloat
    private var glyphs = [CGGlyph](repeating: 0, count: 65536)
    private var isKnown = [Bool](repeating: false, count: 65536)
    private var batch: [CGGlyph] = []
    private var places: [CGPoint] = []

    init(size: CGFloat) {
        let f = NSFont.monospacedSystemFont(ofSize: size, weight: .regular)
        font = f
        small = NSFont.monospacedSystemFont(ofSize: size - 2, weight: .regular)
        var g = CGGlyph(0), m = UniChar(77), advance = CGSize.zero
        CTFontGetGlyphsForCharacters(font, &m, &g, 1)
        CTFontGetAdvancesForGlyphs(font, .horizontal, &g, &advance, 1)
        cell = advance.width
        row = (size * (Island.Text.code.line ?? 20) / Island.Text.code.size).rounded()
        baseline = ((row + CTFontGetAscent(font) - CTFontGetDescent(font)) / 2).rounded()
        batch.reserveCapacity(256)
        places.reserveCapacity(256)
    }

    private func glyph(_ u: UInt16) -> CGGlyph {
        let i = Int(u)
        if !isKnown[i] {
            isKnown[i] = true
            var c = u, g = CGGlyph(0), advance = CGSize.zero
            if CTFontGetGlyphsForCharacters(font, &c, &g, 1) {
                CTFontGetAdvancesForGlyphs(font, .horizontal, &g, &advance, 1)
                if abs(advance.width - cell) < 0.1 { glyphs[i] = g }
            }
        }
        return glyphs[i]
    }

    /// The colour of every unit of a row, as runs. `range`: what is seen of it.
    func text(_ ctx: CGContext, _ shape: Shape, part: Int, _ range: Range<Int>, side: Side, line: Int, x: CGFloat, top: CGFloat = 0, look: Look, plain: CGColor? = nil) {
        guard !range.isEmpty else { return }
        var at = range.lowerBound
        if plain == nil {
            side.colours.each(line) { start, length, kind in
                let a = max(start, at), b = min(start + length, range.upperBound)
                guard a < b else { return }
                if at < a { run(ctx, shape, part, at..<a, x, top, look.text) }
                run(ctx, shape, part, a..<b, x, top, kind < look.code.count ? look.code[kind] : look.text)
                at = b
            }
        }
        if at < range.upperBound { run(ctx, shape, part, at..<range.upperBound, x, top, plain ?? look.text) }
    }

    private func run(_ ctx: CGContext, _ shape: Shape, _ part: Int, _ range: Range<Int>, _ x: CGFloat, _ top: CGFloat, _ colour: CGColor) {
        ctx.setFillColor(colour)
        batch.removeAll(keepingCapacity: true)
        places.removeAll(keepingCapacity: true)
        let units = shape.units
        var i = range.lowerBound
        while i < range.upperBound {
            let u = units[i]
            if u <= 32 { i += 1; continue }
            let g = u & 0xF800 == 0xD800 ? 0 : glyph(u)
            if g != 0, !isMark(shape, i + 1) {
                batch.append(g)
                places.append(CGPoint(x: x + CGFloat(shape.x(i, inRow: part)) * cell, y: -(top + baseline)))
                i += 1
            } else {
                let begin = i
                i += 1
                while i < range.upperBound, Shape.isLow(units[i]) || isMark(shape, i) || units[i - 1] == 0x200D || (isJoined(units[begin]) && isJoined(units[i])) { i += 1 }
                foreign(ctx, Array(units[begin..<i]), x + CGFloat(shape.x(begin, inRow: part)) * cell, top, colour)
            }
        }
        if !batch.isEmpty {
            ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
            CTFontDrawGlyphs(font, batch, places, batch.count, ctx)
        }
    }

    /// It stands over the letter before it and has no cell of its own.
    private func isMark(_ shape: Shape, _ i: Int) -> Bool {
        i < shape.units.count && shape.units[i] >= 0x300 && shape.units[i] & 0xF800 != 0xD800 && shape.cell(i + 1) == shape.cell(i)
    }

    /// Scripts whose letters take their shape from their neighbours.
    private func isJoined(_ u: UInt16) -> Bool { (0x590...0x1100).contains(u) && glyph(u) == 0 }

    private func foreign(_ ctx: CGContext, _ units: [UInt16], _ x: CGFloat, _ top: CGFloat, _ colour: CGColor) {
        let s = NSAttributedString(string: String(decoding: units, as: UTF16.self), attributes: [.font: font, NSAttributedString.Key(kCTForegroundColorAttributeName as String): colour])
        ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        ctx.textPosition = CGPoint(x: x, y: top + baseline)
        CTLineDraw(CTLineCreateWithAttributedString(s), ctx)
    }

    /// A line's number, its right edge at `right`.
    func number(_ ctx: CGContext, _ n: Int, right: CGFloat, colour: CGColor) {
        var digits = Array(String(n).utf16)
        var g = [CGGlyph](repeating: 0, count: digits.count)
        CTFontGetGlyphsForCharacters(small, &digits, &g, digits.count)
        let w = cell * (CTFontGetSize(small) / CTFontGetSize(font)), x = right - w * CGFloat(digits.count)
        let at = digits.indices.map { CGPoint(x: x + CGFloat($0) * w, y: -baseline) }
        ctx.setFillColor(colour)
        ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        CTFontDrawGlyphs(small, g, at, g.count, ctx)
    }

    static func width(_ s: String, font: NSFont, exact: Bool = false) -> CGFloat {
        let w = CGFloat(CTLineGetTypographicBounds(CTLineCreateWithAttributedString(NSAttributedString(string: s, attributes: [.font: font])), nil, nil, nil))
        return exact ? w : w.rounded(.up)
    }

    /// Words in the interface's font, in the middle of `height`; gives their width.
    @discardableResult
    static func words(_ ctx: CGContext, _ s: String, font: NSFont, colour: CGColor, x: CGFloat, height: CGFloat, room: CGFloat = .greatestFiniteMagnitude, right: Bool = false, middle: Bool = false, strike: Bool = false) -> CGFloat {
        var a: [NSAttributedString.Key: Any] = [.font: font, NSAttributedString.Key(kCTForegroundColorAttributeName as String): colour]
        if strike { a[.strikethroughStyle] = 1 }
        var line = CTLineCreateWithAttributedString(NSAttributedString(string: s, attributes: a))
        var width = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
        if width > room {
            guard room > 12 else { return 0 }
            let dots = CTLineCreateWithAttributedString(NSAttributedString(string: "…", attributes: a))
            line = CTLineCreateTruncatedLine(line, Double(room), middle ? .middle : .end, dots) ?? line
            width = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
        }
        ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        let base = ((height + font.ascender + font.descender) / 2).rounded()
        ctx.textPosition = CGPoint(x: right ? x - width : x, y: base)
        CTLineDraw(line, ctx)
        if strike {
            ctx.setFillColor(colour)
            ctx.fill(CGRect(x: right ? x - width : x, y: base - (font.xHeight / 2).rounded(), width: width, height: 1))
        }
        return width
    }
}
