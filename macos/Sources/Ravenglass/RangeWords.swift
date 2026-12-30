// From what to what, in words. The core has only names and numbers.

import RavenglassRust

enum RangeWords {
    /// `Since main`, `Last 3 commits`, `Not committed`.
    static func short(_ s: Snapshot) -> String {
        guard let from = s.from, let to = s.to else { return "" }
        let end: String? = switch to.kind {
        case .now, .fork: nil
        case .head: from.kind == .fork || from.kind == .before ? tr("committed") : tr("to the last commit")
        default: tr("to %@", to.name)
        }
        let begin = switch from.kind {
        case .fork: tr("Since %@", s.main ?? "main")
        case .head, .now: tr("Not committed")
        case .before: s.commits > 0 && (to.kind == .now || to.kind == .head) ? count("Last %lld commits", Int(s.commits)) : tr("From %@", from.name)
        case .commit, .branch, .folder, .tag, .rev: tr("Since %@", from.name)
        }
        return end.map { "\(begin), \($0)" } ?? begin
    }

    /// The two lines of the first screen.
    static func from(_ s: Snapshot) -> (title: String, detail: String) {
        let base = s.base.map { "\($0.subject) · \(Words.ago($0.time))" } ?? ""
        return switch s.from?.kind {
        case .fork: (tr("The place this branch left %@", s.main ?? "main"), s.commits > 0 ? count("%lld commits since then", Int(s.commits)) : base)
        case .head, .now, nil: (tr("The last commit"), base)
        case .before: (count("The last %lld commits", Int(s.commits)), base.isEmpty ? "" : tr("after “%@”", base))
        case .branch, .folder: (tr("The place where it parted with %@", s.from?.name ?? ""), base)
        case .commit, .tag, .rev: (s.from?.name ?? "", base)
        }
    }

    static func to(_ s: Snapshot) -> (title: String, detail: String) {
        switch s.to?.kind {
        case .now, .fork, nil: (tr("Now"), tr("with what is not committed yet"))
        case .head: (tr("The last commit"), tr("without what is not committed yet"))
        default: (s.to?.name ?? "", "")
        }
    }

    /// A row of the palette, for the first point or the second.
    static func row(_ i: PaletteItem, second: Bool, main: String?) -> (symbol: String, title: String, detail: String, right: String) {
        if let hit = i.hit {
            let parts = i.name.split(separator: "/"), name = parts.last.map(String.init) ?? i.name
            // A file itself has no line that is looked for.
            return (hit.text == i.name ? "doc" : "text.alignleft", hit.text == i.name ? name : "\(name):\(hit.at.line + 1)", parts.dropLast().joined(separator: "/"), hit.at.old ? tr("old code") : i.changed ? tr("changed") : "")
        }
        let ago = i.time > 0 ? Words.ago(i.time) : ""
        switch i.kind {
        case .fork: return ("arrow.triangle.branch", tr("The whole branch"), i.count > 0 ? count("since it left main, %lld commits", Int(i.count)) : tr("since it left main"), i.name)
        case .head:
            return second ? ("smallcircle.filled.circle", tr("The last commit"), tr("without what is not committed yet"), "") : ("pencil", tr("What is not committed"), tr("after “%@”", i.name), "")
        case .now: return ("pencil", tr("Now"), tr("with what is not committed yet"), "")
        case .before: return ("smallcircle.filled.circle", i.name, i.count == 1 ? tr("the last commit") : count("the last %lld commits", Int(i.count)), ago)
        case .commit: return ("smallcircle.filled.circle", i.name, tr("and nothing after it"), ago)
        case .branch: return ("arrow.triangle.branch", i.name, second ? tr("its last commit") : tr("since the two parted"), ago)
        case .folder: return ("folder", i.name, tr("as it is now in %@", Words.home(i.detail)), ago)
        case .tag: return ("tag", i.name, "", ago)
        case .rev: return ("smallcircle.filled.circle", i.name, i.detail, ago)
        case nil: return ("doc", (i.name as String).split(separator: "/").last.map(String.init) ?? i.name, i.name.split(separator: "/").dropLast().joined(separator: "/"), i.changed ? tr("changed") : "")
        }
    }

