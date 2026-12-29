// A scroll view whose content may change while a line of it stays where it
// is on the screen. If there is no content for the place above that line, or
// below, empty room is left there; it is gone as soon as it is scrolled out
// of sight, and never grows. A content wider than the view goes sideways
// under what draws it: `content` itself stays at the left edge.

import AppKit
import QuartzCore

final class PinnedScroll: NSScrollView {
    /// The rows are put here; 0 is the top of the content.
    let content = CALayer()
    let page = Page()
    private(set) var height: CGFloat = 0
    /// The empty room above the content.
    private(set) var above: CGFloat = 0
    /// The width of the content, if it may be wider than the view.
    var wide: CGFloat = 0
    /// Free room below the last line, always there.
    var tail: CGFloat = 0
    /// The visible part moved: by the user or by a glide.
    var onScroll: (() -> Void)?
    /// It moved by the user's hand; a glide that was under way is over.
    var onHand: (() -> Void)?
    var onSettle: (() -> Void)?
    /// The content has another place in the page: what stands on the page
    /// beside it has to follow.
    var onPut: (() -> Void)?

    private var isPlacing = false
    private var isLive = false
    private var spring: Spring?
    private var sideways: Spring?
    private var top: CGFloat = 0
    private var link: CADisplayLink?
    private var last: CFTimeInterval = 0

    override class var isCompatibleWithResponsiveScrolling: Bool { false }

