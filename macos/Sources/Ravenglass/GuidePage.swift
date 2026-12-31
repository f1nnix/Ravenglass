// The page of the guide: what an agent wrote about the whole change, and its
// blocks with their words. A link leads to the code, and then this page stands
// beside it. It is only read: what is done with the changes is done where they
// are.

import AppKit
import Islands
import RavenglassRust

final class GuidePage: NSView, PageEvents, Styled, ReadPage {
    let scroll = PinnedScroll()
    var onKey: (NSEvent) -> Bool = { _ in false }
    var onPlace: (UInt32) -> Void { get { text.onPlace } set { text.onPlace = newValue } }
    var onBlock: (Int) -> Void { get { text.onBlock } set { text.onBlock = newValue } }

    private let text = ThreadText(ThreadText.container(PageLayout()))
    private var shown: (guide: GuideItem, states: [BlockItem])?
    /// What the text was made of, and for which width it was set.
    private var texts: [String: NSAttributedString] = [:]
    private var isMade = false, width: CGFloat = 0, height: CGFloat = 0, view: CGFloat = 0
    /// The link that was followed last, while nobody has scrolled since: the
    /// reader looks at it when the page makes room for the code.
    private var held: (at: Int, offset: CGFloat)?

    /// On its way out: what is clicked is what it uncovers.
    var isAway = false
    override func hitTest(_ point: NSPoint) -> NSView? { isAway ? nil : super.hitTest(point) }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = true
        addSubview(scroll)
        scroll.tail = Island.Page.bottom
        scroll.page.events = self
        scroll.onPut = { [weak self] in self?.place() }
        scroll.page.addSubview(text)
        text.onKey = { [weak self] in self?.keyDown(with: $0) }
        text.onLink = { [weak self] at in self.map { $0.held = (at, $0.scroll.offset) } }
        text.setAccessibilityLabel(tr("Guide"))
        setAccessibilityElement(false)
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() {
        layer?.backgroundColor = Look.now.host
        text.selectedTextAttributes = [.backgroundColor: Look.now.selection.ns]
        text.linkTextAttributes = [.cursor: NSCursor.pointingHand]
        // Their colours are the old ones.
        texts = [:]
        isMade = false
        arrange()
    }

    func show(_ guide: GuideItem, _ states: [BlockItem]) {
        guard shown.map({ $0.guide != guide || $0.states != states }) ?? true else { return }
        if shown?.guide != guide { texts = [:] }
        shown = (guide, states)
        isMade = false
        arrange()
    }

    /// There is no guide any more: the next one begins at its top.
    func clear() { (shown, texts, isMade, height, held) = (nil, [:], false, 0, nil) }

    /// The text in the width there is. The link that was just followed stays
    /// where it is; else the words at the top, if the new text has them too.
    private func arrange() {
        let wide = min(bounds.width - 2 * Island.Page.side, Island.Page.column)
        guard let shown, wide > 0, scroll.view > 0, let container = text.textContainer, let manager = text.layoutManager else { return }
        guard !isMade || wide != width else {
            // Only if the window has another height: to be put in its place
            // would stop it on its way.
            if view != scroll.view { scroll.place(height: height, offset: min(scroll.settled, scroll.limit)) }
            view = scroll.view
            return
        }
        let top = height > 0 ? first : nil, words = text.string
        var link = held.flatMap { h in abs(h.offset - scroll.offset) < 0.5 ? (at: h.at, y: y(at: h.at) - scroll.offset) : nil }
        if !isMade {
            let next = PageText.make(shown.guide, shown.states, &texts)
            if next.string != words { link = nil }
            // What is chosen in it stays chosen.
            if next != text.attributedString() { text.textStorage?.setAttributedString(next) }
        }
        container.size = NSSize(width: wide, height: .greatestFiniteMagnitude)
        manager.ensureLayout(for: container)
        view = scroll.view
        (isMade, width, height) = (true, wide, Island.Page.top + manager.usedRect(for: container).maxY.rounded(.up))
        let after = link.map { y(at: $0.at) - $0.y } ?? top.flatMap { t in y(of: t.words).map { $0 - t.y } }
        scroll.place(height: height, offset: min(max(after ?? (top == nil ? 0 : scroll.settled), 0), max(0, height + scroll.tail - scroll.view)))
        held = link.map { ($0.at, scroll.offset) }
        place()
    }

