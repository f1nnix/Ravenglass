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

    func applicationWillFinishLaunching(_ notification: Notification) {
        apply(light: Settings.light)
        NSApp.mainMenu = makeMenu()
        looks = NSApp.observe(\.effectiveAppearance) { _, _ in DispatchQueue.main.async { AppDelegate.shared.restyle() } }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        isReady = true
        if Script.begin() { return }
        // Given on the command line, or what was open the last time.
        let given = CommandLine.arguments.dropFirst().filter { !$0.hasPrefix("-") && FileManager.default.fileExists(atPath: $0) }.map { URL(filePath: $0).standardizedFileURL.path }
        let folders = given.isEmpty && windows.isEmpty ? Settings.windows.filter { FileManager.default.fileExists(atPath: $0) } : given
        folders.forEach(open)
        if windows.isEmpty { newWindow().makeKeyAndOrderFront(nil) }
        NSApp.activate()
    }

    func application(_ sender: NSApplication, open urls: [URL]) {
        for u in urls { open(u.path) }
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        for w in windows { w.core?.send(input: .refresh) }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if !hasVisibleWindows { newWindow().makeKeyAndOrderFront(nil) }
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        isQuitting = true
        remember()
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
    @objc private func larger(_ s: Any?) { Settings.codeSize += 1; restyle() }
    @objc private func smaller(_ s: Any?) { Settings.codeSize -= 1; restyle() }
    @objc private func usual(_ s: Any?) { Settings.codeSize = Island.Text.code.size; restyle() }

    func validateMenuItem(_ i: NSMenuItem) -> Bool {
        switch i.action {
        case #selector(pickTheme): i.state = i.representedObject as? String == Settings.theme.id ? .on : .off
        case #selector(pickLight): i.state = i.representedObject as? String == Settings.light.rawValue ? .on : .off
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
            item(tr("About Ravenglass"), #selector(NSApplication.orderFrontStandardAboutPanel(_:))), line(), item(tr("GitLab Accounts…"), #selector(showAccounts), own: true), line(), servicesItem, line(),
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
            item(tr("Find in This File…"), #selector(ReviewWindow.find), "f"), item(tr("Find Next"), #selector(ReviewWindow.findNext), "g"), item(tr("Find Previous"), #selector(ReviewWindow.findPrevious), "g", [.command, .shift]),
        ])
        _ = menu(tr("Review"), [
            item(tr("Show the Next Change"), #selector(ReviewWindow.nextChange), down, .option), item(tr("Show the Previous Change"), #selector(ReviewWindow.previousChange), up, .option),
            item(tr("Show the Next File"), #selector(ReviewWindow.nextFile), down, [.option, .command]), item(tr("Show the Previous File"), #selector(ReviewWindow.previousFile), up, [.option, .command]), line(),
            item(tr("Mark as Read"), #selector(ReviewWindow.toggleRead), "r", [.command, .shift]), item(tr("Mark as Read and Go On"), #selector(ReviewWindow.readAndNext), "\r"), item(tr("Mark the Folder as Read"), #selector(ReviewWindow.toggleFolderRead), "r", [.command, .option]), line(),
            item(tr("Show or Hide the Old Code"), #selector(ReviewWindow.toggleOld), "d", [.command, .shift]), item(tr("Show or Hide All Old Code"), #selector(ReviewWindow.toggleOldAll), "d", [.command, .shift, .option]), line(),
            item(tr("Go to a File…"), #selector(ReviewWindow.goToFile), "p"), item(tr("Go Back"), #selector(ReviewWindow.goBack), "["), line(),
            item(tr("Show the Discussion"), #selector(ReviewWindow.showTalk), "d"), item(tr("Comment on the Line…"), #selector(ReviewWindow.comment), "c", [.command, .shift]), item(tr("Approve the Merge Request"), #selector(ReviewWindow.approve)), item(tr("Get the Latest Version of the Merge Request"), #selector(ReviewWindow.getLatest)), item(tr("Open the Merge Request in the Browser"), #selector(ReviewWindow.showRequest)),
        ])
        _ = menu(tr("View"), [
            item(tr("Show Only Changes"), #selector(ReviewWindow.toggleFold), "e", [.command, .shift]), item(tr("Show Unchanged Files"), #selector(ReviewWindow.toggleAll), "a", [.command, .shift]),
            item(tr("Show Read Files"), #selector(ReviewWindow.toggleDone), "r", [.command, .shift, .option]), item(tr("Collapse All Folders"), #selector(ReviewWindow.toggleFolders), "e", [.command, .option]),
            item(tr("Fold or Unfold the Block"), #selector(ReviewWindow.toggleBlock), left, [.option, .command]), item(tr("Fold or Unfold All Blocks"), #selector(ReviewWindow.toggleBlocks), left, [.option, .command, .shift]),
            item(tr("Don’t Wrap Long Lines"), #selector(ReviewWindow.toggleWrap), "l", [.command, .shift]), line(),
            item(tr("Hide the List"), #selector(ReviewWindow.toggleSidebar), "s", [.command, .control]), line(),
            sub(tr("Theme"), Island.Theme.all.map { item(tr($0.name), #selector(pickTheme), "", [], $0.id, own: true) }),
            sub(tr("Light or Dark"), [item(tr("As in the System"), #selector(pickLight), "", [], "system", own: true), item(tr("Light"), #selector(pickLight), "", [], "light", own: true), item(tr("Dark"), #selector(pickLight), "", [], "dark", own: true)]),
            line(), item(tr("Larger Text"), #selector(larger), "+", own: true), item(tr("Smaller Text"), #selector(smaller), "-", own: true), item(tr("Usual Size"), #selector(usual), "0", own: true), line(),
            item(tr("Enter Full Screen"), #selector(NSWindow.toggleFullScreen(_:)), "f", [.command, .control]),
        ])
        NSApp.windowsMenu = menu(tr("Window"), [item(tr("Minimize"), #selector(NSWindow.performMiniaturize(_:)), "m"), item(tr("Zoom"), #selector(NSWindow.performZoom(_:)))])
        return bar
    }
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
