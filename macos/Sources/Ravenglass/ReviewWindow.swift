// One window is one review of one folder. It sends what the user does to the
// core and draws what the core says; nothing is decided here but where
// things stand.

import AppKit
import Islands
import RavenglassRust

/// Hears the core on its thread and comes to the main one.
private final class Listener: CoreHost, @unchecked Sendable {
    weak var window: ReviewWindow?
    func changed() {
        DispatchQueue.main.async { MainActor.assumeIsolated { self.window?.take() } }
    }
    func web(address: String, method: String, path: String, body: String?) -> WebReply { GitLab.shared.ask(address, method, path, body: body) }
}

final class ReviewWindow: NSWindow, NSWindowDelegate {
    private let listener = Listener()
    private(set) var core: Core!
    private(set) var state: Snapshot?
    /// For the self-check: called after every snapshot is drawn.
    var onTake: (() -> Void)?

    private let root = Root()
    private let sidebar = Sidebar()
    private let host = HostView()
    private let splitter = Splitter(), divider = Splitter()
    private let palette = PaletteView()
    private let shield = Shield()
    private let toast = Toast()

    var code: CodeView { host.code }
    var talk: TalkPage { host.talk }
    var guidePage: GuidePage { host.guide }
    /// The page of the merge request is on the screen, not a file.
    var isTalking: Bool { state?.stage == .review && state?.talk != nil }
    /// That of the guide is.
    var isGuiding: Bool { state?.stage == .review && state?.guiding == true }
    /// It stays beside the file that is open.
    private var isBeside: Bool { state?.stage == .review && state?.beside == true }
    /// It does, and there is room for both.
    var isSplit: Bool { host.split > 0 }
    private var page: ReadPage? { isTalking ? talk : isGuiding ? guidePage : nil }
    /// Beside the code it has the keys that scroll while it was clicked last.
    var isInGuide: Bool { isSplit && (firstResponder as? NSView)?.isDescendant(of: guidePage) == true }
    private var scrolled: ReadPage? { page ?? (isInGuide ? guidePage : nil) }
    /// What the keys are for.
    private var reader: NSView { page ?? code }
    /// The comment that is written, and its box.
    var writing: CommentItem? { state?.open?.comment ?? state?.talk?.comment }
    var box: CommentBox { isTalking ? talk.box : code.box }
    var tree: TreeView { sidebar.tree }

    private var doc: Doc?
    /// What is said in place of a text, if it is.
    var note: String { host.note.isHidden ? "" : host.note.text }
    private(set) var guide = GuideItem(title: "", intro: "", blocks: [], remarks: [])
    private var guideVersion: UInt64 = 0
    private var revealed: UInt64 = 0
    private var toasted: UInt64 = 0
    private var paletteVersion: (UInt64, PaletteKind, Bool) = (0, .files, false)
    /// The accounts are in the palette, not what the core has for it.
    private var steps: AccountSteps?
    private var placed: UInt64 = 0
    /// Where the user says the copy of a merge request's project is.
    private var copy: String?
    /// The keyboard was in a comment when the palette came.
    private var wasWriting = false
    /// What the palette says in place of rows, or about them.
    var paletteSays: String { palette.said }
    var paletteLines: [String] { palette.isHidden ? [] : palette.titles }
    var toastSays: String { toast.said }
    private var pending: Timer?
    /// Lines are looked for, and it takes longer than nobody would notice.
    private var seeking: Timer?
    private var isLate = false
    private var shownQuery = "", shownScope = false
    private(set) var finding = false
    private var wantsMatch: Int?

    var folder: String? { state.map(\.root).flatMap { $0.isEmpty ? nil : $0 } }

    /// For the command.
    var review: ReviewItem? {
        guard let folder else { return nil }
        let lines = page == nil ? code.selectedLines : nil
        return ReviewItem(core: core, folder: folder, selected: lines.flatMap { l in state?.open.map { $0.path + l } }, typing: isTyping)
    }

    /// The keys that are pressed here go into some text.
    var isTyping: Bool { (firstResponder as? NSTextView)?.isEditable == true }

