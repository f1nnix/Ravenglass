// The box a comment is written in. It stands in the column of the code,
// under its line, or on the page of the merge request, and makes room for
// itself there, so it covers nothing. What is in it is the core's: here it
// is only typed.

import AppKit
import Islands
import RavenglassRust

final class CommentBox: NSView, Styled {
    var onType: (String) -> Void = { _ in }
    /// `true`: and then its thread is resolved, or open again.
    var onSend: (Bool) -> Void = { _ in }
    var onDelete: () -> Void = {}
    var onClose: () -> Void = {}
    var onRemedy: (CommentTrouble) -> Void = { _ in }
    /// It needs another height.
    var onGrow: () -> Void = {}

    /// What the button at the left does. There is only one: what helps with
    /// a trouble goes before the rest.
    private enum Other: Equatable {
        case remedy(CommentTrouble)
        case resolve, reopen, delete, reallyDelete
    }

    private(set) var item: CommentItem?
    private var other: Other?
    private let text = CommentText(), scroll = CommentScroll()
    private let hint = Label("", .row, { $0.faint }), note = Label("", .small, rows: 4)
    private let send = FilledButton(tr("Send")), close = WordButton(tr("Close")), aside = WordButton("")

    private let x = Island.Page.blockX, y = Island.Page.blockY
    private var line: CGFloat { text.layoutManager?.defaultLineHeight(for: Island.Text.row.font) ?? 16 }

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Island.Radius.block
        layer?.borderWidth = Island.Stroke.line
        scroll.documentView = text
        for v in [scroll, hint, note, aside, close, send] as [NSView] { addSubview(v) }
        close.toolTip = "\(tr("Close"))  esc"
        send.toolTip = "\(tr("Send"))  ⌘↩"
        text.delegate = self
        text.onSend = { [weak self] in self?.press(turning: $0 && [.resolve, .reopen].contains(self?.other)) }
        text.onClose = { [weak self] in self?.onClose() }
        send.onPress = { [weak self] in self?.press() }
        close.onPress = { [weak self] in self?.onClose() }
        aside.onPress = { [weak self] in self?.pressAside() }
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() {
        layer?.backgroundColor = Look.now.host
        layer?.borderColor = Look.now.line
        (text.textColor, text.insertionPointColor) = (Look.now.text.ns, Look.now.accent.ns)
        text.selectedTextAttributes = [.backgroundColor: Look.now.selection.ns]
    }

    var hasFocus: Bool { window?.firstResponder === text }
    func focus() { window?.makeFirstResponder(text) }

    /// What is typed, and what is said about it.
    var typed: String { text.string }
    var hinted: String { hint.isHidden ? "" : hint.stringValue }
    var says: String { note.stringValue }

    /// `thread`: the one it answers in. `isOnPage`: it isn't about a line.
    func show(_ c: CommentItem, thread: ThreadItem?, isOnPage: Bool = false) {
        let was = item
        item = c
        if was?.id != c.id {
            text.string = c.text
            text.undoManager?.removeAllActions()
            text.setSelectedRange(NSRange(location: (c.text as NSString).length, length: 0))
        }
        hint.stringValue = c.edits != nil ? tr("Change the comment") : c.reply != nil ? c.user.isEmpty ? tr("Reply") : tr("Reply as %@", c.user) : c.user.isEmpty ? tr("Comment") : isOnPage ? tr("Comment as %@", c.user) : tr(c.at.old ? "Comment on old line %lld as %@" : "Comment on line %lld as %@", Int(c.at.line) + 1, c.user)
        text.setAccessibilityLabel(hint.stringValue)
        text.isEditable = !c.isSending
        note.stringValue = c.isSending ? tr(other == .reallyDelete ? "Deleting…" : "Sending…") : c.trouble.map(RangeWords.trouble) ?? ""
        send.title = tr(c.edits != nil ? "Save" : "Send")
        send.toolTip = "\(send.title)  ⌘↩"
        if !c.isSending || other != .reallyDelete { offer(c, thread, isSame: was?.id == c.id) }
        aside.isHidden = other == nil || c.isSending
        if c.trouble != nil, c.trouble != was?.trouble { NSAccessibility.post(element: self, notification: .announcementRequested, userInfo: [.announcement: note.stringValue]) }
        look()
        needsLayout = true
    }

