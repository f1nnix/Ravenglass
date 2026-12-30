// The page of the merge request itself: what its author wrote about it, what
// was said about all of it, and where to write more. What comes or grows
// moves only what is under it: the reader's place stays.

import AppKit
import Islands
import RavenglassRust

/// What the keys move when no file is on the screen.
@MainActor protocol ReadPage: NSView {
    func page(forward: Bool) -> Bool
    func move(lines: Int)
    func move(pages: Int)
    func move(toEnd: Bool)
}

final class TalkPage: NSView, PageEvents, Styled, ReadPage {
    let scroll = PinnedScroll()
    /// Where a comment is written: under its thread, or at the end.
    let box = CommentBox()
    var send: (Input) -> Void = { _ in }
    var onKey: (NSEvent) -> Bool = { _ in false }

    private(set) var item: TalkItem?
    private var project: URL?
    private let head = ThreadText(ThreadText.container(PageLayout()))
    private let invite = Invite()
    /// Threads that were on the screen, and how each is drawn.
    private(set) var threads: [String: ThreadBox] = [:]
    private var fits: [String: ThreadBox.Fit] = [:]
    /// The thread that was just clicked: it is the one that stays.
    private var hold: Part?

    private enum Part: Hashable { case head, thread(String), box, invite }
    /// From the top to the bottom, with the place of each in the content.
    private var parts: [(part: Part, y: CGFloat, height: CGFloat)] = []
    /// What the head was made of, and when.
    private var set: (item: TalkItem, width: CGFloat, time: CFTimeInterval)?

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
        for v in [head, invite, box] as [NSView] { scroll.page.addSubview(v) }
        box.isHidden = true
        box.onGrow = { [weak self] in
            self?.arrange(.box)
            self?.see(.box)
        }
        head.onKey = { [weak self] in self?.keyDown(with: $0) }
        invite.onPress = { [weak self] in self?.send(.comment(old: false, line: 0)) }
        setAccessibilityElement(false)
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() {
        layer?.backgroundColor = Look.now.host
        head.selectedTextAttributes = [.backgroundColor: Look.now.selection.ns]
        head.linkTextAttributes = [.cursor: NSCursor.pointingHand]
        (fits, set) = ([:], nil)
        arrange()
    }

    // ----- what is shown ---------------------------------------------------------------

    func show(_ next: TalkItem, project: URL?) {
        guard next != item || project != self.project else { return }
        let was = item
        (item, self.project) = (next, project)
        if let c = next.comment { box.show(c, thread: next.threads.first { $0.id == c.reply }, isOnPage: true) }
        invite.show(next.hasDraft)
        let known = Set(next.threads.map(\.id))
        for (id, v) in threads where !known.contains(id) {
            v.removeFromSuperview()
            threads[id] = nil
        }
        arrange(hold)
        hold = nil
        if next.comment == nil, box.hasFocus { window?.makeFirstResponder(self) }
        if let c = next.comment, c.id != was?.comment?.id {
            box.focus()
            see(.box)
        }
    }

    private var width: CGFloat { min(bounds.width - 2 * Island.Page.side, Island.Page.column) }
    private var left: CGFloat { ((bounds.width - width) / 2).rounded() }

    private func fit(_ t: ThreadItem) -> ThreadBox.Fit {
        let isAnswered = item?.comment?.reply == t.id
        if let f = fits[t.id], f.item == t, f.isAnswered == isAnswered, f.width == width, CACurrentMediaTime() - f.time < 60 { return f }
        let f = ThreadBox.fit(t, isAnswered: isAnswered, width: width, project: project)
        fits[t.id] = f
        return f
    }

    /// The height of the title, and of what is under it.
    private func headHeight(_ t: TalkItem) -> CGFloat {
        guard let container = head.textContainer, let manager = head.layoutManager else { return 0 }
        // Of what is under it, it says nothing.
        var t = t
        (t.threads, t.comment, t.hasDraft) = ([], nil, false)
        if t.text != nil { t.trouble = nil }
        let isSame = set?.width == width && set?.item == t
        if !isSame || CACurrentMediaTime() - (set?.time ?? 0) > 60 {
            container.size = NSSize(width: width, height: .greatestFiniteMagnitude)
            let text = PageText.make(t, project: project)
            // What is chosen in it stays chosen.
            if !isSame || text.string != head.string { head.textStorage?.setAttributedString(text) }
            set = (t, width, CACurrentMediaTime())
        }
        manager.ensureLayout(for: container)
        return manager.usedRect(for: container).maxY.rounded(.up)
    }