    /// What is scrolled. Its owner answers for its events.
    final class Page: NSView {
        weak var events: PageEvents?
        override var isFlipped: Bool { true }
        override class var isCompatibleWithResponsiveScrolling: Bool { false }
        override var wantsUpdateLayer: Bool { true }
        override var acceptsFirstResponder: Bool { false }
        override var mouseDownCanMoveWindow: Bool { false }
        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
        override func updateLayer() {}
        /// From the left edge of what is seen, and from the top of the page.
        func place(_ inWindow: NSPoint) -> NSPoint {
            let p = convert(inWindow, from: nil)
            return NSPoint(x: p.x - (superview?.bounds.minX ?? 0), y: p.y)
        }
        override func mouseDown(with e: NSEvent) { events?.down(e, at: place(e.locationInWindow)) }
        override func mouseDragged(with e: NSEvent) { events?.dragged(e, at: place(e.locationInWindow)) }
        override func mouseUp(with e: NSEvent) { events?.up(e, at: place(e.locationInWindow)) }
        override func mouseMoved(with e: NSEvent) { events?.moved(at: place(e.locationInWindow)) }
        override func mouseEntered(with e: NSEvent) { events?.moved(at: place(e.locationInWindow)) }
        override func mouseExited(with e: NSEvent) { events?.moved(at: nil) }
        override func menu(for e: NSEvent) -> NSMenu? { events?.menu(at: place(e.locationInWindow)) }
        override func updateTrackingAreas() {
            super.updateTrackingAreas()
            trackingAreas.forEach(removeTrackingArea)
            addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
        }
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        drawsBackground = false
        contentView.drawsBackground = false
        hasVerticalScroller = true
        scrollerStyle = .overlay
        autohidesScrollers = true
        horizontalScrollElasticity = .none
        automaticallyAdjustsContentInsets = false
        documentView = page
        page.wantsLayer = true
        content.anchorPoint = .zero
        page.layer?.addSublayer(content)
        contentView.postsBoundsChangedNotifications = true
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(moved), name: NSView.boundsDidChangeNotification, object: contentView)
        center.addObserver(self, selector: #selector(began), name: NSScrollView.willStartLiveScrollNotification, object: self)
        center.addObserver(self, selector: #selector(ended), name: NSScrollView.didEndLiveScrollNotification, object: self)
        // The system may ask for the wide scrollers when a mouse is plugged in.
        center.addObserver(self, selector: #selector(slim), name: NSScroller.preferredScrollerStyleDidChangeNotification, object: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    @objc private func slim() { scrollerStyle = .overlay }

    /// The place in the content at the top of the screen; below 0 in the
    /// empty room.
    var offset: CGFloat { contentView.bounds.minY - above }
    /// Where it will be when it stands still.
    var settled: CGFloat { spring?.target ?? offset }
    var view: CGFloat { contentView.bounds.height }
    /// The farthest it goes by hand.
    var limit: CGFloat { max(0, height + tail - view) }
    var isGliding: Bool { spring != nil || sideways != nil }
    /// How much of the content is hidden at the left.
    var aside: CGFloat { contentView.bounds.minX }
    var settledAside: CGFloat { sideways?.target ?? aside }
    private var asideLimit: CGFloat { max(0, wide - contentView.bounds.width) }

    /// Takes a content of another height and puts `offset` at the top,
    /// whatever room that takes.
    func place(height: CGFloat, offset: CGFloat, aside: CGFloat? = nil) {
        spring = nil
        if sideways == nil || aside != nil { stop() }
        self.height = height
        put(offset, aside)
    }

    private func put(_ wanted: CGFloat, _ side: CGFloat? = nil) {
        let scale = window?.backingScaleFactor ?? 2
        let y = (wanted * scale).rounded() / scale
        isPlacing = true
        Motion.still {
            above = max(0, -y)
            let top = y + above, need = max(above + height + tail, top + view), width = max(contentView.bounds.width, wide)
            let x = min(max(((side ?? aside) * scale).rounded() / scale, 0), asideLimit)
            // Never too short on the way, or the system scrolls by itself.
            page.setFrameSize(NSSize(width: max(width, page.frame.width), height: max(need, page.frame.height)))
            contentView.setBoundsOrigin(NSPoint(x: x, y: top))
            content.position = CGPoint(x: x, y: above)
            onPut?()
            page.setFrameSize(NSSize(width: width, height: need))
            self.top = top
            reflectScrolledClipView(contentView)
        }
        isPlacing = false
    }

    /// Scrolls there with the spring.
    func glide(to wanted: CGFloat) {
        let to = min(max(wanted, min(0, offset)), max(limit, offset))
        guard begin() else { return arrive(to, nil) }
        spring = Self.turned(spring, from: offset, to: to, view)
    }

    /// The same to the side.
    func glide(aside wanted: CGFloat) {
        let to = min(max(wanted, 0), asideLimit)
        guard to != settledAside else { return }
        guard begin() else { return arrive(offset, to) }
        sideways = Self.turned(sideways, from: aside, to: to, contentView.bounds.width)
    }

    private static func turned(_ old: Spring?, from: CGFloat, to: CGFloat, _ view: CGFloat) -> Spring {
        var s = old ?? Spring(value: from, target: to)
        s.target = to
        // More than two screens can't be followed: only the end of the way is shown.
        if abs(s.value - to) > 2 * view { s.begin(at: to + (s.value > to ? 2 : -2) * view) }
        return s
    }

    /// Without motion it is there at once.
    private func arrive(_ to: CGFloat, _ side: CGFloat?) {
        stop()
        put(to, side)
        onScroll?()
        onSettle?()
    }

    private func begin() -> Bool {
        guard Motion.isOn, window != nil else { return false }
        if link == nil {
            last = CACurrentMediaTime()
            let l = displayLink(target: self, selector: #selector(tick))
            l.add(to: .main, forMode: .common)
            link = l
        }
        return true
    }

    @objc private func tick(_ l: CADisplayLink) {
        let now = l.targetTimestamp, time = CGFloat(min(max(now - last, 0.001), 0.05))
        last = now
        spring?.step(time)
        sideways?.step(time)
        put(spring.map { $0.isDone ? $0.target : $0.value } ?? offset, sideways.map { $0.isDone ? $0.target : $0.value })
        if spring?.isDone == true { spring = nil }
        if sideways?.isDone == true { sideways = nil }
        let isThere = !isGliding
        if isThere { stop() }
        onScroll?()
        if isThere { onSettle?() }
    }

    func stop() {
        (spring, sideways) = (nil, nil)
        link?.invalidate()
        link = nil
    }

    @objc private func moved() {
        guard !isPlacing else { return }
        stop()
        // To the side it is the same place in the text.
        let isAside = contentView.bounds.minY == top
        top = contentView.bounds.minY
        if !isLive { tidy() }
        Motion.still { content.position.x = aside }
        onPut?()
        if !isAside { onHand?() }
        onScroll?()
    }

    @objc private func began() { isLive = true }

    @objc private func ended() {
        isLive = false
        tidy()
        onSettle?()
    }

    /// Gives up the empty room that isn't seen.
    private func tidy() {
        let top = contentView.bounds.minY
        guard top >= 0 else { return }
        let seen = max(0, above - top)
        let need = max(seen + height + tail, top - (above - seen) + view)
        if seen < above || need < page.frame.height { put(offset) }
    }

    override func scrollWheel(with event: NSEvent) {
        stop()
        super.scrollWheel(with: event)
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window == nil { stop() }
    }
}

@MainActor protocol PageEvents: AnyObject {
    func down(_ e: NSEvent, at p: NSPoint)
    func dragged(_ e: NSEvent, at p: NSPoint)
    func up(_ e: NSEvent, at p: NSPoint)
    /// `nil`: the pointer left.
    func moved(at p: NSPoint?)
    func menu(at p: NSPoint) -> NSMenu?
}
