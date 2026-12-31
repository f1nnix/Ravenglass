// The file, one column from top to bottom. Every row on the screen is a
// layer that keeps its identity: when old code opens, unchanged lines fold
// or the agent rewrites the file, a row that the reader looks at stays at
// the same place of the screen, and the others move to theirs.

import AppKit
import Islands
import RavenglassRust

final class CodeView: NSView, PageEvents, Styled {
    struct State: Equatable {
        var fold = false
        /// Changes with the old code shown, folded places that were opened.
        var old: Set<Int> = [], gaps: Set<Int> = []
        /// Folded blocks, by their first lines.
        var closed: Set<Int> = []
        /// Changes that are folded because another block has them: which one.
        var aside: [Int: Int] = [:]
        /// Long lines are broken; if not, the text goes sideways.
        var wraps = true
        var current: Int?
        /// It is of a merge request: its lines can be commented on.
        var takesComments = false
        /// Lines with a comment that isn't sent, and the one that is written.
        var drafts: [LineItem] = []
        var comment: CommentItem?
        /// What is written at GitLab, from the first line to the last.
        var threads: [ThreadItem] = []

        fileprivate var marked: Set<LineItem> { Set(drafts + [comment?.at].compactMap { $0 }) }
    }

    /// A character, wherever its line is now.
    struct Place: Equatable {
        var old: Bool, line: Int, unit: Int
    }

    struct Match: Equatable {
        var line: Int, start: Int, length: Int
    }

    /// A name, or a path that is written in the text.
    struct Link: Equatable {
        var at: LineItem, units: Range<Int>
    }

    let scroll = PinnedScroll()
    var send: (Input) -> Void = { _ in }
    var onKey: (NSEvent) -> Bool = { _ in false }
    /// For the line that was clicked, if it can be commented on, and the name
    /// there, if there is one: it is followed to its definition, or to where
    /// it is used.
    var makeMenu: (LineItem?, ((_ uses: Bool) -> Void)?) -> NSMenu? = { _, _ in nil }
    var onComment: (LineItem) -> Void = { _ in }
    var onReply: (String) -> Void = { _ in }
    var onEdit: (String, UInt64) -> Void = { _, _ in }
    /// Where a comment is written, under its line.
    let box = CommentBox()
    /// Threads that were on the screen, and how each is drawn.
    private(set) var threads: [String: ThreadBox] = [:]
    private var fits: [String: ThreadBox.Fit] = [:]
    /// The page of the merge request's project.
    var project: URL?
    /// What a block of the guide is called; `nil`: what is in none.
    var titles: [String] = []
    /// The thread that was just clicked: its line is the one that stays.
    private var holdThread: String?

    private(set) var doc: Doc?
    private(set) var path = ""
    private(set) var column: Layout? { didSet { scroll.wide = wide } }
    private(set) var state = State() { didSet { marked = state.marked } }
    private var marked: Set<LineItem> = []
    private var painter = CodePainter(size: Settings.codeSize)
    private var shapes = Shapes()

    // From the back to the front.
    private let tints = CALayer(), marks = CALayer(), texts = CALayer(), lane = CALayer()
    private var rows: [RowKey: RowLayer] = [:]
    private var free: [RowLayer] = []
    private var bands: [BandKey: Band] = [:]
    private var hover: RowKey?
    private var hoverChange: Int?
    /// The block whose arrow or whose count is under the pointer.
    private var hoverBlock: Int?
    /// The pointer is beside the text: every block has its arrow.
    private var hasArrows = false
    /// The line under the pointer: its number gives way to a plus. And
    /// whether the pointer is at the plus itself.
    private var hoverLine: LineItem?
    private var isAtPlus = false
    /// What a click would follow: the name under the pointer while ⌘ is held.
    private(set) var link: Link? { didSet { if link != oldValue { drawMarks() } } }
    private var isFollowing = false, wasHeld = false

    private(set) var selection: (from: Place, to: Place)?
    private var unit: SelectUnit = .character
    private var drag: Timer?
    var matches: [Match] = [] { didSet { matchesByLine = Dictionary(grouping: matches.indices, by: { matches[$0].line }); drawMarks() } }
    var match: Int? { didSet { drawMarks() } }
    private var matchesByLine: [Int: [Int]] = [:]

    /// Where the reader was before the last fold or before old code was
    /// looked for; forgotten once the screen was moved.
    private var place: (key: RowKey, y: CGFloat)?
    private var told: (time: CFTimeInterval, timer: Timer?) = (0, nil)
    private var laidWidth: CGFloat = 0
    /// How far to the side the rows are drawn.
    private var drawnAside: CGFloat = 0

    private var row: CGFloat { painter.row }

    // ----- the measures --------------------------------------------------------

