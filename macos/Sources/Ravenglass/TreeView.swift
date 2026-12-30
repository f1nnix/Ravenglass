// The list of files, or of the guide's blocks with their files. A row is told
// by its path, so whatever comes and goes round it, the file that is read
// stays at its place on the screen.

import AppKit
import Islands
import RavenglassRust

struct TreeRow: Equatable {
    var path, name: String
    var depth: Int
    var isFolder, isOpen, isChanged, isRead, isAgain, isPicked: Bool
    var status: FileStatus?
    var added, removed: Int
    /// Threads that aren't resolved; a comment that isn't sent.
    var threads = 0, isWritten = false
    /// The block of the guide that it is, or whose part of the file it is.
    var block: Int?
    /// The agent thinks that a glance is enough.
    var isSkim = false
    /// The page of the merge request, and that of the guide: before all files.
    var isTalk: Bool { path.isEmpty }
    var isGuide: Bool { path == Self.guide }
    var isPage: Bool { isTalk || isGuide }
    var isBlock: Bool { isFolder && block != nil }
    /// A file may be in several blocks.
    var key: String { isFolder || block == nil ? path : "\(path)\n\(block!)" }
    static let guide = "/"

    /// `ravenglass_ffi::packed::rows`. `titles`: of the blocks.
    static func read(_ data: Data, titles: [String]) -> [TreeRow] {
        guard data.count >= 4 else { return [] }
        let n = Int(data.prefix(4).numbers[0]), head = data.dropFirst(4).prefix(n * 36).numbers, text = data.startIndex + 4 + n * 36
        return (0..<n).map { i in
            let v = head[i * 9..<i * 9 + 9].map(Int.init), flags = v[6], block = v[8] > 0 ? v[8] - 1 : nil
            let path = data[text + v[0]..<text + v[0] + v[1]]
            let status: FileStatus? = switch flags >> 8 {
            case 1: .added
            case 2: .modified
            case 3: .deleted
            case 4: .renamed
            default: nil
            }
            let whole = String(decoding: path, as: UTF8.self)
            let name = path.isEmpty ? tr("Discussion") : whole == guide ? tr("Guide") : flags & 1 != 0 ? block.map { $0 < titles.count ? titles[$0] : tr("Not in the guide") } : nil
            return TreeRow(
                path: whole, name: name ?? String(decoding: path.suffix(v[2]), as: UTF8.self), depth: v[3],
                isFolder: flags & 1 != 0, isOpen: flags & 2 != 0, isChanged: flags & 4 != 0, isRead: flags & 8 != 0, isAgain: flags & 16 != 0, isPicked: flags & 32 != 0,
                status: status, added: v[4], removed: v[5], threads: v[7], isWritten: flags & 64 != 0, block: block, isSkim: flags & 128 != 0)
        }
    }
}

final class TreeView: NSView, PageEvents, Styled {
    let scroll = PinnedScroll()
    var onPick: (TreeRow) -> Void = { _ in }
    var makeMenu: (TreeRow) -> NSMenu? = { _ in nil }

    private(set) var rows: [TreeRow] = []
    /// How many blocks the guide has.
    var blocks = 0
    private var index: [String: Int] = [:]
    private var layers: [String: RowLayer] = [:]
    private var free: [RowLayer] = []
    private let picked = CALayer(), hovered = CALayer(), texts = CALayer()
    private var hover: String?
    /// The row that was pressed: it is the one that stays.
    private var hold: String?

    private let row = Island.Row.height

