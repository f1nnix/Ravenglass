// A run without a person: `RAVENGLASS_SCRIPT=file` does what the file says
// with real events, one command in a line, and prints what came of it.
// macos/check.sh runs the ones in macos/Scripts. With a script the program
// keeps nothing of the user's: RAVENGLASS_SUPPORT has to be given too.
//
//   open PATH              open a folder, wait for the list
//   again                  quit and open the same folder anew
//   key [shift+…]NAME …    press keys: space, return, esc, up, a…z, [ ]
//   type TEXT              type into the field that has the keyboard
//   click X Y [N]          N times; also: drag X Y X Y, point X Y, wheel X Y D
//   follow X Y             a click with ⌘ held; hold-point X Y: only the
//                          pointer, with ⌘. `expect follows …`: what it leads from;
//                          let-go: ⌘ is up
//   press NAME             click in the middle of the button called so
//   buttons                every button that is seen gets the clicks on it
//   menu X Y               the menu of what is there; a button's is asked for
//                          with press. `expect menu …`: what is in it
//   pick TITLE             an item of that menu
//   link WORDS             a click on the link that is written so
//   tell WORDS…            `ravenglass WORDS…` about this folder, as an agent
//                          runs it. `expect said …`: the first line of what it
//                          answered, `answer …`: all of it, `ended …`: its code
//   allow / refuse         what is answered when the program asks something;
//                          `expect asked …`: what it asked
//   panel                  the system's open panel is here; cancel it
//   choose PATH            from now on it isn't asked: this is the answer
//   front                  the program is in front again
//   window N               go on in the N-th window; the first is 1
//   roll X Y D N           the wheel N times, 8 ms apart
//   aside X Y D N          the same to the side
//   do ACTION [TITLE]      an item of the menu: find:, toggleSidebar: …
//   cannot ACTION          that item is disabled now
//   run COMMAND            in the folder: what the agent would do
//   wait [MS]              till everything stands still, or so long
//   until WHAT VALUE       changed 3, read 1, path a.swift, current 2, doc new
//   hold / held            remember where the rows are / nothing has moved:
//                          `held tree`, `held code`, `held line N`; on the
//                          page of a merge request `held talk`, or only its
//                          `head`, its `box`, the N-th of its threads
//   expect WHAT VALUE      as `until`, but now; also: selected TEXT, text TEXT
//   shot NAME              a picture of the window
//   size W H, theme ID, light light|dark, scale POINTS
//   motion always|system|off
//   time NAME COMMAND…     how long the command takes till it is drawn
//   arrive PATH COMMAND…   how long it takes till this file is drawn
//   frames NAME COMMAND…   how long the main thread was busy for each frame

import AppKit
import Islands
import RavenglassRust

@MainActor final class Script {
    nonisolated static let file = ProcessInfo.processInfo.environment["RAVENGLASS_SCRIPT"]
    nonisolated static var isOn: Bool { file != nil }
    private static var running: Script?
    /// The keys that are held; a script's own, whoever sits there.
    static var keys: NSEvent.ModifierFlags { isOn ? held : NSEvent.modifierFlags }
    private static var held: NSEvent.ModifierFlags = []
    /// The menu that would be on the screen: the system's waits for a person.
    static var menu: NSMenu?

    private var window: ReviewWindow
    private let folder: String
    private var failed = 0
    private var line = "" { didSet { watchdog(line) } }
    private var limit: DispatchSourceTimer?
    private var tree: [String: CGFloat] = [:], code: [RowKey: CGFloat] = [:], talk: [String: CGFloat] = [:], words: (String, CGFloat?) = ("", nil)
    private var document: UInt64 = 0
    private var takes = 0
    private var isTimed = false
    private var link = ""
    private var answer = "", ended = "", asked = "", isAllowed = false

    static func begin() -> Bool {
        guard let file, let text = try? String(contentsOfFile: file, encoding: .utf8) else { return isOn }
        guard ProcessInfo.processInfo.environment["RAVENGLASS_SUPPORT"] != nil else {
            print("RAVENGLASS_SUPPORT isn't given")
            exit(2)
        }
        let s = Script(folder: ProcessInfo.processInfo.environment["RAVENGLASS_SHOTS"] ?? NSTemporaryDirectory())
        running = s
        // What was said has to be seen even if it never comes to an end.
        setvbuf(stdout, nil, _IOLBF, 0)
        Task { await s.run(text) }
        return true
    }