    /// The first paragraph on the screen, and how far it is from its top.
    private var first: (words: String, y: CGFloat)? {
        guard let container = text.textContainer, let manager = text.layoutManager, scroll.offset > 1, text.string.utf16.count > 0 else { return nil }
        let at = manager.characterIndex(for: NSPoint(x: 0, y: max(0, scroll.offset - Island.Page.top)), in: container, fractionOfDistanceBetweenInsertionPoints: nil)
        let whole = text.string as NSString, r = whole.paragraphRange(for: NSRange(location: min(at, whole.length - 1), length: 0)), words = whole.substring(with: r)
        return y(of: words).map { (words, $0 - scroll.offset) }
    }

    private func y(of words: String) -> CGFloat? {
        let r = (text.string as NSString).range(of: words)
        return r.location == NSNotFound ? nil : y(at: r.location)
    }

    /// Where a letter is in the content.
    private func y(at letter: Int) -> CGFloat {
        guard let container = text.textContainer, let manager = text.layoutManager else { return 0 }
        return Island.Page.top + manager.boundingRect(forGlyphRange: manager.glyphRange(forCharacterRange: NSRange(location: letter, length: 1), actualCharacterRange: nil), in: container).minY
    }

    /// Where the column is, and how it comes there from where it was.
    var left: CGFloat { text.frame.minX }
    func move(from x: CGFloat) { text.layer.map { Motion.move($0, "position.x", from: x - left) } }

    private func place() {
        text.frame = NSRect(x: ((bounds.width - width) / 2).rounded(), y: Island.Page.top + scroll.above, width: width, height: max(0, height - Island.Page.top))
    }

    override func layout() {
        super.layout()
        scroll.frame = bounds
        arrange()
        place()
    }

    // ----- moving ----------------------------------------------------------------------------

    /// The end of what is written: there is nothing to read in the free room.
    private var end: CGFloat { max(0, height + Island.Page.between - scroll.view) }
    private var line: CGFloat { Island.Text.body.line! }

    /// `false`: there is no more in that direction.
    func page(forward: Bool) -> Bool {
        let now = scroll.settled, step = scroll.view - 2 * line
        guard forward ? now < end - 1 : now > 1 else { return false }
        scroll.glide(to: forward ? min(now + step, end) : max(now - step, 0))
        return true
    }

    func move(lines: Int) { scroll.glide(to: min(max(scroll.settled + CGFloat(lines) * line, 0), scroll.limit)) }
    func move(pages: Int) { scroll.glide(to: min(max(scroll.settled + CGFloat(pages) * (scroll.view - 2 * line), 0), scroll.limit)) }
    func move(toEnd: Bool) { scroll.glide(to: toEnd ? end : 0) }

    override func keyDown(with e: NSEvent) { if !onKey(e) { super.keyDown(with: e) } }

    func down(_ e: NSEvent, at p: NSPoint) { window?.makeFirstResponder(self) }
    func dragged(_ e: NSEvent, at p: NSPoint) {}
    func up(_ e: NSEvent, at p: NSPoint) {}
    func menu(at p: NSPoint) -> NSMenu? { nil }
    func moved(at p: NSPoint?) { if let p, !text.frame.contains(p) { NSCursor.arrow.set() } }

    // ----- for the self-check ------------------------------------------------------------------

    var says: String { text.string }
    /// How far these words are from the top of what is seen.
    func seen(_ words: String) -> CGFloat? { y(of: words).map { $0 - scroll.offset } }
}
