// The small parts: labels, buttons, the strip that moves the window.

import AppKit
import Islands

/// A line of text that isn't edited.
final class Label: NSTextField, Styled {
    var role: Island.Text { didSet { font = role.font } }
    var colour: (Look) -> CGColor { didSet { restyle() } }

    /// `rows`: how many it may take; what doesn't fit is cut.
    init(_ s: String = "", _ role: Island.Text = .row, _ colour: @escaping (Look) -> CGColor = { $0.text }, align: NSTextAlignment = .left, rows: Int = 1) {
        (self.role, self.colour) = (role, colour)
        super.init(frame: .zero)
        (isEditable, isSelectable, isBordered, drawsBackground) = (false, false, false, false)
        (stringValue, font, alignment) = (s, role.font, align)
        lineBreakMode = rows > 1 ? .byWordWrapping : .byTruncatingTail
        cell?.usesSingleLineMode = rows == 1
        cell?.truncatesLastVisibleLine = true
        maximumNumberOfLines = rows
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() { textColor = colour(.now).ns }
    override var mouseDownCanMoveWindow: Bool { true }
    /// Words are a part of what they stand on: of a button, or of a strip
    /// that moves the window.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// The height its text needs in this width.
    func high(_ width: CGFloat) -> CGFloat { (cell?.cellSize(forBounds: NSRect(x: 0, y: 0, width: width, height: 1000)).height ?? 0).rounded(.up) }

    /// The width its text needs.
    var wide: CGFloat { stringValue.isEmpty ? 0 : attributedStringValue.size().width.rounded(.up) + 5 }
}

/// Draws its shade under the pointer and calls when it is pressed.
class Pressable: NSView, Styled {
    var onPress: () -> Void = {}
    var isEnabled = true { didSet { alphaValue = isEnabled ? 1 : 0.35 } }
    var isOn = false { didSet { restyle() } }
    fileprivate(set) var isHot = false
    private var isDown = false

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    /// All that is in it is the button.
    override func hitTest(_ point: NSPoint) -> NSView? { super.hitTest(point) == nil ? nil : self }

    init(radius: CGFloat = Island.Radius.control) {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = radius
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() {
        CATransaction.begin()
        CATransaction.setAnimationDuration(Motion.fades ? Island.Motion.shade : 0)
        layer?.backgroundColor = shade
        CATransaction.commit()
    }

    var shade: CGColor? { isOn || (isDown && isHot) ? Look.now.row : isHot && isEnabled ? Look.now.rowHover : nil }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { isHot = true; restyle() }
    override func mouseExited(with event: NSEvent) { isHot = false; restyle() }
    override func mouseDown(with event: NSEvent) { isDown = isEnabled; restyle() }
    override func mouseDragged(with event: NSEvent) {
        isHot = bounds.contains(convert(event.locationInWindow, from: nil))
        restyle()
    }
    override func mouseUp(with event: NSEvent) {
        let hit = isDown && bounds.contains(convert(event.locationInWindow, from: nil))
        isDown = false
        restyle()
        if hit { onPress() }
    }
    override func accessibilityPerformPress() -> Bool {
        guard isEnabled else { return false }
        // Answer first: a panel waits for the user, and VoiceOver would wait
        // with it, unable to reach the panel.
        RunLoop.main.perform { MainActor.assumeIsolated { self.onPress() } }
        return true
    }
    override func isAccessibilityEnabled() -> Bool { isEnabled }

    override func viewDidHide() { isHot = false; isDown = false }
}

/// An icon alone, 28 by 26.
final class IconButton: Pressable {
    private let image = NSImageView()
    private let size: CGFloat
    var symbol: String { didSet { if symbol != oldValue { restyle() } } }
    /// It is on by itself, not because it opened something: in the accent.
    var isLit = false { didSet { if isLit != oldValue { restyle() } } }