    private init(folder: String) {
        self.folder = folder
        window = AppDelegate.shared.newWindow()
        show()
    }

    private func show() {
        AppDelegate.shared.openLink = { [weak self] in self?.link = $0.absoluteString }
        AppDelegate.shared.ask = { [weak self] title, text, verb in
            self?.asked = ([title] + text.split(separator: "\n").map(String.init)).joined(separator: "|")
            return verb != nil && self?.isAllowed == true
        }
        window.setFrame(NSRect(x: 80, y: 80, width: 1180, height: 780), display: true)
        window.orderFrontRegardless()
        window.onTake = { [weak self] in self?.takes += 1 }
    }

    private func run(_ text: String) async {
        for l in text.split(separator: "\n") {
            line = l.trimmingCharacters(in: .whitespaces)
            if line.isEmpty || line.hasPrefix("#") { continue }
            await perform(line)
        }
        print(failed == 0 ? "ok" : "FAILED: \(failed)")
        window.core.shutdown()
        fflush(stdout)
        exit(failed == 0 ? 0 : 1)
    }

    /// A step that never ends, a panel that nobody closes: say which it was.
    private func watchdog(_ line: String) {
        limit?.cancel()
        let t = DispatchSource.makeTimerSource(queue: .global())
        t.schedule(deadline: .now() + 20)
        t.setEventHandler {
            print("  STUCK `\(line)`")
            exit(1)
        }
        t.resume()
        limit = t
    }

    private func check(_ ok: Bool, _ what: @autoclosure () -> String) {
        guard !ok else { return }
        failed += 1
        print("  WRONG `\(line)`: \(what())")
    }