    private func offer(_ c: CommentItem, _ thread: ThreadItem?, isSame: Bool) {
        if let t = c.trouble, let word = Self.remedy(t) {
            (other, aside.title) = (.remedy(t), word)
        } else if c.edits != nil {
            if !isSame || other != .reallyDelete || c.trouble != nil { (other, aside.title) = (.delete, tr("Delete")) }
        } else if let thread, thread.canResolve {
            (other, aside.title) = thread.isResolved ? (.reopen, tr("Send and Reopen")) : (.resolve, tr("Send and Resolve"))
        } else {
            other = nil
        }
        aside.toolTip = [.resolve, .reopen].contains(other) ? "\(aside.title)  ⇧⌘↩" : nil
    }

    private func pressAside() {
        switch other {
        case let .remedy(t): onRemedy(t)
        case .resolve, .reopen: press(turning: true)
        // It can't be brought back: the word has to be read once more.
        case .delete:
            (other, aside.title) = (.reallyDelete, tr("Delete for Good"))
            onGrow()
            needsLayout = true
        case .reallyDelete: onDelete()
        case nil: break
        }
    }

    /// What can be done about it, as a button.
    private static func remedy(_ t: CommentTrouble) -> String? {
        switch t {
        case .noAccount, .denied, .readOnly: tr("Enter a New Token…")
        case .noVersion: tr("Get the Latest Version")
        case .unsure: tr("Open in the Browser")
        case .unreachable, .noRequest, .noThread, .notThere, .newer, .notAllowed, .refused: nil
        }
    }

    private var isBlank: Bool { text.string.allSatisfy(\.isWhitespace) }

    private func look() {
        hint.isHidden = !text.string.isEmpty
        send.isEnabled = !isBlank && item?.isSending == false
        aside.isEnabled = send.isEnabled || ![.resolve, .reopen].contains(other)
    }

    private func press(turning: Bool = false) {
        if send.isEnabled { onSend(turning) }
    }

    // ----- its size -----------------------------------------------------------------

    /// What can be done has a line of its own when the buttons leave it no
    /// room: a name is never cut.
    private func isApart(_ inside: CGFloat) -> Bool { !aside.isHidden && aside.fit.width + close.fit.width + send.fit.width + 12 > inside + Island.Button.pad }

    /// The height it needs in this width.
    func fit(_ width: CGFloat) -> CGFloat {
        let inside = width - 2 * x
        guard inside > 0, let container = text.textContainer, let manager = text.layoutManager else { return 0 }
        if container.size.width != inside { container.size = NSSize(width: inside, height: .greatestFiniteMagnitude) }
        manager.ensureLayout(for: container)
        // The empty line at the end is a line too.
        let typed = max(manager.usedRect(for: container).height, manager.extraLineFragmentRect.maxY)
        let said = note.stringValue.isEmpty ? 0 : note.high(inside) + y
        return y + min(max(typed, 2 * line), 12 * line).rounded(.up) + y + said + (isApart(inside) ? Island.Button.height : 0) + send.fit.height + y
    }

    override func layout() {
        super.layout()
        let inside = bounds.width - 2 * x, foot = send.fit.height, said = note.stringValue.isEmpty ? 0 : note.high(inside)
        guard inside > 0 else { return }
        var bottom = bounds.height - y - foot, right = bounds.width - x
        send.frame = NSRect(x: right - send.fit.width, y: bottom, width: send.fit.width, height: foot)
        right -= send.fit.width + 6
        let middle = bottom + ((foot - Island.Button.height) / 2).rounded()
        close.frame = NSRect(x: right - close.fit.width, y: middle, width: close.fit.width, height: Island.Button.height)
        // Its words stand in line with the text over them.
        let apart = isApart(inside) ? Island.Button.height : 0
        aside.frame = NSRect(x: x - Island.Button.pad - 2, y: apart > 0 ? bottom - apart - y / 2 : middle, width: aside.fit.width, height: Island.Button.height)
        bottom -= apart + y
        if said > 0 {
            note.frame = NSRect(x: x - 2, y: bottom - said, width: inside + 4, height: said)
            bottom -= said + y
        }
        scroll.frame = NSRect(x: x, y: y, width: inside, height: max(0, bottom - y))
        hint.frame = NSRect(x: x - 2, y: y, width: inside, height: hint.intrinsicContentSize.height)
        // All of its place takes the click.
        text.minSize = NSSize(width: inside, height: scroll.frame.height)
        text.setFrameSize(NSSize(width: inside, height: max(scroll.frame.height, text.layoutManager?.usedRect(for: text.textContainer!).height ?? 0)))
    }

