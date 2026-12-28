// What the host shows when it isn't a file: the first screen, the proposal,
// a word about a file that can't be read as text.

import AppKit
import Islands
import RavenglassRust

/// From what to what, and one button.
final class StartCard: NSView, Styled {
    var onBegin: () -> Void = {}
    var onChange: () -> Void = {}

    private let name = Label("", .welcome, align: .center), branch = Label("", .button, { $0.dim }, align: .center)
    private let range = Pressable(radius: Island.Radius.host)
    private let captions = [Label("", .row, { $0.dim }), Label("", .row, { $0.dim })]
    private let titles = [Label("", .rowStrong), Label("", .rowStrong)], details = [Label("", .small, { $0.dim }), Label("", .small, { $0.dim })]
    private let rule = CALayer()
    private let sum = Label("", .row, align: .center)
    private let begin = FilledButton(tr("Start the Review"))
    private let hint = Label("", .small, { $0.dim }, align: .center)

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        range.layer?.addSublayer(rule)
        for v in [name, branch, range, sum, begin, hint] { addSubview(v) }
        for v in captions + titles + details { range.addSubview(v) }
        (captions[0].stringValue, captions[1].stringValue) = (tr("From"), tr("To"))
        range.toolTip = tr("Choose from what to what")
        range.setAccessibilityLabel(tr("Choose from what to what"))
        range.onPress = { [weak self] in self?.onChange() }
        begin.onPress = { [weak self] in self?.onBegin() }
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() {
        rule.backgroundColor = Look.now.line
        layer?.backgroundColor = Look.now.host
    }

    func show(_ s: Snapshot) {
        name.stringValue = s.request.map { "!\($0.number)" } ?? s.name
        branch.stringValue = s.request?.title ?? s.branch ?? tr("no branch")
        let ends = [RangeWords.from(s), RangeWords.to(s)]
        for i in 0..<2 { (titles[i].stringValue, details[i].stringValue) = (ends[i].title, ends[i].detail) }
        range.setAccessibilityValue("\(ends[0].title), \(ends[1].title)")
        if let t = s.trouble {
            sum.stringValue = RangeWords.trouble(t, s.path)
        } else if s.changed > 0 {
            sum.stringValue = [count("%lld files changed", Int(s.changed)), Words.size(Int(s.added), Int(s.removed))].filter { !$0.isEmpty }.joined(separator: "   ")
        } else {
            sum.stringValue = s.loading ? "" : tr("Nothing changed")
        }
        begin.isHidden = s.changed == 0
        hint.stringValue = s.changed == 0 && !s.loading ? tr("What changes later will show up here by itself") : ""
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let w = min(bounds.width - 40, 440), x = ((bounds.width - w) / 2).rounded(), row = Island.Row.tall
        let h: CGFloat = 32 + 22 + 24 + 2 * row + 20 + 18 + 22 + 36
        var y = max(48, ((bounds.height - h) * 0.42).rounded())
        name.frame = NSRect(x: x, y: y, width: w, height: 32)
        y += 34
        branch.frame = NSRect(x: x, y: y, width: w, height: 20)
        y += 20 + 24
        range.frame = NSRect(x: x, y: y, width: w, height: 2 * row)
        let left: CGFloat = 16, col = max(captions[0].wide, captions[1].wide) + 18
        for i in 0..<2 {
            let top = CGFloat(i) * row, two = !details[i].stringValue.isEmpty
            captions[i].frame = NSRect(x: left, y: top + (two ? Island.Row.firstTop : 16), width: col, height: Island.Row.firstHeight)
            titles[i].frame = NSRect(x: left + col, y: top + (two ? Island.Row.firstTop : 16), width: w - left * 2 - col, height: Island.Row.firstHeight)
            details[i].frame = NSRect(x: left + col, y: top + Island.Row.secondTop, width: w - left * 2 - col, height: Island.Row.secondHeight)
        }
        Motion.still { rule.frame = CGRect(x: left + col, y: row, width: w - left - col, height: Island.Stroke.hairline) }
        y += 2 * row + 20
        sum.frame = NSRect(x: x, y: y, width: w, height: 18)
        y += 18 + 22
        let fit = begin.fit
        begin.frame = NSRect(x: ((bounds.width - fit.width) / 2).rounded(), y: y, width: fit.width, height: fit.height)
        hint.frame = NSRect(x: x, y: y - 16, width: w, height: 16)
        range.layer?.borderWidth = Island.Stroke.line
        range.layer?.borderColor = Look.now.line
    }
}

