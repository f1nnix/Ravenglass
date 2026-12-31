// A thread of the merge request under its line: who said what. Like the box
// of a comment it has room of its own in the column of the code. One that is
// folded, as a resolved one is at first, takes a single row. A remark of the
// guide stands there too, in the colour of its kind.

import AppKit
import Islands
import RavenglassRust

final class ThreadBox: NSView, Styled {
    var onToggle: () -> Void = {}
    var onReply: () -> Void = {}
    /// It is to be resolved, or open again.
    var onResolve: (Bool) -> Void = { _ in }
    /// A comment of the user's own is to be changed.
    var onEdit: (UInt64) -> Void = { _ in }
    /// Of a remark: a link to a place in the code, by its number; it isn't to
    /// be seen any more; its words are to be a comment.
    var onPlace: (UInt32) -> Void = { _ in }
    var onDismiss: () -> Void = {}
    var onDiscuss: () -> Void = {}
    /// A key that isn't for a text that is only read.
    var onKey: (NSEvent) -> Void = { _ in }

    /// How a thread is drawn in one width.
    struct Fit {
        var item: ThreadItem
        /// The box for the answer is under it: no need to ask for it.
        var isAnswered: Bool
        /// The line can be commented on.
        var takesComments: Bool
        var width: CGFloat
        var text: NSAttributedString
        var height: CGFloat
        /// Made then: "5 min ago" is true only for so long.
        var time: CFTimeInterval
    }

    private(set) var fit: Fit?
    private let tint = CALayer()
    private let text = ThreadText(ThreadText.container())
    private let reply = WordButton(""), resolve = WordButton(""), fold = IconButton("chevron.up", size: Island.Icon.small), row = FoldedThread()

    private static let x = Island.Page.blockX, y = Island.Page.blockY

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Island.Radius.block
        layer?.borderWidth = Island.Stroke.line
        layer?.masksToBounds = true
        layer?.addSublayer(tint)
        for v in [text, reply, resolve, fold, row] as [NSView] { addSubview(v) }
        fold.onPress = { [weak self] in self?.onToggle() }
        row.onPress = { [weak self] in self?.onToggle() }
        reply.onPress = { [weak self] in self?.fit?.item.remark == nil ? self?.onReply() : self?.onDiscuss() }
        resolve.onPress = { [weak self] in if let t = self?.fit?.item { t.remark == nil ? self?.onResolve(!t.isResolved) : self?.onDismiss() } }
        text.onEdit = { [weak self] in self?.onEdit($0) }
        text.onPlace = { [weak self] in self?.onPlace($0) }
        text.onKey = { [weak self] in self?.onKey($0) }
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() {
        ground()
        text.selectedTextAttributes = [.backgroundColor: Look.now.selection.ns]
        text.linkTextAttributes = [.cursor: NSCursor.pointingHand]
    }

    private func ground() {
        let kind = fit?.item.remark
        layer?.backgroundColor = Look.now.host
        layer?.borderColor = kind == nil ? Look.now.line : nil
        layer?.borderWidth = kind == nil ? Island.Stroke.line : 0
        // It is seen through, and there is a changed line behind it.
        tint.isHidden = kind == nil
        tint.backgroundColor = kind.map { Look.now.colors.ground($0.facet).cg }
    }

    // ----- its size -----------------------------------------------------------------

    private static let measure: (NSTextStorage, NSLayoutManager, NSTextContainer) = {
        let c = ThreadText.container()
        return (c.layoutManager!.textStorage!, c.layoutManager!, c)
    }()

    static func fit(_ t: ThreadItem, isAnswered: Bool, width: CGFloat, project: URL?, takesComments: Bool = true) -> Fit {
        let string = t.isUnfolded ? NoteText.make(t, project: project) : NSAttributedString()
        var height = Island.Button.height
        if t.isUnfolded {
            let (storage, manager, container) = measure
            shape(container, width)
            storage.setAttributedString(string)
            manager.ensureLayout(for: container)
            height = y + manager.usedRect(for: container).height.rounded(.up) + (isAnswered ? y : 4 + Island.Button.height + 4)
        }
        return Fit(item: t, isAnswered: isAnswered, takesComments: takesComments, width: width, text: string, height: height, time: CACurrentMediaTime())
    }

