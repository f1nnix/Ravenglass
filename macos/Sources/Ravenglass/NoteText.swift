// What people wrote at GitLab, as it is read here. It is Markdown: emphasis,
// code and links are shown as such, the rest as it was typed.

import AppKit
import Islands
import RavenglassRust

@MainActor enum NoteText {
    /// All of a thread: who, when, and under that what. `project`: its page,
    /// where its files are.
    static func make(_ t: ThreadItem, project: URL?) -> NSAttributedString {
        let out = NSMutableAttributedString()
        if let kind = t.remark, let n = t.notes.first {
            let head = NSMutableAttributedString(string: kind.name, attributes: [.font: Island.Text.rowStrong.font, .foregroundColor: Look.now.colors.ink(kind.facet).ns, .paragraphStyle: style(after: 2)])
            let said = [tr("from the guide")] + about(t)
            head.append(NSAttributedString(string: "  " + said.joined(separator: " · ") + "\n", attributes: [.font: Island.Text.small.font, .foregroundColor: Look.now.dim.ns, .paragraphStyle: style(after: 2)]))
            out.append(head)
            out.append(body(n.text, nil, places: true))
            return out
        }
        for (i, n) in t.notes.enumerated() {
            if i > 0 { out.append(NSAttributedString(string: "\n")) }
            let said = [Words.ago(n.time)] + (i == 0 ? about(t) : [])
            let head = NSMutableAttributedString(string: n.author, attributes: [.font: Island.Text.rowStrong.font, .foregroundColor: Look.now.text.ns])
            head.append(NSAttributedString(string: "  " + said.joined(separator: " · ") + "\n", attributes: [.font: Island.Text.small.font, .foregroundColor: Look.now.dim.ns]))
            if n.isMine {
                head.insert(NSAttributedString(string: " · ", attributes: [.font: Island.Text.small.font, .foregroundColor: Look.now.dim.ns]), at: head.length - 1)
                head.insert(NSAttributedString(string: tr("Change"), attributes: [.font: Island.Text.small.font, .foregroundColor: Look.now.dim.ns, .link: "\(edit)\(n.id)"]), at: head.length - 1)
            }
            head.addAttribute(.paragraphStyle, value: style(before: i > 0 ? Island.Page.between : 0, after: 2), range: NSRange(location: 0, length: head.length))
            out.append(head)
            out.append(body(n.text, project))
        }
        return out
    }

    /// Where the word by a comment of one's own leads. Nothing that is written
    /// in a comment can: those are addresses of pages.
    static let edit = "edit:"
    /// A place in the code, in a text of the guide; the number after it is
    /// the core's.
    static let place = "guide:"

    /// The link that such a one leads by, if it is one.
    static func place(_ url: URL?) -> String? { url?.scheme == "guide" ? url?.absoluteString : nil }

    /// What has to be known about its place.
    static func about(_ t: ThreadItem) -> [String] {
        [t.file.map { tr("about %@", $0) }, t.isOfFile ? tr("about the whole file") : t.hasMoved ? tr("the line has changed since") : nil, t.isResolved ? tr("resolved") : nil].compactMap { $0 }
    }

    /// Its beginning, for a row.
    static func line(_ n: NoteItem) -> String { line(n.text) }

    static func line(_ text: String) -> String {
        let first = text.split(whereSeparator: \.isNewline).first { !isFence($0) } ?? ""
        return prose(String(first), nil).string.trimmingCharacters(in: .whitespaces)
    }

    private static func style(before: CGFloat = 0, after: CGFloat = 0) -> NSParagraphStyle {
        let p = NSMutableParagraphStyle()
        (p.paragraphSpacingBefore, p.paragraphSpacing) = (before, after)
        return p
    }

    /// Quotes in quotes, a hundred and more in a line: nobody writes that to be
    /// read, and the system's reader and the page's layout go as deep. Such a
    /// text is shown as it is.
    static func isTooDeep(_ text: String) -> Bool {
        var deep = 0, isBefore = true
        for b in text.utf8 {
            switch b {
            case UInt8(ascii: "\n"), UInt8(ascii: "\r"): (deep, isBefore) = (0, true)
            case UInt8(ascii: ">") where isBefore:
                deep += 1
                if deep > 100 { return true }
            // Lists may stand between them.
            case UInt8(ascii: " "), UInt8(ascii: "\t"), UInt8(ascii: "-"), UInt8(ascii: "*"), UInt8(ascii: "+"), UInt8(ascii: "."), UInt8(ascii: ")"), UInt8(ascii: "0")...UInt8(ascii: "9"): break
            default: isBefore = false
            }
        }
        return false
    }

