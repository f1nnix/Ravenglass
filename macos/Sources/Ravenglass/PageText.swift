// What the author wrote about a merge request, or an agent in a guide, set as
// a page: headings, lists, boxes to tick, code, quotes, tables. It is one
// text, so all of it can be chosen and copied; what isn't letters is drawn
// under them.

import AppKit
import Islands
import RavenglassRust

@MainActor enum PageText {
    /// Its title, who wants what merged where, and the description.
    static func make(_ t: TalkItem, project: URL?) -> NSAttributedString {
        let out = NSMutableAttributedString(string: t.title, attributes: attributes(.title))
        let names = [t.source, t.target].filter { !$0.isEmpty }.joined(separator: " → ")
        let about = [t.time.map(Words.ago), names.isEmpty ? nil : names].compactMap { $0 }.joined(separator: " · ")
        let line = NSMutableAttributedString(string: t.author, attributes: attributes(.rowStrong, above: Island.Page.afterHead))
        line.append(NSAttributedString(string: (t.author.isEmpty ? "" : "  ") + about, attributes: attributes(.small, Look.now.dim, above: Island.Page.afterHead)))
        add(line, to: out)
        let quiet = { (s: String) in add(NSAttributedString(string: s, attributes: attributes(.body, Look.now.dim, above: Island.Page.afterTitle)), to: out) }
        if let text = t.text {
            let body = Markdown(project).read(text)
            if body.length > 0 { add(body, to: out) } else { quiet(tr("There is no description")) }
        } else if let trouble = t.trouble {
            quiet(RangeWords.noThreads(trouble))
        }
        return out
    }

    /// The guide: its introduction, then each block with how far it is read,
    /// its words, and what the agent remarked in it. `texts`: those that were
    /// set before; how far a block is read changes often, its words don't.
    static func make(_ g: GuideItem, _ states: [BlockItem], _ texts: inout [String: NSAttributedString]) -> NSAttributedString {
        let out = NSMutableAttributedString(string: g.title.isEmpty ? tr("Guide") : g.title, attributes: attributes(.title))
        let quiet = { (s: String, above: CGFloat) in NSMutableAttributedString(string: s, attributes: attributes(.small, Look.now.dim, above: above)) }
        let isWhole = states.last.map { $0.files == 0 } ?? true
        add(quiet(tr(isWhole ? "An agent wrote this. No change is left out of it" : "An agent wrote this. What it left out is in the last block"), Island.Page.afterHead), to: out)
        func text(_ s: String) {
            let body = texts[s] ?? Markdown(nil, places: true).read(s)
            texts[s] = body
            if body.length > 0 { add(body, to: out) }
        }
        text(g.intro)
        func block(_ i: Int, _ title: String) {
            guard i < states.count else { return }
            let s = states[i]
            add(NSAttributedString(string: title, attributes: attributes(.head2, above: Island.Page.above2)), to: out)
            let isRead = s.files > 0 && s.unread == 0
            let lines = isRead ? tr("read") : s.left == s.added + s.removed ? count("%lld changed lines", Int(s.left)) : count("%lld changed lines left", Int(s.left))
            let said = s.files == 0 ? [tr("Nothing of it is changed any more")] : [count("%lld files", Int(s.files)), lines, i < g.blocks.count && g.blocks[i].skim ? tr("a glance is enough") : nil, s.isOther && i < g.blocks.count ? tr("changed since this was written") : nil].compactMap { $0 }
            let line = quiet(said.joined(separator: " · "), Island.Page.inList)
            if s.files > 0 {
                line.append(quiet("  ", Island.Page.inList))
                let go = quiet(tr("Go to the Code"), Island.Page.inList)
                go.addAttributes([.link: "block:\(i)", .foregroundColor: Look.now.accent.ns], range: NSRange(location: 0, length: go.length))
                line.append(go)
            }
            add(line, to: out)
        }
        func remarks(_ block: UInt32?) {
            for r in g.remarks where r.block == block {
                let line = NSMutableAttributedString(string: r.kind.name, attributes: attributes(.head4, Look.now.colors.ink(r.kind.facet).cg, above: Island.Page.between))
                line.append(NSAttributedString(string: "  ", attributes: attributes(.body)))
                var a = attributes(.body, Look.now.accent)
                (a[.link], a[.font]) = ("\(NoteText.place)\(r.place)", NSFont.monospacedSystemFont(ofSize: Island.Text.body.size - 2, weight: .regular))
                line.append(NSAttributedString(string: r.address, attributes: a))
                add(line, to: out)
                add(NSAttributedString(string: NoteText.line(r.text), attributes: attributes(.body, above: Island.Page.inList)), to: out)
            }
        }
        remarks(nil)
        for (i, b) in g.blocks.enumerated() {
            block(i, "\((i + 1).formatted())  \(b.title)")
            text(b.text)
            remarks(UInt32(i))
        }
        if let rest = states.last, rest.files > 0 { block(states.count - 1, tr("Not in the guide")) }
        return out
    }