    /// Between its parts it is no code.
    override func mouseDown(with event: NSEvent) { focus() }
    override func menu(for event: NSEvent) -> NSMenu? { nil }

    /// The page under it hears of the pointer, and doesn't know what is here.
    func point(at p: NSPoint) { if !scroll.frame.contains(convert(p, from: superview)) { NSCursor.arrow.set() } }
}

extension CommentBox: NSTextViewDelegate {
    func textDidChange(_ notification: Notification) {
        look()
        onType(text.string)
        onGrow()
    }
}

/// Plain text; ⌘↩ sends, with ⇧ also resolves the thread, Esc closes.
private final class CommentText: NSTextView {
    var onSend: (Bool) -> Void = { _ in }
    var onClose: () -> Void = {}

    init() {
        let storage = NSTextStorage(), manager = NSLayoutManager(), container = NSTextContainer(size: NSSize(width: 100, height: CGFloat.greatestFiniteMagnitude))
        storage.addLayoutManager(manager)
        manager.addTextContainer(container)
        super.init(frame: .zero, textContainer: container)
        (container.lineFragmentPadding, container.widthTracksTextView) = (0, false)
        (isRichText, allowsUndo, drawsBackground, isVerticallyResizable, isHorizontallyResizable) = (false, true, false, true, false)
        // What is quoted there may be code.
        (isAutomaticQuoteSubstitutionEnabled, isAutomaticDashSubstitutionEnabled, isAutomaticLinkDetectionEnabled) = (false, false, false)
        (font, textContainerInset) = (Island.Text.row.font, .zero)
        maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
    }

    required init?(coder: NSCoder) { fatalError() }
    override init(frame: NSRect, textContainer: NSTextContainer?) { super.init(frame: frame, textContainer: textContainer) }

    private func isSending(_ e: NSEvent) -> Bool { [36, 76].contains(e.keyCode) && e.modifierFlags.contains(.command) }

    override func keyDown(with e: NSEvent) {
        if isSending(e) { onSend(e.modifierFlags.contains(.shift)) } else if e.keyCode == 53, !hasMarkedText() { onClose() } else { super.keyDown(with: e) }
    }

    /// The menu has some of these keys for walking through the changes; while
    /// something is typed they are for the text.
    override func performKeyEquivalent(with e: NSEvent) -> Bool {
        guard window?.firstResponder === self else { return super.performKeyEquivalent(with: e) }
        let mods = e.modifierFlags.intersection([.command, .option, .control, .shift])
        guard isSending(e) || ([125, 126].contains(e.keyCode) && mods.subtracting(.shift) == .option) else { return super.performKeyEquivalent(with: e) }
        keyDown(with: e)
        return true
    }
}

/// Scrolls only a long text; else the code under it is scrolled.
private final class CommentScroll: NSScrollView {
    init() {
        super.init(frame: .zero)
        (drawsBackground, hasVerticalScroller, scrollerStyle, autohidesScrollers) = (false, true, .overlay, true)
        contentView.drawsBackground = false
    }

    required init?(coder: NSCoder) { fatalError() }

    override func scrollWheel(with event: NSEvent) {
        if (documentView?.frame.height ?? 0) > contentView.bounds.height + 1 { super.scrollWheel(with: event) } else { nextResponder?.scrollWheel(with: event) }
    }
}