    private let bar = CGRect(x: 10, y: 0, width: 3, height: 0)
    private var numbersRight: CGFloat {
        let n = max(doc?.new.count ?? 0, doc?.old.count ?? 0)
        return 22 + CGFloat(max(3, String(n).count)) * painter.cell * (Settings.codeSize - 2) / Settings.codeSize
    }
    private var textLeft: CGFloat { (numbersRight + 20).rounded() }
    /// Left of it is the bar of a change, right of it the numbers.
    private let barRight: CGFloat = 18
    /// The place of the plus in a row.
    private var plus: CGRect { CGRect(x: numbersRight - row + 5, y: 1, width: row - 2, height: row - 2) }
    private var cells: Int { max(20, Int((bounds.width - textLeft - 18) / painter.cell)) }
    /// Where the text of a line begins; left of `textLeft` nothing of it is
    /// seen.
    private var lineLeft: CGFloat { textLeft - scroll.aside }
    private var textEdge: CGFloat { textLeft - 2 }
    private var wide: CGFloat { column.map { $0.width == .max ? textLeft + CGFloat($0.doc.longest) * painter.cell + 18 : 0 } ?? 0 }
    /// Whether it makes a difference if long lines are broken.
    var hasLongLines: Bool { (doc?.longest ?? 0) > cells }
    /// That may be another now.
    var onFit: () -> Void = {}

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.masksToBounds = true
        addSubview(scroll)
        for l in [tints, marks, texts, lane] {
            l.anchorPoint = .zero
            scroll.content.addSublayer(l)
        }
        scroll.page.events = self
        scroll.hasHorizontalScroller = true
        scroll.onScroll = { [weak self] in self?.scrolled() }
        scroll.onHand = { [weak self] in self?.place = nil }
        scroll.onSettle = { [weak self] in self?.tell(now: true) }
        scroll.onPut = { [weak self] in self?.placeBoxes() }
        box.isHidden = true
        box.onGrow = { [weak self] in self?.fitBoxes() }
        scroll.page.addSubview(box)
        setAccessibilityElement(true)
        setAccessibilityRole(.textArea)
    }

    required init?(coder: NSCoder) { fatalError() }

    // ----- what is shown ---------------------------------------------------------

    /// Shows the open file as the core has it. `reveal` is given once, when
    /// the core wants another place on the screen.
    func show(_ next: Doc?, path: String, state new: State, reveal: RevealTarget?) {
        let was = state
        if let c = new.comment { box.show(c, thread: new.threads.first { $0.id == c.reply }) }
        defer { settleBox(was) }
        guard let next else {
            if doc != nil { swap(nil, path, new, .top) }
            return
        }
        guard let doc, let layout = column, path == self.path else {
            swap(next, path, new, reveal ?? .top)
            return
        }
        if next.id != doc.id {
            update(next, new, layout)
        } else if new.fold != state.fold || new.old != state.old || new.gaps != state.gaps || new.closed != state.closed || new.aside != state.aside || new.wraps != state.wraps {
            turn(new, layout)
        } else {
            state = new
            fitBoxes()
            if new.current != was.current { recolour() }
        }
        if let reveal {
            go(reveal, soft: true)
            if case let .change(c) = reveal { goAside(Int(c)) }
            if case let .line(at, start, length, to) = reveal { choose(at, Int(start), Int(length), to: Int(to), soft: true) }
        }
    }

    /// Another file.
    private func swap(_ next: Doc?, _ path: String, _ new: State, _ target: RevealTarget) {
        let ghost = CALayer(), before = scroll.offset
        ghost.anchorPoint = .zero
        Motion.still {
            for l in Array(tints.sublayers ?? []) + Array(rows.values) + Array(lane.sublayers ?? []) { ghost.addSublayer(l) }
        }
        (rows, bands) = ([:], [:])
        (doc, self.path, state, selection, place, hover, hoverChange, hoverBlock, hoverLine) = (next, path, new, nil, nil, nil, nil, nil, nil)
        (matches, match, link) = ([], nil, nil)
        shapes = Shapes()
        for t in threads.values { t.removeFromSuperview() }
        (threads, holdThread) = ([:], nil)
        // Those of another file are kept: the reader comes back.
        if fits.count > 1000 { fits = [:] }
        column = next.map(make)
        scroll.place(height: height, offset: 0, aside: 0)
        go(target, soft: false)
        if case let .line(at, start, length, to) = target { choose(at, Int(start), Int(length), to: Int(to), soft: false) }
        tile()
        if ghost.sublayers != nil, window != nil {
            Motion.still {
                ghost.position.y = scroll.offset - before
                scroll.content.addSublayer(ghost)
            }
            Motion.remove(ghost)
        }
        setAccessibilityLabel(path)
        NSAccessibility.post(element: self, notification: .valueChanged)
    }

    private func make(_ doc: Doc) -> Layout {
        laidWidth = bounds.width
        defer { onFit() }
        return Layout(doc: doc, width: state.wraps ? cells : .max, fold: state.fold, old: state.old, open: state.gaps, closed: state.closed, aside: state.aside, boxes: rooms, shapes: shapes)
    }

    private var height: CGFloat { CGFloat(column?.rows ?? 0) * row }

    /// The agent wrote the file: its lines are found again in the new text.
    private func update(_ next: Doc, _ new: State, _ old: Layout) {
        let map = next.core.linesFrom(earlier: old.doc.core).numbers
        let sameOld = old.doc.old.count == next.old.count && old.doc.core.text(old: true) == next.core.text(old: true)
        (doc, state) = (next, new)
        shapes = Shapes()
        let layout = make(next)
        let rekey = { (k: RowKey) -> RowKey? in
            switch k.kind {
            case .new: Int(k.line) < map.count && map[Int(k.line)] != .max ? RowKey(kind: .new, line: Int32(map[Int(k.line)]), part: k.part) : nil
            case .old: sameOld ? k : nil
            case .gap, .box: nil
            }
        }
        (selection, matches, match, link) = (nil, [], nil, nil)
        change(to: layout, pin(old, layout, rekey), rekey)
    }

    /// Old code, folds: another view of the same text.
    private func turn(_ new: State, _ old: Layout) {
        let was = state
        state = new
        let layout = make(old.doc)
        if was.wraps != new.wraps {
            let here = seen(old).first
            if !new.wraps {
                fold(to: layout, pin(old, layout))
                place = here
            } else if let place, let b = layout.top(of: place.key) {
                // Back to the very place where they were made whole.
                change(to: layout, offset: CGFloat(b) * row - place.y)
                self.place = nil
            } else {
                change(to: layout, pin(old, layout))
            }
            return
        }
        if was.aside != new.aside {
            // Unfolded where they are; or another block is read in this file.
            let opened = was.aside.keys.filter { new.aside[$0] == nil }.min(), first = opened.flatMap { c in old.aways.first { $0.value.changes.contains(c) } }
            if was.fold == new.fold, new.aside.count < was.aside.count, let first, let a = old.top(of: RowKey(kind: .gap, line: Int32(old.key(away: first.key)))),
               let b = first.value.lines.isEmpty ? layout.extent(of: first.key)?.lowerBound : layout.top(of: RowKey(kind: .new, line: Int32(first.value.lines.lowerBound))) {
                change(to: layout, (a, b))
            } else {
                fold(to: layout, pin(old, layout), whole: false)
            }
            return
        }
        let flipped = was.old.symmetricDifference(new.old), top = scroll.offset
        if was.fold == new.fold, was.gaps == new.gaps, flipped.count == 1, let c = flipped.first, let a = old.extent(of: c)?.lowerBound, let b = layout.extent(of: c)?.lowerBound {
            let y = CGFloat(a) * row - top, opens = new.old.contains(c)
            if y > -row / 2, y < scroll.view - row {
                // In place: what is over the change stays, the rest makes way.
                change(to: layout, (a, b))
                if opens, y > scroll.view - 4 * row { go(.change(change: UInt32(c)), soft: true) }
            } else if opens {
                // The change begins off the screen: show it, and come back after.
                let here = seen(old).first
                change(to: layout, pin(old, layout))
                go(.change(change: UInt32(c)), soft: true)
                place = here
            } else if let place, let to = layout.top(of: place.key) {
                change(to: layout, (a, b))
                scroll.glide(to: CGFloat(to) * row - place.y)
                self.place = nil
            } else {
                change(to: layout, pin(old, layout) ?? (a, b))
            }
            return
        }
        let turned = was.closed.symmetricDifference(new.closed)
        if was.fold == new.fold, was.gaps == new.gaps, !turned.isEmpty {
            let opens = new.closed.isSubset(of: was.closed)
            if opens, let place, old.block(with: Int(place.key.line)) != nil, let b = layout.top(of: place.key) {
                // Back to the very place it was folded at.
                change(to: layout, offset: CGFloat(b) * row - place.y)
                self.place = nil
                return
            }
            if turned.count == 1, let head = turned.first.map({ RowKey(kind: .new, line: Int32($0)) }), let a = old.top(of: head), let b = layout.top(of: head), (-row / 2..<scroll.view - row).contains(CGFloat(a) * row - top) {
                if opens { change(to: layout, (a, b)) } else { fold(to: layout, (a, b), whole: false) }
                return
            }
            let here = seen(old).first
            if opens { change(to: layout, pin(old, layout)) } else { fold(to: layout, pin(old, layout)) }
            if !opens { place = here }
            return
        }
        if was.fold == new.fold, let gap = new.gaps.subtracting(was.gaps).first, let lines = old.gaps[gap], let a = old.top(of: RowKey(kind: .gap, line: Int32(gap))), let b = layout.top(of: RowKey(kind: .new, line: Int32(lines.lowerBound))) {
            change(to: layout, (a, b))
            return
        }
        if was.fold, !new.fold, let place, let b = layout.top(of: place.key) {
            // Back to the very place it was folded at.
            change(to: layout, offset: CGFloat(b) * row - place.y)
            self.place = nil
            return
        }
        let here = seen(old).first
        if new.fold, !was.fold { fold(to: layout, pin(old, layout)) } else { change(to: layout, pin(old, layout)) }
        if new.fold { place = here }
    }

    /// Less is left of the text. The line that is read stays where it is only
    /// if there is enough above it: what is left never hangs under an empty
    /// top. With `whole`, a text that fits is seen from its first line.
    private func fold(to new: Layout, _ pin: (Int, Int)?, whole: Bool = true) {
        let fits = CGFloat(new.rows) * row <= scroll.view
        change(to: new, offset: whole && fits ? 0 : max(0, offset(for: new, pin)))
    }

    /// The rows on the screen, whole ones, and how far they are from its top.
    private func seen(_ layout: Layout) -> [(key: RowKey, y: CGFloat)] {
        let top = scroll.offset
        guard layout.rows > 0 else { return [] }
        let first = max(0, Int((top / row).rounded(.up))), last = min(layout.rows, Int((top + scroll.view) / row))
        guard first < last else { return [] }
        return (first..<last).compactMap { r in layout.key(atRow: r).flatMap { $0.kind == .box ? nil : ($0, CGFloat(r) * row - top) } }
    }

    /// A row that is held, by its number before and after: the change that is
    /// read, if it is on the screen, else the first row that is still there.
    private func pin(_ old: Layout, _ new: Layout, _ rekey: ((RowKey) -> RowKey?)? = nil) -> (Int, Int)? {
        let there = { (k: RowKey) -> Int? in (rekey == nil ? k : rekey?(k)).flatMap(new.top) }
        let seen = seen(old)
        guard let first = seen.first, let last = seen.last else { return nil }
        let rowOf = { (y: CGFloat) in Int(((y + self.scroll.offset) / self.row).rounded()) }
        if let c = state.current, c < old.doc.changes.count, let e = old.extent(of: c), e.lowerBound >= rowOf(first.y), e.lowerBound <= rowOf(last.y) {
            for r in e.lowerBound..<max(e.upperBound, e.lowerBound + 1) {
                if let k = old.key(atRow: r), k.kind == .new, let b = there(k) { return (r, b) }
            }
        }
        for (k, y) in seen {
            if let b = there(k) { return (rowOf(y), b) }
        }
        // All that is seen is folded now: the fold takes its place.
        let line = old.line(atRow: rowOf(first.y)), middle = rowOf(first.y) + max(0, seen.count / 2 - 1)
        if rekey == nil, let g = new.gap(with: line), let b = new.top(of: RowKey(kind: .gap, line: Int32(g))) { return (middle, b) }
        if rekey == nil, let head = new.block(with: line), let b = new.top(of: RowKey(kind: .new, line: Int32(head))) { return (middle, b) }
        return nil
    }

    private func change(to new: Layout, _ pin: (Int, Int)?, _ rekey: ((RowKey) -> RowKey?)? = nil, soft: Bool = true) {
        change(to: new, offset: offset(for: new, pin), rekey, soft: soft)
    }

    private func offset(for new: Layout, _ pin: (Int, Int)?) -> CGFloat {
        pin.map { scroll.offset + CGFloat($0.1 - $0.0) * row } ?? min(scroll.offset, max(0, CGFloat(new.rows) * row + scroll.tail - scroll.view))
    }

    /// Puts the new layout under the reader's eyes, everything moving from
    /// where it was to where it is.
    private func change(to new: Layout, offset after: CGFloat, _ rekey: ((RowKey) -> RowKey?)? = nil, soft: Bool = true) {
        let old = column, before = scroll.offset, row = row, view = scroll.view
        let going = scroll.isGliding ? scroll.settled - before : nil, boxWas = box.isHidden ? nil : box.frame.minY - scroll.above
        let threadsWere = threads.filter { !$0.value.isHidden }.mapValues { $0.frame.minY - scroll.above }
        var was: [RowKey: RowLayer] = [:], gone: [RowLayer] = []
        for (k, l) in rows {
            if let rekey {
                if let n = rekey(k) { was[n] = l } else { gone.append(l) }
            } else {
                was[k] = l
            }
        }
        var bandsWere: [BandKey: Band] = [:]
        for (k, b) in bands {
            let n = rekey == nil ? k : k.kind == .gap ? nil : rekey?(RowKey(kind: k.kind, line: Int32(k.first))).map { BandKey(kind: k.kind, first: Int($0.line)) }
            if let n, bandsWere[n] == nil { bandsWere[n] = b } else { drop(b, before - after) }
        }
        column = new
        scroll.place(height: CGFloat(new.rows) * row, offset: after)
        let from = { (y: CGFloat, to: CGFloat) in min(max((y - before) - (to - after), -view), view) }
        if soft, let boxWas, let l = box.layer { Motion.move(l, from: from(boxWas, box.frame.minY - scroll.above)) }
        for (id, t) in threads where soft && !t.isHidden {
            guard let l = t.layer else { continue }
            if let y = threadsWere[id] { Motion.move(l, from: from(y, t.frame.minY - scroll.above)) } else { Motion.fadeIn(l) }
        }
        rows = [:]
        Motion.still {
            for (key, r) in visible(new) {
                let y = CGFloat(r) * row
                if let l = was.removeValue(forKey: key) {
                    let delta = from(l.position.y, y)
                    let isTurned = old?.width != new.width || drawnAside != scroll.aside || key.kind == .new && (old?.shut[Int(key.line)] == nil) != (new.shut[Int(key.line)] == nil)
                    put(l, key, y, redraw: rekey != nil || isTurned || l.width != bounds.width)
                    rows[key] = l
                    if soft { Motion.move(l, from: delta) }
                } else {
                    let l = layer()
                    put(l, key, y, redraw: true)
                    rows[key] = l
                    guard soft else { continue }
                    if rekey == nil, let r = old?.row(of: key) { Motion.move(l, from: from(CGFloat(r) * row, y)) } else { Motion.fadeIn(l) }
                }
            }
            for (key, l) in was {
                if soft, let r = new.row(of: key) {
                    let y = CGFloat(r) * row, delta = from(l.position.y, y)
                    // Only as far as it is seen.
                    l.position.y = l.position.y - before + after - delta
                    Motion.move(l, from: delta) { [weak self] in self?.retire(l) }
                } else {
                    gone.append(l)
                }
            }
            for l in gone {
                l.position.y += after - before
                if soft { Motion.remove(l) { [weak self] in self?.retire(l) } } else { retire(l) }
            }
            bands = [:]
            drawnAside = scroll.aside
            drawBands(bandsWere, soft: soft, shift: after - before)
        }
        drawMarks()
        if let going { scroll.glide(to: scroll.offset + going) }
    }

    // ----- where to -----------------------------------------------------------------

    func go(_ target: RevealTarget, soft: Bool) {
        guard let layout = column else { return }
        var to: CGFloat
        switch target {
        case .top: to = 0
        case let .place(line, shift):
            let known = layout.top(of: RowKey(kind: .new, line: Int32(line))) ?? layout.gap(with: Int(line)).flatMap { layout.top(of: RowKey(kind: .gap, line: Int32($0))) }
                ?? layout.block(with: Int(line)).flatMap { layout.top(of: RowKey(kind: .new, line: Int32($0))) }
            to = CGFloat(known ?? 0) * row + CGFloat(shift)
        case let .change(change):
            guard let e = layout.extent(of: Int(change)) else { return }
            let a = CGFloat(e.lowerBound) * row, b = CGFloat(max(e.upperBound, e.lowerBound + 1)) * row, now = scroll.settled
            let margin = min(2 * row, scroll.view / 8)
            if soft, a >= now + margin, b <= now + scroll.view - margin { return }
            to = b - a > 0.7 * scroll.view ? a - 3 * row : a - (0.25 * scroll.view).rounded()
        case let .line(at, _, _, _):
            guard let top = layout.top(of: RowKey(kind: at.old ? .old : .new, line: Int32(at.line))) else { return }
            let y = CGFloat(top) * row, now = scroll.settled
            // What is seen already isn't moved.
            if soft, y >= now + 2 * row, y <= now + scroll.view - 4 * row { return }
            to = y - (scroll.view * 0.35).rounded()
        }
        place = nil
        // Another file: folded code that fits is seen from its first line.
        let fits = !soft && (state.fold || !state.closed.isEmpty) && height <= scroll.view
        to = fits ? 0 : min(max(to, 0), scroll.limit)
        if soft { scroll.glide(to: to) } else { scroll.place(height: height, offset: to) }
    }

    /// Whole lines: back to their beginning, or to the first word of the
    /// change if it is farther than can be seen from there.
    private func goAside(_ change: Int) {
        guard !state.wraps, let doc, change < doc.changes.count else { return }
        var word: ClosedRange<CGFloat>?
        for line in doc.changes[change].new where word == nil {
            doc.new.words.each(line) { start, length, _ in
                if word == nil { word = extent(line, start, start + length) }
            }
        }
        scroll.glide(aside: word.map { $0.upperBound > textWidth ? $0.lowerBound - textWidth / 4 : 0 } ?? 0)
    }

    /// The place somebody went to, selected so that the eye finds it; whole
    /// lines are moved to the side if it can't be seen there.
    private func choose(_ at: LineItem, _ start: Int, _ length: Int, to end: Int, soft: Bool) {
        let line = Int(at.line)
        if length == 0, end > line {
            // Whole lines, all of them.
            unit = .line
            selection = (Place(old: at.old, line: line, unit: 0), Place(old: at.old, line: end - 1, unit: 0))
            return drawMarks()
        }
        unit = .character
        selection = length > 0 ? (Place(old: at.old, line: line, unit: start), Place(old: at.old, line: line, unit: start + length)) : nil
        if !state.wraps, let x = extent(line, start, start + length, old: at.old), x.lowerBound < scroll.settledAside || x.upperBound > scroll.settledAside + textWidth {
            let to = x.upperBound > textWidth ? x.lowerBound - textWidth / 4 : 0
            if soft { scroll.glide(aside: to) } else { scroll.place(height: height, offset: scroll.offset, aside: to) }
        }
        drawMarks()
    }

    /// The width in which the text is seen.
    private var textWidth: CGFloat { bounds.width - textLeft - 18 }

    /// From where to where these units are in a whole line.
    private func extent(_ line: Int, _ a: Int, _ b: Int, old: Bool = false) -> ClosedRange<CGFloat>? {
        guard let side = old ? doc?.old : doc?.new, line < side.count else { return nil }
        let shape = shapes.of(side, old, line, .max), n = shape.units.count
        let from = CGFloat(shape.cell(min(a, n))) * painter.cell
        return from...max(from, CGFloat(shape.cell(min(b, n))) * painter.cell)
    }

    /// On through the change that is read, if it doesn't fit; `false`: it is
    /// seen to its end.
    func page(forward: Bool) -> Bool {
        guard let layout = column, let c = state.current, let e = layout.extent(of: c) else { return false }
        let a = CGFloat(e.lowerBound) * row, b = CGFloat(e.upperBound) * row, now = scroll.settled, view = scroll.view
        guard a < now + view, b > now else { return false }
        if forward, b > now + view - row {
            scroll.glide(to: min(now + view - 3 * row, b - view + 3 * row))
        } else if !forward, a < now {
            scroll.glide(to: max(now - view + 3 * row, a - 3 * row))
        } else {
            return false
        }
        place = nil
        return true
    }

    /// To the side; `false`: there is nothing there.
    func move(aside n: CGFloat) -> Bool {
        guard scroll.wide > bounds.width else { return false }
        scroll.glide(aside: scroll.settledAside + n * painter.cell)
        return true
    }
    func move(toSide end: Bool) -> Bool { move(aside: end ? scroll.wide : -scroll.wide) }

    func move(rows n: CGFloat) { hand(scroll.settled + n * row) }
    func move(pages n: CGFloat) { hand(scroll.settled + n * (scroll.view - 2 * row)) }
    func move(toEnd: Bool) { hand(toEnd ? scroll.limit : 0) }

    private func hand(_ to: CGFloat) {
        place = nil
        scroll.glide(to: min(max(to, 0), scroll.limit))
    }

    /// What of the file is on the screen, or will be in a moment.
    var sight: Sight {
        guard let layout = column, layout.rows > 0 else { return Sight(top: 0, bottom: 0, shift: 0) }
        let y = scroll.settled
        let r = min(max(0, Int(y / row)), layout.rows - 1), last = min(max(0, Int((y + scroll.view) / row) - 1), layout.rows - 1)
        let i = layout.items[layout.index(atRow: r)]
        let shift = layout.doc.isGone ? y : i.kind == .new ? y - CGFloat(i.top) * row : 0
        return Sight(top: UInt32(layout.line(atRow: r)), bottom: UInt32(layout.line(atRow: max(r, last))), shift: Float(shift))
    }

    private func scrolled() {
        tile()
        if !scroll.isGliding { tell(now: false) }
        if hover != nil || hoverChange != nil || hoverBlock != nil || hoverLine != nil || link != nil { moved(at: pointer) }
    }

    /// Says where the reader is, not more often than the eye would notice.
    func tell(now: Bool) {
        guard let doc else { return }
        told.timer?.invalidate()
        told.timer = nil
        let t = CACurrentMediaTime()
        if now || t - told.time > 0.08 {
            told.time = t
            send(.scrolled(document: doc.id, sight: sight))
        } else {
            told.timer = Timer.scheduledTimer(withTimeInterval: 0.08, repeats: false) { [weak self] _ in MainActor.assumeIsolated { self?.tell(now: true) } }
        }
    }

    /// Before a step: the core has to know what the reader sees.
    func flush() {
        if told.timer != nil { tell(now: true) }
    }

    // ----- rows ---------------------------------------------------------------------

    private func visible(_ layout: Layout) -> [(RowKey, Int)] {
        guard layout.rows > 0, scroll.view > 0 else { return [] }
        let first = max(0, Int(scroll.offset / row) - 1), last = min(layout.rows, Int((scroll.offset + scroll.view) / row) + 2)
        guard first < last else { return [] }
        var out: [(RowKey, Int)] = []
        var i = layout.index(atRow: first)
        while i < layout.items.count, Int(layout.items[i].top) < last {
            let item = layout.items[i]
            if item.kind == .gap {
                out.append((RowKey(kind: .gap, line: item.line), Int(item.top)))
            } else if item.kind.isLine {
                for p in max(0, Int32(first) - item.top)..<min(item.rows, Int32(last) - item.top) {
                    out.append((RowKey(kind: item.kind, line: item.line, part: p), Int(item.top + p)))
                }
            }
            i += 1
        }
        return out
    }

    /// Makes the rows that came on the screen, takes back those that left it.
    private func tile() {
        guard let layout = column else { drawMarks(); return }
        Motion.still {
            var next: [RowKey: RowLayer] = [:], missing: [(RowKey, Int)] = []
            for (key, r) in visible(layout) {
                if let l = rows.removeValue(forKey: key) { next[key] = l } else { missing.append((key, r)) }
            }
            for l in rows.values { retire(l) }
            if drawnAside != scroll.aside {
                drawnAside = scroll.aside
                for (key, l) in next where key.kind != .gap { l.setNeedsDisplay() }
            }
            for (key, r) in missing {
                let l = layer()
                put(l, key, CGFloat(r) * row, redraw: true)
                next[key] = l
            }
            rows = next
            let were = bands
            bands = [:]
            drawBands(were, soft: false, shift: 0)
        }
        drawMarks()
    }

    private func layer() -> RowLayer {
        let l = free.popLast() ?? RowLayer()
        l.removeAllAnimations()
        (l.owner, l.opacity, l.contentsScale) = (self, 1, window?.backingScaleFactor ?? 2)
        texts.addSublayer(l)
        return l
    }

    private func put(_ l: RowLayer, _ key: RowKey, _ y: CGFloat, redraw: Bool) {
        let size = CGSize(width: bounds.width, height: key.kind == .gap ? 2 * row : row)
        if l.bounds.size != size { l.bounds.size = size }
        (l.key, l.width, l.position) = (key, size.width, CGPoint(x: 0, y: y))
        if redraw { l.setNeedsDisplay() }
    }

    private func retire(_ l: RowLayer) {
        guard l.superlayer != nil || !free.contains(where: { $0 === l }) else { return }
        l.removeAllAnimations()
        l.removeFromSuperlayer()
        if free.count < 80 { free.append(l) }
    }

    final class RowLayer: CALayer {
        weak var owner: CodeView?
        var key = RowKey(kind: .new, line: 0)
        var width: CGFloat = 0

        override init() {
            super.init()
            anchorPoint = .zero
            contentsFormat = .RGBA8Uint
        }
        override init(layer: Any) { super.init(layer: layer) }
        required init?(coder: NSCoder) { fatalError() }

        /// It moves only when it is told to. By itself it would fade from the
        /// line it had before to its new one, and that is drawn later than it
        /// is asked for, when nobody forbids it any more.
        override func action(forKey event: String) -> (any CAAction)? { nil }

        override func draw(in ctx: CGContext) {
            MainActor.assumeIsolated { owner?.paint(self, ctx) }
        }
    }

    private func paint(_ l: RowLayer, _ ctx: CGContext) {
        guard let layout = column, let doc else { return }
        let look = Look.now, line = Int(l.key.line)
        if l.key.kind == .gap {
            guard let lines = layout.gaps[line] else { return }
            paintGap(ctx, doc, lines, layout.away(gap: line), last: line == doc.changes.count || lines.upperBound == doc.new.count, isHot: hover == l.key, look)
            return
        }
        let isOld = l.key.kind == .old, side = isOld ? doc.old : doc.new
        guard line < side.count else { return }
        let shape = shapes.of(side, isOld, line, layout.width), part = Int(l.key.part)
        guard part < shape.breaks.count else { return }
        if part == 0, !paintPlus(ctx, LineItem(old: isOld, line: UInt32(line)), look) { painter.number(ctx, line + 1, right: numbersRight, colour: isOld ? look.removed.words : look.faint) }
        let isShut = !isOld && layout.shut[line] != nil
        if !isOld, part == 0, isShut || hasArrows, side.blocks.beginning(line) != nil {
            Symbols.draw(ctx, isShut ? "chevron.right" : "chevron.down", size: Island.Icon.small, weight: .semibold, colour: isShut || hoverBlock == line ? look.dim : look.faint, middle: CGPoint(x: numbersRight + 11, y: row / 2))
        }
        let left = lineLeft
        if left < textLeft { ctx.clip(to: CGRect(x: textEdge, y: 0, width: bounds.width, height: row)) }
        // The text ends where the count of what is folded begins.
        let count = isShut && part == shape.breaks.count - 1 ? countPlace(line) : nil
        ctx.saveGState()
        if let count { ctx.clip(to: CGRect(x: 0, y: 0, width: count.minX - 4, height: row)) }
        // The edges of the blocks it is in, one under another down the file.
        let lead = part > 0 ? .max : side.lead(shape)
        side.blocks.each(around: line) { b in
            guard b.indent < lead else { return }
            ctx.setFillColor(look.line)
            ctx.fill(CGRect(x: (left + CGFloat(b.indent) * painter.cell).rounded(), y: 0, width: Island.Stroke.line, height: row))
        }
        // Of a line that isn't broken, only what is seen.
        let range = layout.width < .max ? shape.units(ofRow: part) : shape.units(ofRow: part, from: scroll.aside / painter.cell, to: (scroll.aside + bounds.width - textLeft) / painter.cell)
        let colour = isOld ? look.removed.words : look.modified.words
        side.words.each(line) { start, length, _ in
            let a = max(start, range.lowerBound), b = min(start + length, range.upperBound)
            guard a < b else { return }
            let x = left + CGFloat(shape.x(a, inRow: part)) * painter.cell, w = CGFloat(shape.cell(b) - shape.cell(a)) * painter.cell
            ctx.setFillColor(colour)
            ctx.addPath(CGPath(roundedRect: CGRect(x: x - 1, y: 1, width: w + 2, height: row - 2), cornerWidth: 3, cornerHeight: 3, transform: nil))
            ctx.fillPath()
        }
        painter.text(ctx, shape, part: part, range, side: side, line: line, x: left, look: look)
        ctx.restoreGState()
        if let count {
            let hides = changes(in: layout.shut[line]!) > 0
            ctx.setFillColor(hides ? look.modified.words : hoverBlock == line ? look.row : look.fill)
            ctx.addPath(CGPath(roundedRect: count, cornerWidth: Island.Radius.mark, cornerHeight: Island.Radius.mark, transform: nil))
            ctx.fillPath()
            CodePainter.words(ctx, countWords(line), font: Island.Text.small.font, colour: hoverBlock == line ? look.text : look.dim, x: count.minX + 6, height: row)
        }
    }

    /// In place of a line's number: a plus under the pointer, a bubble if
    /// something is written there.
    private func paintPlus(_ ctx: CGContext, _ at: LineItem, _ look: Look) -> Bool {
        let isHot = hoverLine == at, has = marked.contains(at)
        guard isHot || has else { return false }
        if isHot {
            ctx.setFillColor(isAtPlus ? look.picked : look.row)
            ctx.addPath(CGPath(roundedRect: plus, cornerWidth: Island.Radius.mark, cornerHeight: Island.Radius.mark, transform: nil))
            ctx.fillPath()
        }
        Symbols.draw(ctx, has ? "text.bubble" : "plus", size: Island.Icon.kind, weight: .semibold, colour: has || isAtPlus ? look.accent : look.dim, middle: CGPoint(x: plus.midX, y: row / 2))
        return true
    }

    /// `12 lines, 2 changes`: what is in a folded block.
    private func countWords(_ head: Int) -> String {
        guard let lines = column?.shut[head] else { return "" }
        let n = changes(in: lines)
        return ([count("%lld lines", lines.count), n > 0 ? count("%lld changes", n) : nil].compactMap { $0 } + notes(in: lines)).joined(separator: ", ")
    }

    private func changes(in lines: Range<Int>) -> Int {
        guard let doc else { return 0 }
        return doc.changes[doc.change(at: lines.lowerBound)...].prefix { $0.new.lowerBound < lines.upperBound }.count
    }

    /// After the text of a folded block's first line, in its last row.
    private func countPlace(_ head: Int) -> CGRect? {
        guard let layout = column, let doc, layout.shut[head] != nil else { return nil }
        let shape = shapes.of(doc.new, false, head, layout.width), end = lineLeft + CGFloat(shape.x(shape.units.count, inRow: shape.breaks.count - 1)) * painter.cell
        let width = CodePainter.width(countWords(head), font: Island.Text.small.font) + 12
        return CGRect(x: min(end + 8, bounds.width - width - 12), y: 2, width: width, height: row - 4)
    }

    private func paintGap(_ ctx: CGContext, _ doc: Doc, _ lines: Range<Int>, _ away: Layout.Away?, last: Bool, isHot: Bool, _ look: Look) {
        let h = row + 8, y = (2 * row - h) / 2
        ctx.setFillColor(isHot ? look.rowHover : look.fill)
        ctx.addPath(CGPath(roundedRect: CGRect(x: textLeft - 10, y: y, width: bounds.width - textLeft - 8, height: h), cornerWidth: Island.Radius.row, cornerHeight: Island.Radius.row, transform: nil))
        ctx.fillPath()
        ctx.saveGState()
        ctx.translateBy(x: 0, y: y)
        let said = ([away.map(awayWords) ?? count("%lld unchanged lines", lines.count)] + notes(in: lines)).joined(separator: ", ")
        if away != nil {
            // Something changed there, as at the lines that are seen.
            ctx.setFillColor(look.modified.bar.copy(alpha: 0.4)!)
            ctx.addPath(CGPath(roundedRect: CGRect(x: bar.minX, y: 1.5, width: bar.width, height: h - 3), cornerWidth: 1.5, cornerHeight: 1.5, transform: nil))
            ctx.fillPath()
        }
        let w = CodePainter.words(ctx, said, font: Island.Text.small.font, colour: look.dim, x: textLeft, height: h)
        // Where the lines after it are.
        if !last, let scope = doc.core.scope(line: UInt32(lines.upperBound)), Int(scope) < lines.upperBound {
            let s = doc.new.string(Int(scope)).trimmingCharacters(in: .whitespaces), x = textLeft + w + 14
            CodePainter.words(ctx, s, font: painter.small as NSFont, colour: look.faint, x: x, height: h, room: bounds.width - x - 28)
        }
        ctx.restoreGState()
    }

    // ----- the side: what changed ------------------------------------------------------

    /// `28 changed lines in “The palette”`
    private func awayWords(_ a: Layout.Away) -> String {
        guard let doc else { return "" }
        let n = a.changes.reduce(0) { $0 + doc.changes[$1].old.count + doc.changes[$1].new.count }, blocks = Set(a.changes.compactMap { state.aside[$0] })
        guard blocks.count == 1, let b = blocks.first else { return count("%lld changed lines in other blocks", n) }
        return b < titles.count ? count("%lld changed lines in “%@”", n, titles[b]) : count("%lld changed lines that aren’t in the guide", n)
    }

    /// Lines of a change that stand together; a cut has the kind of a gap.
    struct BandKey: Hashable {
        var kind: RowKey.Kind, first: Int
    }

    struct Band {
        let tint, bar: CALayer
        var change: Int
    }

    private func drawBands(_ were: [BandKey: Band], soft: Bool, shift: CGFloat) {
        guard let layout = column else { return }
        var were = were
        let top = Int(scroll.offset / row) - 2, bottom = Int((scroll.offset + scroll.view) / row) + 2
        let draw = { [self] (key: BandKey, change: Int, first: Int, count: Int) in
            guard first < bottom, first + max(count, 1) > top else { return }
            let y = CGFloat(first) * row, h = CGFloat(count) * row
            let tint = CGRect(x: 0, y: y, width: bounds.width, height: h)
            let side = key.kind == .gap ? CGRect(x: bar.minX, y: y - 1.5, width: 12, height: 3) : CGRect(x: bar.minX, y: y + 1.5, width: hoverChange == change ? 5 : bar.width, height: h - 3)
            if var b = were.removeValue(forKey: key) {
                for (l, to) in [(b.tint, tint), (b.bar, side)] where soft {
                    Motion.move(l, from: l.position.y - to.minY + shift)
                    Motion.move(l, "bounds.size.height", from: l.bounds.height - to.height)
                }
                (b.tint.position, b.tint.bounds.size) = (tint.origin, tint.size)
                (b.bar.position, b.bar.bounds.size) = (side.origin, side.size)
                b.change = change
                bands[key] = b
            } else {
                let b = Band(tint: CALayer(), bar: CALayer(), change: change)
                for l in [b.tint, b.bar] { l.anchorPoint = .zero }
                (b.tint.position, b.tint.bounds.size) = (tint.origin, tint.size)
                (b.bar.position, b.bar.bounds.size, b.bar.cornerRadius) = (side.origin, side.size, 1.5)
                tints.addSublayer(b.tint)
                lane.addSublayer(b.bar)
                if soft { Motion.fadeIn(b.tint); Motion.fadeIn(b.bar) }
                bands[key] = b
            }
            paint(bands[key]!, key)
        }
        for b in layout.runs { draw(BandKey(kind: b.kind, first: b.first), b.change, b.top, b.rows) }
        for c in layout.cuts { draw(BandKey(kind: .gap, first: layout.doc.changes[c.change].new.lowerBound), c.change, c.top, 0) }
        for b in were.values { soft ? drop(b, -shift) : [b.tint, b.bar].forEach { $0.removeFromSuperlayer() } }
    }

    /// Lets it fade where it is seen.
    private func drop(_ b: Band, _ shift: CGFloat) {
        for l in [b.tint, b.bar] {
            Motion.still { l.position.y -= shift }
            Motion.remove(l)
        }
    }

    private func paint(_ b: Band, _ key: BandKey) {
        guard let doc else { return }
        let look = Look.now, c = doc.changes[b.change]
        let shades = key.kind != .new ? look.removed : c.old.isEmpty ? look.added : look.modified
        // A new file is all new: a tint would say nothing.
        b.tint.backgroundColor = doc.isNew || doc.isGone || key.kind == .gap ? nil : shades.lines
        b.bar.backgroundColor = shades.bar
        b.bar.opacity = b.change == state.current || b.change == hoverChange ? 1 : 0.4
    }

    private func recolour() {
        for (k, b) in bands { paint(b, k) }
    }

    func restyle() {
        painter = CodePainter(size: Settings.codeSize)
        guard doc != nil else { return }
        Motion.still { recolour() }
        fits = [:]
        placeBoxes()
        if abs(CGFloat(column?.rows ?? 0) * row - scroll.height) > 0.5 || (state.wraps ? cells : .max) != column?.width || wide != scroll.wide { relayout() }
        for l in rows.values { l.setNeedsDisplay() }
        drawMarks()
    }

    // ----- size ----------------------------------------------------------------------------

    /// The view's top is about to come down by this much, or go up: the
    /// text is to stay where it is in the window.
    var topMoves: CGFloat = 0

    override func layout() {
        super.layout()
        let y = scroll.frame.height == 0 ? 0 : scroll.offset + topMoves
        topMoves = 0
        scroll.frame = bounds
        scroll.tail = max(Island.Page.bottom, (bounds.height * 0.4).rounded())
        guard doc != nil else { return }
        if bounds.width != laidWidth { relayout() } else { scroll.place(height: height, offset: y) ; tile() }
    }

    /// The same content in another width or another size of the font.
    private func relayout() {
        guard let doc, let old = column, bounds.width > 0 else { return }
        let known = scroll.height / CGFloat(max(old.rows, 1)), first = max(0, Int((scroll.offset / known).rounded(.down)))
        let key = old.key(atRow: first), y = scroll.offset - CGFloat(first) * known
        let new = make(doc)
        let to = key.flatMap(new.top).map { CGFloat($0) * row + y } ?? scroll.offset
        // Or the system fades from all the rows as they were to the new ones.
        Motion.still {
            (rows.values).forEach(retire)
            rows = [:]
            column = new
            scroll.place(height: height, offset: to)
            tile()
        }
        if box.hasFocus { seeBox() }
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        for l in rows.values {
            l.contentsScale = window?.backingScaleFactor ?? 2
            l.setNeedsDisplay()
        }
    }

    // ----- boxes under the lines: threads, and a comment that is written ---------------------------

    private var boxWidth: CGFloat { min(bounds.width - textLeft - 8, Island.Page.column) }

    /// What the boxes need in the column: whole rows, with some air round
    /// them. An answer stands under its thread.
    private var rooms: [Layout.Box] {
        guard bounds.width > 0, state.comment != nil || !state.threads.isEmpty else { return [] }
        let rows = { (h: CGFloat) in Int(((h + 2 * Self.air) / self.row).rounded(.up)) }
        var out = state.threads.map { Layout.Box(thread: $0.id, isOld: $0.at.old, line: Int($0.at.line), rows: rows(fit($0).height)) }
        if let c = state.comment {
            let own = Layout.Box(thread: nil, isOld: c.at.old, line: Int(c.at.line), rows: rows(box.fit(boxWidth)))
            out.insert(own, at: c.reply.flatMap { id in out.firstIndex { $0.thread == id }.map { $0 + 1 } } ?? out.count)
        }
        return out
    }
    private static let air: CGFloat = 4

    private func fit(_ t: ThreadItem) -> ThreadBox.Fit {
        let isAnswered = state.comment?.reply == t.id
        if let f = fits[t.id], f.item == t, f.isAnswered == isAnswered, f.takesComments == state.takesComments, f.width == boxWidth, CACurrentMediaTime() - f.time < 60 { return f }
        let f = ThreadBox.fit(t, isAnswered: isAnswered, width: boxWidth, project: project, takesComments: state.takesComments)
        fits[t.id] = f
        return f
    }

    /// Where a box is in the content; `nil`: its line is folded, or there is
    /// none.
    private func boxFrame(_ i: Int?) -> CGRect? {
        guard let layout = column, let item = i.flatMap({ layout.boxItems[$0] }).map({ layout.items[$0] }) else { return nil }
        return CGRect(x: textLeft - 10, y: CGFloat(item.top) * row + Self.air, width: boxWidth, height: CGFloat(item.rows) * row - 2 * Self.air)
    }
    private var boxFrame: CGRect? { state.comment == nil ? nil : boxFrame(column?.boxes.firstIndex { $0.thread == nil }) }

    /// Puts them where their lines are; a thread gets its view when it comes
    /// on the screen.
    private func placeBoxes() {
        if let f = boxFrame { box.frame = f.offsetBy(dx: scroll.aside, dy: scroll.above) }
        guard let layout = column, !layout.boxes.isEmpty || !threads.isEmpty else { return }
        var gone = threads
        for (i, b) in layout.boxes.enumerated() {
            guard let id = b.thread, let f = boxFrame(i), f.maxY > scroll.offset - row, f.minY < scroll.offset + scroll.view + row, let t = state.threads.first(where: { $0.id == id }) else { continue }
            let v = gone.removeValue(forKey: id) ?? makeThread(id), fit = fit(t)
            if v.fit?.time != fit.time { v.show(fit) }
            // Rows are whole, and a thread isn't: what is left goes round it.
            let spare = max(0, f.height - fit.height)
            v.frame = NSRect(x: f.minX + scroll.aside, y: f.minY + scroll.above + (spare / 2).rounded(.down), width: f.width, height: f.height - spare)
            v.isHidden = false
        }
        for v in gone.values where !v.isHidden { v.isHidden = true }
    }

    private func makeThread(_ id: String) -> ThreadBox {
        let v = ThreadBox()
        v.onToggle = { [weak self] in self?.hold(id) { $0.send(.toggleThread(thread: id)) } }
        v.onReply = { [weak self] in self?.hold(id) { $0.onReply(id) } }
        v.onResolve = { [weak self] resolved in self?.hold(id) { $0.send(.resolve(thread: id, resolved: resolved)) } }
        v.onEdit = { [weak self] note in self?.hold(id) { $0.onEdit(id, note) } }
        v.onPlace = { [weak self] in
            self?.flush()
            self?.send(.followLink(place: $0))
        }
        v.onDismiss = { [weak self] in self?.hold(id) { $0.send(.dismiss(remark: id)) } }
        v.onDiscuss = { [weak self] in self?.hold(id) { $0.send(.discuss(remark: id)) } }
        v.onKey = { [weak self] in self?.keyDown(with: $0) }
        threads[id] = v
        scroll.page.addSubview(v, positioned: .below, relativeTo: box)
        return v
    }

    private func hold(_ thread: String, _ run: (CodeView) -> Void) {
        holdThread = thread
        run(self)
    }

    /// Something came, went or has another height. The line it is about stays
    /// if the user is at it, else what is read.
    private func fitBoxes() {
        guard let old = column, let doc else { return }
        let next = rooms
        if next != old.boxes {
            let own = { (all: [Layout.Box]) in all.first { $0.thread == nil } }, mine = own(next) == own(old.boxes) ? nil : own(next) ?? own(old.boxes)
            let new = make(doc), about = mine ?? next.first { $0.thread == holdThread && holdThread != nil }, top = scroll.offset
            holdThread = nil
            if let key = about.map({ RowKey(kind: $0.isOld ? .old : .new, line: Int32($0.line)) }), let a = old.top(of: key), let to = new.top(of: key), (-row / 2..<scroll.view - row / 2).contains(CGFloat(a) * row - top) {
                change(to: new, (a, to))
            } else {
                change(to: new, pin(old, new))
            }
            // What is folded says how many threads are in it.
            for (k, l) in rows where k.kind == .gap || k.kind == .new && new.shut[Int(k.line)] != nil { l.setNeedsDisplay() }
        } else {
            placeBoxes()
        }
        if box.hasFocus { seeBox() }
    }

    /// Threads that aren't resolved and remarks of the guide, on lines that
    /// are folded.
    private func notes(in lines: Range<Int>) -> [String] {
        guard let doc, !state.threads.isEmpty else { return [] }
        let own = state.threads.filter { t in
            let line = Int(t.at.line)
            return !t.isResolved && lines.contains(t.at.old ? doc.changes.first { $0.old.contains(line) }?.new.lowerBound ?? -1 : line)
        }
        let remarks = own.count { $0.remark != nil }, threads = own.count - remarks
        return [threads > 0 ? count("%lld threads", threads) : nil, remarks > 0 ? count("%lld remarks", remarks) : nil].compactMap { $0 }
    }

    /// All of it comes on the screen, by the shortest way.
    private func seeBox() {
        guard let f = boxFrame else { return }
        let now = scroll.settled, top = f.minY - Self.air - row, bottom = f.maxY + 2 * Self.air
        if top < now { hand(top) } else if bottom > now + scroll.view { hand(min(top, bottom - scroll.view)) }
    }

    /// After a new state: it is seen or not, and has the keyboard if the user
    /// has just asked for it.
    private func settleBox(_ was: State) {
        let isThere = boxFrame != nil
        if !isThere, box.hasFocus { window?.makeFirstResponder(self) }
        if doc == nil { box.isHidden = true } else { Motion.show(box, isThere) }
        if isThere, state.comment?.id != was.comment?.id {
            box.focus()
            seeBox()
        }
        if was.threads != state.threads {
            let known = Set(state.threads.map(\.id))
            for (id, v) in threads where !known.contains(id) {
                v.removeFromSuperview()
                threads[id] = nil
            }
        }
        let marks = was.marked.symmetricDifference(marked)
        guard !marks.isEmpty else { return }
        for (k, l) in rows where k.kind.isLine && k.part == 0 && marks.contains(LineItem(old: k.kind == .old, line: UInt32(k.line))) { l.setNeedsDisplay() }
    }

    /// The line a comment is about when no line was pointed at: the end of
    /// what is chosen, or the one with the plus, or the end of the change that
    /// is read, or the first one seen.
    var commentPlace: LineItem? {
        guard state.takesComments, let layout = column, let doc else { return nil }
        let item = { (i: Int) in LineItem(old: layout.items[i].kind == .old, line: UInt32(layout.items[i].line)) }
        if let s = selected {
            var i = s.to.1 == 0 && s.to.0 > s.from.0 ? s.to.0 - 1 : s.to.0
            while i > s.from.0, !layout.items[i].kind.isLine { i -= 1 }
            return item(i)
        }
        if let hoverLine { return hoverLine }
        let seen = seen(layout).map(\.key).filter(\.kind.isLine)
        if let c = state.current, c < doc.changes.count {
            if let k = seen.last(where: { k in layout.index(of: k.kind, Int(k.line)).map { Int(layout.items[$0].change) == c } ?? false }) { return LineItem(old: k.kind == .old, line: UInt32(k.line)) }
            // Only the place is seen where lines were taken away.
            if let cut = layout.cuts.first(where: { $0.change == c }), (0...scroll.view).contains(CGFloat(cut.top) * row - scroll.offset) { return LineItem(old: true, line: UInt32(doc.changes[c].old.upperBound - 1)) }
        }
        return seen.first.map { LineItem(old: $0.kind == .old, line: UInt32($0.line)) }
    }

    /// The line at this place of the page.
    private func commented(at p: NSPoint) -> LineItem? {
        guard state.takesComments, let (layout, r) = item(at: p), r >= 0, r < layout.rows else { return nil }
        let i = layout.items[layout.index(atRow: r)]
        return i.kind.isLine ? LineItem(old: i.kind == .old, line: UInt32(i.line)) : nil
    }

    /// The same, if that is where its plus is.
    private func plus(at p: NSPoint) -> LineItem? {
        guard p.x >= barRight, p.x < numbersRight + 4, let (layout, r) = item(at: p), let at = commented(at: p), Int(layout.items[layout.index(atRow: r)].top) == r else { return nil }
        return at
    }

    // ----- selecting ---------------------------------------------------------------------------

    enum SelectUnit { case character, word, line }

    private var pointer: NSPoint? {
        guard let window else { return nil }
        let p = scroll.page.place(window.mouseLocationOutsideOfEventStream)
        return scroll.page.visibleRect.contains(NSPoint(x: p.x + scroll.aside, y: p.y)) ? p : nil
    }

    private func item(at p: NSPoint) -> (Layout, Int)? {
        guard let layout = column, layout.rows > 0 else { return nil }
        return (layout, Int(((p.y - scroll.above) / row).rounded(.down)))
    }

    private func place(at p: NSPoint) -> Place? {
        guard let (layout, r) = item(at: p), let doc else { return nil }
        if r < 0 { return layout.items.first.map { Place(old: $0.kind == .old, line: Int($0.line), unit: 0) } }
        var i = layout.index(atRow: min(r, layout.rows - 1))
        if layout.items[i].kind == .gap { i = min(i + 1, layout.items.count - 1) }
        // Under its line.
        while i > 0, layout.items[i].kind == .box { i -= 1 }
        let item = layout.items[i], isOld = item.kind == .old, side = isOld ? doc.old : doc.new
        guard item.kind.isLine else { return nil }
        let shape = shapes.of(side, isOld, Int(item.line), layout.width)
        if r >= layout.rows { return Place(old: isOld, line: Int(item.line), unit: shape.units.count) }
        let part = min(max(r - Int(item.top), 0), shape.breaks.count - 1)
        return Place(old: isOld, line: Int(item.line), unit: shape.unit(atX: Double((max(p.x, textEdge) - lineLeft) / painter.cell), inRow: part))
    }

    private func order(_ a: Place) -> (Int, Int) { (column?.index(of: a.old ? .old : .new, a.line) ?? -1, a.unit) }

    /// The selection from its beginning to its end, by items of the layout.
    private var selected: (from: (Int, Int), to: (Int, Int))? {
        guard let s = selection, let doc else { return nil }
        var a = order(s.from), b = order(s.to)
        guard a.0 >= 0, b.0 >= 0 else { return nil }
        if a > b { Swift.swap(&a, &b) }
        guard let layout = column else { return nil }
        let text = { (i: Int) -> [UInt16] in
            let item = layout.items[i]
            return Array((item.kind == .old ? doc.old : doc.new).string(Int(item.line)).utf16)
        }
        switch unit {
        case .character: break
        case .word:
            a.1 = Self.word(text(a.0), a.1).lowerBound
            b.1 = Self.word(text(b.0), b.1).upperBound
        case .line: (a.1, b.1) = (0, text(b.0).count + 1)
        }
        return a == b ? nil : (a, b)
    }

    static func word(_ units: [UInt16], _ at: Int) -> Range<Int> {
        let kind = { (u: UInt16) -> Int in
            if u == 32 || u == 9 { return 0 }
            return u == 95 || Unicode.Scalar(u).map { CharacterSet.alphanumerics.contains($0) } ?? true ? 1 : 2
        }
        guard !units.isEmpty else { return 0..<0 }
        let i = min(at, units.count - 1), k = kind(units[i])
        var a = i, b = i + 1
        while a > 0, kind(units[a - 1]) == k, k != 2 { a -= 1 }
        while b < units.count, kind(units[b]) == k, k != 2 { b += 1 }
        return a..<b
    }

    func down(_ e: NSEvent, at p: NSPoint) {
        window?.makeFirstResponder(self)
        if let (layout, r) = item(at: p), r >= 0, r < layout.rows {
            let i = layout.items[layout.index(atRow: r)]
            if i.kind == .gap { send(layout.opening(Int(i.line))); return }
            if i.kind == .box { return }
        }
        if let at = plus(at: p) { onComment(at); return }
        if let c = change(atSide: p) { send(.toggleOld(change: UInt32(c))); return }
        if let b = block(at: p) { send(.toggleBlock(line: UInt32(b), sight: sight)); return }
        // Followed when it is let go, as a link is.
        isFollowing = e.modifierFlags.contains(.command)
        if isFollowing { link = link(at: p); return }
        guard let at = place(at: p) else { return }
        unit = e.clickCount >= 3 ? .line : e.clickCount == 2 ? .word : .character
        selection = e.modifierFlags.contains(.shift) && selection != nil ? (selection!.from, at) : (at, at)
        drawMarks()
    }

    func dragged(_ e: NSEvent, at p: NSPoint) {
        guard selection != nil, !isFollowing else { return }
        if let at = place(at: p) { selection?.to = at }
        drawMarks()
        // Past the edge: on and on, the faster the farther.
        let y = p.y - scroll.contentView.bounds.minY, over = y < 0 ? y : max(0, y - scroll.view)
        let aside = p.x < textLeft ? p.x - textLeft : max(0, p.x - bounds.width), goes = aside != 0 && scroll.wide > bounds.width
        drag?.invalidate()
        drag = nil
        guard over != 0 || goes else { return }
        let timer = Timer(timeInterval: 1 / 60, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, let window = self.window else { return }
                let to = min(max(self.scroll.offset + over / 4, 0), self.scroll.limit)
                self.scroll.place(height: self.height, offset: to, aside: self.scroll.aside + aside / 4)
                self.scrolled()
                if let at = self.place(at: self.scroll.page.place(window.mouseLocationOutsideOfEventStream)) { self.selection?.to = at }
                self.drawMarks()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        drag = timer
    }

    func up(_ e: NSEvent, at p: NSPoint) {
        drag?.invalidate()
        drag = nil
        guard isFollowing else {
            // A word was chosen: maybe to follow it by its key.
            if unit == .word, hasName { send(.warm) }
            return
        }
        isFollowing = false
        if let link, link == self.link(at: p) { follow(link) }
        link = nil
    }

    // ----- where a name leads ------------------------------------------------------------------

    /// ⌘ went down or up, with the pointer where it is.
    func heldKeysChanged() {
        let isHeld = Script.keys.contains(.command)
        // By the time of the click everything is read already.
        if isHeld, !wasHeld, doc != nil { send(.warm) }
        wasHeld = isHeld
        moved(at: pointer)
    }

    /// What can be followed at a place: a name, or the path of a file. What
    /// it leads to is the core's to find.
    private func link(at p: NSPoint) -> Link? {
        guard p.x > textLeft - 1, let (layout, r) = item(at: p), r >= 0, r < layout.rows, layout.items[layout.index(atRow: r)].kind.isLine, let at = place(at: p), let doc else { return nil }
        let side = at.old ? doc.old : doc.new, shape = shapes.of(side, at.old, at.line, layout.width), units = shape.units
        // Not past the end of the line. The place is between two letters,
        // and the pointer is at one of them.
        let part = r - Int(layout.items[layout.index(atRow: r)].top), x = Double((p.x - lineLeft) / painter.cell)
        guard part >= 0, part < shape.breaks.count, let unit = [at.unit - 1, at.unit].first(where: { u in
            shape.units(ofRow: part).contains(u) && Double(shape.x(u, inRow: part)) <= x && x < Double(shape.x(u, inRow: part) + max(1, shape.cell(u + 1) - shape.cell(u)))
        }) else { return nil }
        let token = Self.token(side, at.line, unit)
        let line = LineItem(old: at.old, line: UInt32(at.line))
        // In a string, a comment, or a text that has no colours.
        if token == nil || token == Self.string || token == Self.comment, let path = Self.path(units, unit) { return Link(at: line, units: path) }
        let word = Self.word(units, unit)
        guard token != Self.keyword, token != Self.number, Self.isName(units[word.lowerBound]) else { return nil }
        return Link(at: line, units: word)
    }

    /// The core's `TokenKind`.
    private static let keyword = 0, string = 1, comment = 2, number = 3

    private static func token(_ side: Side, _ line: Int, _ unit: Int) -> Int? {
        var token: Int?
        side.colours.each(line) { start, length, kind in if (start..<start + length).contains(unit) { token = kind } }
        return token
    }

    private static func isName(_ u: UInt16) -> Bool { u == 95 || u == 36 || Unicode.Scalar(u).map { CharacterSet.letters.contains($0) } ?? true }

    /// `docs/a.md`: with a folder, or it may be anything.
    private static func path(_ units: [UInt16], _ at: Int) -> Range<Int>? {
        let isIn = { (u: UInt16) in u == 95 || (43...57).contains(u) && u != 44 || u == 64 || Unicode.Scalar(u).map { CharacterSet.alphanumerics.contains($0) } ?? true }
        guard isIn(units[at]) else { return nil }
        var a = at, b = at + 1
        while a > 0, isIn(units[a - 1]) { a -= 1 }
        while b < units.count, isIn(units[b]) { b += 1 }
        while b > a + 1, units[b - 1] == 46 { b -= 1 }
        let path = units[a..<b]
        return path.contains(47) && path.contains { isName($0) } && !path.starts(with: [47, 47]) && at < b ? a..<b : nil
    }

    private func follow(_ l: Link, uses: Bool = false) {
        flush()
        send(.define(old: l.at.old, line: l.at.line, unit: UInt32(l.units.lowerBound), uses: uses))
    }

    /// The name that is selected, or found: for the keyboard, and the menu.
    private var named: Link? {
        if let s = selected, s.from.0 == s.to.0, let layout = column, let doc {
            let i = layout.items[s.from.0], side = i.kind == .old ? doc.old : doc.new, units = Array(side.string(Int(i.line)).utf16)
            guard s.from.1 < units.count, Self.isName(units[s.from.1]), Self.token(side, Int(i.line), s.from.1) != Self.keyword else { return nil }
            let word = Self.word(units, s.from.1)
            return word.lowerBound <= s.from.1 && s.to.1 <= word.upperBound ? Link(at: LineItem(old: i.kind == .old, line: UInt32(i.line)), units: word) : nil
        }
        return match.map { Link(at: LineItem(old: false, line: UInt32(matches[$0].line)), units: matches[$0].start..<matches[$0].start + matches[$0].length) }
    }
    var hasName: Bool { named != nil }
    func followName(uses: Bool) { named.map { follow($0, uses: uses) } }

    /// For the script: what is underlined.
    var linkText: String {
        guard let l = link, let doc else { return "" }
        return String(decoding: Array((l.at.old ? doc.old : doc.new).string(Int(l.at.line)).utf16)[l.units], as: UTF16.self)
    }

    /// The change whose bar is under the pointer, if it has old code to show.
    private func change(atSide p: NSPoint) -> Int? {
        guard p.x < (state.takesComments ? barRight : numbersRight + 4), let (layout, r) = item(at: p), let doc, !doc.isGone else { return nil }
        let y = (p.y - scroll.above) / row
        if let c = layout.cuts.first(where: { abs(CGFloat($0.top) - y) < 0.5 }) { return c.change }
        guard r >= 0, r < layout.rows else { return nil }
        let c = Int(layout.items[layout.index(atRow: r)].change)
        return c >= 0 && !doc.changes[c].old.isEmpty ? c : nil
    }

    /// The block that a click there folds or unfolds.
    private func block(at p: NSPoint) -> Int? {
        guard let (layout, r) = item(at: p), r >= 0, r < layout.rows, let doc else { return nil }
        let i = layout.items[layout.index(atRow: r)], line = Int(i.line)
        guard i.kind == .new, doc.new.blocks.beginning(line) != nil else { return nil }
        if isBeside(p) { return line }
        return p.x >= textEdge && r == Int(i.top + i.rows) - 1 && countPlace(line).map { $0.minX <= p.x && p.x <= $0.maxX } ?? false ? line : nil
    }

    private func isBeside(_ p: NSPoint) -> Bool { p.x >= numbersRight + 4 && p.x < textLeft - 1 }

    func moved(at p: NSPoint?) {
        var p = p
        // It is on the page, and the pointer isn't over the code there.
        if let at = p.map({ NSPoint(x: $0.x + scroll.aside, y: $0.y) }) {
            if !box.isHidden, box.frame.contains(at) {
                box.point(at: at)
                p = nil
            } else if let t = threads.values.first(where: { !$0.isHidden && $0.frame.contains(at) }) {
                t.point(at: at)
                p = nil
            }
        }
        var key: RowKey?, side: Int?
        let line = p.flatMap(commented(at:)), atPlus = p.flatMap(plus(at:)) != nil
        let block = p.flatMap(block(at:)), arrows = p.map { $0.x < textLeft - 1 } ?? false
        if let p, let (layout, r) = item(at: p) {
            if r >= 0, r < layout.rows, layout.items[layout.index(atRow: r)].kind == .gap { key = RowKey(kind: .gap, line: layout.items[layout.index(atRow: r)].line) }
            side = change(atSide: p)
            if Script.keys.contains(.command), side == nil, block == nil, !atPlus { link = self.link(at: p) } else if !isFollowing { link = nil }
            (link != nil || key != nil || side != nil || block != nil || atPlus ? NSCursor.pointingHand : p.x > textLeft - 1 ? .iBeam : .arrow).set()
        } else if !isFollowing {
            link = nil
        }
        if key != hover {
            let was = hover
            hover = key
            for k in [was, key] { k.flatMap { rows[$0] }?.setNeedsDisplay() }
        }
        if line != hoverLine || atPlus != isAtPlus {
            let were = [hoverLine, line].compactMap { $0 }
            (hoverLine, isAtPlus) = (line, atPlus)
            for at in were { rows[RowKey(kind: at.old ? .old : .new, line: Int32(at.line))]?.setNeedsDisplay() }
        }
        if arrows != hasArrows || block != hoverBlock {
            let was = hoverBlock, all = arrows != hasArrows
            (hasArrows, hoverBlock) = (arrows, block)
            for (k, l) in rows where k.kind == .new && (all || Int(k.line) == was || Int(k.line) == block) { l.setNeedsDisplay() }
        }
        let tip = side.map { tr(state.old.contains($0) ? "Hide the old code" : "Show the old code") } ?? block.map { tr(state.closed.contains($0) ? "Unfold the block" : "Fold the block") } ?? (atPlus ? tr("Comment on the line") : nil)
        if scroll.page.toolTip != tip { scroll.page.toolTip = tip }
        if side != hoverChange {
            hoverChange = side
            for (k, b) in bands {
                if k.kind != .gap { b.bar.bounds.size.width = b.change == side ? 5 : bar.width }
                paint(b, k)
            }
        }
    }

    func menu(at p: NSPoint) -> NSMenu? {
        window?.makeFirstResponder(self)
        return makeMenu(commented(at: p), link(at: p).map { l in { [weak self] in self?.follow(l, uses: $0) } })
    }

    override func keyDown(with event: NSEvent) {
        if !onKey(event) { super.keyDown(with: event) }
    }

    @objc func copy(_ sender: Any?) {
        guard let s = selectedText else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(s, forType: .string)
    }

    override func selectAll(_ sender: Any?) {
        guard let layout = column, let doc, let a = layout.items.first(where: \.kind.isLine), let b = layout.items.last(where: \.kind.isLine) else { return }
        unit = .character
        selection = (Place(old: a.kind == .old, line: Int(a.line), unit: 0), Place(old: b.kind == .old, line: Int(b.line), unit: (b.kind == .old ? doc.old : doc.new).string(Int(b.line)).utf16.count))
        drawMarks()
    }

    /// Which lines are selected, as an address in this file: `:12-40`.
    var selectedLines: String? {
        guard let s = selected, let layout = column, let doc else { return nil }
        let first = layout.items[s.from.0], isOld = first.kind == .old
        // It ends before the first letter of a line: that one isn't meant.
        let end = s.to.1 == 0 && s.to.0 > s.from.0 ? s.to.0 - 1 : s.to.0
        guard first.kind.isLine, let last = layout.items[s.from.0...end].last(where: { $0.kind == first.kind }), Int(last.line) < (isOld ? doc.old : doc.new).count else { return nil }
        return ":\(isOld ? "old:" : "")\(first.line + 1)" + (last.line > first.line ? "-\(last.line + 1)" : "")
    }

    var selectedText: String? {
        guard let s = selected, let layout = column, let doc else { return nil }
        var out = ""
        for i in s.from.0...s.to.0 where layout.items[i].kind.isLine {
            let item = layout.items[i], units = Array((item.kind == .old ? doc.old : doc.new).string(Int(item.line)).utf16)
            let a = i == s.from.0 ? min(s.from.1, units.count) : 0, b = i == s.to.0 ? min(s.to.1, units.count) : units.count
            out += String(decoding: units[min(a, b)..<b], as: UTF16.self)
            if i < s.to.0 || s.to.1 > units.count { out += "\n" }
            // What is folded between the two ends is chosen too.
            if i < s.to.0, item.kind == .new { for l in layout.shut[Int(item.line)] ?? 0..<0 { out += doc.new.string(l) + "\n" } }
        }
        return out.isEmpty ? nil : out
    }

    // ----- what is found and selected ----------------------------------------------------------------

    /// Shades behind the text of the rows on the screen.
    private func drawMarks() {
        var rects: [(CGRect, CGColor, CGFloat)] = []
        let look = Look.now
        if let layout = column, let doc, selection != nil || !matches.isEmpty || link != nil {
            let s = selected
            for (key, r) in visible(layout) where key.kind != .gap {
                let isOld = key.kind == .old, line = Int(key.line), i = layout.index(atRow: r)
                let found = isOld ? nil : matchesByLine[line], isIn = s.map { i >= $0.from.0 && i <= $0.to.0 } ?? false
                let linked = link.flatMap { $0.at.old == isOld && Int($0.at.line) == line && key.kind != .box ? $0.units : nil }
                guard isIn || found != nil || linked != nil else { continue }
                let shape = shapes.of(isOld ? doc.old : doc.new, isOld, line, layout.width), part = Int(key.part), range = shape.units(ofRow: part)
                let rect = { [self] (a: Int, b: Int, more: CGFloat) in
                    CGRect(x: lineLeft + CGFloat(shape.x(a, inRow: part)) * painter.cell, y: CGFloat(r) * row, width: CGFloat(shape.cell(b) - shape.cell(a)) * painter.cell + more, height: row)
                }
                for m in found ?? [] {
                    let a = max(matches[m].start, range.lowerBound), b = min(matches[m].start + matches[m].length, range.upperBound)
                    if a < b { rects.append((rect(a, b, 0).insetBy(dx: -1, dy: 1), m == match ? look.accent.copy(alpha: 0.45)! : look.highlight, 3)) }
                }
                if let linked {
                    let a = max(linked.lowerBound, range.lowerBound), b = min(linked.upperBound, range.upperBound)
                    if a < b { rects.append((CGRect(x: rect(a, b, 0).minX, y: CGFloat(r + 1) * row - 2, width: rect(a, b, 0).width, height: Island.Stroke.line), look.accent, 0)) }
                }
                if isIn, let s {
                    let a = max(i == s.from.0 ? s.from.1 : 0, range.lowerBound), end = i == s.to.0 ? s.to.1 : .max, b = min(end, range.upperBound)
                    if a <= b, !(a == b && end <= range.upperBound) { rects.append((rect(a, b, end > shape.units.count && part == shape.breaks.count - 1 ? painter.cell / 2 : 0), look.selection, 0)) }
                }
            }
        }
        if scroll.aside > 0 {
            let seen = CGRect(x: textEdge, y: -.greatestFiniteMagnitude / 2, width: bounds.width - textEdge, height: .greatestFiniteMagnitude)
            rects = rects.compactMap { r in r.0.intersects(seen) ? (r.0.intersection(seen), r.1, r.2) : nil }
        }
        Motion.still {
            let have = marks.sublayers ?? []
            for (i, r) in rects.enumerated() {
                let l = i < have.count ? have[i] : CALayer()
                if i >= have.count { marks.addSublayer(l) }
                (l.frame, l.backgroundColor, l.cornerRadius, l.isHidden) = (r.0, r.1, r.2, false)
            }
            for l in have.dropFirst(rects.count) { l.isHidden = true }
        }
    }

    /// Shows a match; the lines round it are unfolded if need be.
    func show(match i: Int) {
        guard let layout = column, matches.indices.contains(i) else { return }
        match = i
        let line = matches[i].line
        if let gap = layout.gap(with: line) { send(layout.opening(gap)); return }
        if layout.block(with: line) != nil { send(.showLine(line: UInt32(line))); return }
        guard let top = layout.top(of: RowKey(kind: .new, line: Int32(line))) else { return }
        let y = CGFloat(top) * row, now = scroll.settled
        if y < now + 2 * row || y > now + scroll.view - 4 * row { hand(y - (scroll.view * 0.35).rounded()) }
        if !state.wraps, let x = extent(line, matches[i].start, matches[i].start + matches[i].length), x.lowerBound < scroll.settledAside || x.upperBound > scroll.settledAside + textWidth {
            scroll.glide(aside: x.upperBound > textWidth ? x.lowerBound - textWidth / 4 : 0)
        }
    }

    /// What was found last stays selected when the strip for finding goes.
    func chooseMatch() {
        guard let i = match, matches.indices.contains(i) else { return }
        let m = matches[i]
        unit = .character
        selection = (Place(old: false, line: m.line, unit: m.start), Place(old: false, line: m.line, unit: m.start + m.length))
        if hasName { send(.warm) }
    }

    override func accessibilityValue() -> Any? {
        guard let doc else { return nil }
        return String(decoding: doc.core.text(old: doc.isGone), as: UTF8.self)
    }

    // ----- for the self-check ------------------------------------------------------------------------------

    /// What is said about changes that are folded because of the guide.
    var foldedWords: [String] { column.map { c in c.aways.values.sorted { $0.lines.lowerBound < $1.lines.lowerBound }.map(awayWords) } ?? [] }

    /// Where the rows are on the screen, by what they are.
    var picture: [RowKey: CGFloat] {
        guard let layout = column else { return [:] }
        return Dictionary(seen(layout).map { ($0.key, $0.y) }, uniquingKeysWith: { a, _ in a })
    }
}