/// No folder yet, or one that can't be opened.
final class Welcome: NSView, Styled {
    var onOpen: () -> Void = {}
    var onRecent: (String) -> Void = { _ in }
    var onRequest: () -> Void = {}

    private let name = Label("Ravenglass", .welcome, align: .center)
    private let line = Label("", .button, { $0.dim }, align: .center)
    private let open = FilledButton(tr("Open a Repository…")), request = WordButton(tr("Open a Merge Request…"))
    private var rows: [RecentRow] = []

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        for v in [name, line, open, request] { addSubview(v) }
        open.onPress = { [weak self] in self?.onOpen() }
        request.onPress = { [weak self] in self?.onRequest() }
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() { layer?.backgroundColor = Look.now.host }

    func show(trouble: String?) {
        line.stringValue = trouble ?? tr("Read what your agents wrote")
        rows.forEach { $0.removeFromSuperview() }
        rows = Settings.recent.filter { FileManager.default.fileExists(atPath: $0) }.prefix(8).map { path in
            let r = RecentRow(path)
            r.onPress = { [weak self] in self?.onRecent(path) }
            addSubview(r)
            return r
        }
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let w = min(bounds.width - 40, 380), x = ((bounds.width - w) / 2).rounded(), row = Island.Row.height
        let list = rows.isEmpty ? 0 : 28 + CGFloat(rows.count) * row, h = 34 + 20 + 24 + 34 + 8 + Island.Button.height + list
        var y = max(40, ((bounds.height - h) * 0.42).rounded())
        name.frame = NSRect(x: x, y: y, width: w, height: 32)
        y += 36
        line.frame = NSRect(x: 20, y: y, width: bounds.width - 40, height: 20)
        y += 20 + 24
        let fit = open.fit
        open.frame = NSRect(x: ((bounds.width - fit.width) / 2).rounded(), y: y, width: fit.width, height: fit.height)
        y += fit.height + 8
        let words = request.fit
        request.frame = NSRect(x: ((bounds.width - words.width) / 2).rounded(), y: y, width: words.width, height: words.height)
        y += words.height + 24
        for r in rows {
            r.frame = NSRect(x: x, y: y, width: w, height: row)
            r.isHidden = y + row > bounds.height - 12
            y += row
        }
    }

    private final class RecentRow: Pressable {
        private let name: Label, place: Label

        init(_ path: String) {
            name = Label((path as NSString).lastPathComponent, .rowStrong)
            place = Label(Words.home((path as NSString).deletingLastPathComponent), .small, { $0.dim })
            place.lineBreakMode = .byTruncatingMiddle
            super.init(radius: Island.Radius.row)
            addSubview(name)
            addSubview(place)
            setAccessibilityLabel(path)
        }

        required init?(coder: NSCoder) { fatalError() }

        override func layout() {
            super.layout()
            let n = min(name.wide, bounds.width * 0.6)
            name.frame = NSRect(x: 12, y: 5, width: n, height: 18)
            place.frame = NSRect(x: 12 + n + 10, y: 6, width: bounds.width - n - 34, height: 16)
        }
    }
}