    init() {
        super.init(contentRect: NSRect(x: 0, y: 0, width: 1180, height: 780), styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        (titlebarAppearsTransparent, titleVisibility, isReleasedWhenClosed, tabbingMode) = (true, .hidden, false, .disallowed)
        minSize = NSSize(width: Island.Window.minWidth, height: Island.Window.minHeight)
        title = "Ravenglass"
        delegate = self
        contentView = root
        for v in [sidebar, host, splitter, divider, shield, palette, toast] as [NSView] { root.addSubview(v) }
        root.onLayout = { [weak self] in self?.arrange() }
        root.onDrop = { AppDelegate.shared.open($0) }
        connect()
        restyle()
        center()
        listener.window = self
        core = Core.start(host: listener, support: AppDelegate.support)
        send(.accounts(accounts: Settings.accounts))
        take()
        makeFirstResponder(code)
        for n in [NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification, NSWindow.didExitFullScreenNotification, NSWindow.didEnterFullScreenNotification] {
            NotificationCenter.default.addObserver(self, selector: #selector(placeButtons), name: n, object: self)
        }
    }

    func open(_ path: String) {
        if !Script.isOn { setFrameAutosaveName("review \(path)") }
        core.send(input: .open(path: path))
    }

    private func send(_ i: Input) { core.send(input: i) }

    /// A script clicks at places it counted in a window of its size, so that
    /// is kept on a screen that is smaller, as a build server's is.
    override func constrainFrameRect(_ frame: NSRect, to screen: NSScreen?) -> NSRect {
        Script.isOn ? frame : super.constrainFrameRect(frame, to: screen)
    }

    private weak var pressed: Pressable?

    /// In a window that isn't in front the system keeps the first click on
    /// its title bar for itself, and our buttons are there. A button takes
    /// the first click wherever it is.
    override func sendEvent(_ e: NSEvent) {
        switch e.type {
        case .leftMouseDown:
            pressed = isKeyWindow ? nil : contentView?.superview?.hitTest(e.locationInWindow) as? Pressable
            guard let pressed else { break }
            makeKeyAndOrderFront(nil)
            return pressed.mouseDown(with: e)
        case .leftMouseDragged:
            if let pressed { return pressed.mouseDragged(with: e) }
        case .leftMouseUp:
            guard let b = pressed else { break }
            pressed = nil
            return b.mouseUp(with: e)
        case .otherMouseDown where e.buttonNumber == 3: return goBack(nil)
        case .otherMouseDown where e.buttonNumber == 4: return goForward(nil)
        case .flagsChanged where shield.isHidden && page == nil: code.heldKeysChanged()
        default: break
        }
        super.sendEvent(e)
    }

    private func connect() {
        tree.onPick = { [weak self] r in
            guard let self else { return }
            send(r.isFolder ? .toggleFolder(path: r.path) : r.block.map { .selectPart(path: r.path, part: UInt32($0)) } ?? .select(path: r.path))
            makeFirstResponder(reader)
        }
        tree.makeMenu = { [weak self] in self?.menu(for: $0) }
        sidebar.head.onPress = { [weak self] in self?.send(.palettePoints) }
        sidebar.all.onPress = { [weak self] in self?.toggleAll(nil) }
        sidebar.done.onPress = { [weak self] in self?.toggleDone(nil) }
        sidebar.folders.onPress = { [weak self] in self?.toggleFolders(nil) }
        sidebar.order.onPress = { [weak self] in self?.toggleOrder(nil) }
        sidebar.offer.onYes = { AppDelegate.shared.changeSkill(nil) }
        sidebar.offer.onNo = { [weak self] in
            Settings.isSkillDeclined = true
            self?.offerSkill()
        }
        guidePage.onKey = { [weak self] in self?.handle($0) ?? false }
        guidePage.onPlace = { [weak self] in self?.follow(.followLink(place: $0)) }
        guidePage.onBlock = { [weak self] in self?.follow(.selectPart(path: TreeRow.guide + String($0), part: UInt32($0))) }
        host.close.onPress = { [weak self] in self?.showGuide(nil) }
        sidebar.more.onPress = { [weak self] in self.map { $0.sidebar.more.open($0.moreMenu()) } }
        code.send = { [weak self] in self?.send($0) }
        code.onKey = { [weak self] in self?.handle($0) ?? false }
        code.makeMenu = { [weak self] in self?.codeMenu($0, $1) }
        code.onComment = { [weak self] in self?.write(at: $0) }
        code.onReply = { [weak self] in self?.send(.reply(thread: $0)) }
        code.onEdit = { [weak self] in self?.send(.edit(thread: $0, note: $1)) }
        talk.send = { [weak self] in self?.send($0) }
        talk.onKey = { [weak self] in self?.handle($0) ?? false }
        for box in [code.box, talk.box] {
            box.onType = { [weak self] in self?.send(.typeComment(text: $0)) }
            box.onSend = { [weak self] in self?.send(.sendComment(turning: $0)) }
            box.onDelete = { [weak self] in self?.send(.deleteComment) }
            box.onClose = { [weak self] in self?.send(.closeComment) }
            box.onRemedy = { [weak self] in self?.remedy($0) }
        }
        host.start.onBegin = { [weak self] in self?.send(.begin) }
        host.start.onChange = { [weak self] in self?.send(.palettePoints) }
        host.welcome.onOpen = { AppDelegate.shared.openFolder(nil) }
        host.welcome.onRecent = { AppDelegate.shared.open($0) }
        host.welcome.onRequest = { [weak self] in self?.openRequest(nil) }
        host.panel.onPress = { [weak self] in self?.toggleSidebar(nil) }
        host.leave.onPress = { [weak self] in self?.goBack(nil) }
        host.back.onPress = { [weak self] in self?.previousChange(nil) }
        host.next.onPress = { [weak self] in self?.nextChange(nil) }
        host.old.onPress = { [weak self] in self?.toggleOld(nil) }
        host.fold.onPress = { [weak self] in self?.toggleFold(nil) }
        host.wrap.onPress = { [weak self] in self?.toggleWrap(nil) }
        host.read.onPress = { [weak self] in self?.toggleRead(nil) }
        host.find.onStep = { [weak self] in self?.step(match: $0) }
        host.find.onClose = { [weak self] in self?.closeFind() }
        host.find.field.onChange = { [weak self] _ in self?.search() }
        shield.onPress = { [weak self] in self?.closePalette() }
        palette.onQuery = { [weak self] s in self?.steps.map { $0.type(s) } ?? self?.send(.paletteQuery(text: s)) }
        palette.onBack = { [weak self] in self?.steps.map { $0.back() } ?? self?.send(.paletteBack) }
        palette.onClose = { [weak self] in self?.closePalette() }
        palette.onScope = { [weak self] in self?.send(.paletteScope(changed: $0)) }
        splitter.onMove = { [weak self] x in
            guard let self else { return }
            let most = min(Island.Window.sidebarMax, root.bounds.width - 3 * Island.Window.gap - needs)
            Settings.sidebar = min(max(x - Island.Window.gap - 4, Island.Window.sidebarMin), most)
            arrange()
        }
        divider.onMove = { [weak self] x in
            guard let self else { return }
            Settings.guide = divided(x - host.frame.minX)
            arrange()
        }
    }

    // ----- the core's word -----------------------------------------------------------

    func take() {
        guard let core else { return }
        let s = core.snapshot(), was = state
        state = s
        if s.guideVersion != guideVersion {
            (guide, guideVersion) = (core.guide(), s.guideVersion)
            (tree.blocks, code.titles) = (guide.blocks.count, guide.blocks.map(\.title))
            if !s.guided { guidePage.clear() }
        }
        if s.rowsVersion != was?.rowsVersion ?? 0 { tree.show(TreeRow.read(core.rows(), titles: code.titles)) }
        sidebar.show(s)
        if s.stage != was?.stage || s.changed != was?.changed || s.guided != was?.guided || s.added != was?.added { offerSkill() }
        if s.root != was?.root, !s.root.isEmpty {
            representedURL = nil
            AppDelegate.shared.opened(self, s.root)
        }
        title = s.request.map { "!\($0.number) \($0.title)" } ?? (s.root.isEmpty ? "Ravenglass" : s.name)
        show(s, was)
        showPalette(s, was)
        if s.toastSerial != toasted, let t = s.toast {
            toasted = s.toastSerial
            switch t {
            case .allRead: toast.say(tr("Everything is read"))
            case let .read(files): toast.say(count("%lld files are marked as read", Int(files)))
            case let .notRead(files): toast.say(count("%lld files are marked as not read", Int(files)))
            case let .end(unread): toast.say(count("That was the last change. %lld files aren’t read", Int(unread)))
            case .latest: toast.say(tr("This is the latest version"))
            case .moved: toast.say(tr("This is the latest version now"))
            case .kept: toast.say(tr("There is a newer version, but this folder has changes of its own"))
            case .same: toast.say(tr("These are the same changes as before"))
            case let .refused(trouble): toast.say(RangeWords.trouble(trouble, s.path))
            case .commented: toast.say(tr("The comment is sent"))
            case .notSent: toast.say(tr("The comment may not have arrived. Its text is kept"))
            case let .noThreads(trouble): toast.say(RangeWords.noThreads(trouble))
            case .approved: toast.say(tr("You approved the merge request"))
            case .notApproved: toast.say(tr("Your approval is taken back"))
            case let .notDone(trouble): toast.say(RangeWords.notDone(trouble))
            case let .notDefined(name): toast.say(tr("“%@” isn’t defined in these files", name))
            case .guided: toast.say(tr("The guide is a newer one now"))
            case .guide: toast.say(tr("There is a guide to this change now"))
            case .unguided: toast.say(tr("The guide is removed"))
            case let .notUsed(name): toast.say(tr("“%@” isn’t used anywhere else", name))
            }
        }
        if was?.stage != s.stage { arrange() }
        if s.placedSerial != placed {
            placed = s.placedSerial
            if let copy, !Settings.copies.contains(copy) { Settings.copies.append(copy) }
            copy = nil
            let there = AppDelegate.shared.window(of: s.placed)
            if s.placedHere, there == nil {
                send(.follow)
            } else {
                AppDelegate.shared.open(s.placed)
                if s.placedHere { there?.send(.catchUp) }
            }
        }
        onTake?()
    }

    private func show(_ s: Snapshot, _ was: Snapshot?) {
        if s.stage == .empty || s.stage == .failed { host.welcome.show(trouble: s.trouble.map { RangeWords.trouble($0, s.path) }) }
        if s.stage == .proposal { host.start.show(s) }
        host.isEmpty = s.stage == .review && s.open == nil && s.talk == nil && !s.guiding && !s.loading && s.changed == 0
        if s.stage == .review, s.changed == 0 || s.trouble != nil, s.open == nil, !s.guiding { host.start.show(s) }
        host.set(stage: s.stage)
        pending?.invalidate()
        // The keyboard goes along, unless something floats over them.
        let isTurned = (s.talk != nil) != (was?.talk != nil) || s.guiding != (was?.guiding ?? false)
        if isTurned, shield.isHidden {
            if finding { closeFind() }
            makeFirstResponder(reader)
        }
        let project = s.request.flatMap { $0.link.components(separatedBy: "/-/").first }.flatMap(URL.init(string:))
        code.project = project
        if isTalking, let t = s.talk { talk.show(t, project: project) }
        if isGuiding || isBeside { guidePage.show(guide, s.blocks) }
        if page != nil || s.open == nil { showPage() }
        guard let o = s.open, s.stage == .review else {
            if s.stage != .review || !s.loading || page != nil { doc = nil; code.show(nil, path: "", state: .init(), reveal: nil) }
            host.show(nil, s)
            return
        }
        guard let d = o.document else {
            // What was on the screen stays until the next text is here, but
            // not so long that it is taken for it.
            pending = .scheduledTimer(withTimeInterval: 0.2, repeats: false) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self, let o = self.state?.open, o.document == nil else { return }
                    self.code.show(nil, path: o.path, state: .init(), reveal: nil)
                    self.host.show(nil, s)
                    self.showPage()
                }
            }
            return
        }
        let isNew = doc?.id != o.documentId
        if isNew { doc = Doc(d, status: o.status) }
        showPage()
        // Asked for beside the code, it is what is read next.
        if !isTurned, s.beside != (was?.beside ?? false), was?.open != nil, shield.isHidden, !isTyping { makeFirstResponder(isSplit ? guidePage : code) }
        host.show(doc, s)
        let state = CodeView.State(fold: s.fold, old: Set(o.old.map(Int.init)), gaps: Set(o.gaps.map(Int.init)), closed: Set(o.closed.map(Int.init)), aside: Dictionary(uniqueKeysWithValues: o.aside.map { (Int($0.change), Int($0.block)) }), wraps: o.wraps, current: o.current.map(Int.init),
                                   takesComments: o.takesComments, drafts: o.drafts, comment: o.comment, threads: o.threads)
        code.show(doc, path: o.path, state: state, reveal: s.revealSerial == revealed ? nil : s.reveal)
        revealed = s.revealSerial
        if finding {
            if isNew { search(keep: true) }
            if let m = wantsMatch { wantsMatch = nil; code.show(match: m) }
        }
    }

    /// Who has the card: a file, a page, or the guide and a file together.
    private func showPage() {
        Motion.show(talk, isTalking)
        guard host.isGuideWhole != isGuiding || host.wantsGuide != isBeside else { return }
        host.turn(whole: isGuiding, beside: isBeside) { place() }
    }

    /// A link of the guide: what it leads to is what is read next.
    private func follow(_ i: Input) {
        send(i)
        if isSplit { makeFirstResponder(code) }
    }

    func say(_ s: String) { toast.say(s) }
    var isOffering: Bool { sidebar.isOffering }

    /// The skill makes sense when there is much to read, and nobody has
    /// explained it yet.
    func offerSkill() {
        guard let s = state else { return }
        let isLarge = s.changed >= 15 || s.added + s.removed >= 400, isOpen = s.stage == .review || s.stage == .proposal
        sidebar.isOffering = isOpen && isLarge && !s.guided && !Settings.isSkillDeclined && AppDelegate.shared.isInPlace && AppDelegate.shared.skill?.state == .missing
    }

    // ----- where things stand ------------------------------------------------------------