    private static func add(_ s: NSAttributedString, to out: NSMutableAttributedString) {
        // The end of a line belongs to it, with its place and its height.
        let last = out.length > 0 ? out.attributes(at: out.length - 1, effectiveRange: nil).filter { $0.key != .link && $0.key != .chip } : [:]
        if out.length > 0 { out.append(NSAttributedString(string: "\n", attributes: last)) }
        out.append(s)
    }

    /// `above`: free room over it.
    fileprivate static func attributes(_ role: Island.Text, _ colour: CGColor? = nil, above: CGFloat = 0) -> [NSAttributedString.Key: Any] {
        [.font: role.font, .foregroundColor: (colour ?? Look.now.text).ns, .paragraphStyle: style(role, above: above)]
    }

    fileprivate static func style(_ role: Island.Text, above: CGFloat = 0) -> NSMutableParagraphStyle {
        let p = NSMutableParagraphStyle()
        p.paragraphSpacingBefore = above
        if let line = role.line { (p.minimumLineHeight, p.maximumLineHeight) = (line, line) }
        return p
    }

    /// One description being read.
    @MainActor private final class Markdown {
        private typealias Intent = PresentationIntent
        private let project: URL?
        /// Its links may lead into the code.
        private let places: Bool
        private let out = NSMutableAttributedString()
        /// Quotes, by their numbers: one that goes on is the same.
        private var blocks: [Int: NSTextBlock] = [:]
        /// The first block of the page is nearer to what is over it.
        private var gap = Island.Page.afterTitle
        private var lastItem: Int?

        init(_ project: URL?, places: Bool = false) { (self.project, self.places) = (project, places) }

        func read(_ text: String) -> NSAttributedString {
            let options = AttributedString.MarkdownParsingOptions(allowsExtendedAttributes: false, interpretedSyntax: .full, failurePolicy: .returnPartiallyParsedIfPossible)
            guard !NoteText.isTooDeep(text), let all = try? AttributedString(markdown: text, options: options) else {
                return NSAttributedString(string: text, attributes: attributes(.body, above: gap))
            }
            var part: [AttributedString.Runs.Run] = [], number: Int?, cells: [(Intent, [AttributedString.Runs.Run])] = []
            func end() {
                defer { part = [] }
                guard let first = part.first else { return }
                if let i = first.presentationIntent, Self.table(i) != nil { cells.append((i, part)); return }
                if !cells.isEmpty { table(cells, all); cells = [] }
                block(part, all)
            }
            for r in all.runs {
                let n = r.presentationIntent?.components.first?.identity
                if n == nil || n != number { end() }
                number = n
                part.append(r)
            }
            end()
            if !cells.isEmpty { table(cells, all) }
            return out
        }

        // ----- blocks --------------------------------------------------------------

