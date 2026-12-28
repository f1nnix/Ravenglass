// The accounts at GitLab, in the palette: which there are, signing in to
// one, signing out. The core has no part in it: a token isn't for it.

import AppKit
import RavenglassRust

@MainActor final class AccountSteps {
    enum Step: Equatable {
        case all
        case one(AccountItem)
        case address
        case token(String)
    }

    private(set) var step: Step
    /// `true`: the user signed in.
    var onEnd: (Bool) -> Void = { _ in }

    private let palette: PaletteView
    /// Where the user came from: a step back, or out.
    private var before: [Step] = []
    private var typed = ""
    private var note = ""
    /// The question the user waits for; another one makes it old.
    private var asking: (id: UUID, host: String)?

    init(_ palette: PaletteView, _ first: Step) { (self.palette, step) = (palette, first) }

    func show() { show(isNew: true) }

    func type(_ s: String) {
        (typed, note, asking) = (s, "", nil)
        show(isNew: false)
    }

    func back() {
        guard asking == nil else { return stopAsking() }
        guard let last = before.popLast() else { return onEnd(false) }
        go(last, remember: false)
    }

    private func go(_ next: Step, remember: Bool = true) {
        if remember { before.append(step) }
        (step, typed, note) = (next, "", "")
        show(isNew: true)
    }

    private func stopAsking() {
        asking = nil
        show(isNew: false)
    }

    private func show(isNew: Bool) {
        let (hint, chosen, lines, about) = content
        palette.show(.init(hint: hint, chosen: chosen, lines: asking == nil ? lines : [], note: asking.map { tr("Asking %@…", $0.host) } ?? (note.isEmpty ? about : note), noteIsFirst: true, isSecret: isToken, symbol: symbol), isNew: isNew)
        if isNew {
            palette.active.text.stringValue = ""
            palette.active.focus()
        }
        palette.superview?.needsLayout = true
    }

    private var isToken: Bool { if case .token = step { true } else { false } }

    private var symbol: String {
        switch step {
        case .all, .one: "person.crop.circle"
        case .address: "globe"
        case .token: "key"
        }
    }

    private typealias Content = (hint: String, chosen: String?, lines: [PaletteView.Line], note: String)

    private var content: Content {
        let line = { (symbol: String, title: String, detail: String, pick: @escaping () -> Void) in PaletteView.Line((symbol, title, detail, ""), pick: pick) }
        switch step {
        case .all:
            let known = Settings.accounts.filter { typed.isEmpty || $0.host.contains(typed.lowercased()) }.map { a in line("person.crop.circle", a.host, a.user) { [weak self] in self?.go(.one(a)) } }
            return (tr("GitLab accounts"), nil, known + [line("plus", tr("Add a GitLab Account…"), "") { [weak self] in self?.go(.address) }], "")
        case let .one(a):
            return (a.user, a.host, [
                line("key", tr("Enter a New Token…"), "") { [weak self] in self?.go(.token(a.address)) },
                line("rectangle.portrait.and.arrow.right", tr("Sign Out"), tr("its token is deleted from the Keychain")) { [weak self] in self?.signOut(a) },
            ], "")
        case .address:
            switch GitLab.read(typed) {
            case let .address(a): return (tr("Address of GitLab"), nil, [line("arrow.right", tr("Go On with %@", GitLab.host(a)), "") { [weak self] in self?.find(a) }], "")
            case .open: return (tr("Address of GitLab"), nil, [], tr("Only https will do: with http, anyone on the way could read the token"))
            case .nothing: return (tr("Address of GitLab"), nil, [], tr("Such as gitlab.example.com"))
            }
        case let .token(a):
            let host = GitLab.host(a), about = tr("The token needs the scope api; read_api is enough to read without commenting. It is kept in the Keychain of this Mac and sent only to %@.", host)
            guard typed.isEmpty else { return (tr("Access token"), host, [line("arrow.right", tr("Sign In"), "") { [weak self] in self?.signIn(a) }], about) }
            return (tr("Access token"), host, [line("safari", tr("Create a Token in the Browser…"), "") { GitLab.tokenPage(a).map { AppDelegate.shared.openLink($0) } }], about)
        }
    }

    /// Asks on another thread, and goes on if the user still waits for it.
    private func ask<T>(_ host: String, _ question: @escaping @Sendable () -> Result<T, GitLab.Refusal>, _ then: @escaping (T) -> Void) {
        guard asking == nil else { return }
        let id = UUID()
        asking = (id, host)
        show(isNew: false)
        DispatchQueue.global(qos: .userInitiated).async {
            let result = question()
            DispatchQueue.main.async { MainActor.assumeIsolated { [weak self] in
                guard let self, asking?.id == id else { return }
                asking = nil
                switch result {
                case let .success(x): then(x)
                case let .failure(why):
                    note = Self.words(why, host)
                    show(isNew: false)
                    // What is typed next takes its place.
                    palette.active.text.selectText(nil)
                }
            } }
        }
    }

    private func find(_ address: String) {
        ask(GitLab.host(address), { GitLab.shared.find(address) }) { [weak self] in self?.go(.token($0)) }
    }

    private func signIn(_ address: String) {
        let token = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !token.isEmpty else { return }
        ask(GitLab.host(address), { GitLab.shared.signIn(address, token) }) { [weak self] account in
            Tokens.set(token, for: account.address)
            AppDelegate.shared.set(accounts: Settings.accounts.filter { $0.address != account.address } + [account])
            self?.onEnd(true)
        }
    }

    private func signOut(_ a: AccountItem) {
        Tokens.set(nil, for: a.address)
        AppDelegate.shared.set(accounts: Settings.accounts.filter { $0.address != a.address })
        back()
    }

    private static func words(_ r: GitLab.Refusal, _ host: String) -> String {
        switch r {
        case .token: tr("%@ doesn’t accept this token", host)
        case .scope: tr("This token can’t read merge requests: it needs the scope api or read_api")
        case .notGitLab: tr("There is no GitLab at %@", host)
        case let .unreachable(why): tr("%@ can’t be reached. %@", host, why)
        }
    }
}