    private var isFull: Bool { styleMask.contains(.fullScreen) }
    /// Hidden by the user, by a narrow window, or because there is nothing in it.
    private var hidesSidebar: Bool { Settings.isSidebarHidden || root.bounds.width < Island.Window.listNeeds || isBare || divides && root.bounds.width < needs + Island.Window.sidebarMin + 3 * Island.Window.gap }
    /// The guide and the code are as wide as a content has to be, or there is
    /// only the code.
    private var canDivide: Bool { root.bounds.width - 2 * Island.Window.gap >= 2 * Island.Window.contentMin + Island.Stroke.line }
    private var divides: Bool { host.wantsGuide && canDivide }
    /// What the card can't be narrower than while the list can give way.
    private var needs: CGFloat { divides ? 2 * Island.Window.contentMin + Island.Stroke.line : Island.Window.contentMin }
    /// The width of the guide, if the user wants it to be `width`.
    private func divided(_ width: CGFloat) -> CGFloat { min(max(width.rounded(), Island.Window.contentMin), host.frame.width - Island.Window.contentMin - Island.Stroke.line) }
    private var isBare: Bool { state.map { $0.stage == .empty || $0.stage == .failed } ?? true }

    private func arrange(soft: Bool = false) {
        guard soft, Motion.isOn else { place(); return }
        NSAnimationContext.runAnimationGroup { c in
            (c.duration, c.allowsImplicitAnimation) = (Island.Motion.move, true)
            c.timingFunction = CAMediaTimingFunction(controlPoints: 0.2, 0.9, 0.3, 1)
            place()
        }
    }

    private func place() {
        let b = root.bounds, gap = Island.Window.gap, hidden = hidesSidebar
        guard b.width > 0 else { return }
        let width = min(Settings.sidebar, max(Island.Window.sidebarMin, b.width - 3 * gap - needs))
        sidebar.room = isFull ? gap : Island.Window.bar + gap
        sidebar.frame = NSRect(x: hidden ? -width : gap, y: 0, width: width, height: b.height)
        sidebar.alphaValue = hidden ? 0 : 1
        let x = hidden ? gap : width + 2 * gap
        host.left = hidden && !isFull ? Island.Window.lightsRoom - gap : Island.Button.edge
        host.hasPanel = !isBare
        host.frame = NSRect(x: x, y: gap, width: b.width - x - gap, height: b.height - 2 * gap)
        splitter.isHidden = hidden
        // Code needs more of the room than words do.
        host.split = divides ? divided(Settings.guide ?? host.frame.width * 0.4) : 0
        divider.isHidden = !isSplit
        for (s, middle) in [(splitter, x - gap / 2), (divider, x + host.split + Island.Stroke.line / 2)] {
            s.frame = NSRect(x: middle - Island.Window.splitter / 2, y: Island.Window.bar + gap, width: Island.Window.splitter, height: b.height - Island.Window.bar - 2 * gap)
        }
        host.seeGuide()
        for s in [splitter, divider] { invalidateCursorRects(for: s) }
        shield.frame = b
        let w = min(Island.Palette.width, b.width - 40)
        let h = min(palette.fit(w), b.height - 80)
        palette.frame = NSRect(x: ((b.width - w) / 2).rounded(), y: min(max(40, (b.height * 0.14).rounded()), max(20, b.height - h - 40)), width: w, height: h)
        let t = toast.fit
        toast.frame = NSRect(x: ((b.width - t.width) / 2).rounded(), y: b.height - t.height - Island.Toast.bottom, width: t.width, height: t.height)
        placeButtons()
    }

    /// The window's own buttons, in line with the buttons of the bars. The
    /// system puts them back now and then.
    @objc private func placeButtons() {
        guard !isFull, let close = standardWindowButton(.closeButton), let mini = standardWindowButton(.miniaturizeButton), let zoom = standardWindowButton(.zoomButton),
              let box = close.superview?.superview, let whole = box.superview else { return }
        let middle = Island.Window.lightsCenter, height = 2 * middle, step = mini.frame.midX - close.frame.midX
        // The box grows down around the buttons, or they couldn't be clicked.
        box.frame = NSRect(x: 0, y: whole.bounds.height - height, width: whole.bounds.width, height: height)
        for (i, b) in [close, mini, zoom].enumerated() {
            let to = NSPoint(x: middle + CGFloat(i) * step - b.frame.width / 2, y: (height - b.frame.height) / 2)
            if b.frame.origin != to { b.setFrameOrigin(to) }
        }
    }

    func windowDidResize(_ notification: Notification) { placeButtons() }

    /// What is said at GitLab is asked for only while somebody can see it.
    func windowDidChangeOcclusionState(_ notification: Notification) {
        if !Script.isOn { send(.watched(seen: occlusionState.contains(.visible))) }
    }

    func restyle() {
        backgroundColor = Look.now.background.ns
        root.restyleAll()
    }

    // ----- the palette -----------------------------------------------------------------------