    private func perform(_ l: String) async {
        let words = l.split(separator: " ").map(String.init), rest = l.split(separator: " ", maxSplits: 1).dropFirst().first.map(String.init) ?? ""
        let n = words.compactMap(Double.init).map { CGFloat($0) }
        switch words[0] {
        case "open":
            window.open(rest)
            await until("stage") { !$0.loading && ($0.stage == .proposal || $0.stage == .review) || $0.stage == .failed }
            await settle()
        case "again":
            let path = window.folder ?? ""
            window.core.shutdown()
            window.orderOut(nil)
            AppDelegate.shared.closed(window)
            window = AppDelegate.shared.newWindow()
            show()
            await perform("open \(path)")
        case "window":
            let i = Int(n.first ?? 1) - 1
            let ok = await until("a window") { _ in AppDelegate.shared.windows.count > i }
            guard ok else { return check(false, "there are \(AppDelegate.shared.windows.count)") }
            window = AppDelegate.shared.windows[i]
            show()
            await settle()
        case "front":
            AppDelegate.shared.applicationDidBecomeActive(Notification(name: NSApplication.didBecomeActiveNotification))
            await settle()
        case "key": for k in words.dropFirst() { press(k); await turn() }
        case "type":
            if let e = window.firstResponder as? NSTextView { e.insertText(rest, replacementRange: NSRange(location: NSNotFound, length: 0)) }
            await settle()
        case "click": for i in 1...max(1, n.count > 2 ? Int(n[2]) : 1) { await click(n[0], n[1], i) }
        case "press":
            guard let b = buttons.first(where: { $0.accessibilityLabel() == rest }) else { return check(false, "there are \(buttons.map { $0.accessibilityLabel() ?? "?" })") }
            let r = b.convert(b.bounds, to: nil)
            await click(r.midX, window.frame.height - r.midY, 1)
            await settle()
        case "buttons":
            // Its middle, and near its ends. Asked of the whole window: the
            // system's title bar lies over what we draw.
            // Those that are scrolled away are under what they are scrolled under.
            for b in buttons where b.visibleRect.contains(NSPoint(x: b.bounds.midX, y: b.bounds.midY)) {
                for x in [0.1, 0.5, 0.9] {
                    let p = b.convert(NSPoint(x: b.bounds.width * x, y: b.bounds.midY), to: nil), v = window.contentView?.superview?.hitTest(p)
                    check(v === b, "\(b.accessibilityLabel() ?? "?") is under \(v.map { "\(type(of: $0))" } ?? "nothing")")
                }
            }
        case "menu":
            let p = NSPoint(x: n[0], y: window.frame.height - n[1]), e = NSEvent.mouseEvent(with: .rightMouseDown, location: p, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
            Self.menu = e.flatMap { e in window.contentView?.superview?.hitTest(p)?.menu(for: e) }
            check(Self.menu != nil, "there is none")
        case "pick":
            guard let m = Self.menu, let i = m.items.firstIndex(where: { $0.title == rest }) else { return check(false, "there are \(value("menu"))") }
            m.update()
            check(m.items[i].isEnabled, "it is disabled")
            m.performActionForItem(at: i)
            Self.menu = nil
            await settle()
        case "panel":
            let begin = CACurrentMediaTime()
            while !(NSApp.modalWindow is NSOpenPanel), CACurrentMediaTime() - begin < 5 { await turn() }
            guard let p = NSApp.modalWindow as? NSOpenPanel else { return check(false, "there is no panel") }
            try? await Task.sleep(for: .milliseconds(500))
            check(p.isVisible, "the panel isn't seen")
            p.cancel(nil)
            await settle()
        case "link":
            func texts(_ v: NSView) -> [ThreadText] { v.isHidden || v.visibleRect.isEmpty ? [] : (v as? ThreadText).map { [$0] } ?? v.subviews.flatMap(texts) }
            guard let p = window.contentView.map(texts)?.lazy.compactMap({ $0.link(rest) }).first else { return check(false, "there is none") }
            await click(p.x, p.y, 1)
            await settle()
        case "tell": await tell(Array(words.dropFirst()))
        case "allow": isAllowed = true
        case "refuse": isAllowed = false
        case "choose": AppDelegate.shared.chooseFolders = { [URL(filePath: rest)] }
        case "drag":
            mouse(.leftMouseDown, n[0], n[1], 1)
            for i in 1...8 { mouse(.leftMouseDragged, n[0] + (n[2] - n[0]) * CGFloat(i) / 8, n[1] + (n[3] - n[1]) * CGFloat(i) / 8, 1) }
            mouse(.leftMouseUp, n[2], n[3], 1)
            await heard()
        case "point": mouse(.mouseMoved, n[0], n[1], 0)
        case "hold-point", "follow":
            Self.held = .command
            mouse(.mouseMoved, n[0], n[1], 0)
            if words[0] == "follow" {
                await click(n[0], n[1], 1)
                Self.held = []
                await settle()
            }
        case "let-go":
            Self.held = []
            window.code.heldKeysChanged()
        case "wheel": wheel(n[0], n[1], n[2])
        case "roll":
            for _ in 0..<Int(n[3]) { wheel(n[0], n[1], n[2]); try? await Task.sleep(for: .milliseconds(8)) }
        case "aside":
            for _ in 0..<Int(n[3]) { wheel(n[0], n[1], 0, n[2]); try? await Task.sleep(for: .milliseconds(8)) }
        case "do": choose(words[1], title: words.dropFirst(2).joined(separator: " "))
        case "cannot":
            guard let menu = NSApp.mainMenu else { return }
            let all = menu.items.flatMap { $0.submenu?.items ?? [] }
            let i = all.first { $0.action == Selector(words[1]) }
            i?.target = window
            i?.menu?.update()
            check(i?.isEnabled == false, "it can be chosen")
            i?.target = nil
        case "run":
            let p = Process()
            (p.executableURL, p.arguments) = (URL(filePath: "/bin/sh"), ["-c", rest])
            p.currentDirectoryURL = window.folder.map { URL(filePath: $0) }
            try? p.run()
            p.waitUntilExit()
            check(p.terminationStatus == 0, "it ended with \(p.terminationStatus)")
        case "wait": if let ms = n.first { try? await Task.sleep(for: .milliseconds(Int(ms))) } else { await settle() }
        case "until":
            let ok = await until(rest) { [self] _ in value(words[1]) == words.dropFirst(2).joined(separator: " ") || (words[1] == "doc" && window.code.doc?.id != document) }
            check(ok, "it is \(value(words[1]))")
            document = window.code.doc?.id ?? 0
        case "expect":
            let wanted = words.dropFirst(2).joined(separator: " "), is_ = value(words[1]).trimmingCharacters(in: .whitespaces)
            check(is_ == wanted, "it is \(is_)")
        case "hold": (tree, code, talk, document) = (window.tree.picture, seen, window.talk.picture, window.code.doc?.id ?? 0)
            // `hold guide some words`: where they are on the guide's page.
            if words.count > 2 { self.words = (words.dropFirst(2).joined(separator: " "), window.guidePage.seen(words.dropFirst(2).joined(separator: " "))) }
        case "held": held(words)
        case "shot":
            await settle()
            let p = Process()
            (p.executableURL, p.arguments) = (URL(filePath: "/usr/sbin/screencapture"), ["-x", "-o", "-l\(window.windowNumber)", "\(folder)/\(words[1]).png"])
            try? p.run()
            p.waitUntilExit()
        case "size": window.setContentSize(NSSize(width: n[0], height: n[1])); await settle()
        case "theme": Island.Theme.all.first { $0.id == words[1] }.map { Look.now = Look(theme: $0, isDark: Look.now.isDark); window.restyle() }
        case "light":
            window.appearance = NSAppearance(named: words[1] == "dark" ? .darkAqua : .aqua)
            Look.now = Look(theme: Look.now.theme, isDark: words[1] == "dark")
            window.restyle()
        case "motion": Settings.movement = Settings.Movement(rawValue: words[1]) ?? .always
        case "time", "arrive":
            let t = CACurrentMediaTime(), before = takes
            let isThere = { [self] in words[0] == "time" ? takes != before : value("path") == words[1] }
            isTimed = true
            await perform(words.dropFirst(2).joined(separator: " "))
            while !isThere(), CACurrentMediaTime() - t < 5 { await turn() }
            CATransaction.flush()
            isTimed = false
            print(String(format: "  %@: %.1f ms", words[1], (CACurrentMediaTime() - t) * 1000))
        case "frames": await frames(words[1], words.dropFirst(2).joined(separator: " "))
        case "print": print("  \(rest): \(rest.split(separator: " ").map { value(String($0)) }.joined(separator: ", "))")
        default: check(false, "no such command")
        }
    }

    /// The command itself, in a process of its own. The main thread goes on:
    /// the answer comes from it.
    private func tell(_ words: [String]) async {
        let folder = window.folder ?? NSTemporaryDirectory()
        let (text, code) = await Task.detached { () -> (String, Int32) in
            let p = Process(), out = Pipe()
            (p.executableURL, p.arguments, p.standardOutput, p.standardError) = (URL(filePath: AppDelegate.helper), words, out, out)
            p.currentDirectoryURL = URL(filePath: folder)
            guard (try? p.run()) != nil else { return ("it can't be run", -1) }
            let data = out.fileHandleForReading.readDataToEndOfFile()
            p.waitUntilExit()
            return (String(decoding: data, as: UTF8.self), p.terminationStatus)
        }.value
        (answer, ended) = (text.trimmingCharacters(in: .newlines), "\(code)")
        await settle()
    }

    /// Through the menu, as the user does: the item has to be there, to be
    /// enabled, and to be called what it is called.
    private func choose(_ action: String, title: String) {
        func find(_ m: NSMenu) -> NSMenuItem? {
            for i in m.items {
                if i.action == Selector(action) { return i }
                if let found = i.submenu.flatMap(find) { return found }
            }
            return nil
        }
        guard let i = NSApp.mainMenu.flatMap(find), let menu = i.menu else { return check(false, "it isn't in the menu") }
        // The program isn't in front, so the system wouldn't find the window.
        let was = i.target
        if was == nil { i.target = window }
        defer { i.target = was }
        menu.update()
        check(title.isEmpty || i.title == title, "it is called \(i.title)")
        check(i.isEnabled, "it is disabled")
        guard i.isEnabled else { return }
        // This window, not the one in front; what it can't do is the program's.
        if !window.tryToPerform(Selector(action), with: i), let was { NSApp.sendAction(Selector(action), to: was, from: i) }
    }

    private func value(_ what: String) -> String {
        let s = window.state, o = s?.open, c = window.writing, threads = o?.threads ?? s?.talk?.threads ?? []
        return switch what {
        case "stage": "\(s?.stage ?? .empty)"
        case "changed": "\(s?.changed ?? 0)"
        case "read": "\(s?.read ?? 0)"
        case "path": o?.path ?? ""
        case "current": o?.current.map(String.init) ?? ""
        case "old": o.map { $0.old.map(String.init).joined(separator: ",") } ?? ""
        case "fold": "\(s?.fold ?? false)"
        case "wraps": "\(o?.wraps ?? true)"
        case "aside": "\(Int(window.code.scroll.aside.rounded()))"
        case "closed": o.map { $0.closed.map(String.init).joined(separator: ",") } ?? ""
        case "all": "\(s?.all ?? false)"
        case "shows": "\(s?.showRead ?? false)"
        // Below 0: empty room over the first row.
        case "list": "\(Int(window.tree.scroll.offset.rounded()))"
        case "rows": "\(window.tree.rows.count)"
        case "guided": "\(s?.guided ?? false)"
        case "by-blocks": "\(s?.byBlocks ?? false)"
        // The page of the guide, if it is on the screen.
        case "split": "\(window.isSplit)"
        case "guide-width": "\(Int(window.guidePage.frame.width))"
        case "keys": window.isInGuide ? "guide" : "code"
        case "guide": window.isGuiding || window.isSplit ? window.guidePage.says.replacingOccurrences(of: "\n", with: "|") : ""
        case "guide-offset": "\(Int(window.guidePage.scroll.offset.rounded()))"
        // The rows of the blocks: open or not, the title, lines left.
        case "blocks": window.tree.rows.filter(\.isBlock).map { "\($0.isOpen ? "-" : "+") \($0.name) \($0.isRead ? "read" : "\($0.added)")\($0.isAgain ? " changed" : "")" }.joined(separator: ", ")
        // The lines that are selected, as the command says it.
        case "lines-selected": window.code.selectedLines ?? ""
        // What the bar says of the open file's changes.
        case "bar-size": o.map { Words.size(Int($0.added), Int($0.removed)) } ?? ""
        case "part": o?.part.map(String.init) ?? ""
        case "count": o.map { "\($0.nth) of \($0.changes)" } ?? ""
        case "folded": window.code.foldedWords.joined(separator: ", ")
        case "offers": "\(window.isOffering)"
        case "said": answer.components(separatedBy: "\n")[0].split(separator: " ").joined(separator: " ")
        case "answer": answer.replacingOccurrences(of: "\n", with: "|").split(separator: " ").joined(separator: " ")
        case "ended": ended
        case "asked": asked
        case "files": window.tree.rows.filter { !$0.isFolder && !$0.isPage }.map(\.path).joined(separator: " ")
        case "selected": window.code.selectedText ?? ""
        case "text": window.code.doc.map { d in (0..<min(d.new.count, 1)).map(d.new.string).joined() } ?? ""
        case "top": "\(window.code.sight.top)"
        // Below 0: empty room over the first line.
        case "offset": "\(Int(window.code.scroll.offset.rounded()))"
        case "palette":
            switch s?.palette?.kind {
            case .files: "files"
            case .text: "text"
            case .definitions: "definitions"
            case .uses: "uses"
            case .notDefined: "not-defined"
            case .points: s?.palette?.from == nil ? "points" : "second"
            case .requests: "requests"
            case nil: ""
            }
        // What git said is on the lines below.
        case "says": window.paletteSays.components(separatedBy: "\n")[0]
        case "scope": s?.palette.map { $0.onlyChanged ? "changed" : "all" } ?? ""
        case "query": s?.palette?.query ?? ""
        case "follows": window.code.linkText
        case "back": "\(s?.canGoBack ?? false)"
        case "forward": "\(s?.canGoOn ?? false)"
        case "status": o.map { o in o.status.map { "\($0)" } ?? "not changed" } ?? ""
        case "lines": window.paletteLines.joined(separator: ", ")
        case "toast": window.toastSays
        case "title": window.title
        // The box under a line: what is typed, what stands in it before that,
        // what is said about it, which line it is under.
        case "comment": c == nil ? "" : window.box.typed.replacingOccurrences(of: "\n", with: "|")
        case "hint": c == nil ? "" : window.box.hinted
        case "comment-says": c == nil ? "" : window.box.says
        case "comment-at": c.map { "\($0.at.old ? "old " : "")\($0.at.line)" } ?? ""
        case "drafts": o?.drafts.map { "\($0.old ? "old " : "")\($0.line)" }.joined(separator: ",") ?? ""
        // Threads of the file: the line, who says what; and the files with some.
        case "threads": threads.map { t in "\(t.at.old ? "old " : "")\(t.at.line)\(t.remark.map { " \($0)" } ?? "")\(t.isResolved ? " resolved" : "")\(t.isUnfolded ? "" : " folded") " + t.notes.map { "\($0.author): \($0.text.replacingOccurrences(of: "\n", with: "|"))" }.joined(separator: " / ") }.joined(separator: "; ")
        // As they are read on the screen.
        case "thread-says": (window.isTalking ? window.talk.threadsSay : window.code.threads.values.filter { !$0.isHidden }.sorted { $0.frame.minY < $1.frame.minY }.map(\.says)).joined(separator: "; ").replacingOccurrences(of: "\n", with: "|").split(separator: " ").joined(separator: " ")
        // The page of the merge request: what is over the threads, whether the
        // list has something new for it, and where it is scrolled to.
        case "talk": window.isTalking ? window.talk.says.replacingOccurrences(of: "\n", with: "|").replacingOccurrences(of: "\t", with: " ").replacingOccurrences(of: "\u{A0}", with: "").split(separator: " ").joined(separator: " ") : ""
        case "news": "\(window.tree.rows.first { $0.isTalk }?.isAgain ?? false)"
        case "talk-offset": "\(Int(window.talk.scroll.offset.rounded()))"
        // The menu that was asked for last; what can't be chosen in brackets.
        case "menu": Self.menu.map { m in m.update(); return m.items.map { $0.isSeparatorItem ? "-" : $0.isEnabled ? $0.title : "(\($0.title))" }.joined(separator: ", ") } ?? ""
        case "approval": s?.approval.map { a in ([a.isMine ? "mine" : a.canApprove ? "can" : "cannot"] + a.others).joined(separator: ", ") } ?? ""
        case "chosen": (window.firstResponder as? NSTextView).map { ($0.string as NSString).substring(with: $0.selectedRange()) } ?? ""
        case "bubbles": window.tree.rows.filter { $0.threads > 0 || $0.isWritten }.map { "\($0.name) \($0.threads)\($0.isWritten ? " written" : "")" }.joined(separator: ", ")
        case "writing": "\(window.box.hasFocus)"
        case "folder": window.folder ?? ""
        case "windows": "\(AppDelegate.shared.windows.count)"
        // Files that changed since they were read.
        case "again": window.tree.rows.filter { $0.isAgain && !$0.isFolder && !$0.isPage }.map(\.name).joined(separator: " ")
        case "link": link
        case "copies": Settings.copies.joined(separator: " ")
        case "accounts": Settings.accounts.map { "\($0.user)" }.joined(separator: " ")
        case "sidebar": "\(!Settings.isSidebarHidden)"
        case "finding": "\(window.finding)"
        case "from": "\(s?.from?.kind ?? .now)"
        case "age":
            {
                var p = kinfo_proc(), n = MemoryLayout<kinfo_proc>.size, name = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
                sysctl(&name, 4, &p, &n, nil, 0)
                let t = p.kp_proc.p_starttime
                return String(format: "%.0f ms", (Date().timeIntervalSince1970 - Double(t.tv_sec) - Double(t.tv_usec) / 1e6) * 1000)
            }()
        case "memory":
            {
                var i = task_vm_info_data_t(), n = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / 4)
                _ = withUnsafeMutablePointer(to: &i) { $0.withMemoryRebound(to: integer_t.self, capacity: Int(n)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &n) } }
                return "\(i.phys_footprint / 1_000_000) MB"
            }()
        case "note": window.note
        case "motion": "\(Settings.movement)"
        case "gliding": "\(window.code.scroll.isGliding)"
        case "trouble": s?.trouble.map { "\($0)" } ?? ""
        default: "?"
        }
    }

    /// The code's rows and where they are in the window.
    private var seen: [RowKey: CGFloat] {
        let c = window.code, top = window.frame.height - c.convert(c.bounds, to: nil).maxY
        return c.picture.mapValues { $0 + top }
    }

    /// What was held is where it was. The code's rows are counted from the
    /// top of the window, as they are seen.
    private func held(_ words: [String]) {
        let near = { (a: CGFloat?, b: CGFloat?) in a != nil && b != nil && abs(a! - b!) < 0.51 }
        switch words.dropFirst().first {
        case "tree":
            guard let p = window.tree.rows.first(where: { $0.isPicked })?.key else { return check(false, "no file is open") }
            let now = window.tree.picture
            check(near(tree[p], now[p]), "\(p) was at \(tree[p] ?? -1), it is at \(now[p] ?? -1)")
        case "talk":
            let now = window.talk.picture, wanted = words.count > 2 ? [words[2]] : Array(talk.keys)
            for k in wanted { check(near(talk[k], now[k]), "\(k) was at \(talk[k] ?? -1), it is at \(now[k] ?? -1)") }
        case "guide":
            let now = window.guidePage.seen(self.words.0)
            check(near(self.words.1, now), "it was at \(self.words.1 ?? -1), it is at \(now ?? -1)")
        case "line":
            let key = RowKey(kind: .new, line: Int32(words[2]) ?? 0), now = seen
            // Where the text stood says which of the two went wrong.
            let lines = { (s: [RowKey: CGFloat]) in "\(s.keys.map(\.line).min() ?? -1) to \(s.keys.map(\.line).max() ?? -1)" }
            check(near(code[key], now[key]), "it was at \(code[key] ?? -1), it is at \(now[key] ?? -1); lines \(lines(code)) were seen, now \(lines(now)), offset \(value("offset"))")
        default:
            let now = seen, moved = code.filter { $0.key.kind != .gap && !near($0.value, now[$0.key]) }
            check(code.count > 10 && moved.isEmpty, "\(moved.count) of \(code.count) rows moved")
        }
    }

    // ----- waiting ---------------------------------------------------------------------

    private func turn() async { try? await Task.sleep(for: .milliseconds(1)) }

    /// Nothing came from the core for a while, and nothing glides.
    private func settle() async {
        // What is measured is the program, not this waiting.
        if isTimed { return }
        var last = takes, quiet = CACurrentMediaTime()
        let begin = quiet
        while CACurrentMediaTime() - begin < 6 {
            try? await Task.sleep(for: .milliseconds(10))
            if takes != last || window.state?.loading == true || window.code.scroll.isGliding || window.talk.scroll.isGliding || window.guidePage.scroll.isGliding || window.tree.scroll.isGliding { (last, quiet) = (takes, CACurrentMediaTime()) }
            if CACurrentMediaTime() - quiet > 0.35 { return }
        }
    }

    @discardableResult
    private func until(_ what: String, _ is_: (Snapshot) -> Bool) async -> Bool {
        let begin = CACurrentMediaTime()
        while CACurrentMediaTime() - begin < 8 {
            if let s = window.state, is_(s) { return true }
            await turn()
        }
        return false
    }

    /// Does the command and measures how evenly the main thread keeps up.
    private func frames(_ name: String, _ command: String) async {
        final class Meter: NSObject {
            var gaps: [Double] = [], last = 0.0
            @objc func tick(_ l: CADisplayLink) {
                let now = CACurrentMediaTime()
                if last > 0 { gaps.append((now - last) * 1000) }
                last = now
            }
        }
        let m = Meter(), link = window.contentView!.displayLink(target: m, selector: #selector(Meter.tick))
        link.add(to: .main, forMode: .common)
        await perform(command)
        try? await Task.sleep(for: .milliseconds(300))
        link.invalidate()
        let g = m.gaps.sorted()
        guard !g.isEmpty else { return print("  \(name): no frames, the window can't be seen") }
        print(String(format: "  %@: %d frames, middle %.1f ms, 95%% %.1f ms, worst %.1f ms", name, g.count, g[g.count / 2], g[g.count * 95 / 100], g.last!))
    }

    // ----- events ------------------------------------------------------------------------

    private static let codes: [String: UInt16] = [
        "space": 49, "return": 36, "esc": 53, "up": 126, "down": 125, "left": 123, "right": 124, "pageup": 116, "pagedown": 121, "home": 115, "end": 119, "delete": 51,
        "a": 0, "b": 11, "f": 3, "r": 15, "o": 31, "j": 38, "k": 40, "[": 33, "]": 30, "n": 45, "m": 46, "f7": 98, "z": 6, "c": 8, "d": 2, "e": 14, "w": 13, "g": 5, "tab": 48,
    ]

    private func press(_ name: String) {
        var parts = name.split(separator: "+").map(String.init), flags: NSEvent.ModifierFlags = []
        let key = parts.removeLast()
        for p in parts { flags.insert(p == "shift" ? .shift : p == "alt" ? .option : p == "cmd" ? .command : .control) }
        guard let code = Self.codes[key] else { return check(false, "no such key \(key)") }
        let special = [36: "\r", 53: "\u{1B}", 48: "\t", 126: "\u{F700}", 125: "\u{F701}", 49: " ", 51: "\u{7F}"][Int(code)] ?? key
        for type in [NSEvent.EventType.keyDown, .keyUp] {
            if let e = NSEvent.keyEvent(with: type, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, characters: special, charactersIgnoringModifiers: special, isARepeat: false, keyCode: code) { window.sendEvent(e) }
        }
    }

    /// From the window's top left corner, as in a picture of it.
    private func click(_ x: CGFloat, _ y: CGFloat, _ count: Int) async {
        mouse(.leftMouseDown, x, y, count)
        mouse(.leftMouseUp, x, y, count)
        await heard()
    }

    /// The events went through the program's own queue: till it is empty.
    private func heard() async {
        let begin = CACurrentMediaTime()
        repeat { await turn() } while NSApp.nextEvent(matching: [.leftMouseDown, .leftMouseUp, .leftMouseDragged], until: nil, inMode: .default, dequeue: false) != nil && CACurrentMediaTime() - begin < 2
    }

    private var buttons: [Pressable] {
        func all(_ v: NSView) -> [Pressable] { v.isHidden || v.alphaValue == 0 || v.visibleRect.isEmpty ? [] : (v as? Pressable).map { [$0] } ?? v.subviews.flatMap(all) }
        return window.contentView.map(all) ?? []
    }

    private func mouse(_ type: NSEvent.EventType, _ x: CGFloat, _ y: CGFloat, _ count: Int) {
        let p = NSPoint(x: x, y: window.frame.height - y)
        guard let e = NSEvent.mouseEvent(with: type, location: p, modifierFlags: Self.held, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: count, pressure: type == .leftMouseUp ? 0 : 1) else { return }
        if type == .mouseMoved, let v = window.contentView?.hitTest(p) { v.mouseMoved(with: e) } else { NSApp.postEvent(e, atStart: false) }
    }

    private func wheel(_ x: CGFloat, _ y: CGFloat, _ d: CGFloat, _ aside: CGFloat = 0) {
        guard let c = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2, wheel1: Int32(-d), wheel2: Int32(-aside), wheel3: 0) else { return }
        // Without the time all of them would be one movement, along one axis.
        c.timestamp = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
        guard let e = NSEvent(cgEvent: c) else { return }
        var v = window.contentView?.hitTest(NSPoint(x: x, y: window.frame.height - y))
        while let u = v, !(u is NSScrollView) { v = u.superview }
        v?.scrollWheel(with: e)
    }
}