    private func measure() -> [(part: Part, y: CGFloat, height: CGFloat)] {
        guard let item, width > 0 else { return [] }
        var out: [(part: Part, y: CGFloat, height: CGFloat)] = [], y = Island.Page.top
        func put(_ part: Part, _ height: CGFloat) {
            out.append((part, y, height))
            y += height + (part == .head ? Island.Page.above1 : Island.Page.between)
        }
        put(.head, headHeight(item))
        for t in item.threads {
            put(.thread(t.id), fit(t).height)
            if item.comment?.reply == t.id { put(.box, box.fit(width)) }
        }
        if item.comment == nil || out.contains(where: { $0.part == .box }) { put(.invite, Invite.height) } else { put(.box, box.fit(width)) }
        return out
    }

    /// Everything gets its place anew; what is read stays where it is. `held`:
    /// what the user has just touched.
    private func arrange(_ held: Part? = nil) {
        let old = parts, before = scroll.offset, view = scroll.view, going = scroll.isGliding ? scroll.settled - before : nil
        let next = measure()
        guard !next.isEmpty, view > 0 else { return }
        parts = next
        let at = { (p: Part, all: [(part: Part, y: CGFloat, height: CGFloat)]) in all.first { $0.part == p } }
        let isSeen = { (p: Part) in at(p, old).map { $0.y + $0.height > before && $0.y < before + view } ?? false && at(p, next) != nil }
        let writing: Part? = box.hasFocus ? .box : nil
        let pin = [held, writing].compactMap { $0 }.first(where: isSeen) ?? old.map(\.part).first(where: isSeen)
        var after = pin.map { before + at($0, next)!.y - at($0, old)!.y } ?? before
        // A long thread that was folded from its end: its row is still seen.
        if let held, let now = at(held, next), now.y + now.height < after + Island.Page.between { after = max(0, now.y - Island.Page.between) }
        if old.isEmpty { after = 0 }
        scroll.place(height: next.last!.y + next.last!.height, offset: after)
        if let going { scroll.glide(to: after + going) }
        guard !old.isEmpty else { return }
        for (part, y, height) in next where y + height > after - view && y < after + 2 * view {
            guard let l = layer(of: part) else { continue }
            if let was = at(part, old) { Motion.move(l, from: (was.y - before) - (y - after)) } else { Motion.fadeIn(l) }
        }
    }

    private func layer(of part: Part) -> CALayer? {
        switch part {
        case .head: head.layer
        case let .thread(id): threads[id].flatMap { $0.isHidden ? nil : $0.layer }
        case .box: box.layer
        case .invite: invite.layer
        }
    }

    /// Puts what is seen where it is; a thread gets its view when it comes on
    /// the screen.
    private func place() {
        guard let item else { return }
        var hidden: Set<Part> = [.box, .invite]
        for (part, y, height) in parts {
            let f = NSRect(x: left, y: y + scroll.above, width: width, height: height), isNear = y + height > scroll.offset - 40 && y < scroll.offset + scroll.view + 40
            switch part {
            case .head: head.frame = f
            case .box: box.frame = f
            case .invite: invite.frame = f
            case let .thread(id):
                guard isNear, let t = item.threads.first(where: { $0.id == id }) else { threads[id]?.isHidden = true; continue }
                let v = threads[id] ?? make(id), fit = fit(t)
                if v.fit?.time != fit.time { v.show(fit) }
                (v.frame, v.isHidden) = (f, false)
            }
            hidden.remove(part)
        }
        (box.isHidden, invite.isHidden) = (hidden.contains(.box), hidden.contains(.invite))
    }

    private func make(_ id: String) -> ThreadBox {
        let v = ThreadBox()
        let act = { [weak self] (i: Input) in
            self?.hold = .thread(id)
            self?.send(i)
        }
        v.onToggle = { act(.toggleThread(thread: id)) }
        v.onReply = { act(.reply(thread: id)) }
        v.onResolve = { act(.resolve(thread: id, resolved: $0)) }
        v.onEdit = { act(.edit(thread: id, note: $0)) }
        v.onKey = { [weak self] in self?.keyDown(with: $0) }
        threads[id] = v
        scroll.page.addSubview(v, positioned: .below, relativeTo: box)
        return v
    }