    /// The text goes round the arrow in the corner.
    private static func shape(_ c: NSTextContainer, _ width: CGFloat) {
        let inside = max(width - 2 * x, 1)
        guard c.size.width != inside else { return }
        c.size = NSSize(width: inside, height: .greatestFiniteMagnitude)
        c.exclusionPaths = [NSBezierPath(rect: NSRect(x: inside + x - 4 - Island.Button.width, y: 0, width: Island.Button.width, height: Island.Button.height - y + 2))]
    }

    func show(_ f: Fit) {
        let was = fit
        fit = f
        let isOpen = f.item.isUnfolded
        (row.isHidden, text.isHidden, fold.isHidden, reply.isHidden) = (isOpen, !isOpen, !isOpen, !isOpen || f.isAnswered)
        if f.item.remark != nil {
            (reply.title, resolve.title) = (tr("Comment…"), tr("Dismiss"))
            (reply.isHidden, resolve.isHidden, resolve.isEnabled) = (!isOpen || !f.takesComments, !isOpen, true)
        } else {
            reply.title = tr(f.item.hasDraft ? "Finish the Reply" : "Reply")
            resolve.title = tr(f.item.isResolved ? "Reopen" : "Resolve")
            (resolve.isHidden, resolve.isEnabled) = (reply.isHidden || !f.item.canResolve, !f.item.isTurning)
        }
        fold.name(tr(f.item.remark == nil ? "Fold the thread" : "Fold the remark"))
        if was?.item.remark != f.item.remark { ground() }
        if isOpen {
            Self.shape(text.textContainer!, f.width)
            if was?.text !== f.text { text.textStorage?.setAttributedString(f.text) }
            text.setAccessibilityLabel(f.item.remark?.name ?? tr("Thread"))
        } else {
            row.show(f.item)
        }
        needsLayout = true
    }

    override func layout() {
        super.layout()
        guard let f = fit else { return }
        row.frame = bounds
        Motion.still { tint.frame = bounds }
        let inside = bounds.width - 2 * Self.x, foot = f.isAnswered ? Self.y : 4 + Island.Button.height + 4
        text.frame = NSRect(x: Self.x, y: Self.y, width: inside, height: max(0, f.height - Self.y - foot))
        fold.frame = NSRect(x: bounds.width - 4 - Island.Button.width, y: 4, width: Island.Button.width, height: Island.Button.height)
        // Its words stand in line with the text over them.
        reply.frame = NSRect(x: Self.x - Island.Button.pad - 2, y: f.height - 4 - Island.Button.height, width: reply.fit.width, height: Island.Button.height)
        resolve.frame = NSRect(x: reply.isHidden ? reply.frame.minX : reply.frame.maxX + 2, y: reply.frame.minY, width: resolve.fit.width, height: Island.Button.height)
    }

    /// Between its parts it is no code.
    override func mouseDown(with event: NSEvent) {}
    override func menu(for event: NSEvent) -> NSMenu? { nil }

    /// The page under it hears of the pointer, and doesn't know what is here.
    func point(at p: NSPoint) { if text.isHidden || !text.frame.contains(convert(p, from: superview)) { NSCursor.arrow.set() } }

    /// For the self-check: what is read there.
    var says: String { row.isHidden ? text.string : row.said }
}

/// The one row of a folded thread; all of it unfolds it.
private final class FoldedThread: Pressable {
    private let arrow = NSImageView(), author = Label("", .rowStrong, { $0.dim }), line = Label("", .row, { $0.dim }), about = Label("", .small, { $0.dim }, align: .right)
    var said: String { [author, line, about].map(\.stringValue).joined(separator: " ") }

    init() {
        super.init(radius: Island.Radius.block)
        arrow.imageScaling = .scaleNone
        for v in [arrow, author, line, about] as [NSView] { addSubview(v) }
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ t: ThreadItem) {
        toolTip = tr(t.remark == nil ? "Unfold the thread" : "Unfold the remark")
        setAccessibilityLabel(toolTip)
        author.stringValue = t.remark?.name ?? t.notes[0].author
        line.stringValue = NoteText.line(t.notes[0])
        about.stringValue = [t.notes.count > 1 ? count("%lld comments", t.notes.count) : nil, t.isResolved ? tr("resolved") : nil].compactMap { $0 }.joined(separator: " · ")
        needsLayout = true
    }