    init(_ symbol: String, size: CGFloat = Island.Icon.bar) {
        (self.symbol, self.size) = (symbol, size)
        super.init()
        frame.size = NSSize(width: Island.Button.width, height: Island.Button.height)
        image.imageScaling = .scaleNone
        addSubview(image)
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    /// The system's menu under it, and it stays pressed as long.
    func open(_ m: NSMenu) {
        guard !Script.isOn else { return Script.menu = m }
        isOn = true
        m.popUp(positioning: nil, at: NSPoint(x: 0, y: bounds.maxY + Island.Window.gap / 2), in: self)
        isOn = false
    }

    /// Its name, a verb, and the key that does the same.
    func name(_ s: String, _ key: String = "") {
        setAccessibilityLabel(s)
        toolTip = key.isEmpty ? s : "\(s)  \(key)"
    }

    override func restyle() {
        super.restyle()
        image.image = Symbols.image(symbol, size: size)
        image.contentTintColor = (isLit ? Look.now.accent : Look.now.dim).ns
    }

    override func layout() {
        super.layout()
        image.frame = bounds
    }
}

/// The one filled button of a screen.
final class FilledButton: Pressable {
    private let label: Label

    var title: String {
        get { label.stringValue }
        set { label.stringValue = newValue; setAccessibilityLabel(newValue); needsLayout = true }
    }

    init(_ title: String) {
        label = Label(title, .button, { $0.host }, align: .center)
        super.init(radius: Island.Radius.floating)
        addSubview(label)
        setAccessibilityLabel(title)
    }

    required init?(coder: NSCoder) { fatalError() }

    override var shade: CGColor? { isHot ? Look.now.accent.copy(alpha: 0.88) : Look.now.accent }
    var fit: NSSize { NSSize(width: label.wide + 2 * Island.Button.pad, height: label.intrinsicContentSize.height + 2 * Island.Button.padY) }

    override func layout() {
        super.layout()
        let h = label.intrinsicContentSize.height
        label.frame = NSRect(x: 0, y: ((bounds.height - h) / 2).rounded(), width: bounds.width, height: h)
    }
}

/// Words alone, beside the filled one; with `accent` in a panel, where there is
/// none.
final class WordButton: Pressable {
    private let label: Label
    private let pad: CGFloat
    var title: String {
        get { label.stringValue }
        set { label.stringValue = newValue; setAccessibilityLabel(newValue) }
    }

    init(_ title: String, accent: Bool = false) {
        label = accent ? Label(title, .small, { $0.accent }, align: .center) : Label(title, .row, { $0.dim }, align: .center)
        pad = accent ? Island.Window.gap : Island.Button.pad
        super.init()
        addSubview(label)
        setAccessibilityLabel(title)
    }

    required init?(coder: NSCoder) { fatalError() }

    var fit: NSSize { NSSize(width: label.wide + 2 * pad, height: Island.Button.height) }

    override func layout() {
        super.layout()
        let h = label.intrinsicContentSize.height
        label.frame = NSRect(x: 0, y: ((bounds.height - h) / 2).rounded(), width: bounds.width, height: h)
    }
}

/// Moves the window; a double click does what the system is set to.
class DragStrip: NSView {
    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseDown(with event: NSEvent) {
        guard event.clickCount < 2 else {
            switch UserDefaults.standard.string(forKey: "AppleActionOnDoubleClick") {
            case "Minimize": window?.performMiniaturize(nil)
            case "None": break
            default: window?.performZoom(nil)
            }
            return
        }
        window?.performDrag(with: event)
    }
}

/// A line of 1 that catches the pointer over 9.
final class Splitter: NSView {
    var onMove: (CGFloat) -> Void = { _ in }
    var onEnd: () -> Void = {}
    override var mouseDownCanMoveWindow: Bool { false }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .resizeLeftRight) }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) {}
    override func mouseDragged(with event: NSEvent) { onMove(event.locationInWindow.x) }
    override func mouseUp(with event: NSEvent) { onEnd() }
}