    override func layout() {
        super.layout()
        scroll.frame = bounds
        arrange()
    }

    // ----- moving ----------------------------------------------------------------------------

    /// All of it comes on the screen, by the shortest way.
    private func see(_ part: Part) {
        guard let p = parts.first(where: { $0.part == part }) else { return }
        let now = scroll.settled, air = Island.Page.between, top = p.y - air, bottom = p.y + p.height + air
        if top < now { scroll.glide(to: top) } else if bottom > now + scroll.view { scroll.glide(to: min(top, bottom - scroll.view)) }
    }

    /// The end of what is written: there is nothing to read in the free room.
    private var end: CGFloat { max(0, scroll.height + Island.Page.between - scroll.view) }

    /// `false`: there is no more in that direction.
    func page(forward: Bool) -> Bool {
        let now = scroll.settled, step = scroll.view - 2 * Island.Text.body.line!
        guard forward ? now < end - 1 : now > 1 else { return false }
        scroll.glide(to: forward ? min(now + step, end) : max(now - step, 0))
        return true
    }

    func move(lines: Int) { scroll.glide(to: min(max(scroll.settled + CGFloat(lines) * Island.Text.body.line!, 0), scroll.limit)) }
    func move(pages: Int) { scroll.glide(to: min(max(scroll.settled + CGFloat(pages) * (scroll.view - 2 * Island.Text.body.line!), 0), scroll.limit)) }
    func move(toEnd: Bool) { scroll.glide(to: toEnd ? end : 0) }

    override func keyDown(with e: NSEvent) { if !onKey(e) { super.keyDown(with: e) } }

    func down(_ e: NSEvent, at p: NSPoint) { window?.makeFirstResponder(self) }
    func dragged(_ e: NSEvent, at p: NSPoint) {}
    func up(_ e: NSEvent, at p: NSPoint) {}
    func menu(at p: NSPoint) -> NSMenu? { nil }

    func moved(at p: NSPoint?) {
        guard let p else { return }
        if !box.isHidden, box.frame.contains(p) { box.point(at: p) } else if let t = threads.values.first(where: { !$0.isHidden && $0.frame.contains(p) }) { t.point(at: p) } else if !head.frame.contains(p) { NSCursor.arrow.set() }
    }

    // ----- for the self-check ------------------------------------------------------------------

    /// What is read in its head, and in its threads on the screen.
    var says: String { head.string }
    var threadsSay: [String] { threads.values.filter { !$0.isHidden }.sorted { $0.frame.minY < $1.frame.minY }.map(\.says) }

    /// Where its parts are on the screen: the head, the threads by their
    /// numbers from 1, the box.
    var picture: [String: CGFloat] {
        var n = 0
        return Dictionary(uniqueKeysWithValues: parts.map { p in
            let name = switch p.part {
            case .head: "head"
            case .box: "box"
            case .invite: "invite"
            case .thread: { n += 1; return "\(n)" }()
            }
            return (name, p.y - scroll.offset)
        })
    }
}

/// Where the next comment will be written. The box takes its place.
private final class Invite: Pressable {
    static let height = Island.Button.height + Island.Page.blockY
    private let label = Label("", .row, { $0.dim })

    init() {
        super.init(radius: Island.Radius.block)
        layer?.borderWidth = Island.Stroke.line
        addSubview(label)
        show(false)
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ hasDraft: Bool) {
        label.stringValue = tr(hasDraft ? "Finish the Comment" : "Write a Comment")
        setAccessibilityLabel(label.stringValue)
        toolTip = "\(label.stringValue)  C"
    }

    override func restyle() {
        super.restyle()
        layer?.borderColor = Look.now.line
    }

    override func layout() {
        super.layout()
        let h = label.intrinsicContentSize.height
        label.frame = NSRect(x: Island.Page.blockX - 2, y: ((bounds.height - h) / 2).rounded(), width: max(0, bounds.width - 2 * Island.Page.blockX), height: h)
    }
}
