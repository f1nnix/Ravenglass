// The way to everything: files, commands, and from what to what. The core
// finds; the commands are the shell's own.

import AppKit
import Islands
import RavenglassRust

struct Command {
    let title: String
    let key: String
    let run: () -> Void
}

final class PaletteView: Floating {
    /// Its words are made when it is first seen: there may be thousands.
    final class Line {
        typealias Words = (symbol: String, title: String, detail: String, right: String)
        private let make: () -> Words
        private(set) lazy var words = make()
        /// A line of a file, under its name.
        let hit: HitItem?
        /// A file that didn't change: there, but not in the way.
        let isQuiet: Bool
        let pick: () -> Void

        init(_ make: @escaping @autoclosure () -> Words, hit: HitItem? = nil, isQuiet: Bool = false, pick: @escaping () -> Void) { (self.make, self.hit, self.isQuiet, self.pick) = (make, hit, isQuiet, pick) }

        var height: CGFloat { hit == nil ? Island.Palette.row : Island.Palette.rowTall }
    }

    struct Content {
        var hint: String
        /// What was chosen a step before.
        var chosen: String?
        var lines: [Line]
        /// A word about them, or in place of them.
        var note = ""
        /// The lines are what can be done about the note.
        var noteIsFirst = false
        /// At the end of the field: what goes on.
        var aside = ""
        var isSecret = false
        var symbol = "magnifyingglass"
        /// Which files are looked at; `nil`: that isn't asked here.
        var onlyChanged: Bool?
    }

    let field = Field(.field, shade: false), secret = Field(.field, shade: false, isSecret: true)
    /// The one that is typed into.
    var active: Field { secret.isHidden ? field : secret }
    var onQuery: (String) -> Void = { _ in }
    var onBack: () -> Void = {}
    var onClose: () -> Void = {}
    /// Only the files that changed, or all of them.
    var onScope: (Bool) -> Void = { _ in }

    private let glass = NSImageView()
    private let chip = Pressable(radius: Island.Radius.item)
    private let chipLabel = Label("", .small)
    private let list = PaletteList()
    private let rule = CALayer()
    private let note = Label("", .row, { $0.dim }, rows: 4), aside = Label("", .small, { $0.dim }, align: .right)
    private let changed = WordButton(tr("Changed files")), every = WordButton(tr("All files"))
    private var onlyChanged: Bool?
    private var noteIsFirst = false
    private var symbol = "magnifyingglass"

