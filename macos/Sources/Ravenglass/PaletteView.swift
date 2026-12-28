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
        let pick: () -> Void

        init(_ make: @escaping @autoclosure () -> Words, pick: @escaping () -> Void) { (self.make, self.pick) = (make, pick) }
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
    }

    let field = Field(.field, shade: false), secret = Field(.field, shade: false, isSecret: true)
    /// The one that is typed into.
    var active: Field { secret.isHidden ? field : secret }
    var onQuery: (String) -> Void = { _ in }
    var onBack: () -> Void = {}
    var onClose: () -> Void = {}

    private let glass = NSImageView()
    private let chip = Pressable(radius: Island.Radius.item)
    private let chipLabel = Label("", .small)
    private let list = PaletteList()
    private let rule = CALayer()
    private let note = Label("", .row, { $0.dim }, rows: 4), aside = Label("", .small, { $0.dim }, align: .right)
    private var noteIsFirst = false
    private var symbol = "magnifyingglass"

    init() {
        super.init(radius: Island.Radius.palette, shadow: .palette)
        isHidden = true
        glass.imageScaling = .scaleNone
        layer?.addSublayer(rule)
        secret.isHidden = true
        for v in [glass, field, secret, chip, list, note, aside] { addSubview(v) }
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
        for f in [field, secret] { f.frame = NSRect(x: x, y: 0, width: w - x - 16 - (a > 0 ? a + 10 : 0), height: head) }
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

    var full: CGFloat { CGFloat(lines.count) * row }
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
        if reset { (picked, offset) = (0, 0) }
        picked = min(picked, max(0, lines.count - 1))
        needsDisplay = true
        say()
    }

    func move(_ n: Int) {
        guard !lines.isEmpty else { return }
        // One step goes round; a page stops at the end.
        picked = abs(n) == 1 ? (picked + n + lines.count) % lines.count : min(max(picked + n, 0), lines.count - 1)
        let y = CGFloat(picked) * row
        offset = min(max(offset, y + row - bounds.height), y)
        needsDisplay = true
        say()
    }

    func choose() { if lines.indices.contains(picked) { lines[picked].pick() } }

    private func say() {
        guard lines.indices.contains(picked) else { return }
        setAccessibilityLabel("\(lines[picked].words.title), \(lines[picked].words.detail)")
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
        for i in max(0, Int(offset / row))..<max(0, min(lines.count, Int((offset + bounds.height) / row) + 1)) {
            let l = lines[i].words, text = Island.Palette.text - Island.Palette.inset
            ctx.saveGState()
            ctx.translateBy(x: 0, y: CGFloat(i) * row - offset)
            if i == picked {
                ctx.setFillColor(look.picked)
                ctx.addPath(CGPath(roundedRect: CGRect(x: 0, y: 0, width: w, height: row), cornerWidth: Island.Radius.item, cornerHeight: Island.Radius.item, transform: nil))
                ctx.fillPath()
            }
            Symbols.draw(ctx, l.symbol, size: Island.Icon.row, colour: look.dim, middle: CGPoint(x: text / 2 + 1, y: row / 2))
            var right = w - 10
            if !l.right.isEmpty { right -= CodePainter.words(ctx, l.right, font: Island.Text.small.font, colour: look.dim, x: right, height: row, right: true) + 12 }
            let used = CodePainter.words(ctx, l.title, font: Island.Text.row.font, colour: look.text, x: text, height: row, room: l.detail.isEmpty ? right - text : (right - text) * 0.66)
            CodePainter.words(ctx, l.detail, font: Island.Text.small.font, colour: look.dim, x: text + used + 10, height: row, room: right - text - used - 10, middle: true)
            ctx.restoreGState()
        }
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

    private func at(_ e: NSEvent) -> Int? {
        let i = Int((convert(e.locationInWindow, from: nil).y + offset) / row)
        return lines.indices.contains(i) ? i : nil
    }

    override func mouseMoved(with event: NSEvent) {
        // A list that came under a pointer at rest isn't chosen from.
        guard let i = at(event), i != picked else { return }
        picked = i
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) { if let i = at(event) { picked = i; needsDisplay = true } }
    override func mouseUp(with event: NSEvent) { if at(event) == picked { choose() } }
}
