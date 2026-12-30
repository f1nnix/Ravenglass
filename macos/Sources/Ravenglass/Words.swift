// Texts. The English one is the key; Localizable.xcstrings has the others.
// Counts are keys of their own there, with the forms each language needs.

import Foundation

func tr(_ key: String) -> String { NSLocalizedString(key, comment: "") }

func tr(_ key: String, _ args: CVarArg...) -> String { String(format: tr(key), locale: .current, arguments: args) }

/// `%lld files` and the like.
func count(_ key: String, _ n: Int) -> String { String.localizedStringWithFormat(tr(key), n) }
func count(_ key: String, _ n: Int, _ name: String) -> String { String.localizedStringWithFormat(tr(key), n, name) }

enum Words {
    static func bytes(_ n: UInt64) -> String { ByteCountFormatter.string(fromByteCount: Int64(clamping: n), countStyle: .file) }

    /// One for all: to make it takes longer than to draw a row.
    private static let age = {
        let f = RelativeDateTimeFormatter()
        // The shortest is "3h ago" in English, but "-3 ч" in Russian.
        f.unitsStyle = Locale.current.language.languageCode == .english ? .abbreviated : .short
        return f
    }()

    static func ago(_ time: Int64) -> String {
        // A server's clock may be a little ahead.
        if abs(Date().timeIntervalSince1970 - TimeInterval(time)) < 60 { return tr("just now") }
        return age.localizedString(for: Date(timeIntervalSince1970: TimeInterval(time)), relativeTo: Date())
    }

    static func home(_ path: String) -> String { (path as NSString).abbreviatingWithTildeInPath }

    /// `+12 −3`
    static func size(_ added: Int, _ removed: Int) -> String {
        [added > 0 ? "+\(added.formatted())" : nil, removed > 0 ? "−\(removed.formatted())" : nil].compactMap { $0 }.joined(separator: " ")
    }
}