    private func showPalette(_ s: Snapshot, _ was: Snapshot?) {
        guard let p = s.palette else {
            if was?.palette != nil, steps == nil { hidePalette() }
            return
        }
        // The shield tells whether it is wanted: one that fades isn't hidden yet.
        let isNew = shield.isHidden || steps != nil, version = (p.version, p.kind, p.from != nil)
        steps = nil
        // It takes a few milliseconds: till then what was there stays, or the
        // palette would grow and shrink with every letter.
        seeking?.invalidate()
        if p.isSeeking, !isNew, version.1 == paletteVersion.1, !isLate {
            seeking = .scheduledTimer(withTimeInterval: 0.15, repeats: false) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self, let s = self.state, s.palette?.isSeeking == true else { return }
                    self.isLate = true
                    self.showPalette(s, nil)
                }
            }
            return
        }
        isLate = p.isSeeking && isLate
        let isSame = version == paletteVersion && p.isSeeking == was?.palette?.isSeeking && p.onlyChanged == was?.palette?.onlyChanged && p.more == was?.palette?.more && p.query == was?.palette?.query && s.asking == was?.asking && s.getting == was?.getting && s.hubTrouble == was?.hubTrouble
        guard isNew || !isSame else { return }
        keepKeyboard()
        let another = isNew || version.1 != paletteVersion.1 || version.2 != paletteVersion.2
        paletteVersion = version
        let second = p.from != nil, main = s.main
        var lines = core.paletteRows().enumerated().map { i, item in
            PaletteView.Line(item.request.map { RangeWords.request($0, why: item.why ?? .here, time: item.time) } ?? RangeWords.row(item, second: second, main: main), hit: item.hit, isQuiet: item.kind == nil && item.request == nil && !item.changed) { [weak self] in self?.send(.paletteChoose(row: UInt32(i))) }
        }
        let requests = lines.count
        // Lines come after the commands: no file is called so, and there may
        // be many of them.
        if p.kind == .files { lines = lines.first?.hit == nil ? lines + found(p.query) : found(p.query) + lines }
        if p.kind == .requests { lines += remedies(s) }
        let isPlaces = [.definitions, .uses, .notDefined].contains(p.kind)
        let chosen = isPlaces ? s.sought : p.from.map { tr($0.kind == .before ? "From: %@" : "Since: %@", RangeWords.row($0, second: false, main: s.main).title) }
        let hint = switch p.kind {
        case .files: tr("Find a file, a command or a text")
        case .text: tr("Find a text in the files")
        case .definitions: tr("Where is it defined?")
        case .uses, .notDefined: tr("Where is it used?")
        case .points: tr(chosen == nil ? "Show what changed since…" : "…and up to")
        case .requests: tr("Find a merge request, or paste its link")
        }
        var c = PaletteView.Content(hint: hint, chosen: chosen, lines: lines, note: lines.isEmpty ? tr("Nothing found") : "")
        if p.kind == .files || p.kind == .text {
            c.onlyChanged = p.onlyChanged
            if lines.isEmpty { c.note = p.isSeeking ? tr("Searching…") : p.kind == .text && p.query.trimmingCharacters(in: .whitespaces).count < 2 ? "" : tr("Nothing found") }
        }
        if p.more, !lines.isEmpty { c.note = tr("There are more. A longer text finds fewer") }
        if p.kind == .notDefined, !lines.isEmpty { (c.note, c.noteIsFirst) = (tr("It isn’t defined in these files, but it is used here:"), true) }
        if p.kind == .requests {
            c.note = s.getting.map { s.copying ? tr("Fetching %@. The first time this can take a few minutes…", $0.project) : tr("Getting !%lld %@…", Int($0.number), $0.title) } ?? s.hubTrouble.map(RangeWords.trouble)
                ?? (requests > 0 ? "" : s.asking ? tr("Asking GitLab…") : p.query.isEmpty ? tr("There are no open merge requests for you") : tr("Nothing found"))
            c.noteIsFirst = requests == 0
            if s.asking, requests > 0 { c.aside = tr("Asking GitLab…") }
        }
        palette.show(c, isNew: another || p.query != shownQuery || p.onlyChanged != shownScope)
        (shownQuery, shownScope) = (p.query, p.onlyChanged)
        if another { palette.field.text.stringValue = p.query }
        if isNew { comePalette() }
        if another { palette.field.focus() }
        // The words of the last time, or what was selected: to type over.
        if another, p.kind == .text { palette.field.text.selectText(nil) }
        root.needsLayout = true
    }

    /// Before the palette takes the keyboard: whether to give it back to a
    /// comment.
    private func keepKeyboard() {
        if shield.isHidden { wasWriting = box.hasFocus }
    }

    private func comePalette() {
        let wasHidden = shield.isHidden
        shield.isHidden = false
        place()
        if wasHidden { palette.come() }
    }

    private func hidePalette() {
        paletteVersion = (0, .files, false)
        shield.isHidden = true
        Motion.show(palette, false)
        if wasWriting, writing != nil { box.focus() } else { makeFirstResponder(reader) }
    }

    private func closePalette() {
        guard steps != nil else { return send(.paletteClose) }
        steps = nil
        hidePalette()
    }

    /// What can be done about the trouble with merge requests.
    private func remedies(_ s: Snapshot) -> [PaletteView.Line] {
        func line(_ symbol: String, _ title: String, _ detail: String = "", run: @escaping (ReviewWindow) -> Void) -> PaletteView.Line {
            PaletteView.Line((symbol, title, detail, "")) { [weak self] in self.map(run) }
        }
        return switch s.hubTrouble {
        case .noAccount: [line("plus", tr("Add a GitLab Account…")) { $0.begin(.address) }]
        case let .denied(address): [line("key", tr("Enter a New Token…")) { $0.begin(.token(address)) }]
        case .noCopy, .another: [
            line("folder", tr("Choose Its Folder…")) { w in
                guard let folder = AppDelegate.shared.chooseFolders().first?.path else { return }
                w.copy = folder
                w.send(.getIn(folder: folder))
            },
            line("arrow.down.circle", tr("Fetch the Project"), tr("if there is no copy")) { w in
                w.copy = nil
                w.send(.getCopy)
            },
        ]
        default: []
        }
    }

    /// The accounts take the palette over. `then`: what the user signs in
    /// for; if nothing is given, to see the merge requests.
    private func begin(_ first: AccountSteps.Step, then: (() -> Void)? = nil) {
        let next = AccountSteps(palette, first)
        next.onEnd = { [weak self] isIn in
            guard let self else { return }
            guard isIn, then == nil else {
                closePalette()
                if isIn { then?() }
                return
            }
            openRequest(nil)
        }
        steps = next
        keepKeyboard()
        if state?.palette != nil { send(.paletteClose) }
        next.show()
        comePalette()
        palette.active.focus()
    }

    /// Commands whose words begin as those that were typed.
    private func found(_ query: String) -> [PaletteView.Line] {
        let typed = query.lowercased().split(separator: " ")
        guard !typed.isEmpty else { return [] }
        return commands.filter { c in
            let words = c.title.lowercased().split(separator: " ")
            return typed.allSatisfy { t in words.contains { $0.hasPrefix(t) } }
        }.map { c in
            PaletteView.Line(("command", c.title, "", c.key)) { [weak self] in
                self?.send(.paletteClose)
                c.run()
            }
        }
    }

    private var commands: [Command] {
        let c = { [weak self] (title: String, key: String, action: @escaping (ReviewWindow) -> (Any?) -> Void) in Command(title: tr(title), key: key) { if let self { action(self)(nil) } } }
        return [
            c("Choose What to Review…", "⌘R", ReviewWindow.chooseRange), c("Show the Next Change", "J", ReviewWindow.nextChange), c("Show the Previous Change", "K", ReviewWindow.previousChange),
            c("Show the Next File", "]", ReviewWindow.nextFile), c("Show the Previous File", "[", ReviewWindow.previousFile), c("Go Back", "⌘[", ReviewWindow.goBack), c("Go Forward", "⌘]", ReviewWindow.goForward),
            c("Go to a File…", "⌘P", ReviewWindow.goToFile), c("Find in All Files…", "⇧⌘F", ReviewWindow.findText), c("Go to the Definition", "G", ReviewWindow.showDefinition), c("Show Where It Is Used", "⇧G", ReviewWindow.showUses),
            c(state?.open?.read == true ? "Mark as Not Read" : "Mark as Read", "R", ReviewWindow.toggleRead), c("Mark as Read and Go On", "↩", ReviewWindow.readAndNext),
            c(state?.open?.folderRead == true ? "Mark the Folder as Not Read" : "Mark the Folder as Read", "⌥R", ReviewWindow.toggleFolderRead),
            c("Show or Hide the Old Code", "O", ReviewWindow.toggleOld), c("Show or Hide All Old Code", "⇧O", ReviewWindow.toggleOldAll),
            c("Fold or Unfold the Block", "Z", ReviewWindow.toggleBlock), c("Fold or Unfold All Blocks", "⇧Z", ReviewWindow.toggleBlocks),
            c(state?.fold == true ? "Show Whole Files" : "Show Only Changes", "F", ReviewWindow.toggleFold), c(state?.all == true ? "Hide Unchanged Files" : "Show Unchanged Files", "A", ReviewWindow.toggleAll),
            c(state?.open?.wraps == false ? "Wrap Long Lines" : "Don’t Wrap Long Lines", "W", ReviewWindow.toggleWrap),
            c(state?.showRead == true ? "Hide Read Files" : "Show Read Files", "⇧R", ReviewWindow.toggleDone), c(sidebar.isFolded ? "Expand All Folders" : "Collapse All Folders", "E", ReviewWindow.toggleFolders),
            c(Settings.isSidebarHidden ? "Show the List" : "Hide the List", "⌃⌘S", ReviewWindow.toggleSidebar), c("Find in This File…", "⌘F", ReviewWindow.find),
            Command(title: tr("Open a Repository…"), key: "⌘O") { AppDelegate.shared.openFolder(nil) },
            c("Open a Merge Request…", "⇧⌘M", ReviewWindow.openRequest), c("GitLab Accounts…", "", ReviewWindow.showAccounts),
        ] + (AppDelegate.shared.skillTitle.map { t in [Command(title: t, key: "") { AppDelegate.shared.changeSkill(nil) }] } ?? [])
            + (state?.guided == true ? [c(isSplit ? "Hide the Guide" : "Show the Guide", "⇧B", ReviewWindow.showGuide), c(state?.byBlocks == true ? "Show the List by Files" : "Show the List by Blocks", "B", ReviewWindow.toggleOrder), c("Remove the Guide", "", ReviewWindow.removeGuide)] : []) + (state?.request == nil ? [] : [c("Show the Discussion", "D", ReviewWindow.showTalk), c(isTalking ? "Comment on the Merge Request…" : "Comment on the Line…", "C", ReviewWindow.comment)] + (canApprove ? [c(state?.approval?.isMine == true ? "Take Your Approval Back" : "Approve the Merge Request", "", ReviewWindow.approve)] : []) + [c("Get the Latest Version of the Merge Request", "", ReviewWindow.getLatest), c("Open the Merge Request in the Browser", "", ReviewWindow.showRequest)]) + Island.Theme.all.map { t in Command(title: tr("Theme: %@", tr(t.name)), key: "") { AppDelegate.shared.set(theme: t) } }
    }

    // ----- what the user can do -------------------------------------------------------------------

    private var isReading: Bool { state?.stage == .review && doc != nil }
    private var isText: Bool { isReading && host.note.isHidden }

    /// Keys without ⌘. By their place, so they work in any alphabet.
    private func handle(_ e: NSEvent) -> Bool {
        let m = e.modifierFlags.intersection([.command, .option, .control, .shift])
        guard !m.contains(.command) || (123...126).contains(e.keyCode), !m.contains(.control) else { return false }
        let shift = m.contains(.shift), option = m.contains(.option)
        if let scrolled, let done = turn(e.keyCode, m, scrolled) { return done }
        switch e.keyCode {
        case 49: readOn(!shift)
        case 38 where !option: nextChange(nil)
        case 40 where !option: previousChange(nil)
        case 125: m.contains(.command) ? code.move(toEnd: true) : option ? nextChange(nil) : code.move(rows: 3)
        case 126: m.contains(.command) ? code.move(toEnd: false) : option ? previousChange(nil) : code.move(rows: -3)
        case 123 where !option: return m.contains(.command) ? code.move(toSide: false) : code.move(aside: -8)
        case 124 where !option: return m.contains(.command) ? code.move(toSide: true) : code.move(aside: 8)
        case 98: shift ? previousChange(nil) : nextChange(nil)
        case 30: nextFile(nil)
        case 33: previousFile(nil)
        case 36, 76: readAndNext(nil)
        case 15: option ? toggleFolderRead(nil) : shift ? toggleDone(nil) : toggleRead(nil)
        case 14: toggleFolders(nil)
        case 31: shift ? toggleOldAll(nil) : toggleOld(nil)
        case 3: toggleFold(nil)
        case 13: toggleWrap(nil)
        case 6: shift ? toggleBlocks(nil) : toggleBlock(nil)
        case 0: toggleAll(nil)
        case 5: shift ? showUses(nil) : showDefinition(nil)
        case 2: showTalk(nil)
        case 11 where state?.guided == true: shift ? showGuide(nil) : toggleOrder(nil)
        case 8 where state?.open?.takesComments == true: comment(nil)
        case 121: code.move(pages: 1)
        case 116: code.move(pages: -1)
        case 119: code.move(toEnd: true)
        case 115: code.move(toEnd: false)
        case 53 where finding: closeFind()
        default: return false
        }
        return true
    }

    /// Keys that mean another thing on a page that is no file; `nil`: the same.
    private func turn(_ key: UInt16, _ m: NSEvent.ModifierFlags, _ page: ReadPage) -> Bool? {
        switch key {
        case 125 where !m.contains(.option): m.contains(.command) ? page.move(toEnd: true) : page.move(lines: 3)
        case 126 where !m.contains(.option): m.contains(.command) ? page.move(toEnd: false) : page.move(lines: -3)
        case 121: page.move(pages: 1)
        case 116: page.move(pages: -1)
        case 119: page.move(toEnd: true)
        case 115: page.move(toEnd: false)
        case 8 where isTalking: comment(nil)
        // What is only for a file, and there is none.
        case 3, 5, 6, 8, 13, 31, 123, 124: return self.page == nil ? nil : false
        default: return nil
        }
        return true
    }

    override func keyDown(with event: NSEvent) {
        if !handle(event) { super.keyDown(with: event) }
    }

    /// The system beeps then. The checks press keys that do nothing, too, and
    /// somebody may be sitting there.
    override func noResponder(for selector: Selector) {
        if !Script.isOn { super.noResponder(for: selector) }
    }

    /// One key for the whole review: to the end of a long change, then on.
    private func readOn(_ forward: Bool) {
        if let scrolled, scrolled.page(forward: forward) { return }
        // The guide beside it is at its end: on with the code.
        if isInGuide { makeFirstResponder(code) }
        if page == nil, isReading, code.page(forward: forward) { return }
        step(forward)
    }

    private func step(_ forward: Bool) {
        guard state?.stage == .review || state?.stage == .proposal else { return }
        code.flush()
        send(.step(forward: forward, sight: code.sight))
    }

    @objc func nextChange(_ s: Any?) { step(true) }
    @objc func previousChange(_ s: Any?) { step(false) }
    @objc func nextFile(_ s: Any?) { send(.stepFile(forward: true)) }
    @objc func previousFile(_ s: Any?) { send(.stepFile(forward: false)) }
    @objc func goBack(_ s: Any?) { code.flush(); send(.back) }
    @objc func goForward(_ s: Any?) { code.flush(); send(.forward) }
    /// Of the name that is selected.
    @objc func showDefinition(_ s: Any?) { if isText { code.followName(uses: false) } }
    @objc func showUses(_ s: Any?) { if isText { code.followName(uses: true) } }
    @objc func toggleOld(_ s: Any?) { code.flush(); send(.toggleOld(change: nil)) }
    @objc func toggleOldAll(_ s: Any?) { send(.toggleOldAll) }
    @objc func toggleBlock(_ s: Any?) { code.flush(); send(.toggleBlock(line: nil, sight: code.sight)) }
    @objc func toggleBlocks(_ s: Any?) { send(.toggleBlocks) }
    @objc func toggleFold(_ s: Any?) { send(.setFold(fold: !(state?.fold ?? false))) }
    @objc func toggleWrap(_ s: Any?) {
        guard isText, let o = state?.open, code.hasLongLines else { return }
        send(.setWrap(wrap: !o.wraps))
    }
    @objc func toggleAll(_ s: Any?) { send(.showAll(all: !(state?.all ?? false))) }
    @objc func toggleDone(_ s: Any?) { send(.showRead(read: !(state?.showRead ?? false))) }
    @objc func toggleRead(_ s: Any?) { if let o = state?.open, o.status != nil { send(.setRead(path: o.path, part: o.part, read: !o.read)) } }
    /// All that changed in the folder of the open file.
    @objc func toggleFolderRead(_ s: Any?) { if let o = state?.open, let f = o.folder { send(.setFolderRead(path: f, read: !o.folderRead)) } }
    @objc func toggleFolders(_ s: Any?) { send(.toggleFolders) }
    @objc func readAndNext(_ s: Any?) { state?.stage == .proposal ? send(.begin) : send(.readAndNext) }
    @objc func goToFile(_ s: Any?) { code.flush(); send(.paletteFiles) }
    /// The selected words, or those of the last time.
    @objc func findText(_ s: Any?) {
        code.flush()
        let words = code.selectedText.flatMap { $0.contains("\n") ? nil : $0.trimmingCharacters(in: .whitespaces) }
        send(.paletteText(text: words?.isEmpty == false ? words : nil))
    }
    @objc func chooseRange(_ s: Any?) { send(.palettePoints) }
    @objc func openRequest(_ s: Any?) {
        guard !Settings.accounts.isEmpty else { return begin(.address) }
        send(.paletteRequests(folders: AppDelegate.shared.folders))
    }
    @objc func showAccounts(_ s: Any?) { begin(Settings.accounts.isEmpty ? .address : .all) }
    @objc func getLatest(_ s: Any?) { send(.getLatest) }
    /// Beside the code, and away again; with nothing to stand beside, or no
    /// room for that, its page.
    @objc func showGuide(_ s: Any?) {
        guard state?.guided == true else { return }
        code.flush()
        send(isSplit ? .beside(on: false) : canDivide && state?.open != nil ? .beside(on: true) : .select(path: TreeRow.guide))
    }
    /// The list by the guide's blocks, or by files.
    @objc func toggleOrder(_ s: Any?) { if let s = state, s.guided { send(.byFiles(byFiles: s.byBlocks)) } }
    @objc func removeGuide(_ s: Any?) { if state?.guided == true { send(.clearGuide) } }
    /// What is written about the merge request itself.
    @objc func showTalk(_ s: Any?) { if state?.request != nil { send(.select(path: "")) } }
    @objc func showRequest(_ s: Any?) { state?.request.flatMap { URL(string: $0.link) }.map { AppDelegate.shared.openLink($0) } }
    private var canApprove: Bool { state?.approval.map { ($0.canApprove || $0.isMine) && !$0.isBusy } ?? false }
    @objc func approve(_ s: Any?) { if canApprove { send(.approve(yes: state?.approval?.isMine == false)) } }
    /// The box that is open, or one at the line that is read.
    @objc func comment(_ s: Any?) {
        if isTalking { return writing == nil ? send(.comment(old: false, line: 0)) : box.focus() }
        if code.selectedText == nil, state?.open?.comment != nil, !code.box.isHidden { return code.box.focus() }
        code.commentPlace.map(write)
    }

    private func write(at line: LineItem) {
        if let c = state?.open?.comment, c.at == line, c.reply == nil, !code.box.isHidden { code.box.focus() } else { send(.comment(old: line.old, line: line.line)) }
    }

    /// What can be done about a comment that isn't there.
    private func remedy(_ t: CommentTrouble) {
        switch t {
        case let .noAccount(address), let .denied(address), let .readOnly(address):
            // With the new token its place is asked for again.
            begin(.token(address)) { [weak self] in
                guard let self, let c = writing else { return }
                send(c.reply.map { t in c.edits.map { .edit(thread: t, note: $0) } ?? .reply(thread: t) } ?? .comment(old: c.at.old, line: c.at.line))
            }
        case .noVersion: getLatest(nil)
        case .unsure: showRequest(nil)
        case .unreachable, .noRequest, .noThread, .notThere, .newer, .notAllowed, .refused: break
        }
    }

    @objc func toggleSidebar(_ s: Any?) {
        Settings.isSidebarHidden.toggle()
        arrange(soft: true)
    }

    override func validateUserInterfaceItem(_ item: any NSValidatedUserInterfaceItem) -> Bool {
        let s = state, i = item as? NSMenuItem
        let has = s?.stage == .review || s?.stage == .proposal
        switch item.action {
        case #selector(toggleFold): i?.title = tr(s?.fold == true ? "Show Whole Files" : "Show Only Changes"); return isText
        case #selector(toggleWrap): i?.title = tr(s?.open?.wraps == false ? "Wrap Long Lines" : "Don’t Wrap Long Lines"); return isText && code.hasLongLines
        case #selector(toggleAll): i?.title = tr(s?.all == true ? "Hide Unchanged Files" : "Show Unchanged Files"); return has
        case #selector(toggleDone): i?.title = tr(s?.showRead == true ? "Hide Read Files" : "Show Read Files"); return has
        case #selector(toggleRead): i?.title = tr(s?.open?.read == true ? "Mark as Not Read" : "Mark as Read"); return isReading && s?.open?.status != nil
        case #selector(toggleFolderRead): i?.title = tr(s?.open?.folderRead == true ? "Mark the Folder as Not Read" : "Mark the Folder as Read"); return isReading && s?.open?.status != nil && s?.open?.folder != nil
        case #selector(toggleFolders): i?.title = tr(sidebar.isFolded ? "Expand All Folders" : "Collapse All Folders"); return has && sidebar.folders.isEnabled
        case #selector(toggleSidebar): i?.title = tr(Settings.isSidebarHidden ? "Show the List" : "Hide the List"); return !isBare
        case #selector(toggleOld), #selector(toggleOldAll), #selector(toggleBlock), #selector(toggleBlocks), #selector(find), #selector(findNext), #selector(findPrevious): return isText
        case #selector(goBack): return s?.canGoBack == true
        case #selector(goForward): return s?.canGoOn == true
        case #selector(showDefinition), #selector(showUses): return isText && code.hasName
        case #selector(readAndNext): return isReading || page != nil
        case #selector(showGuide): i?.title = tr(isSplit ? "Hide the Guide" : "Show the Guide"); return s?.guided == true
        case #selector(removeGuide): return s?.guided == true
        case #selector(toggleOrder): i?.title = tr(s?.byBlocks == true ? "Show the List by Files" : "Show the List by Blocks"); return s?.guided == true
        case #selector(getLatest), #selector(showRequest), #selector(showTalk): return s?.request != nil
        case #selector(approve): i?.title = tr(s?.approval?.isMine == true ? "Take Your Approval Back" : "Approve the Merge Request"); return canApprove
        case #selector(comment): i?.title = tr(isTalking ? "Comment on the Merge Request…" : "Comment on the Line…"); return isTalking || isText && s?.open?.takesComments == true
        case #selector(nextChange), #selector(previousChange), #selector(nextFile), #selector(previousFile), #selector(goToFile), #selector(findText), #selector(chooseRange): return has
        default: return super.validateUserInterfaceItem(item)
        }
    }

    private func menu(for r: TreeRow) -> NSMenu? {
        let m = NSMenu()
        if r.isTalk {
            m.add(tr("Open the Merge Request in the Browser")) { [weak self] in self?.showRequest(nil) }
            return m
        }
        if r.isGuide {
            addGuide(m)
            return m
        }
        if r.isBlock {
            m.add(tr(r.isRead ? "Mark the Block as Not Read" : "Mark the Block as Read")) { [weak self] in self?.send(.setFolderRead(path: r.path, read: !r.isRead)) }
            return m
        }
        if r.isFolder, r.isChanged {
            m.add(tr(r.isRead ? "Mark the Folder as Not Read" : "Mark the Folder as Read")) { [weak self] in self?.send(.setFolderRead(path: r.path, read: !r.isRead)) }
        } else if r.isChanged { m.add(tr(r.isRead ? "Mark as Not Read" : "Mark as Read")) { [weak self] in self?.send(.setRead(path: r.path, part: r.block.map(UInt32.init), read: !r.isRead)) } }
        addPaths(m, r.path)
        return m
    }

    private func addGuide(_ m: NSMenu) {
        if !isGuiding { m.add(tr(isSplit ? "Hide the Guide" : "Show the Guide")) { [weak self] in self?.showGuide(nil) } }
        m.add(tr(state?.byBlocks == true ? "Show the List by Files" : "Show the List by Blocks")) { [weak self] in self?.toggleOrder(nil) }
        m.add(tr("Remove the Guide")) { [weak self] in self?.removeGuide(nil) }
    }

    /// What can be done with all that is reviewed.
    private func moreMenu() -> NSMenu {
        let m = NSMenu()
        if state?.guided == true {
            addGuide(m)
            m.addItem(.separator())
        }
        if let a = state?.approval {
            if !a.others.isEmpty { m.addItem(NSMenuItem(title: tr("Approved by %@", a.others.joined(separator: ", ")), action: nil, keyEquivalent: "")) }
            if a.isMine || a.canApprove { m.add(tr(a.isMine ? "Take Your Approval Back" : "Approve the Merge Request"), isEnabled: !a.isBusy) { [weak self] in self?.approve(nil) } }
            if m.items.last.map({ !$0.isSeparatorItem }) ?? false { m.addItem(.separator()) }
        }
        if state?.request != nil {
            m.add(tr("Get the Latest Version of the Merge Request")) { [weak self] in self?.getLatest(nil) }
            m.add(tr("Open the Merge Request in the Browser")) { [weak self] in self?.showRequest(nil) }
            m.addItem(.separator())
        }
        m.add(tr("Choose What to Review…")) { [weak self] in self?.chooseRange(nil) }
        if let folder {
            let url = URL(filePath: folder)
            m.add(tr("Open in Another Program")) { NSWorkspace.shared.open(url) }
            m.add(tr("Show in Finder")) { NSWorkspace.shared.activateFileViewerSelecting([url]) }
        }
        return m
    }

    private func codeMenu(_ line: LineItem?, _ follow: ((_ uses: Bool) -> Void)?) -> NSMenu? {
        guard isReading, let o = state?.open else { return nil }
        let m = NSMenu()
        if let follow {
            m.add(tr("Go to the Definition")) { follow(false) }
            m.add(tr("Show Where It Is Used")) { follow(true) }
            m.addItem(.separator())
        }
        if code.selectedText != nil { m.add(tr("Copy")) { [weak self] in self?.code.copy(nil) } }
        if let line { m.add(tr("Comment on the Line…")) { [weak self] in self?.write(at: line) } }
        if o.current != nil { m.add(tr("Show or Hide the Old Code")) { [weak self] in self?.toggleOld(nil) } }
        if o.status != nil { m.add(tr(o.read ? "Mark as Not Read" : "Mark as Read")) { [weak self] in self?.toggleRead(nil) } }
        m.addItem(.separator())
        addPaths(m, o.path)
        return m
    }

    private func addPaths(_ m: NSMenu, _ path: String) {
        guard let folder else { return }
        m.add(tr("Copy the Path")) {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(path, forType: .string)
        }
        let url = URL(filePath: folder).appending(path: path)
        guard FileManager.default.fileExists(atPath: url.path) else { return }
        m.add(tr("Open in Another Program")) { NSWorkspace.shared.open(url) }
        m.add(tr("Show in Finder")) { NSWorkspace.shared.activateFileViewerSelecting([url]) }
    }

    // ----- find ------------------------------------------------------------------------------------------

    @objc func find(_ s: Any?) {
        guard isText else { return }
        finding = true
        if let t = code.selectedText, !t.contains("\n") { host.find.field.text.stringValue = t }
        host.showFind(true)
        host.find.field.focus()
        host.find.field.text.selectText(nil)
        search()
    }

    @objc func findNext(_ s: Any?) { finding ? step(match: 1) : find(s) }
    @objc func findPrevious(_ s: Any?) { finding ? step(match: -1) : find(s) }

    private func closeFind() {
        finding = false
        code.chooseMatch()
        (code.matches, code.match) = ([], nil)
        host.showFind(false)
        makeFirstResponder(reader)
    }

    /// `keep`: the text is another one, the screen isn't to move.
    private func search(keep: Bool = false) {
        guard let doc else { return }
        let n = doc.core.find(query: host.find.field.text.stringValue).numbers
        let found = stride(from: 0, to: n.count, by: 3).map { CodeView.Match(line: Int(n[$0]), start: Int(n[$0 + 1]), length: Int(n[$0 + 2])) }
        let top = Int(code.sight.top), first = found.firstIndex { $0.line >= top } ?? (found.isEmpty ? nil : 0)
        (code.match, code.matches) = (nil, found)
        if let first { keep ? (code.match = first) : show(match: first) }
        host.find.say(first, of: found.count)
    }

    private func step(match by: Int) {
        let n = code.matches.count
        guard n > 0 else { return }
        show(match: ((code.match ?? -1) + by + n) % n)
        host.find.say(code.match, of: n)
    }

    private func show(match i: Int) {
        // In a folded place it is shown when that has opened.
        let line = code.matches[i].line
        if code.column?.gap(with: line) != nil || code.column?.block(with: line) != nil { wantsMatch = i }
        code.show(match: i)
    }

    // ----- the end --------------------------------------------------------------------------------------------

    func windowWillClose(_ notification: Notification) {
        listener.window = nil
        let c = core!
        DispatchQueue.global().async { c.shutdown() }
        AppDelegate.shared.closed(self)
    }
}