        private func block(_ part: [AttributedString.Runs.Run], _ all: AttributedString) {
            guard let intent = part[0].presentationIntent else { return html(part.map { String(all[$0.range].characters) }.joined()) }
            let place = Place(intent)
            switch intent.components[0].kind {
            case let .header(level):
                let role: Island.Text = [.head1, .head2, .head3][safe: level - 1] ?? .head4
                put(line(part, all, role), role, place, above: [Island.Page.above1, Island.Page.above2][safe: level - 1] ?? Island.Page.above3)
                gap = Island.Page.afterHead
            case .codeBlock:
                let code = part.map { String(all[$0.range].characters) }.joined().trimmingCharacters(in: .newlines)
                put(NSMutableAttributedString(string: code, attributes: attributes(.code)), .code, place, ground: CodeGround())
            case .thematicBreak:
                put(NSMutableAttributedString(string: "\u{A0}", attributes: attributes(.small).merging([.rule: true]) { $1 }), .small, place)
            default:
                let text = line(part, all, .body)
                // A template leaves places where nothing was written.
                guard place.mark != nil || !text.string.allSatisfy(\.isWhitespace) else { return }
                put(text, .body, place)
            }
        }

        /// GitLab lets some of it through. Here its words are read.
        private func html(_ s: String) {
            let isName = s.range(of: "<summary", options: .caseInsensitive) != nil
            let text = NSMutableAttributedString()
            let plain = s.replacing(#/<!--[\s\S]*?(-->|$)/#, with: "")
            var rest = Substring(plain)
            while let m = rest.firstMatch(of: #/<img\b[^>]*>/#.ignoresCase()) {
                text.append(words(String(rest[..<m.range.lowerBound])))
                text.append(picture(String(m.output)))
                rest = rest[m.range.upperBound...]
            }
            text.append(words(String(rest)))
            guard !text.string.allSatisfy(\.isWhitespace) else { return }
            if isName { text.addAttribute(.font, value: Island.Text.head4.font, range: NSRange(location: 0, length: text.length)) }
            put(text, .body, Place(nil))
        }

        private func words(_ s: String) -> NSAttributedString {
            let text = s.replacing(#/<br\s*/?>/#.ignoresCase(), with: "\u{2028}").replacing(#/<[^>]*>/#, with: " ").split(whereSeparator: { $0.isWhitespace && $0 != "\u{2028}" }).joined(separator: " ")
            return NSAttributedString(string: text, attributes: attributes(.body))
        }

        /// Where a block stands: in which lists, quotes, and after which mark.
        private struct Place {
            /// Lists round it, but for those round its quotes.
            var depth = 0, item: Int?, mark: String?
            /// The quotes it is in, the outer first, and the lists round each.
            var quotes: [(number: Int, depth: Int)] = []

            init(_ intent: Intent?) {
                guard let all = intent?.components else { return }
                for (i, c) in all.enumerated() {
                    switch c.kind {
                    case .unorderedList, .orderedList: if quotes.isEmpty { depth += 1 } else { quotes[0].depth += 1 }
                    case .blockQuote: quotes.insert((c.identity, 0), at: 0)
                    case let .listItem(ordinal) where item == nil:
                        item = c.identity
                        if case .orderedList = all[safe: i + 1]?.kind { mark = "\(ordinal)." } else { mark = "•" }
                    default: break
                    }
                }
            }
        }

        /// The marks that were put already: an item may have several blocks.
        private var marked: Set<Int> = []

        private func put(_ text: NSMutableAttributedString, _ role: Island.Text, _ place: Place, above: CGFloat? = nil, ground: NSTextBlock? = nil) {
            let isFirst = place.item.map { marked.insert($0).inserted } ?? false
            // Items of one list are close to each other.
            var space = isFirst && lastItem != nil ? min(gap, Island.Page.inList) : out.length == 0 ? gap : above ?? gap
            (gap, lastItem) = (Island.Page.between, place.item)
            for q in place.quotes where blocks[q.number] == nil {
                let b = QuoteGround()
                b.setWidth(space, type: .absoluteValueType, for: .margin, edge: .minY)
                b.setWidth(CGFloat(q.depth) * Island.Page.indent, type: .absoluteValueType, for: .margin, edge: .minX)
                b.setContentWidth(100, type: .percentageValueType)
                (blocks[q.number], space) = (b, 0)
            }
            var around = place.quotes.compactMap { blocks[$0.number] }
            let p = style(role, above: space), indent = CGFloat(place.depth) * Island.Page.indent
            if let ground {
                // It has a room of its own: what is round it is no part of a line.
                ground.setWidth(space, type: .absoluteValueType, for: .margin, edge: .minY)
                ground.setWidth(indent, type: .absoluteValueType, for: .margin, edge: .minX)
                ground.setContentWidth(100, type: .percentageValueType)
                p.paragraphSpacingBefore = 0
                around.append(ground)
            } else {
                (p.firstLineHeadIndent, p.headIndent) = (indent, indent)
            }
            p.textBlocks = around
            if isFirst, ground == nil, let mark = place.mark { begin(text, mark, p, indent) }
            text.addAttribute(.paragraphStyle, value: p, range: NSRange(location: 0, length: text.length))
            add(text, to: out)
        }

        /// The mark stands left of the text. A dot and a box are drawn over a
        /// letter that is copied for them.
        private func begin(_ text: NSMutableAttributedString, _ mark: String, _ p: NSMutableParagraphStyle, _ indent: CGFloat) {
            var a = attributes(.body), sign = mark
            p.firstLineHeadIndent = indent - Island.Page.indent
            p.tabStops = [NSTextTab(textAlignment: .left, location: indent)]
            if mark == "•" {
                let start = text.string.prefix(4).lowercased(), isDone = start == "[x] "
                if isDone || start == "[ ] " {
                    text.deleteCharacters(in: NSRange(location: 0, length: 4))
                    (sign, a[.mark]) = (isDone ? "☑" : "☐", isDone ? Mark.done : .toDo)
                } else {
                    a[.mark] = indent > Island.Page.indent ? Mark.hollow : .dot
                }
                a[.foregroundColor] = NSColor.clear
            }
            text.insert(NSAttributedString(string: "\(sign)\t", attributes: a), at: 0)
        }

        // ----- tables ----------------------------------------------------------------

        private static func table(_ i: Intent) -> (number: Int, columns: [Intent.TableColumn])? {
            for c in i.components { if case let .table(columns) = c.kind { return (c.identity, columns) } }
            return nil
        }

        /// The parser leaves out cells with nothing in them.
        private func table(_ cells: [(Intent, [AttributedString.Runs.Run])], _ all: AttributedString) {
            var rows: [[Int: NSMutableAttributedString]] = [], last: (table: Int, row: Int)?, columns: [Intent.TableColumn] = []
            func end() { if !rows.isEmpty { set(rows, columns) } }
            for (intent, part) in cells {
                guard let (number, wide) = Self.table(intent), case let .tableCell(column) = intent.components[0].kind, let row = intent.components[safe: 1]?.identity else { continue }
                if last?.table != number { end(); (rows, columns) = ([], wide) }
                if last?.table != number || last?.row != row { rows.append([:]) }
                last = (number, row)
                rows[rows.count - 1][column] = line(part, all, rows.count == 1 ? .head4 : .body)
            }
            end()
        }

        private func set(_ rows: [[Int: NSMutableAttributedString]], _ columns: [Intent.TableColumn]) {
            let table = NSTextTable()
            (table.numberOfColumns, table.layoutAlgorithm) = (columns.count, .automaticLayoutAlgorithm)
            let whole = NSMutableAttributedString()
            for (r, row) in rows.enumerated() {
                for c in columns.indices {
                    let cell = CellGround(table: table, startingRow: r, rowSpan: 1, startingColumn: c, columnSpan: 1), p = style(.body)
                    cell.rows = rows.count
                    if r == 0 { cell.setWidth(gap, type: .absoluteValueType, for: .margin, edge: .minY) }
                    p.textBlocks = [cell]
                    p.alignment = columns[c].alignment == .right ? .right : columns[c].alignment == .center ? .center : .left
                    // Without a letter there would be no cell.
                    let text = row[c].flatMap { $0.length > 0 ? $0 : nil } ?? NSMutableAttributedString(string: "\u{A0}", attributes: attributes(.body))
                    text.addAttribute(.paragraphStyle, value: p, range: NSRange(location: 0, length: text.length))
                    add(text, to: whole)
                }
            }
            add(whole, to: out)
            (gap, lastItem) = (Island.Page.between, nil)
        }

        // ----- words -------------------------------------------------------------------

        private func line(_ part: [AttributedString.Runs.Run], _ all: AttributedString, _ role: Island.Text) -> NSMutableAttributedString {
            let out = NSMutableAttributedString()
            var wasPicture = false
            for r in part {
                let intent = r.inlinePresentationIntent ?? []
                var a = attributes(role), s = String(all[r.range].characters)
                // GitLab writes the size of a picture after it.
                if wasPicture, let size = s.prefixMatch(of: #/\{\s*(width|height)\s*=[^}]*\}/#) { s.removeSubrange(size.range) }
                wasPicture = r.imageURL != nil
                if intent.contains(.softBreak) { s = " " }
                if intent.contains(.lineBreak) { s = "\u{2028}" }
                if intent.contains(.inlineHTML) {
                    if s.lowercased().hasPrefix("<img") { out.append(picture(s)); wasPicture = true; continue }
                    s = s.lowercased().hasPrefix("<br") ? "\u{2028}" : ""
                }
                if wasPicture, s == "\u{FFFC}" { s = tr("Picture") }
                if intent.contains(.stronglyEmphasized) { a[.font] = NSFont.systemFont(ofSize: role.size, weight: .semibold) }
                if intent.contains(.code) { (a[.font], a[.chip]) = (NSFont.monospacedSystemFont(ofSize: role.size - 1, weight: .regular), true) }
                if intent.contains(.emphasized), let f = a[.font] as? NSFont { a[.font] = NSFontManager.shared.convert(f, toHaveTrait: .italicFontMask) }
                if intent.contains(.strikethrough) { a[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
                if let link = (r.link ?? r.imageURL).flatMap({ NoteText.safe($0, project) }) { (a[.link], a[.foregroundColor]) = (link, Look.now.accent.ns) }
                if places, let link = NoteText.place(r.link) { (a[.link], a[.foregroundColor]) = (link, Look.now.accent.ns) }
                out.append(NSAttributedString(string: s, attributes: a))
            }
            NoteText.link(out)
            return out
        }

        private func picture(_ tag: String) -> NSAttributedString {
            let value = { (name: String) in tag.firstMatch(of: try! Regex("\(name)\\s*=\\s*[\"']([^\"']*)", as: (Substring, Substring).self).ignoresCase()).map { String($0.output.1) } }
            var a = attributes(.body)
            if let link = value("src").flatMap(URL.init(string:)).flatMap({ NoteText.safe($0, project) }) { (a[.link], a[.foregroundColor]) = (link, Look.now.accent.ns) }
            return NSAttributedString(string: value("alt").flatMap { $0.isEmpty ? nil : $0 } ?? tr("Picture"), attributes: a)
        }
    }
}

private extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}

private enum Mark { case dot, hollow, toDo, done }

private extension NSAttributedString.Key {
    static let mark = NSAttributedString.Key("mark"), rule = NSAttributedString.Key("rule"), chip = NSAttributedString.Key("chip")
}

// ----- what is under the letters ----------------------------------------------------------

/// Draws what isn't letters, and sets each line in the middle of its height.
final class PageLayout: NSLayoutManager, NSLayoutManagerDelegate {
    override init() {
        super.init()
        delegate = self
    }

    required init?(coder: NSCoder) { fatalError() }

    /// The system puts all the room of a high line over its letters.
    func layoutManager(_ m: NSLayoutManager, shouldSetLineFragmentRect rect: UnsafeMutablePointer<NSRect>, lineFragmentUsedRect used: UnsafeMutablePointer<NSRect>, baselineOffset: UnsafeMutablePointer<CGFloat>, in container: NSTextContainer, forGlyphRange glyphs: NSRange) -> Bool {
        let i = characterIndexForGlyph(at: glyphs.location)
        guard let storage = textStorage, i < storage.length, let font = storage.attribute(.font, at: i, effectiveRange: nil) as? NSFont, let p = storage.attribute(.paragraphStyle, at: i, effectiveRange: nil) as? NSParagraphStyle else { return false }
        let spare = p.minimumLineHeight - (font.ascender - font.descender)
        guard p.minimumLineHeight > 0, spare > 0 else { return false }
        // Counted from the end of the line: it may be asked for twice.
        baselineOffset.pointee = (rect.pointee.height + font.descender - (spare / 2).rounded(.down)).rounded()
        return true
    }

    override func drawBackground(forGlyphRange glyphs: NSRange, at origin: NSPoint) {
        super.drawBackground(forGlyphRange: glyphs, at: origin)
        guard let storage = textStorage, let container = textContainers.first else { return }
        let characters = characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        MainActor.assumeIsolated {
            storage.enumerateAttribute(.chip, in: characters) { on, range, _ in
                guard on != nil else { return }
                let of = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
                enumerateEnclosingRects(forGlyphRange: of, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0), in: container) { r, _ in
                    let high = min(r.height, (Island.Text.body.size * 1.25).rounded())
                    Look.now.fill.ns.setFill()
                    // The room over the first line is no part of it.
                    NSBezierPath(roundedRect: NSRect(x: r.minX - 2, y: r.maxY - (Island.Text.body.line! + high) / 2, width: r.width + 4, height: high).offsetBy(dx: origin.x, dy: origin.y), xRadius: Island.Radius.mark, yRadius: Island.Radius.mark).fill()
                }
            }
            storage.enumerateAttribute(.mark, in: characters) { mark, range, _ in
                guard let mark = mark as? Mark else { return }
                let line = line(at: range).offsetBy(dx: origin.x, dy: origin.y)
                draw(mark, NSPoint(x: line.minX, y: line.maxY - Island.Text.body.line!))
            }
            storage.enumerateAttribute(.rule, in: characters) { on, range, _ in
                guard on != nil else { return }
                let line = line(at: range).offsetBy(dx: origin.x, dy: origin.y)
                Look.now.line.ns.setFill()
                NSRect(x: line.minX, y: (line.maxY - line.height / 2).rounded(), width: container.size.width - (line.minX - origin.x), height: Island.Stroke.line).fill()
            }
        }
    }

    private func line(at characters: NSRange) -> NSRect {
        let g = glyphRange(forCharacterRange: characters, actualCharacterRange: nil).location, r = lineFragmentRect(forGlyphAt: g, effectiveRange: nil)
        return NSRect(x: r.minX + location(forGlyphAt: g).x, y: r.minY, width: r.width, height: r.height)
    }

    /// `at`: the left end of the text's line.
    @MainActor private func draw(_ mark: Mark, _ at: NSPoint) {
        let high = Island.Text.body.line!, dot = Island.Page.bullet, box = Island.Page.check
        switch mark {
        case .dot, .hollow:
            let r = NSRect(x: at.x + 3, y: at.y + (high - dot) / 2, width: dot, height: dot)
            if mark == .dot {
                Look.now.text.ns.setFill()
                NSBezierPath(ovalIn: r).fill()
            } else {
                Look.now.text.ns.setStroke()
                let p = NSBezierPath(ovalIn: r.insetBy(dx: Island.Stroke.line / 2, dy: Island.Stroke.line / 2))
                p.lineWidth = Island.Stroke.line
                p.stroke()
            }
        case .toDo, .done:
            let r = NSRect(x: at.x, y: at.y + (high - box) / 2, width: box, height: box)
            if mark == .done {
                Look.now.accent.ns.setFill()
                NSBezierPath(roundedRect: r, xRadius: Island.Radius.mark, yRadius: Island.Radius.mark).fill()
                let p = NSBezierPath()
                p.move(to: NSPoint(x: r.minX + 3.9, y: r.minY + 7.3))
                p.line(to: NSPoint(x: r.minX + 6.1, y: r.minY + 9.5))
                p.line(to: NSPoint(x: r.minX + 10.1, y: r.minY + 4.9))
                (p.lineWidth, p.lineCapStyle, p.lineJoinStyle) = (1.6, .round, .round)
                Look.now.host.ns.setStroke()
                p.stroke()
            } else {
                Look.now.faint.ns.setStroke()
                let half = Island.Stroke.check / 2, p = NSBezierPath(roundedRect: r.insetBy(dx: half, dy: half), xRadius: Island.Radius.mark - half, yRadius: Island.Radius.mark - half)
                p.lineWidth = Island.Stroke.check
                p.stroke()
            }
        }
    }
}

private extension NSTextBlock {
    /// The system counts the free room round a block as the block's.
    func inner(_ f: NSRect) -> NSRect {
        let w = { (e: NSRectEdge) in self.width(for: .margin, edge: e) }
        return NSRect(x: f.minX + w(.minX), y: f.minY + w(.minY), width: f.width - w(.minX) - w(.maxX), height: f.height - w(.minY) - w(.maxY))
    }
}

/// Code lies on a shade.
private final class CodeGround: NSTextBlock {
    override init() {
        super.init()
        for (edge, w) in [(NSRectEdge.minX, Island.Page.blockX), (.maxX, Island.Page.blockX), (.minY, Island.Page.blockY), (.maxY, Island.Page.blockY)] { setWidth(w, type: .absoluteValueType, for: .padding, edge: edge) }
    }

    required init?(coder: NSCoder) { fatalError() }

    override func drawBackground(withFrame frame: NSRect, in view: NSView?, characterRange: NSRange, layoutManager: NSLayoutManager) {
        MainActor.assumeIsolated {
            Look.now.fill.ns.setFill()
            NSBezierPath(roundedRect: inner(frame), xRadius: Island.Radius.block, yRadius: Island.Radius.block).fill()
        }
    }
}

/// A quote has a bar, and no ground.
private final class QuoteGround: NSTextBlock {
    override init() {
        super.init()
        setWidth(Island.Page.blockX, type: .absoluteValueType, for: .padding, edge: .minX)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func drawBackground(withFrame frame: NSRect, in view: NSView?, characterRange: NSRange, layoutManager: NSLayoutManager) {
        MainActor.assumeIsolated {
            Look.now.text.ns.setFill()
            let half = Island.Page.quote / 2, frame = inner(frame)
            NSBezierPath(roundedRect: NSRect(x: frame.minX, y: frame.minY, width: Island.Page.quote, height: frame.height), xRadius: half, yRadius: half).fill()
        }
    }
}

/// A cell of a table with a round border; its head is on a shade.
private final class CellGround: NSTextTableBlock {
    var rows = 1

    override init(table: NSTextTable, startingRow: Int, rowSpan: Int, startingColumn: Int, columnSpan: Int) {
        super.init(table: table, startingRow: startingRow, rowSpan: rowSpan, startingColumn: startingColumn, columnSpan: columnSpan)
        for (edge, w) in [(NSRectEdge.minX, Island.Page.cellX), (.maxX, Island.Page.cellX), (.minY, Island.Page.cellY), (.maxY, Island.Page.cellY)] { setWidth(w, type: .absoluteValueType, for: .padding, edge: edge) }
    }

    required init?(coder: NSCoder) { fatalError() }

    override func drawBackground(withFrame frame: NSRect, in view: NSView?, characterRange: NSRange, layoutManager: NSLayoutManager) {
        let frame = inner(frame), row = startingRow, column = startingColumn, isLastRow = row == rows - 1, isLastColumn = column == table.numberOfColumns - 1
        MainActor.assumeIsolated {
            NSGraphicsContext.saveGraphicsState()
            defer { NSGraphicsContext.restoreGraphicsState() }
            NSBezierPath(rect: frame).addClip()
            // The border of the whole table, as far as it goes through here.
            let away = 3 * Island.Radius.block, half = Island.Stroke.line / 2
            var all = frame
            if column > 0 { all.origin.x -= away; all.size.width += away }
            if !isLastColumn { all.size.width += away }
            if row > 0 { all.origin.y -= away; all.size.height += away }
            if !isLastRow { all.size.height += away }
            let border = NSBezierPath(roundedRect: all.insetBy(dx: half, dy: half), xRadius: Island.Radius.block - half, yRadius: Island.Radius.block - half)
            if row == 0 {
                Look.now.fill.ns.setFill()
                border.fill()
            }
            Look.now.line.ns.set()
            border.lineWidth = Island.Stroke.line
            border.stroke()
            if column > 0 { NSRect(x: frame.minX, y: frame.minY, width: Island.Stroke.line, height: frame.height).fill() }
            if row > 0 { NSRect(x: frame.minX, y: frame.minY, width: frame.width, height: Island.Stroke.line).fill() }
        }
    }
}