/// Instead of a text: what the file is.
final class FileNote: NSView, Styled {
    private let title = Label("", .rowStrong, align: .center), detail = Label("", .row, { $0.dim }, align: .center)

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        addSubview(title)
        addSubview(detail)
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() { layer?.backgroundColor = Look.now.host }

    func show(_ s: (String, String)) { (title.stringValue, detail.stringValue) = s }
    var text: String { "\(title.stringValue) \(detail.stringValue)" }

    /// `nil`: it is a text.
    static func words(_ d: Doc, isChanged: Bool) -> (String, String)? {
        switch d.kind {
        case .text: return d.new.count == 0 && d.old.count == 0 ? (tr("An empty file"), "") : nil
        case let .binary(old, new):
            let sizes = [old, new].compactMap { $0.map(Words.bytes) }
            return (tr("Not a text"), isChanged && sizes.count == 2 ? sizes.joined(separator: " → ") : sizes.last ?? "")
        case let .large(size): return (tr("Too large to read"), Words.bytes(size))
        case let .submodule(old, new): return (tr("Another repository"), [old, new].compactMap { $0.map { String($0.prefix(7)) } }.joined(separator: " → "))
        case let .missing(message): return (tr("The file can’t be read"), message)
        }
    }

    override func layout() {
        super.layout()
        let y = (bounds.height * 0.42).rounded()
        title.frame = NSRect(x: 20, y: y - 20, width: bounds.width - 40, height: 18)
        detail.frame = NSRect(x: 20, y: y + 2, width: bounds.width - 40, height: 18)
    }
}

/// Find in the open file.
final class FindStrip: NSView, Styled {
    let field = Field(.row, shade: true)
    var onStep: (Int) -> Void = { _ in }
    var onClose: () -> Void = {}
    private let number = Label("", .number, { $0.dim }, align: .right)
    private let back = IconButton("chevron.up"), next = IconButton("chevron.down"), close = IconButton("xmark")
    private let rule = CALayer()

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.addSublayer(rule)
        for v in [field, number, back, next, close] { addSubview(v) }
        field.hint = tr("Find in this file")
        back.name(tr("Show the previous match"), "⇧↩")
        next.name(tr("Show the next match"), "↩")
        close.name(tr("Close"), "esc")
        back.onPress = { [weak self] in self?.onStep(-1) }
        next.onPress = { [weak self] in self?.onStep(1) }
        close.onPress = { [weak self] in self?.onClose() }
        field.onCommand = { [weak self] s in
            guard let self else { return false }
            switch s {
            case #selector(insertNewline(_:)): onStep(NSEvent.modifierFlags.contains(.shift) ? -1 : 1)
            case #selector(moveDown(_:)): onStep(1)
            case #selector(moveUp(_:)): onStep(-1)
            case #selector(cancelOperation(_:)): onClose()
            default: return false
            }
            return true
        }
        isHidden = true
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() {
        rule.backgroundColor = Look.now.line
        layer?.backgroundColor = Look.now.host
    }

    func say(_ i: Int?, of n: Int) {
        number.stringValue = field.text.stringValue.isEmpty ? "" : n == 0 ? tr("Nothing found") : tr("%lld of %lld", (i ?? 0) + 1, n)
        for b in [back, next] { b.isEnabled = n > 0 }
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let y = (bounds.height - Island.Button.height) / 2
        var right = bounds.width - Island.Button.edge
        for b in [close, next, back] {
            right -= Island.Button.width
            b.frame.origin = NSPoint(x: right, y: y)
            right -= 2
        }
        let n = number.wide
        number.frame = NSRect(x: right - n - 6, y: y + 5, width: n, height: 16)
        field.frame = NSRect(x: Island.Find.inset, y: y, width: min(Island.Find.fieldMax, right - n - 20 - Island.Find.inset), height: Island.Button.height)
        Motion.still { rule.frame = CGRect(x: 0, y: bounds.height - Island.Stroke.line, width: bounds.width, height: Island.Stroke.line) }
    }
}