    init() {
        super.init(radius: Island.Radius.palette, shadow: .palette)
        isHidden = true
        glass.imageScaling = .scaleNone
        layer?.addSublayer(rule)
        secret.isHidden = true
        for v in [glass, field, secret, chip, list, note, aside, changed, every] { addSubview(v) }
        changed.onPress = { [weak self] in self?.onScope(true) }
        every.onPress = { [weak self] in self?.onScope(false) }
        for b in [changed, every] { b.toolTip = "⇥" }
        chip.addSubview(chipLabel)
        chip.onPress = { [weak self] in self?.onBack() }
        chip.isOn = true
        for f in [field, secret] {
            f.onChange = { [weak self] in self?.onQuery($0) }
            f.onCommand = { [weak self] in self?.did($0) ?? false }
        }
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    private func did(_ s: Selector) -> Bool {
        switch s {
        case #selector(moveUp(_:)): list.move(-1)
        case #selector(moveDown(_:)): list.move(1)
        case #selector(scrollPageUp(_:)), #selector(pageUp(_:)): list.move(-8)
        case #selector(scrollPageDown(_:)), #selector(pageDown(_:)): list.move(8)
        case #selector(insertNewline(_:)): list.choose()
        case #selector(cancelOperation(_:)): onClose()
        case #selector(insertTab(_:)), #selector(insertBacktab(_:)): if let onlyChanged { onScope(!onlyChanged) }
        case #selector(deleteBackward(_:)) where active.text.stringValue.isEmpty && !chip.isHidden: onBack()
        default: return false
        }
        return true
    }

    override func restyle() {
        super.restyle()
        guard rule.superlayer != nil else { return }
        rule.backgroundColor = Look.now.line
        glass.image = Symbols.image(symbol, size: Island.Icon.field)
        glass.contentTintColor = Look.now.dim.ns
        list.needsDisplay = true
    }

    func show(_ c: Content, isNew: Bool) {
        (secret.isHidden, field.isHidden) = (!c.isSecret, c.isSecret)
        if !c.isSecret { secret.text.stringValue = "" }
        active.hint = c.hint
        if symbol != c.symbol { symbol = c.symbol; restyle() }
        chip.isHidden = c.chosen == nil
        chipLabel.stringValue = c.chosen ?? ""
        chip.setAccessibilityLabel(c.chosen)
        onlyChanged = c.onlyChanged
        (changed.isHidden, every.isHidden) = (c.onlyChanged == nil, c.onlyChanged == nil)
        (changed.isOn, every.isOn) = (c.onlyChanged == true, c.onlyChanged == false)
        for b in [changed, every] { b.setAccessibilityValue(b.isOn) }
        list.show(c.lines, reset: isNew)
        (note.stringValue, aside.stringValue, noteIsFirst) = (c.note, c.aside, c.noteIsFirst || c.lines.isEmpty)
        superview?.needsLayout = true
        needsLayout = true
    }

    var said: String { note.stringValue }
    var titles: [String] { list.lines.map(\.words.title) }

    func fit(_ width: CGFloat) -> CGFloat {
        Island.Palette.head + 1 + (list.lines.isEmpty ? 0 : min(list.full, Island.Palette.listMax) + 2 * Island.Palette.inset) + noteHeight(width)
    }

    /// With 14 above it and 12 under it.
    private func noteHeight(_ width: CGFloat) -> CGFloat { note.stringValue.isEmpty ? 0 : note.high(width - Island.Palette.text - 16) + 26 }

    override func layout() {
        super.layout()
        let head = Island.Palette.head, w = bounds.width
        glass.frame = NSRect(x: 12, y: 0, width: 24, height: head)
        var x = Island.Palette.text
        if !chip.isHidden {
            let c = min(chipLabel.wide + 16, w * 0.5)
            chip.frame = NSRect(x: x - 2, y: (head - 24) / 2, width: c, height: 24)
            chipLabel.frame = NSRect(x: 8, y: 4, width: c - 14, height: 16)
            x += c + 8
        }
        let a = aside.wide
        aside.frame = NSRect(x: w - a - 16, y: (head - 16) / 2, width: a, height: 16)
        var right = w - 16 - (a > 0 ? a + 10 : 0)
        if onlyChanged != nil {
            right = w - (head - Island.Button.height) / 2
            for b in [every, changed] {
                right -= b.fit.width
                b.frame = NSRect(x: right, y: (head - b.fit.height) / 2, width: b.fit.width, height: b.fit.height)
                right -= 2
            }
            right -= 8
        }
        for f in [field, secret] { f.frame = NSRect(x: x, y: 0, width: right - x, height: head) }
        Motion.still { rule.frame = CGRect(x: 0, y: head, width: w, height: Island.Stroke.hairline) }
        let words = noteHeight(w), top = head + 1 + (noteIsFirst ? words : 0)
        list.frame = NSRect(x: Island.Palette.inset, y: top + Island.Palette.inset, width: w - 2 * Island.Palette.inset, height: max(0, bounds.height - head - 1 - words - 2 * Island.Palette.inset))
        note.frame = NSRect(x: Island.Palette.text, y: (noteIsFirst ? head + 1 : bounds.height - words) + 13, width: w - Island.Palette.text - 16, height: max(0, words - 26))
    }

    /// From a little higher and a little smaller.
    func come() {
        Motion.show(self, true)
        guard let layer, Motion.isOn else { return }
        let a = CABasicAnimation(keyPath: "transform")
        a.fromValue = CATransform3DTranslate(CATransform3DMakeScale(0.985, 0.985, 1), bounds.width * 0.0075, -6, 0)
        (a.duration, a.timingFunction) = (Island.Motion.appear, CAMediaTimingFunction(name: .easeOut))
        layer.add(a, forKey: "step")
    }
}

/// The palette's rows. It draws those that are seen, at its own offset.
final class PaletteList: NSView {
    private(set) var lines: [PaletteView.Line] = []
    private var picked = 0
    private var offset: CGFloat = 0
    private var pointer: NSPoint?
    private let row = Island.Palette.row
    /// Where each row begins, and where the last one ends.
    private var tops: [CGFloat] = [0]

    var full: CGFloat { tops[lines.count] }
    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        layer?.masksToBounds = true
        setAccessibilityElement(true)
        setAccessibilityRole(.list)
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ next: [PaletteView.Line], reset: Bool) {
        lines = next
        tops = next.reduce(into: [0]) { $0.append($0.last! + $1.height) }
        if reset { (picked, offset) = (0, 0) }
        picked = min(picked, max(0, lines.count - 1))
        needsDisplay = true
        say()
    }

    func move(_ n: Int) {
        guard !lines.isEmpty else { return }
        // One step goes round; a page stops at the end.
        picked = abs(n) == 1 ? (picked + n + lines.count) % lines.count : min(max(picked + n, 0), lines.count - 1)
        offset = min(max(offset, tops[picked + 1] - bounds.height), tops[picked])
        needsDisplay = true
        say()
    }

    func choose() { if lines.indices.contains(picked) { lines[picked].pick() } }

