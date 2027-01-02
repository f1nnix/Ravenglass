// The program: its windows, its menu, what is common to all of them.

import AppKit
import Islands
import RavenglassRust

@MainActor final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuItemValidation {
    static let shared = AppDelegate()
    /// Where the reviews are kept. A scripted run has a folder of its own.
    static let support = ProcessInfo.processInfo.environment["RAVENGLASS_SUPPORT"]
        ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appending(path: "Ravenglass").path

    private(set) var windows: [ReviewWindow] = []
    private var isQuitting = false
    private var isReady = false
    private var looks: NSKeyValueObservation?
    /// Answers `ravenglass`, the command.
    private var commands: Commands?
    /// The skill for Claude Code; `nil`: nobody has looked yet.
    private(set) var skill: SkillItem?

    func applicationWillFinishLaunching(_ notification: Notification) {
        apply(light: Settings.light)
        NSApp.mainMenu = makeMenu()
        looks = NSApp.observe(\.effectiveAppearance) { _, _ in DispatchQueue.main.async { AppDelegate.shared.restyle() } }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        isReady = true
        commands = serveCommands(support: Self.support, host: Desk())
        lookAtSkill()
        if Script.begin() { return }
        // Given on the command line, or what was open the last time.
        let given = CommandLine.arguments.dropFirst().filter { !$0.hasPrefix("-") && FileManager.default.fileExists(atPath: $0) }.map(\.realPath)
        let folders = given.isEmpty && windows.isEmpty ? Settings.windows.filter { FileManager.default.fileExists(atPath: $0) } : given
        folders.forEach(open)
        if windows.isEmpty { newWindow().makeKeyAndOrderFront(nil) }
        NSApp.activate()
    }

    func application(_ sender: NSApplication, open urls: [URL]) {
        for u in urls { open(u.path) }
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        lookAtSkill()
        for w in windows { w.core?.send(input: .refresh) }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if !hasVisibleWindows { newWindow().makeKeyAndOrderFront(nil) }
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        isQuitting = true
        remember()
        commands?.stop()
        for w in windows { w.core.shutdown() }
    }

    // ----- windows ----------------------------------------------------------------

    func newWindow() -> ReviewWindow {
        let w = ReviewWindow()
        if let last = windows.last { w.setFrameTopLeftPoint(NSPoint(x: last.frame.minX + 28, y: last.frame.maxY - 28)) }
        windows.append(w)
        return w
    }

    func window(of path: String) -> ReviewWindow? { windows.first { $0.folder == path } }

    /// In the window that has it, in an empty one, or in a new one.
    func open(_ path: String) {
        if let w = window(of: path) { w.makeKeyAndOrderFront(nil); return }
        let w = windows.first { $0.state?.stage == .empty || $0.state?.stage == .failed } ?? newWindow()
        w.open(path)
        w.makeKeyAndOrderFront(nil)
    }

    func opened(_ w: ReviewWindow, _ root: String) {
        Settings.recent = [root] + Settings.recent.filter { $0 != root }
        remember()
    }

    func closed(_ w: ReviewWindow) {
        windows.removeAll { $0 === w }
        remember()
    }

    private func remember() {
        guard !Script.isOn else { return }
        // Closed one after another while quitting: they were all open.
        if !isQuitting || !windows.isEmpty { Settings.windows = windows.compactMap(\.folder) }
    }

    @objc func openFolder(_ sender: Any?) { chooseFolders().forEach { open($0.path) } }

    @objc private func openRequest(_ sender: Any?) { front.openRequest(sender) }
    @objc private func showAccounts(_ sender: Any?) { front.showAccounts(sender) }

    /// The window to ask something in.
    private var front: ReviewWindow {
        let w = NSApp.keyWindow as? ReviewWindow ?? windows.last ?? newWindow()
        w.makeKeyAndOrderFront(nil)
        return w
    }

    /// Where a copy of a project may be.
    var folders: [String] {
        var out: [String] = []
        for f in windows.compactMap(\.folder) + Settings.recent + Settings.copies where !out.contains(f) { out.append(f) }
        return out
    }

    func set(accounts: [AccountItem]) {
        Settings.accounts = accounts
        for w in windows { w.core?.send(input: .accounts(accounts: accounts)) }
    }

    /// A script looks where it leads instead.
    var openLink: (URL) -> Void = { NSWorkspace.shared.open($0) }

    /// Asks with the system's panel. A script gives the answer itself: the
    /// panel is another program's, and breaks if it is told what to choose.
    var chooseFolders: () -> [URL] = {
        let p = NSOpenPanel()
        (p.canChooseDirectories, p.canChooseFiles, p.allowsMultipleSelection) = (true, false, true)
        p.prompt = tr("Open")
        p.message = tr("Choose the folder of a Git repository")
        return p.runModal() == .OK ? p.urls : []
    }

    @objc private func openRecent(_ sender: NSMenuItem) { (sender.representedObject as? String).map(open) }

    /// A question with one thing to do. A script gives the answer.
    var ask: (_ title: String, _ text: String, _ verb: String?) -> Bool = { title, text, verb in
        let a = NSAlert()
        (a.messageText, a.informativeText) = (title, text)
        if let verb { a.addButton(withTitle: verb) }
        a.addButton(withTitle: tr(verb == nil ? "Close" : "Cancel"))
        return a.runModal() == .alertFirstButtonReturn && verb != nil
    }

    // ----- the skill for Claude Code --------------------------------------------------

    /// In a folder of its own: `Ravenglass` and `ravenglass` are the same name
    /// on most disks.
    nonisolated static let helper = Bundle.main.bundleURL.appending(path: "Contents/Helpers/ravenglass").path

    /// Not on the disk image, nor where the system puts a program that was only
    /// downloaded: a link to there leads nowhere tomorrow.
    let isInPlace = (try? Bundle.main.bundleURL.resourceValues(forKeys: [.volumeIsReadOnlyKey]).volumeIsReadOnly) != true

    /// Not on the main thread: it looks at the disk. A script has to say where,
    /// or it would be the user's own.
    private func lookAtSkill(_ act: SkillAct = .look, then: @escaping (SkillItem) -> Void = { _ in }) {
        if Script.isOn, ProcessInfo.processInfo.environment["CLAUDE_CONFIG_DIR"] == nil || ProcessInfo.processInfo.environment["RAVENGLASS_COMMANDS"] == nil { return }
        DispatchQueue.global(qos: .userInitiated).async {
            let s = RavenglassRust.skill(act: act, helper: Self.helper)
            DispatchQueue.main.async {
                self.skill = s
                for w in self.windows { w.offerSkill() }
                then(s)
            }
        }
    }

    /// What `changeSkill` would do; `nil`: nothing can be done.
    var skillTitle: String? {
        switch skill?.state {
        case .missing, .another: tr("Install the Claude Code Skill…")
        case .old: tr("Renew the Claude Code Skill…")
        case .installed: tr("Remove the Claude Code Skill…")
        case .noClaude, nil: nil
        }
    }

    /// Installs it, renews it or removes it, after saying what is written.
    @objc func changeSkill(_ sender: Any?) {
        guard let s = skill, let w = NSApp.keyWindow as? ReviewWindow ?? windows.last else { return }
        guard isInPlace || s.state == .installed else {
            _ = ask(tr("Move Ravenglass to Applications first"), tr("The skill needs a command that is in this app, and the app was opened from a place that goes away."), nil)
            return
        }
        let files = ([Words.home(s.skill)] + (s.link.map { [tr("%@, a link to the command in this app", Words.home($0))] } ?? [])).joined(separator: "\n")
        let does: (act: SkillAct, isWanted: Bool)? = switch s.state {
        case .missing: (.install, ask(tr("Install the skill for Claude Code?"), tr("With it, Claude Code can write a guide to a large change and show it here. This will be written:") + "\n\n" + files, tr("Install")))
        case .old: (.install, ask(tr("Renew the skill for Claude Code?"), tr("It is of another version. This will be written:") + "\n\n" + files, tr("Renew")))
        case .installed: (.remove, ask(tr("Remove the skill for Claude Code?"), tr("This will be deleted:") + "\n\n" + files, tr("Remove")))
        case .another:
            { _ = ask(tr("There is another skill of this name"), tr("It isn’t Ravenglass’s, or was changed since, so it stays as it is:") + "\n\n" + Words.home(s.skill), nil); return nil }()
        case .noClaude: nil
        }
        guard let does, does.isWanted else { return }
        lookAtSkill(does.act) { s in
            w.say(s.trouble ?? tr(does.act == .remove ? "The skill is removed" : "The skill is installed. Ask Claude Code for a guide"))
        }
    }

    // ----- what the command asks for -----------------------------------------------------

    fileprivate var reviews: [ReviewItem] {
        let front = NSApp.orderedWindows.compactMap { $0 as? ReviewWindow }
        return (front + windows.filter { !front.contains($0) }).filter { windows.contains($0) }.compactMap(\.review)
    }

    /// What is typed goes on where it went: the window only comes to be seen.
    fileprivate func openQuietly(_ path: String) -> ReviewItem? {
        let w = window(of: path) ?? windows.first { $0.state?.stage == .empty || $0.state?.stage == .failed } ?? newWindow()
        if w.folder != path { w.open(path) }
        w.orderFrontRegardless()
        return ReviewItem(core: w.core, folder: path, selected: w.review?.selected, typing: w.isTyping)
    }

    fileprivate func bring(_ path: String) { window(of: path)?.orderFrontRegardless() }

    // ----- the look -----------------------------------------------------------------

    func restyle() {
        Look.now = Look(theme: Settings.theme, isDark: NSApp.effectiveAppearance.isDark)
        for w in windows { w.restyle() }
    }

    func set(theme: Island.Theme) {
        Settings.theme = theme
        restyle()
    }

    func set(light: Settings.Light) {
        Settings.light = light
        apply(light: light)
        restyle()
    }

    private func apply(light: Settings.Light) {
        NSApp.appearance = switch light {
        case .system: nil
        case .light: NSAppearance(named: .aqua)
        case .dark: NSAppearance(named: .darkAqua)
        }
    }

    @objc private func pickTheme(_ s: NSMenuItem) { Island.Theme.all.first { $0.id == s.representedObject as? String }.map(set(theme:)) }
    @objc private func pickLight(_ s: NSMenuItem) { (s.representedObject as? String).flatMap(Settings.Light.init).map(set(light:)) }
    @objc private func pickMovement(_ s: NSMenuItem) { (s.representedObject as? String).flatMap(Settings.Movement.init).map { Settings.movement = $0 } }
    @objc private func larger(_ s: Any?) { Settings.codeSize += 1; restyle() }
    @objc private func smaller(_ s: Any?) { Settings.codeSize -= 1; restyle() }
    @objc private func usual(_ s: Any?) { Settings.codeSize = Island.Text.code.size; restyle() }

    func validateMenuItem(_ i: NSMenuItem) -> Bool {
        switch i.action {
        case #selector(pickTheme): i.state = i.representedObject as? String == Settings.theme.id ? .on : .off
        case #selector(changeSkill):
            i.title = skillTitle ?? tr("Install the Claude Code Skill…")
            return skillTitle != nil
        case #selector(pickLight): i.state = i.representedObject as? String == Settings.light.rawValue ? .on : .off
        case #selector(pickMovement): i.state = i.representedObject as? String == Settings.movement.rawValue ? .on : .off
        default: break
        }
        return true
    }

    // ----- the menu --------------------------------------------------------------------

    private func makeMenu() -> NSMenu {
        let bar = NSMenu()
        func menu(_ title: String, _ items: [NSMenuItem]) -> NSMenu {
            let m = NSMenu(title: title), i = NSMenuItem()
            items.forEach(m.addItem)
            i.submenu = m
            bar.addItem(i)
            return m
        }
        func item(_ title: String, _ action: Selector?, _ key: String = "", _ mods: NSEvent.ModifierFlags = .command, _ value: String? = nil, own: Bool = false) -> NSMenuItem {
            let i = NSMenuItem(title: title, action: action, keyEquivalent: key)
            i.keyEquivalentModifierMask = mods
            i.representedObject = value
            if own { i.target = self }
            return i
        }
        func sub(_ title: String, _ items: [NSMenuItem]) -> NSMenuItem {
            let i = NSMenuItem(title: title, action: nil, keyEquivalent: ""), m = NSMenu(title: title)
            items.forEach(m.addItem)
            i.submenu = m
            return i
        }
        let line = { NSMenuItem.separator() }
        let up = String(UnicodeScalar(NSUpArrowFunctionKey)!), down = String(UnicodeScalar(NSDownArrowFunctionKey)!), left = String(UnicodeScalar(NSLeftArrowFunctionKey)!)

        let services = NSMenu()
        NSApp.servicesMenu = services
        let servicesItem = item(tr("Services"), nil)
        servicesItem.submenu = services
        _ = menu("Ravenglass", [
            item(tr("About Ravenglass"), #selector(NSApplication.orderFrontStandardAboutPanel(_:))), line(), item(tr("GitLab Accounts…"), #selector(showAccounts), own: true), item(tr("Install the Claude Code Skill…"), #selector(changeSkill), own: true), line(), servicesItem, line(),
            item(tr("Hide Ravenglass"), #selector(NSApplication.hide(_:)), "h"), item(tr("Hide Others"), #selector(NSApplication.hideOtherApplications(_:)), "h", [.command, .option]),
            item(tr("Show All"), #selector(NSApplication.unhideAllApplications(_:))), line(), item(tr("Quit Ravenglass"), #selector(NSApplication.terminate(_:)), "q"),
        ])
        let recent = sub(tr("Open Recent"), [])
        recent.submenu?.delegate = self
        _ = menu(tr("File"), [
            item(tr("Open a Repository…"), #selector(openFolder), "o", own: true), recent, item(tr("Open a Merge Request…"), #selector(openRequest), "m", [.command, .shift], own: true), line(),
            item(tr("Choose What to Review…"), #selector(ReviewWindow.chooseRange), "r"), line(), item(tr("Close"), #selector(NSWindow.performClose(_:)), "w"),
        ])
        _ = menu(tr("Edit"), [
            item(tr("Undo"), Selector(("undo:")), "z"), item(tr("Redo"), Selector(("redo:")), "z", [.command, .shift]), line(),
            item(tr("Cut"), #selector(NSText.cut(_:)), "x"), item(tr("Copy"), #selector(NSText.copy(_:)), "c"), item(tr("Paste"), #selector(NSText.paste(_:)), "v"),
            item(tr("Select All"), #selector(NSResponder.selectAll(_:)), "a"), line(),
            item(tr("Find in This File…"), #selector(ReviewWindow.find), "f"), item(tr("Find in All Files…"), #selector(ReviewWindow.findText), "f", [.command, .shift]), item(tr("Find Next"), #selector(ReviewWindow.findNext), "g"), item(tr("Find Previous"), #selector(ReviewWindow.findPrevious), "g", [.command, .shift]),
        ])
        _ = menu(tr("Review"), [
            item(tr("Show the Next Change"), #selector(ReviewWindow.nextChange), down, .option), item(tr("Show the Previous Change"), #selector(ReviewWindow.previousChange), up, .option),
            item(tr("Show the Next File"), #selector(ReviewWindow.nextFile), down, [.option, .command]), item(tr("Show the Previous File"), #selector(ReviewWindow.previousFile), up, [.option, .command]), line(),
            item(tr("Mark as Read"), #selector(ReviewWindow.toggleRead), "r", [.command, .shift]), item(tr("Mark as Read and Go On"), #selector(ReviewWindow.readAndNext), "\r"), item(tr("Mark the Folder as Read"), #selector(ReviewWindow.toggleFolderRead), "r", [.command, .option]), line(),
            item(tr("Show or Hide the Old Code"), #selector(ReviewWindow.toggleOld), "d", [.command, .shift]), item(tr("Show or Hide All Old Code"), #selector(ReviewWindow.toggleOldAll), "d", [.command, .shift, .option]), line(),
            item(tr("Go to a File…"), #selector(ReviewWindow.goToFile), "p"), item(tr("Go to the Definition"), #selector(ReviewWindow.showDefinition), "j", [.command, .control]), item(tr("Show Where It Is Used"), #selector(ReviewWindow.showUses), "j", [.command, .control, .shift]),
            item(tr("Go Back"), #selector(ReviewWindow.goBack), "["), item(tr("Go Forward"), #selector(ReviewWindow.goForward), "]"), line(),
            item(tr("Show the Guide"), #selector(ReviewWindow.showGuide), "b", [.command, .shift]), item(tr("Remove the Guide"), #selector(ReviewWindow.removeGuide)), line(),
            item(tr("Show the Discussion"), #selector(ReviewWindow.showTalk), "d"), item(tr("Comment on the Line…"), #selector(ReviewWindow.comment), "c", [.command, .shift]), item(tr("Approve the Merge Request"), #selector(ReviewWindow.approve)), item(tr("Get the Latest Version of the Merge Request"), #selector(ReviewWindow.getLatest)), item(tr("Open the Merge Request in the Browser"), #selector(ReviewWindow.showRequest)),
        ])
        _ = menu(tr("View"), [
            item(tr("Show Only Changes"), #selector(ReviewWindow.toggleFold), "e", [.command, .shift]), item(tr("Show Unchanged Files"), #selector(ReviewWindow.toggleAll), "a", [.command, .shift]),
            item(tr("Show the List by Blocks"), #selector(ReviewWindow.toggleOrder), "b", [.command, .option]), item(tr("Show Read Files"), #selector(ReviewWindow.toggleDone), "r", [.command, .shift, .option]), item(tr("Collapse All Folders"), #selector(ReviewWindow.toggleFolders), "e", [.command, .option]),
            item(tr("Fold or Unfold the Block"), #selector(ReviewWindow.toggleBlock), left, [.option, .command]), item(tr("Fold or Unfold All Blocks"), #selector(ReviewWindow.toggleBlocks), left, [.option, .command, .shift]),
            item(tr("Don’t Wrap Long Lines"), #selector(ReviewWindow.toggleWrap), "l", [.command, .shift]), line(),
            item(tr("Hide the List"), #selector(ReviewWindow.toggleSidebar), "s", [.command, .control]), line(),
            sub(tr("Theme"), Island.Theme.all.map { item(tr($0.name), #selector(pickTheme), "", [], $0.id, own: true) }),
            sub(tr("Light or Dark"), [item(tr("As in the System"), #selector(pickLight), "", [], "system", own: true), item(tr("Light"), #selector(pickLight), "", [], "light", own: true), item(tr("Dark"), #selector(pickLight), "", [], "dark", own: true)]),
            sub(tr("Motion"), [item(tr("Always"), #selector(pickMovement), "", [], "always", own: true), item(tr("As in the System"), #selector(pickMovement), "", [], "system", own: true), item(tr("Off"), #selector(pickMovement), "", [], "off", own: true)]),
            line(), item(tr("Larger Text"), #selector(larger), "+", own: true), item(tr("Smaller Text"), #selector(smaller), "-", own: true), item(tr("Usual Size"), #selector(usual), "0", own: true), line(),
            item(tr("Enter Full Screen"), #selector(NSWindow.toggleFullScreen(_:)), "f", [.command, .control]),
        ])
        NSApp.windowsMenu = menu(tr("Window"), [item(tr("Minimize"), #selector(NSWindow.performMiniaturize(_:)), "m"), item(tr("Zoom"), #selector(NSWindow.performZoom(_:)))])
        return bar
    }
}

extension String {
    /// As git has it. What is made of a `URL` leaves out the `/private` that
    /// `/tmp` leads to, and a folder with two names would get two windows.
    var realPath: String {
        guard let p = realpath(self, nil) else { return self }
        defer { free(p) }
        return String(cString: p)
    }
}

/// Asked on threads of the core: the windows are the main one's.
private final class Desk: CommandHost, @unchecked Sendable {
    private func main<T: Sendable>(_ run: @MainActor () -> T) -> T { DispatchQueue.main.sync { MainActor.assumeIsolated(run) } }

    func reviews() -> [ReviewItem] { main { AppDelegate.shared.reviews } }

    func show(folder: String) -> ReviewItem? {
        // The repository's own folder, as a window has it.
        var at = URL(filePath: folder)
        while at.pathComponents.count > 1, !FileManager.default.fileExists(atPath: at.appending(path: ".git").path) { at.deleteLastPathComponent() }
        let root = (at.pathComponents.count > 1 ? at.path : folder).realPath
        return main { AppDelegate.shared.openQuietly(root) }
    }

    func bring(folder: String) { main { AppDelegate.shared.bring(folder) } }
}

extension AppDelegate: NSMenuDelegate {
    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        for path in Settings.recent {
            let i = NSMenuItem(title: Words.home(path), action: #selector(openRecent), keyEquivalent: "")
            (i.target, i.representedObject) = (self, path)
            menu.addItem(i)
        }
    }
}