    private static func isFence(_ line: Substring) -> Bool {
        let l = line.drop { $0 == " " }
        return l.hasPrefix("```") || l.hasPrefix("~~~")
    }

    private static func body(_ text: String, _ project: URL?, places: Bool = false) -> NSAttributedString {
        let out = NSMutableAttributedString(), lines = text.replacingOccurrences(of: "\r\n", with: "\n").trimmingCharacters(in: .whitespacesAndNewlines).split(separator: "\n", omittingEmptySubsequences: false)
        var part: [Substring] = [], isCode = false
        let end = {
            guard !part.isEmpty else { return }
            if out.length > 0 { out.append(NSAttributedString(string: "\n", attributes: plain)) }
            out.append(isCode ? NSAttributedString(string: part.joined(separator: "\n"), attributes: code) : prose(part.joined(separator: "\n"), project, places: places))
            part = []
        }
        for l in lines {
            guard isFence(l) else { part.append(l); continue }
            end()
            // How GitLab writes down a change that is proposed.
            if !isCode, l.contains("suggestion") {
                if out.length > 0 { out.append(NSAttributedString(string: "\n", attributes: plain)) }
                out.append(NSAttributedString(string: tr("Proposed instead:"), attributes: [.font: Island.Text.small.font, .foregroundColor: Look.now.dim.ns, .paragraphStyle: style()]))
            }
            isCode.toggle()
        }
        end()
        return out
    }

    private static var plain: [NSAttributedString.Key: Any] { [.font: Island.Text.row.font, .foregroundColor: Look.now.text.ns, .paragraphStyle: style()] }
    private static var code: [NSAttributedString.Key: Any] { [.font: Island.Text.code.font, .foregroundColor: Look.now.text.ns, .paragraphStyle: style()] }

    private static func prose(_ s: String, _ project: URL?, places: Bool = false) -> NSAttributedString {
        let options = AttributedString.MarkdownParsingOptions(allowsExtendedAttributes: false, interpretedSyntax: .inlineOnlyPreservingWhitespace, failurePolicy: .returnPartiallyParsedIfPossible)
        guard !isTooDeep(s), let read = try? AttributedString(markdown: s, options: options) else { return NSAttributedString(string: s, attributes: plain) }
        let out = NSMutableAttributedString()
        for r in read.runs {
            var a = plain
            let intent = r.inlinePresentationIntent ?? []
            if intent.contains(.code) { a[.font] = Island.Text.code.font }
            if intent.contains(.stronglyEmphasized) { a[.font] = Island.Text.rowStrong.font }
            if intent.contains(.emphasized), let f = a[.font] as? NSFont { a[.font] = NSFontManager.shared.convert(f, toHaveTrait: .italicFontMask) }
            if intent.contains(.strikethrough) { a[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
            if let link = (r.link ?? r.imageURL).flatMap({ safe($0, project) }) { (a[.link], a[.foregroundColor]) = (link, Look.now.accent.ns) }
            if places, let link = place(r.link) { (a[.link], a[.foregroundColor]) = (link, Look.now.accent.ns) }
            let words = String(read[r.range].characters)
            out.append(NSAttributedString(string: words == "\u{FFFC}" ? tr("Picture") : words, attributes: a))
        }
        link(out)
        return out
    }

    /// An address that is written as it is leads there too.
    static func link(_ out: NSMutableAttributedString) {
        let all = NSRange(location: 0, length: out.length)
        addresses?.enumerateMatches(in: out.string, range: all) { m, _, _ in
            guard let m, let link = m.url.flatMap({ safe($0) }), out.attribute(.link, at: m.range.location, effectiveRange: nil) == nil else { return }
            out.addAttributes([.link: link, .foregroundColor: Look.now.accent.ns], range: m.range)
        }
    }

    /// One for all: to make it takes longer than to read a note.
    private static let addresses = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue)

    /// Somebody else wrote it: it may lead to a page, never into a program.
    /// What was added to a comment is beside its project.
    static func safe(_ url: URL, _ project: URL? = nil) -> URL? {
        if let project, url.scheme == nil, url.host() == nil, url.path().hasPrefix("/uploads/"), !url.path().contains("..") { return URL(string: project.absoluteString + url.path()) }
        return ["http", "https"].contains(url.scheme?.lowercased()) && url.host() != nil ? url : nil
    }
}

extension RemarkKind {
    var name: String {
        switch self {
        case .problem: tr("Problem")
        case .question: tr("Question")
        case .note: tr("Note")
        }
    }

    /// The colour of a callout of this kind.
    var facet: Island.Facet {
        switch self {
        case .problem: .coral
        case .question: .violet
        case .note: .indigo
        }
    }
}