    private func say() {
        guard lines.indices.contains(picked) else { return }
        setAccessibilityLabel([lines[picked].words.title, lines[picked].words.detail, lines[picked].hit?.text ?? ""].filter { !$0.isEmpty }.joined(separator: ", "))
        NSAccessibility.post(element: self, notification: .selectedChildrenChanged)
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        offset = min(offset, max(0, full - newSize.height))
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let look = Look.now, w = bounds.width
        guard !lines.isEmpty else { return }
        for i in (index(at: offset) ?? 0)...(index(at: offset + bounds.height) ?? lines.count - 1) {
            let l = lines[i].words, text = Island.Palette.text - Island.Palette.inset, full = lines[i].height
            ctx.saveGState()
            ctx.translateBy(x: 0, y: tops[i] - offset)
            if i == picked {
                ctx.setFillColor(look.picked)
                ctx.addPath(CGPath(roundedRect: CGRect(x: 0, y: 0, width: w, height: full), cornerWidth: Island.Radius.item, cornerHeight: Island.Radius.item, transform: nil))
                ctx.fillPath()
            }
            // The two lines of a tall row are nearer to each other.
            let row = lines[i].hit == nil ? row : full / 2 + 4
            if lines[i].hit != nil { ctx.translateBy(x: 0, y: 1) }
            Symbols.draw(ctx, l.symbol, size: Island.Icon.row, colour: look.dim, middle: CGPoint(x: text / 2 + 1, y: row / 2))
            var right = w - 10
            if !l.right.isEmpty { right -= CodePainter.words(ctx, l.right, font: Island.Text.small.font, colour: look.dim, x: right, height: row, right: true) + 12 }
            let used = CodePainter.words(ctx, l.title, font: Island.Text.row.font, colour: lines[i].isQuiet ? look.dim : look.text, x: text, height: row, room: l.detail.isEmpty ? right - text : (right - text) * 0.66)
            CodePainter.words(ctx, l.detail, font: Island.Text.small.font, colour: look.dim, x: text + used + 10, height: row, room: right - text - used - 10, middle: true)
            if let hit = lines[i].hit {
                ctx.translateBy(x: 0, y: row - 6)
                paint(hit, ctx, x: text, height: full - row + 2, room: w - 10 - text, look)
            }
            ctx.restoreGState()
        }
    }

    /// The line, and what was found in it. It begins a little before that if
    /// it is far to the right.
    private func paint(_ hit: HitItem, _ ctx: CGContext, x: CGFloat, height: CGFloat, room: CGFloat, _ look: Look) {
        let font = NSFont.monospacedSystemFont(ofSize: Island.Text.small.size, weight: .regular), cell = CodePainter.width("0", font: font, exact: true)
        var units = Array(hit.text.utf16), marks = hit.marks.map { (Int($0.start), Int($0.length)) }
        if let first = marks.map(\.0).min(), let end = marks.filter({ $0.0 == first }).map({ $0.0 + $0.1 }).first, CGFloat(end) * cell > room * 0.9 {
            let cut = max(0, min(first, end - 1) - 24)
            units = [0x2026] + units[cut...]
            marks = marks.map { ($0.0 - cut + 1, $0.1) }
        }
        for (start, length) in marks where start >= 0 && start < units.count {
            // Not every letter is one cell wide.
            let from = CodePainter.width(String(decoding: units[..<start], as: UTF16.self), font: font, exact: true), wide = CodePainter.width(String(decoding: units[start..<min(start + length, units.count)], as: UTF16.self), font: font, exact: true)
            guard from < room else { continue }
            ctx.setFillColor(look.highlight)
            ctx.addPath(CGPath(roundedRect: CGRect(x: x + from - 1, y: 2, width: min(wide, room - from) + 2, height: height - 4), cornerWidth: 3, cornerHeight: 3, transform: nil))
            ctx.fillPath()
        }
        CodePainter.words(ctx, String(decoding: units, as: UTF16.self), font: font, colour: look.dim, x: x, height: height, room: room)
    }

    /// The row at so far from the top of the list.
    private func index(at y: CGFloat) -> Int? {
        guard y >= 0, y < full else { return nil }
        var (a, b) = (0, lines.count)
        while b - a > 1 {
            let m = (a + b) / 2
            if tops[m] <= y { a = m } else { b = m }
        }
        return a
    }

    override func scrollWheel(with event: NSEvent) {
        let step = event.hasPreciseScrollingDeltas ? event.scrollingDeltaY : event.scrollingDeltaY * row
        offset = min(max(0, offset - step), max(0, full - bounds.height))
        needsDisplay = true
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .activeInKeyWindow, .inVisibleRect], owner: self))
    }

    private func at(_ e: NSEvent) -> Int? { index(at: convert(e.locationInWindow, from: nil).y + offset) }

    override func mouseMoved(with event: NSEvent) {
        // A list that came under a pointer at rest isn't chosen from.
        guard let i = at(event), i != picked else { return }
        picked = i
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) { if let i = at(event) { picked = i; needsDisplay = true } }
    override func mouseUp(with event: NSEvent) { if at(event) == picked { choose() } }
}