    override var isFlipped: Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.masksToBounds = true
        addSubview(scroll)
        for l in [picked, hovered, texts] {
            l.anchorPoint = .zero
            scroll.content.addSublayer(l)
        }
        for l in [picked, hovered] { (l.cornerRadius, l.isHidden) = (Island.Radius.row, true) }
        scroll.page.events = self
        scroll.tail = 8
        scroll.onScroll = { [weak self] in
            self?.tile()
            self?.moved(at: self?.pointer)
        }
        setAccessibilityElement(true)
        setAccessibilityRole(.outline)
        setAccessibilityLabel(tr("Files"))
    }

    required init?(coder: NSCoder) { fatalError() }

    /// The row the reader looks at stays where it is, but only as far as the
    /// list could be scrolled there by hand: no empty room over it, and no
    /// folder kept off the screen when there is room for all of them.
    func show(_ next: [TreeRow]) {
        guard next != rows else { return }
        let old = rows, oldIndex = index, before = scroll.offset
        rows = next
        index = Dictionary(next.indices.map { (next[$0].key, $0) }, uniquingKeysWith: { a, _ in a })
        let seen = { (i: Int) in CGFloat(i) * self.row >= before - self.row / 2 && CGFloat(i + 1) * self.row <= before + self.scroll.view + self.row / 2 }
        let isThere = { (p: String?) -> String? in
            guard let p, let i = oldIndex[p], seen(i), self.index[p] != nil else { return nil }
            return p
        }
        let first = max(0, Int((before / row).rounded(.up)))
        let wasPicked = old.first { $0.isPicked }?.key, nowPicked = next.first { $0.isPicked }?.key
        // The one that was picked has left the list: what is above it stays,
        // and the rest closes up.
        let stays = isThere(wasPicked) ?? (wasPicked.map { index[$0] == nil } ?? false ? nil : isThere(nowPicked))
        let pin = isThere(hold) ?? stays ?? old.dropFirst(first).first { isThere($0.key) != nil }?.key
        hold = nil
        let most = max(0, CGFloat(next.count) * row + scroll.tail - scroll.view)
        let after = min(max(pin.map { before + CGFloat(index[$0]! - oldIndex[$0]!) * row } ?? before, 0), most)
        // The same rows in the same places: only what they say has changed.
        let soft = !old.isEmpty && !next.isEmpty
        var was = layers
        layers = [:]
        Motion.still {
            scroll.place(height: CGFloat(next.count) * row, offset: after)
            let from = { (y: CGFloat, to: CGFloat) in min(max((y - before) - (to - after), -self.scroll.view), self.scroll.view) }
            for i in visible {
                let r = next[i], y = CGFloat(i) * row
                if let l = was.removeValue(forKey: r.key) {
                    let delta = from(l.position.y, y), turned = l.row?.isOpen != r.isOpen
                    put(l, r, y)
                    layers[r.key] = l
                    if soft { Motion.move(l, from: delta) }
                    if turned { l.turn(soft: soft) }
                } else {
                    let l = layer()
                    put(l, r, y)
                    l.turn(soft: false)
                    layers[r.key] = l
                    if soft, let o = oldIndex[r.key] { Motion.move(l, from: from(CGFloat(o) * row, y)) } else if soft { Motion.fadeIn(l) }
                }
            }
            for (path, l) in was {
                if soft, let i = index[path] {
                    let delta = from(l.position.y, CGFloat(i) * row)
                    l.position.y += after - before - delta
                    Motion.move(l, from: delta) { [weak self] in self?.retire(l) }
                } else {
                    l.position.y += after - before
                    if soft { Motion.remove(l) { [weak self] in self?.retire(l) } } else { retire(l) }
                }
            }
        }
        shade(before: before, after: after, soft: soft)
        if let nowPicked, nowPicked != wasPicked { reveal(nowPicked) }
        NSAccessibility.post(element: self, notification: .layoutChanged)
    }

    /// Scrolls only as far as it must.
    func reveal(_ path: String) {
        guard let i = index[path], scroll.view > 0 else { return }
        let y = CGFloat(i) * row, now = scroll.settled, margin = min(2 * row, scroll.view / 4)
        let to = y < now + margin ? max(0, y - margin) : y + row > now + scroll.view - margin ? min(scroll.limit, y + row + margin - scroll.view) : now
        if abs(to - now) > 0.5 { scroll.glide(to: to) }
    }

    /// The shade goes from one picked row to the next.
    private func shade(before: CGFloat, after: CGFloat, soft: Bool) {
        let to = rows.firstIndex { $0.isPicked }.map { CGFloat($0) * row }
        Motion.still {
            guard let to else { picked.isHidden = true; return }
            let y = picked.position.y, was = picked.isHidden
            (picked.position, picked.bounds.size, picked.isHidden) = (CGPoint(x: 0, y: to), CGSize(width: bounds.width, height: row), false)
            if soft, !was { Motion.move(picked, from: (y - before) - (to - after)) } else if soft { Motion.fadeIn(picked) }
        }
        moved(at: pointer)
    }

    private var visible: Range<Int> {
        let first = max(0, Int(scroll.offset / row) - 1), last = min(rows.count, Int((scroll.offset + scroll.view) / row) + 2)
        return first < last ? first..<last : 0..<0
    }

    private func tile() {
        Motion.still {
            var next: [String: RowLayer] = [:], missing: [Int] = []
            for i in visible {
                if let l = layers.removeValue(forKey: rows[i].key) { next[rows[i].key] = l } else { missing.append(i) }
            }
            layers.values.forEach(retire)
            for i in missing {
                let l = layer()
                put(l, rows[i], CGFloat(i) * row)
                l.turn(soft: false)
                next[rows[i].key] = l
            }
            layers = next
        }
    }

    private func layer() -> RowLayer {
        let l = free.popLast() ?? RowLayer()
        l.removeAllAnimations()
        l.row = nil
        l.contentsScale = window?.backingScaleFactor ?? 2
        texts.addSublayer(l)
        return l
    }

    private func retire(_ l: RowLayer) {
        guard l.superlayer != nil else { return }
        l.removeAllAnimations()
        l.removeFromSuperlayer()
        if free.count < 60 { free.append(l) }
    }

    private func put(_ l: RowLayer, _ r: TreeRow, _ y: CGFloat) {
        l.blocks = blocks
        let size = CGSize(width: bounds.width, height: row)
        l.position = CGPoint(x: 0, y: y)
        l.opacity = 1
        if l.row != r || l.bounds.size != size {
            (l.row, l.bounds.size) = (r, size)
            l.setNeedsDisplay()
        }
    }

    final class RowLayer: CALayer {
        var row: TreeRow?
        /// How many the guide has.
        var blocks = 0
        private let arrow = CAShapeLayer()

        /// The middle of an arrow so many folders deep.
        private static func arrowX(_ depth: Int) -> CGFloat { Island.Row.arrow + 8 + CGFloat(depth) * Island.Row.indent }
        /// What didn't change is there, but not in the way.
        private static func strength(_ r: TreeRow) -> CGFloat { r.isChanged ? 1 : r.isPicked ? 0.7 : 0.45 }

        override init() {
            super.init()
            anchorPoint = .zero
            let p = CGMutablePath()
            p.move(to: CGPoint(x: -1.6, y: -3.4))
            p.addLine(to: CGPoint(x: 1.8, y: 0))
            p.addLine(to: CGPoint(x: -1.6, y: 3.4))
            (arrow.path, arrow.fillColor, arrow.lineWidth, arrow.lineCap, arrow.lineJoin) = (p, nil, 1.5, .round, .round)
            addSublayer(arrow)
        }
        override init(layer: Any) { super.init(layer: layer) }
        required init?(coder: NSCoder) { fatalError() }

        /// The arrow, to the side or down.
        @MainActor func turn(soft: Bool) {
            guard let row else { return }
            Motion.still {
                arrow.isHidden = !row.isFolder
                arrow.position = CGPoint(x: Self.arrowX(row.depth), y: bounds.midY)
                arrow.transform = CATransform3DMakeRotation(row.isOpen ? .pi / 2 : 0, 0, 0, 1)
            }
            if soft { Motion.move(arrow, "transform.rotation.z", from: row.isOpen ? -.pi / 2 : .pi / 2) }
        }

        override func draw(in ctx: CGContext) {
            guard let row else { return }
            MainActor.assumeIsolated {
                Motion.still { (arrow.strokeColor, arrow.opacity) = (Look.now.faint, Float(Self.strength(row))) }
                paint(row, ctx)
            }
        }

        @MainActor private func check(_ ctx: CGContext, _ right: CGFloat, _ h: CGFloat) {
            Symbols.draw(ctx, "checkmark", size: Island.Icon.small, weight: .semibold, colour: Look.now.dim, middle: CGPoint(x: right - 5, y: h / 2))
        }

        @MainActor private func paint(_ r: TreeRow, _ ctx: CGContext) {
            let look = Look.now, shift = CGFloat(r.depth) * Island.Row.indent, h = bounds.height
            var right = bounds.width - Island.Row.count
            // The folders it is in: a line from the arrow of each, the same
            // in every row, or it would be in pieces.
            ctx.setFillColor(look.line)
            for d in 0..<r.depth {
                let x = ((Self.arrowX(d) - Island.Stroke.line / 2) * contentsScale).rounded() / contentsScale
                ctx.fill(CGRect(x: x, y: 0, width: Island.Stroke.line, height: h))
            }
            ctx.setAlpha(Self.strength(r))
            if r.isGuide {
                Symbols.draw(ctx, "map", size: Island.Icon.row, colour: look.dim, middle: CGPoint(x: Island.Row.icon + Island.Row.iconBox / 2, y: h / 2))
            } else if let b = r.block, r.isFolder {
                // Its number, as on the page. What is in no block has none.
                let number = r.path == "/\(blocks)" ? "–" : (b + 1).formatted(), font = Island.Text.number.font
                CodePainter.words(ctx, number, font: font, colour: look.dim, x: Island.Row.icon + (Island.Row.iconBox - CodePainter.width(number, font: font)) / 2 + shift, height: h)
                if r.isRead {
                    check(ctx, right, h)
                    right -= 18
                } else {
                    if r.isAgain { dot(ctx, &right, h) }
                    if r.added > 0 { right -= CodePainter.words(ctx, r.added.formatted(), font: font, colour: look.faint, x: right, height: h, right: true) + 8 }
                }
            } else if r.isTalk {
                // The bubble says it here as at the files, but it is its icon.
                Symbols.draw(ctx, "text.bubble", size: Island.Icon.row, colour: r.isWritten ? look.accent : look.dim, middle: CGPoint(x: Island.Row.icon + Island.Row.iconBox / 2, y: h / 2))
                if r.isAgain { dot(ctx, &right, h) }
                if r.threads > 0 { right -= CodePainter.words(ctx, r.threads.formatted(), font: Island.Text.number.font, colour: look.dim, x: right, height: h, right: true) + 8 }
            } else if r.isFolder {
                Symbols.draw(ctx, "folder", size: Island.Icon.row, colour: look.dim, middle: CGPoint(x: Island.Row.icon + Island.Row.iconBox / 2 + shift, y: h / 2))
                if r.isRead {
                    check(ctx, right, h)
                    right -= 18
                }
            } else if let s = r.status {
                let shades = s == .added ? look.added : s == .deleted ? look.removed : look.modified
                ctx.setFillColor(r.isRead ? shades.bar.copy(alpha: 0.35)! : shades.bar)
                ctx.addPath(CGPath(roundedRect: CGRect(x: Island.Row.icon + Island.Row.iconBox / 2 + shift - 1.5, y: h / 2 - 7, width: 3, height: 14), cornerWidth: 1.5, cornerHeight: 1.5, transform: nil))
                ctx.fillPath()
                if r.isRead {
                    check(ctx, right, h)
                    right -= 18
                } else if r.isAgain {
                    dot(ctx, &right, h)
                } else if r.added + r.removed > 0 {
                    right -= CodePainter.words(ctx, (r.added + r.removed).formatted(), font: Island.Text.number.font, colour: look.faint, x: right, height: h, right: true) + 8
                }
            }
            if !r.isPage, r.threads > 0 || r.isWritten {
                if r.threads > 1 { right -= CodePainter.words(ctx, r.threads.formatted(), font: Island.Text.number.font, colour: look.dim, x: right, height: h, right: true) + 3 }
                Symbols.draw(ctx, "text.bubble", size: Island.Icon.small, colour: r.isWritten ? look.accent : look.dim, middle: CGPoint(x: right - 6, y: h / 2))
                right -= 20
            }
            let x = Island.Row.label + shift
            let w = CodePainter.words(ctx, r.name, font: Island.Text.row.font, colour: r.isRead || r.isSkim || r.status == .deleted ? look.dim : look.text, x: x, height: h, room: right - x, middle: !r.isFolder, strike: r.status == .deleted)
            // In a block there are no folders: where the file is, is said after it.
            guard r.block != nil, !r.isFolder, let end = r.path.lastIndex(of: "/"), right - x - w - 8 > 40 else { return }
            CodePainter.words(ctx, String(r.path[..<end]), font: Island.Text.small.font, colour: look.dim, x: x + w + 8, height: h, room: right - x - w - 8, middle: true)
        }

        @MainActor private func dot(_ ctx: CGContext, _ right: inout CGFloat, _ h: CGFloat) {
            ctx.setFillColor(Look.now.accent)
            ctx.fillEllipse(in: CGRect(x: right - 8, y: h / 2 - 3, width: 6, height: 6))
            right -= 18
        }
    }

    func restyle() {
        Motion.still {
            (picked.backgroundColor, hovered.backgroundColor) = (Look.now.row, Look.now.rowHover)
        }
        for l in layers.values { l.setNeedsDisplay() }
    }

    override func layout() {
        super.layout()
        let y = scroll.offset, isNew = scroll.frame.width != bounds.width
        scroll.frame = bounds
        // A window that has grown has room for what was over the top.
        scroll.place(height: CGFloat(rows.count) * row, offset: min(max(y, 0), max(0, CGFloat(rows.count) * row + scroll.tail - scroll.view)))
        if isNew { layers.values.forEach(retire); layers = [:] }
        tile()
        shade(before: 0, after: 0, soft: false)
    }

    // ----- the pointer --------------------------------------------------------------

    private var pointer: NSPoint? {
        guard let window else { return nil }
        let p = scroll.page.convert(window.mouseLocationOutsideOfEventStream, from: nil)
        return scroll.page.visibleRect.contains(p) ? p : nil
    }

    private func row(at p: NSPoint) -> Int? {
        let i = Int(((p.y - scroll.above) / row).rounded(.down))
        return rows.indices.contains(i) ? i : nil
    }

    func down(_ e: NSEvent, at p: NSPoint) {
        guard let i = row(at: p) else { return }
        hold = rows[i].key
        onPick(rows[i])
    }

    func dragged(_ e: NSEvent, at p: NSPoint) {}
    func up(_ e: NSEvent, at p: NSPoint) {}

    func moved(at p: NSPoint?) {
        let i = p.flatMap(row), path = i.map { rows[$0].key }
        Motion.still {
            if let i {
                (hovered.position, hovered.bounds.size, hovered.isHidden) = (CGPoint(x: 0, y: CGFloat(i) * row), CGSize(width: bounds.width, height: row), rows[i].isPicked)
            } else {
                hovered.isHidden = true
            }
        }
        guard path != hover else { return }
        hover = path
        scroll.page.toolTip = i.map { i in
            let r = rows[i], size = Words.size(r.added, r.removed)
            if r.isBlock {
                return [r.name, r.isRead ? tr("Read") : count("%lld changed lines left", r.added), r.isSkim ? tr("A glance is enough, the agent thinks") : nil, r.isAgain ? tr("Changed since the guide was written") : nil].compactMap { $0 }.joined(separator: "\n")
            }
            return [r.isPage ? r.name : r.path, size.isEmpty ? nil : size, r.threads > 0 ? count(r.block == nil ? "%lld threads" : "%lld threads and remarks", r.threads) : nil, r.isWritten ? tr("A comment isn’t sent") : nil, r.isAgain ? tr("New since you read it") : nil].compactMap { $0 }.joined(separator: "\n")
        }
    }

    func menu(at p: NSPoint) -> NSMenu? { row(at: p).flatMap { makeMenu(rows[$0]) } }

    // ----- VoiceOver -------------------------------------------------------------------

    override func accessibilityChildren() -> [Any]? {
        visible.map { i in
            let r = rows[i], e = RowElement()
            e.press = { [weak self] in self?.onPick(r) }
            e.setAccessibilityRole(.row)
            e.setAccessibilityParent(self)
            let state = r.isFolder ? [r.isBlock ? tr("Block") : tr("Folder"), r.isRead ? tr("Read") : nil].compactMap { $0 }.joined(separator: ", ") : r.isRead ? tr("Read") : r.isAgain ? tr("New since you read it") : r.isPage ? "" : r.isChanged ? tr("Changed") : tr("Not changed")
            e.setAccessibilityLabel([r.name, state].filter { !$0.isEmpty }.joined(separator: ", "))
            e.setAccessibilitySelected(r.isPicked)
            e.setAccessibilityFrameInParentSpace(NSRect(x: 0, y: bounds.height - (CGFloat(i + 1) * row - scroll.offset), width: bounds.width, height: row))
            return e
        }
    }

    final class RowElement: NSAccessibilityElement {
        var press: () -> Void = {}
        override func accessibilityPerformPress() -> Bool { press(); return true }
    }

    /// For the self-check: where the rows are on the screen.
    var picture: [String: CGFloat] {
        Dictionary(uniqueKeysWithValues: visible.map { (rows[$0].key, CGFloat($0) * row - scroll.offset) })
    }
}

/// The system's symbols, for layers.
@MainActor enum Symbols {
    private static var known: [String: NSImage] = [:]

    static func image(_ name: String, size: CGFloat, weight: NSFont.Weight = .regular, colour: CGColor? = nil) -> NSImage? {
        let key = "\(name) \(size) \(weight.rawValue) \(colour?.components ?? [])"
        if let i = known[key] { return i }
        var c = NSImage.SymbolConfiguration(pointSize: size, weight: weight)
        if let colour { c = c.applying(.init(paletteColors: [colour.ns])) }
        let i = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(c)
        known[key] = i
        return i
    }

    static func draw(_ ctx: CGContext, _ name: String, size: CGFloat, weight: NSFont.Weight = .regular, colour: CGColor, middle: CGPoint) {
        guard let i = image(name, size: size, weight: weight, colour: colour) else { return }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
        i.draw(in: NSRect(x: (middle.x - i.size.width / 2).rounded(), y: middle.y - i.size.height / 2, width: i.size.width, height: i.size.height), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        NSGraphicsContext.restoreGraphicsState()
    }
}