    override func restyle() {
        super.restyle()
        arrow.image = Symbols.image("chevron.right", size: Island.Icon.small, weight: .semibold)
        arrow.contentTintColor = Look.now.dim.ns
    }

    override func layout() {
        super.layout()
        let x = Island.Page.blockX, h = bounds.height
        arrow.frame = NSRect(x: x - 2, y: 0, width: 12, height: h)
        func put(_ l: Label, _ from: CGFloat, _ width: CGFloat) {
            let high = l.intrinsicContentSize.height
            l.frame = NSRect(x: from, y: ((h - high) / 2).rounded(), width: max(0, width), height: high)
        }
        let right = bounds.width - x + 2, left = x + 14
        put(about, right - about.wide, about.wide)
        let name = min(author.wide, (right - about.wide - left) / 2)
        put(author, left, name)
        put(line, left + name + 4, right - about.wide - 10 - left - name - 4)
    }
}

/// Text that is read and copied.
final class ThreadText: NSTextView, NSTextViewDelegate {
    var onKey: (NSEvent) -> Void = { _ in }
    var onEdit: (UInt64) -> Void = { _ in }
    /// A place in the code, and a block, by its number in the guide.
    var onPlace: (UInt32) -> Void = { _ in }
    var onBlock: (Int) -> Void = { _ in }
    /// Before any link is followed: where in the text it is.
    var onLink: (Int) -> Void = { _ in }

    /// Of an older kind, which can be measured without a view.
    static func container(_ manager: NSLayoutManager = NSLayoutManager()) -> NSTextContainer {
        let storage = NSTextStorage(), container = NSTextContainer(size: NSSize(width: 1, height: CGFloat.greatestFiniteMagnitude))
        storage.addLayoutManager(manager)
        manager.addTextContainer(container)
        (container.lineFragmentPadding, container.widthTracksTextView) = (0, false)
        // Nobody else holds the storage.
        objc_setAssociatedObject(container, &key, storage, .OBJC_ASSOCIATION_RETAIN)
        return container
    }
    private static var key: UInt8 = 0

    init(_ container: NSTextContainer) {
        super.init(frame: .zero, textContainer: container)
        (isEditable, isSelectable, drawsBackground, isVerticallyResizable, isHorizontallyResizable) = (false, true, false, false, false)
        textContainerInset = .zero
        delegate = self
    }

    required init?(coder: NSCoder) { fatalError() }
    override init(frame: NSRect, textContainer: NSTextContainer?) { super.init(frame: frame, textContainer: textContainer) }

    override func keyDown(with e: NSEvent) { onKey(e) }
    /// Its words, not how they look here.
    override var writablePasteboardTypes: [NSPasteboard.PasteboardType] { [.string] }
    /// As the code and the buttons round it.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
        onLink(charIndex)
        if let own = link as? String {
            let number = own.drop { $0 != ":" }.dropFirst()
            if own.hasPrefix(NoteText.edit) { UInt64(number).map(onEdit) } else if own.hasPrefix(NoteText.place) { UInt32(number).map(onPlace) } else { Int(number).map(onBlock) }
        } else { (link as? URL).map { AppDelegate.shared.openLink($0) } }
        return true
    }

    /// For the self-check: the middle of a link's words in the window, from its
    /// top left corner; of those in its first line, if it is broken.
    func link(_ words: String) -> NSPoint? {
        guard let textContainer, let layoutManager, let window else { return nil }
        var found: NSRect?
        attributedString().enumerateAttribute(.link, in: NSRange(location: 0, length: string.utf16.count)) { link, r, stop in
            guard link != nil, (string as NSString).substring(with: r) == words else { return }
            let glyphs = layoutManager.glyphRange(forCharacterRange: r, actualCharacterRange: nil)
            layoutManager.enumerateEnclosingRects(forGlyphRange: glyphs, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0), in: textContainer) { part, last in
                found = part
                last.pointee = true
            }
            stop.pointee = true
        }
        return found.map { convert(NSPoint(x: $0.midX, y: $0.midY), to: nil) }.map { NSPoint(x: $0.x, y: window.frame.height - $0.y) }
    }

    /// What was chosen here isn't chosen any more when something else is.
    override func resignFirstResponder() -> Bool {
        let ok = super.resignFirstResponder()
        if ok { setSelectedRange(NSRange(location: 0, length: 0)) }
        return ok
    }
}