private extension OpenItem {
    /// Nothing at the top.
    var folder: String? { path.lastIndex(of: "/").map { String(path[..<$0]) } }
}

extension NSMenu {
    func add(_ title: String, isEnabled: Bool = true, _ run: @escaping () -> Void) {
        let i = BlockItem(title: title, action: isEnabled ? #selector(BlockItem.fire) : nil, keyEquivalent: "")
        (i.target, i.run) = (i, run)
        addItem(i)
    }

    private final class BlockItem: NSMenuItem {
        var run: () -> Void = {}
        @objc func fire() { run() }
    }
}

/// The background, and everything on it.
private final class Root: DragStrip, Styled {
    var onLayout: () -> Void = {}
    var onDrop: (String) -> Void = { _ in }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        registerForDraggedTypes([.fileURL])
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() { layer?.backgroundColor = Look.now.background }

    override func layout() {
        super.layout()
        onLayout()
    }

    private func folder(_ i: NSDraggingInfo) -> String? {
        (i.draggingPasteboard.readObjects(forClasses: [NSURL.self]) as? [URL])?.first { $0.hasDirectoryPath }?.path
    }
    override func draggingEntered(_ sender: any NSDraggingInfo) -> NSDragOperation { folder(sender) == nil ? [] : .generic }
    override func performDragOperation(_ sender: any NSDraggingInfo) -> Bool {
        guard let f = folder(sender) else { return false }
        onDrop(f)
        return true
    }
}

/// Behind the palette: a click beside it closes it.
private final class Shield: NSView {
    var onPress: () -> Void = {}
    init() { super.init(frame: .zero); isHidden = true }
    required init?(coder: NSCoder) { fatalError() }
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) { onPress() }
    override func scrollWheel(with event: NSEvent) {}
}