    /// A merge request in the palette. What waits for the user has an eye.
    static func request(_ r: RequestItem, why: RequestWhy, time: Int64) -> (symbol: String, title: String, detail: String, right: String) {
        let symbol = switch why {
        case .review: "eye"
        case .here: "arrow.triangle.pull"
        case .mine: "person"
        }
        let detail = ["!\(r.number)", r.isDraft ? tr("draft") : "", r.project, r.author, why == .review ? tr("your review") : ""]
        return (symbol, r.title, detail.filter { !$0.isEmpty }.joined(separator: " · "), time > 0 ? Words.ago(time) : "")
    }

    static func trouble(_ t: HubTrouble) -> String {
        switch t {
        case .noAccount: tr("Merge requests need an account at GitLab")
        case let .denied(address): tr("%@ doesn’t accept the token", GitLab.host(address))
        case let .unreachable(address, message): tr("%@ can’t be reached. %@", GitLab.host(address), message)
        case .noRequest: tr("There is no such merge request, or your account can’t see it")
        case let .noCopy(project, message?): tr("Git couldn’t fetch %@.", project) + "\n" + message
        case let .noCopy(project, nil): tr("Do you have a copy of %@ on this Mac? The merge request gets a folder of its own beside it.", project)
        case let .another(folder, project): tr("%@ is not a copy of %@", Words.home(folder), project)
        case let .failed(message): message.trimmingCharacters(in: .whitespacesAndNewlines)
        }
    }

    static func trouble(_ t: CommentTrouble) -> String {
        switch t {
        case let .noAccount(address): tr("You are signed out of %@", GitLab.host(address))
        case let .denied(address): tr("%@ doesn’t accept the token", GitLab.host(address))
        case let .readOnly(address): tr("Your token for %@ can only read. To write there, it needs the scope api", GitLab.host(address))
        case let .unreachable(address, message): tr("%@ can’t be reached. %@", GitLab.host(address), message)
        case let .unsure(address, message): tr("The comment was sent, but %@ didn’t answer. It may be there already: look before you send it again.", GitLab.host(address)) + (message.isEmpty ? "" : " " + message)
        case .noRequest: tr("There is no such merge request, or your account can’t see it")
        case .noThread: tr("This thread was deleted at GitLab")
        case .noVersion: tr("This folder isn’t at any version of the merge request that GitLab knows")
        case .newer: tr("This folder isn’t at the last commit of the merge request. Get the latest version first")
        case .notAllowed: tr("GitLab doesn’t let you do this. In the browser it may say why")
        case .notThere: tr("This line isn’t in the merge request, only in this folder")
        case let .refused(message): tr("The comment wasn’t sent. %@", message.trimmingCharacters(in: .whitespacesAndNewlines))
        }
    }

    /// A thread that wasn't resolved, a request that wasn't approved.
    static func notDone(_ t: CommentTrouble) -> String {
        if case let .refused(message) = t { tr("GitLab didn’t do it. %@", message.trimmingCharacters(in: .whitespacesAndNewlines)) } else { trouble(t) }
    }

    /// Shorter: it is read in passing.
    static func noThreads(_ t: CommentTrouble) -> String {
        switch t {
        case .noAccount, .denied: trouble(t)
        default: tr("Comments from GitLab can’t be loaded now")
        }
    }

    static func trouble(_ t: Trouble, _ path: String) -> String {
        switch t {
        case .noGit: tr("Git isn’t installed. Apple’s command line tools have it.")
        case .noFolder: tr("There is no folder %@", Words.home(path))
        case .notARepository: tr("%@ is not a Git repository", Words.home(path))
        case .noFork: tr("There is no main branch to compare with")
        case let .noPoint(point): tr("%@ is no longer in the repository", point.name)
        case let .failed(message): message
        }
    }
}