/// What floats: its own colour, a line of 0.5, a shadow.
class Floating: NSView, Styled {
    private let look: Island.Shadow

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    init(radius: CGFloat, shadow: Island.Shadow) {
        look = shadow
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = radius
        layer?.borderWidth = Island.Stroke.hairline
        self.shadow = NSShadow()
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() {
        guard let layer else { return }
        (layer.backgroundColor, layer.borderColor) = (Look.now.floating, Look.now.line)
        (layer.shadowOpacity, layer.shadowRadius, layer.shadowOffset) = (Float(look.opacity), look.radius / 2, CGSize(width: 0, height: look.y))
        layer.shadowColor = .black
    }

    override func layout() {
        super.layout()
        layer?.shadowPath = CGPath(roundedRect: bounds, cornerWidth: layer?.cornerRadius ?? 0, cornerHeight: layer?.cornerRadius ?? 0, transform: nil)
    }

    /// Clicks on it don't reach what is behind.
    override func mouseDown(with event: NSEvent) {}
}

/// Says what can't be seen, and goes by itself.
final class Toast: Floating {
    private let label = Label("", .row, align: .center)
    private var timer: Timer?

    init() {
        super.init(radius: Island.Radius.floating, shadow: .menu)
        addSubview(label)
        isHidden = true
    }

    required init?(coder: NSCoder) { fatalError() }

    var fit: NSSize { NSSize(width: min(label.wide + 2 * Island.Toast.pad + 4, Island.Toast.max), height: label.intrinsicContentSize.height + 18) }

    var said: String { label.stringValue }

    func say(_ s: String) {
        label.stringValue = s
        superview?.needsLayout = true
        Motion.show(self, true)
        NSAccessibility.post(element: self, notification: .announcementRequested, userInfo: [.announcement: s])
        timer?.invalidate()
        timer = .scheduledTimer(withTimeInterval: 2.2, repeats: false) { [weak self] _ in MainActor.assumeIsolated { self?.hide() } }
    }

    func hide() {
        timer?.invalidate()
        Motion.show(self, false, Island.Motion.leave)
    }

    override func layout() {
        super.layout()
        label.frame = NSRect(x: Island.Toast.pad, y: 9, width: bounds.width - 2 * Island.Toast.pad, height: bounds.height - 18)
    }
}

/// A field on a shade, without a border.
final class Field: NSView, Styled, NSTextFieldDelegate {
    let text: NSTextField
    var onChange: (String) -> Void = { _ in }
    /// A key that isn't typing: the selector the system has for it.
    var onCommand: (Selector) -> Bool = { _ in false }
    private let hasShade: Bool
    var hint = "" { didSet { restyle() } }

    init(_ role: Island.Text, shade: Bool, isSecret: Bool = false) {
        (hasShade, text) = (shade, isSecret ? NSSecureTextField() : NSTextField())
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Island.Radius.control
        (text.isBordered, text.drawsBackground, text.focusRingType, text.font) = (false, false, .none, role.font)
        text.cell?.usesSingleLineMode = true
        text.cell?.isScrollable = true
        text.delegate = self
        addSubview(text)
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    func restyle() {
        layer?.backgroundColor = hasShade ? Look.now.fill : nil
        text.textColor = Look.now.text.ns
        text.placeholderAttributedString = NSAttributedString(string: hint, attributes: [.foregroundColor: Look.now.faint.ns, .font: text.font as Any])
        (text.currentEditor() as? NSTextView)?.insertionPointColor = Look.now.accent.ns
    }

    func focus() {
        window?.makeFirstResponder(text)
        (text.currentEditor() as? NSTextView)?.insertionPointColor = Look.now.accent.ns
    }

    override func layout() {
        super.layout()
        let h = text.intrinsicContentSize.height, x: CGFloat = hasShade ? 6 : 0
        text.frame = NSRect(x: x, y: ((bounds.height - h) / 2).rounded(), width: bounds.width - 2 * x, height: h)
    }

    func controlTextDidChange(_ obj: Notification) { onChange(text.stringValue) }
    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool { onCommand(selector) }
}