/// The list, right on the background: what is reviewed, the files, a strip.
private final class Sidebar: DragStrip {
    let head = Head()
    let tree = TreeView()
    let all = IconButton("list.bullet.indent"), done = IconButton("checkmark.circle"), folders = IconButton("minus.square"), order = IconButton("map")
    /// Under the list, if there is something to say.
    let offer = Offer()
    var isOffering = false { didSet { if isOffering != oldValue { offer.isHidden = !isOffering; needsLayout = true } } }
    /// What changes something for others is in its menu, away from what only
    /// changes the list.
    let more = IconButton("ellipsis")
    /// Every folder in the list is closed.
    var isFolded: Bool { !tree.rows.contains { $0.isFolder && $0.isOpen } }
    private let read = Label("", .number, { $0.dim }, align: .right)
    /// What `read` says, the longest first.
    private var said = [""]
    /// In place of the files, when all of them are read.
    private let nothing = Label("", .row, { $0.dim })
    /// Kept free for the window's buttons.
    var room: CGFloat = 46 { didSet { if room != oldValue { needsLayout = true } } }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        for v in [head, more, tree, all, done, folders, order, read, nothing, offer] as [NSView] { addSubview(v) }
        (order.isHidden, offer.isHidden) = (true, true)
        nothing.stringValue = tr("Everything is read")
        nothing.isHidden = true
        more.name(tr("Show more actions"))
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ s: Snapshot) {
        head.show(s)
        all.isLit = s.all
        all.name(tr(s.all ? "Hide unchanged files" : "Show unchanged files"), "A")
        done.isLit = s.showRead
        done.name(tr(s.showRead ? "Hide read files" : "Show read files"), "⇧R")
        nothing.isHidden = !(s.changed > 0 && s.read == s.changed && tree.rows.allSatisfy(\.isPage))
        folders.isEnabled = tree.rows.contains(where: \.isFolder)
        folders.symbol = isFolded && folders.isEnabled ? "plus.square" : "minus.square"
        folders.name(tr(isFolded && folders.isEnabled ? "Expand all folders" : "Collapse all folders"), "E")
        (order.isHidden, order.isLit) = (!s.guided, s.byBlocks)
        order.name(tr(s.byBlocks ? "Show the list by files" : "Show the list by blocks"), "B")
        // The number is what matters: in a narrow list it stands alone.
        said = s.changed > 0 ? [tr("%lld of %lld read", Int(s.read), Int(s.changed)), tr("%lld of %lld", Int(s.read), Int(s.changed)), ""] : [""]
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let b = bounds, foot = Island.Row.foot, end = b.height - Island.Window.gap
        head.frame = NSRect(x: 0, y: room, width: b.width - Island.Button.step, height: Island.Row.tall)
        more.frame.origin = NSPoint(x: b.width - Island.Button.width, y: room + ((Island.Row.tall - Island.Button.height) / 2).rounded())
        let top = room + Island.Row.tall + 6
        let said = isOffering ? offer.fit(b.width) : 0
        offer.frame = NSRect(x: 0, y: end - foot - said, width: b.width, height: said)
        tree.frame = NSRect(x: 0, y: top, width: b.width, height: max(0, end - foot - said - top))
        nothing.frame = NSRect(x: 10, y: top + CGFloat(tree.rows.count) * Island.Row.height + (Island.Row.height - Island.Row.firstHeight) / 2, width: b.width - 20, height: Island.Row.firstHeight)
        all.frame.origin = NSPoint(x: 0, y: end - foot + 6)
        done.frame.origin = NSPoint(x: Island.Button.step, y: end - foot + 6)
        folders.frame.origin = NSPoint(x: 2 * Island.Button.step, y: end - foot + 6)
        order.frame.origin = NSPoint(x: 3 * Island.Button.step, y: end - foot + 6)
        let x = (order.isHidden ? 3 : 4) * Island.Button.step + 4
        for s in self.said {
            read.stringValue = s
            if read.wide <= b.width - x - Island.Row.count { break }
        }
        read.frame = NSRect(x: x, y: end - foot + 11, width: b.width - x - Island.Row.count, height: 16)
    }

    /// The folder, its branch, and from what to what.
    final class Head: Pressable {
        private let name = Label("", .rowStrong), branch = Label("", .row, { $0.dim }), range = Label("", .small, { $0.dim })

        init() {
            super.init(radius: Island.Radius.row)
            for v in [name, branch, range] { addSubview(v) }
            toolTip = tr("Choose from what to what")
        }

        required init?(coder: NSCoder) { fatalError() }

        func show(_ s: Snapshot) {
            (name.stringValue, branch.stringValue, range.stringValue) = (s.request.map { "!\($0.number)" } ?? s.name, s.request?.title ?? s.branch ?? "", RangeWords.short(s))
            let approved = s.approval.map { $0.others.count + ($0.isMine ? 1 : 0) } ?? 0
            if approved > 0 { range.stringValue += " · " + count("%lld approvals", approved) }
            setAccessibilityLabel("\(tr("Choose from what to what")): \(range.stringValue)")
            needsLayout = true
        }

        override func layout() {
            super.layout()
            let x: CGFloat = 10, w = bounds.width - 2 * x, n = min(name.wide, w)
            name.frame = NSRect(x: x, y: Island.Row.firstTop, width: n, height: Island.Row.firstHeight)
            branch.frame = NSRect(x: x + n + 6, y: Island.Row.firstTop, width: max(0, w - n - 6), height: Island.Row.firstHeight)
            branch.isHidden = w - n < 40
            range.frame = NSRect(x: x, y: Island.Row.secondTop, width: w, height: Island.Row.secondHeight)
        }
    }
}

