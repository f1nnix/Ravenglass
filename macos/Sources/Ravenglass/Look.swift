// The colours and fonts of now: the theme in the light or the dark, ready
// for layers. Every size and colour comes from Islands.

import AppKit
import Islands
import RavenglassRust

struct Look {
    let theme: Island.Theme
    let isDark: Bool
    let colors: Island.Colors

    let background, host, floating, text, dim, faint, accent, line, fill, row, rowHover, picked, selection, highlight: CGColor
    /// By `TokenKind` of the core.
    let code: [CGColor]
    let added, modified, removed: Shades

    /// The colours of a change: its bar, its lines, the words in them.
    struct Shades {
        let bar, lines, words: CGColor
    }

    init(theme: Island.Theme, isDark: Bool) {
        let c = theme.colors(dark: isDark)
        (self.theme, self.isDark, colors) = (theme, isDark, c)
        (background, host, floating, text, dim, faint) = (c.background.cg, c.host.cg, c.floating.cg, c.text.cg, c.dim.cg, c.faint.cg)
        (accent, line, fill, row, rowHover) = (c.accent.cg, c.line.cg, c.fill.cg, c.row.cg, c.rowHover.cg)
        (picked, selection, highlight) = (c.picked.cg, c.selection.cg, c.highlight.cg)
        let ink = { (light: String, dark: String) in Island.Ink(isDark ? dark : light)! }
        // `code-colours` of tokens.json, the same in every theme.
        let keyword = ink("#A3358F", "#D98AC9"), string = ink("#3D7A2A", "#9CC58B"), number = ink("#A05A12", "#D9A772")
        let type = ink("#1D7F7A", "#7CC4C0"), function = ink("#2A66AE", "#7FB2E5"), property = ink("#7A6413", "#C3B07A")
        // Comments are read here like the rest, so they aren't `faint`.
        code = [keyword, string, c.dim, number, type, function, number, keyword, c.dim, c.dim, property, keyword].map(\.cg)
        let shades = { (i: Island.Ink) in Shades(bar: i.cg, lines: i.opacity(isDark ? 0.08 : 0.06).cg, words: i.opacity(isDark ? 0.24 : 0.17).cg) }
        added = shades(string)
        modified = shades(function)
        // What is gone is coral in every theme: a theme of one colour has
        // no other for it.
        removed = shades(Island.Theme.facets.colors(dark: isDark).ink(.coral))
    }

    @MainActor static var now = Look(theme: Settings.theme, isDark: NSApp.effectiveAppearance.isDark)
}

extension Island.Ink {
    var cg: CGColor { CGColor(srgbRed: r, green: g, blue: b, alpha: a) }
    var ns: NSColor { NSColor(srgbRed: r, green: g, blue: b, alpha: a) }
}

extension CGColor {
    var ns: NSColor { NSColor(cgColor: self) ?? .textColor }
}

extension NSAppearance {
    var isDark: Bool { bestMatch(from: [.aqua, .darkAqua]) == .darkAqua }
}

extension Island.Text {
    var font: NSFont {
        let w: NSFont.Weight = switch weight {
        case 700: .bold
        case 600: .semibold
        case 500: .medium
        default: .regular
        }
        return switch self {
        case .code: .monospacedSystemFont(ofSize: size, weight: w)
        case .number: .monospacedDigitSystemFont(ofSize: size, weight: w)
        default: .systemFont(ofSize: size, weight: w)
        }
    }
}

/// What the user chose for every window.
@MainActor enum Settings {
    /// A scripted run has its own, which nobody sees again.
    private static var script: [String: Any]? = Script.isOn ? [:] : nil

    private static func get<T>(_ key: String) -> T? { (script.map { $0[key] } ?? UserDefaults.standard.object(forKey: key)) as? T }
    private static func set(_ key: String, _ value: Any) {
        if script != nil { script?[key] = value } else { UserDefaults.standard.set(value, forKey: key) }
    }

    static var theme: Island.Theme {
        get { let id: String? = get("theme"); return Island.Theme.all.first { $0.id == id } ?? .facets }
        set { set("theme", newValue.id) }
    }

    enum Light: String { case system, light, dark }

    static var light: Light {
        get { get("light").flatMap(Light.init) ?? .system }
        set { set("light", newValue.rawValue) }
    }

    enum Movement: String { case always, system, off }

    /// Whether things move to their new places. A scripted run begins without:
    /// the result has to be the same, and a window nobody sees gets no frames.
    static var movement: Movement {
        get { get("movement").flatMap(Movement.init) ?? (Script.isOn ? .off : .always) }
        set { set("movement", newValue.rawValue) }
    }

    /// Of the code; the interface keeps its own.
    static var codeSize: CGFloat {
        get { get("codeSize") ?? Island.Text.code.size }
        set { set("codeSize", min(max(newValue, 10), 22)) }
    }

    static var sidebar: CGFloat {
        get { get("sidebar") ?? Island.Window.list }
        set { set("sidebar", newValue) }
    }

    /// How wide the guide is beside the code, once the user has moved the line.
    static var guide: CGFloat? {
        get { get("guide") }
        set { if let newValue { set("guide", newValue) } }
    }

    static var isSidebarHidden: Bool {
        get { get("sidebarHidden") ?? false }
        set { set("sidebarHidden", newValue) }
    }

    /// Folders opened before, the last one first.
    static var recent: [String] {
        get { get("recent") ?? [] }
        set { set("recent", Array(newValue.prefix(12))) }
    }

    /// The skill for Claude Code isn't wanted: nobody asks again.
    static var isSkillDeclined: Bool {
        get { get("skillDeclined") ?? false }
        set { set("skillDeclined", newValue) }
    }

    /// Copies of projects the user pointed at, so that nobody asks again.
    static var copies: [String] {
        get { get("copies") ?? [] }
        set { set("copies", newValue) }
    }

    /// At GitLab. Their tokens are in the Keychain.
    static var accounts: [AccountItem] {
        get { (get("accounts") as [[String: String]]? ?? []).compactMap { a in a["address"].flatMap { address in a["user"].map { AccountItem(address: address, user: $0) } } } }
        set { set("accounts", newValue.map { ["address": $0.address, "user": $0.user] }) }
    }

    /// Folders with a window when the program ended.
    static var windows: [String] {
        get { get("windows") ?? [] }
        set { set("windows", newValue) }
    }
}

/// A view that takes its colours from the look by itself.
@MainActor protocol Styled: NSView {
    func restyle()
}

extension NSView {
    /// This view and all in it.
    func restyleAll() {
        (self as? Styled)?.restyle()
        for v in subviews { v.restyleAll() }
    }
}