/// One sentence under the list, and what can be answered to it.
private final class Offer: NSView {
    var onYes: () -> Void = {}, onNo: () -> Void = {}
    private let label = Label(tr("Claude Code can explain large changes"), .small, { $0.dim }, rows: 3)
    private let yes = WordButton(tr("Install the Skill…"), accent: true), no = WordButton(tr("Not Now"), accent: true)
    private static let x: CGFloat = 10

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: .zero)
        for v in [label, yes, no] as [NSView] { addSubview(v) }
        yes.onPress = { [weak self] in self?.onYes() }
        no.onPress = { [weak self] in self?.onNo() }
    }

    required init?(coder: NSCoder) { fatalError() }

    /// The two stand one under the other if the list is too narrow for both.
    private func isNarrow(_ width: CGFloat) -> Bool { yes.fit.width + no.fit.width > width - 4 }

    func fit(_ width: CGFloat) -> CGFloat { Island.Window.gap + label.high(width - 2 * Self.x) + (isNarrow(width) ? 2 : 1) * Island.Button.height + 2 }

    override func layout() {
        super.layout()
        let h = label.high(bounds.width - 2 * Self.x), y = Island.Window.gap + h + 2
        label.frame = NSRect(x: Self.x, y: Island.Window.gap, width: bounds.width - 2 * Self.x, height: h)
        // The words of the buttons begin under those of the sentence.
        yes.frame = NSRect(x: Self.x - Island.Window.gap, y: y, width: yes.fit.width, height: Island.Button.height)
        no.frame = isNarrow(bounds.width) ? NSRect(x: yes.frame.minX, y: yes.frame.maxY, width: no.fit.width, height: Island.Button.height) : NSRect(x: yes.frame.maxX, y: y, width: no.fit.width, height: Island.Button.height)
    }
}

/// The one card. Its bar says which file it is and what can be done with it.
private final class HostView: NSView, Styled {
    let bar = DragStrip()
    /// To where the reader was before.
    let leave = IconButton("chevron.left")
    let panel = IconButton("sidebar.left"), back = IconButton("chevron.up"), next = IconButton("chevron.down")
    let old = IconButton("clock.arrow.circlepath"), fold = IconButton("arrow.up.and.line.horizontal.and.arrow.down"), wrap = IconButton("arrow.left.and.right"), read = IconButton("circle")
    private let name = Label("", .rowStrong), place = Label("", .row, { $0.dim }), size = Label("", .number, { $0.dim }), number = Label("", .number, { $0.dim }, align: .right)
    /// Of the guide, when it stands beside the code.
    private let title = Label(tr("Guide"), .rowStrong)
    let close = IconButton("xmark")
    let find = FindStrip(), code = CodeView(), talk = TalkPage(), guide = GuidePage(), start = StartCard(), welcome = Welcome(), note = FileNote()
    private let edge = CALayer(), rule = CALayer()

    /// The guide has the whole card; or is to stand beside the code.
    private(set) var isGuideWhole = false, wantsGuide = false
    /// How wide it is there; 0: it isn't.
    var split: CGFloat = 0 { didSet { if split != oldValue { (needsLayout, bar.needsLayout) = (true, true) } } }
    /// Where the code begins.
    private var codeLeft: CGFloat { split > 0 ? split + Island.Stroke.line : 0 }
    /// Where the bar's first button stands.
    var left: CGFloat = Island.Button.edge { didSet { if left != oldValue { needsLayout = true } } }
    var hasPanel = false { didSet { panel.isHidden = !hasPanel } }
    var isEmpty = false
    /// The file isn't one of those that changed.
    private var isOther = false { didSet { if isOther != oldValue { name.colour = isOther ? { $0.dim } : { $0.text } } } }

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Island.Radius.host
        layer?.cornerCurve = .continuous
        layer?.masksToBounds = true
        for v in [code, note, talk, guide, find, start, welcome, bar] as [NSView] { addSubview(v) }
        for v in [panel, leave, title, close, name, place, size, number, back, next, old, fold, wrap, read] as [NSView] { bar.addSubview(v) }
        place.lineBreakMode = .byTruncatingMiddle
        for l in [rule, edge] {
            l.zPosition = 10
            layer?.addSublayer(l)
        }
        close.name(tr("Hide the guide"), "⇧B")
        // With all of a line seen there is nothing to wrap.
        code.onFit = { [weak self] in if let self { wrap.isEnabled = code.hasLongLines } }
        panel.name(tr("Show or hide the list"), "⌃⌘S")
        leave.name(tr("Go back"), "⌘[")
        leave.isHidden = true
        back.name(tr("Show the previous change"), "K")
        next.name(tr("Show the next change"), "J")
        (start.isHidden, note.isHidden, talk.isHidden, guide.isHidden) = (true, true, true, true)
        restyle()
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() {
        layer?.backgroundColor = Look.now.host
        Motion.still {
            (edge.borderColor, edge.borderWidth, edge.cornerRadius, edge.cornerCurve) = (Look.now.line, Island.Stroke.line, Island.Radius.host, .continuous)
            rule.backgroundColor = Look.now.line
        }
    }

    func set(stage: Stage) {
        Motion.show(start, stage == .proposal || isEmpty)
        Motion.show(welcome, stage == .empty || stage == .failed)
    }

    private var showsGuide: Bool { isGuideWhole || split > 0 }
    private var isTurning = false

    /// The window may have no room for it any more, or has it again.
    func seeGuide() { if !isTurning { Motion.show(guide, showsGuide) } }

    /// The guide comes, goes, or makes room for the code. `place` gives the
    /// panels their widths.
    func turn(whole: Bool, beside: Bool, place: () -> Void) {
        let was = (isWhole: isGuideWhole, isSplit: split > 0, code: codeLeft, text: guide.left, name: name.frame.minX)
        (isGuideWhole, wantsGuide, needsLayout, isTurning) = (whole, beside, true, true)
        place()
        isTurning = false
        layoutSubtreeIfNeeded()
        let code = [code, note, find].compactMap(\.layer), names = [name, self.place, size].compactMap(\.layer), delta = was.code - codeLeft
        guard !was.isWhole, !isGuideWhole, delta != 0, let panel = guide.layer else {
            _ = guide.layer.flatMap(Motion.stay)
            Motion.show(guide, showsGuide)
            // The page is there before and after: only its column moves.
            if was.isWhole || was.isSplit, showsGuide { guide.move(from: was.text) }
            if was.isWhole, split > 0 { (code + names + [rule]).forEach { Motion.fadeIn($0) } }
            return
        }
        // Beside the code it is a panel, and slides in and out with it.
        code.forEach { Motion.move($0, "position.x", from: delta) }
        names.forEach { Motion.move($0, "position.x", from: was.name - name.frame.minX) }
        Motion.move(rule, "position.x", from: delta)
        if split > 0 {
            guide.isHidden = false
            Motion.still { panel.opacity = 1 }
            Motion.move(panel, "position.x", from: Motion.stay(panel) ?? delta)
            [title, close].compactMap(\.layer).forEach { Motion.fadeIn($0) }
        } else {
            Motion.leave(panel, "position.x", by: -delta) { [weak self] in if let self, !showsGuide { guide.isHidden = true } }
        }
    }

    func show(_ d: Doc?, _ s: Snapshot) {
        let o = s.stage == .review ? s.open : nil, isChanged = o?.status != nil
        let isTalking = s.stage == .review && s.talk != nil, isPage = isTalking || s.stage == .review && s.guiding
        for v in [back, next] { v.isHidden = o == nil && !isPage }
        for v in [fold, wrap] { v.isHidden = o == nil }
        (leave.isHidden, leave.isEnabled) = (o == nil && !isPage, s.canGoBack)
        // A page is before all changes.
        back.isEnabled = !isPage
        old.isHidden = o == nil || !isChanged
        read.isHidden = old.isHidden
        guard let o else {
            for l in [name, place, size, number] { l.stringValue = "" }
            if isPage { name.stringValue = tr(isTalking ? "Discussion" : "Guide") }
            isOther = false
            (name.toolTip, place.toolTip) = (nil, nil)
            note.isHidden = true
            needsLayout = true
            bar.needsLayout = true
            return
        }
        let parts = o.path.split(separator: "/")
        name.stringValue = parts.last.map(String.init) ?? o.path
        let folder = parts.dropLast().joined(separator: "/")
        place.stringValue = o.oldPath.map { tr("was %@", $0) } ?? folder
        (name.toolTip, place.toolTip) = (o.path, o.path)
        size.stringValue = says(d, o)
        isOther = !isChanged
        number.stringValue = o.changes > 0 && isChanged ? tr("%lld of %lld", max(1, Int(o.nth)), Int(o.changes)) : ""
        let isOpen = o.current.map { o.old.contains($0) } ?? false
        (old.isOn, fold.isOn) = (isOpen && d?.isGone == false, s.fold)
        old.isEnabled = d.map { d in o.current.map { Int($0) < d.changes.count && !d.changes[Int($0)].old.isEmpty && !d.isGone } ?? false } ?? false
        old.name(tr(isOpen ? "Hide the old code" : "Show the old code"), "O")
        fold.isEnabled = !(d?.changes.isEmpty ?? true)
        fold.name(tr(s.fold ? "Show whole files" : "Show only changes"), "F")
        (wrap.isOn, wrap.isEnabled) = (!o.wraps, d != nil && code.hasLongLines)
        wrap.name(tr(o.wraps ? "Don’t wrap long lines" : "Wrap long lines"), "W")
        (read.symbol, read.isLit) = (o.read ? "checkmark.circle.fill" : "circle", o.read)
        read.name(tr(o.read ? "Mark as not read" : "Mark as read"), "R")
        let words = d.flatMap { FileNote.words($0, isChanged: isChanged) }
        if let words { note.show(words) }
        note.isHidden = words == nil
        needsLayout = true
        bar.needsLayout = true
    }

    private func says(_ d: Doc?, _ o: OpenItem) -> String {
        // It is here only to be looked at.
        if o.status == nil { return tr("not changed") }
        guard let d else { return "" }
        if o.status == .deleted { return tr("deleted") }
        if o.added + o.removed == 0 {
            switch d.note {
            case .lineBreaks: return tr("only the line breaks changed")
            case .sameText: return tr(o.oldPath == nil ? "only the permissions changed" : "only the name changed")
            case .none: return ""
            }
        }
        return Words.size(Int(o.added), Int(o.removed))
    }

    func showFind(_ on: Bool) {
        guard find.isHidden == on else { return }
        find.isHidden = !on
        code.topMoves = on ? Island.Find.bar : -Island.Find.bar
        code.needsLayout = true
        needsLayout = true
        layoutSubtreeIfNeeded()
    }

    override func layout() {
        super.layout()
        let b = bounds, h = Island.Window.bar, y = Island.Window.barTop
        guard b.width > 0 else { return }
        CATransaction.begin()
        if !NSAnimationContext.current.allowsImplicitAnimation { CATransaction.setDisableActions(true) }
        edge.frame = b
        // Without a guide it is just outside.
        rule.frame = CGRect(x: codeLeft - Island.Stroke.line, y: 0, width: Island.Stroke.line, height: b.height)
        CATransaction.commit()
        bar.frame = NSRect(x: 0, y: 0, width: b.width, height: h)
        panel.frame.origin = NSPoint(x: left, y: y)
        var right = b.width - Island.Button.edge
        for (v, gap) in [(read, 2), (wrap, 2), (fold, 2), (old, 14), (next, 2), (back, 6)] as [(IconButton, CGFloat)] where !v.isHidden {
            right -= Island.Button.width
            v.frame.origin = NSPoint(x: right, y: y)
            right -= gap
        }
        let n = number.wide
        number.frame = NSRect(x: right - n, y: 11, width: n, height: 16)
        right -= n + 16
        // The name first, then what changed, and the folder if there is room.
        var x = left + (hasPanel ? Island.Button.step : 0)
        if !leave.isHidden {
            leave.frame.origin = NSPoint(x: x, y: y)
            x += Island.Button.step
        }
        x += 6
        (title.isHidden, close.isHidden) = (split == 0, split == 0)
        if split > 0 {
            close.frame.origin = NSPoint(x: split - Island.Button.edge - Island.Button.width, y: y)
            title.frame = NSRect(x: x, y: 10, width: min(title.wide, max(0, close.frame.minX - x)), height: 18)
            x = codeLeft + Island.Button.edge + 6
        }
        let named = min(name.wide, max(0, right - x))
        name.frame = NSRect(x: x, y: 10, width: named, height: 18)
        x += named + 10
        let sum = size.wide <= right - x ? size.wide : 0
        let room = max(0, right - x - (sum > 0 ? sum + 10 : 0)), folder = room > 50 ? min(place.wide, room) : 0
        place.frame = NSRect(x: x, y: 10, width: folder, height: 18)
        if folder > 0 { x += folder + 10 }
        size.frame = NSRect(x: x, y: 11, width: sum, height: 16)
        let strip = find.isHidden ? 0 : Island.Find.bar
        find.frame = NSRect(x: codeLeft, y: h, width: b.width - codeLeft, height: Island.Find.bar)
        code.frame = NSRect(x: codeLeft, y: h + strip, width: b.width - codeLeft, height: b.height - h - strip)
        note.frame = code.frame
        for v in [start, welcome, talk] as [NSView] { v.frame = NSRect(x: 0, y: h, width: b.width, height: b.height - h) }
        // While it goes it stays as it was.
        guide.isAway = !showsGuide
        if showsGuide { guide.frame = NSRect(x: 0, y: h, width: isGuideWhole ? b.width : split, height: b.height - h) }
    }
}
