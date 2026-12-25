import Foundation

/// What a pane's header calls it: the program first, its folder after.
///
/// A shell at its prompt titles itself with its folder, so the program was
/// the one thing the header never said there; a program that sets a title
/// says itself, and its folder was said nowhere.
package struct PaneTitle: Equatable {
    package let name: String
    /// The last part of its folder; nil when unknown, or already the name.
    package let folder: String?

    /// `name`: one given by hand, kept as it is.
    package init(
        name: String? = nil, title: String, directory: String?, shell: String = PaneTitle.loginShell, home: String = NSHomeDirectory(),
        host: String = PaneTitle.thisHost()
    ) {
        // `me@host:~/src`, as many shells title themselves: here it is the
        // folder; another host's is where the pane is, said whole.
        let prompt = Self.prompt(title)
        let isElsewhere = prompt.map { !Self.isSame($0.host, host) } ?? false
        let title = isElsewhere ? title : prompt?.path ?? title
        let folder = isElsewhere ? nil : directory.flatMap { Self.folder($0, home: home) }
        let shown = name ?? (isElsewhere ? title : Self.isFolder(title, directory: directory, home: home) ? shell : Self.shortened(title))
        self.name = shown
        self.folder = folder == shown ? nil : folder
    }

    package static let loginShell: String = {
        let name = (ProcessInfo.processInfo.environment["SHELL"] as NSString?)?.lastPathComponent ?? ""
        return name.isEmpty ? "zsh" : name
    }()

    package static func thisHost() -> String {
        var buffer = [CChar](repeating: 0, count: 256)
        guard gethostname(&buffer, buffer.count - 1) == 0 else { return "" }
        return String(decoding: buffer.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
    }

    /// `user@host:path` and nothing else but the path's own spaces.
    private static func prompt(_ title: String) -> (host: String, path: String)? {
        guard let colon = title.firstIndex(of: ":"), let at = title[..<colon].firstIndex(of: "@"), at != title.startIndex else { return nil }
        let host = title[title.index(after: at)..<colon]
        let path = title[title.index(after: colon)...].trimmingCharacters(in: .whitespaces)
        guard !host.isEmpty, !title[..<colon].contains(where: { $0.isWhitespace || $0 == "/" }), path.hasPrefix("~") || path.hasPrefix("/") else { return nil }
        return (String(host), path)
    }

    /// By the first label, as shells write it (`%m`).
    private static func isSame(_ one: String, _ other: String) -> Bool {
        func short(_ host: String) -> Substring { host.lowercased().prefix { $0 != "." } }
        return short(one) == short(other)
    }

    /// `./scripts/dev.sh` is `dev.sh`: a command that is nothing but a path.
    private static func shortened(_ title: String) -> String {
        guard title.contains("/"), !title.contains(" ") else { return title }
        let last = (title as NSString).lastPathComponent
        return last.isEmpty ? title : last
    }

    private static func folder(_ path: String, home: String) -> String? {
        if path == home { return "~" }
        let last = (path as NSString).lastPathComponent
        return last.isEmpty ? nil : last
    }

    /// The title is where the shell is, not what runs: a path and nothing
    /// else, or the folder itself, spaces and all.
    private static func isFolder(_ title: String, directory: String?, home: String) -> Bool {
        let title = title.trimmingCharacters(in: .whitespaces)
        if title.isEmpty || title == "~" { return true }
        if title.hasPrefix("/") || title.hasPrefix("~/"), !title.contains(" ") { return true }
        guard let directory else { return false }
        let full = title.hasPrefix("~/") ? home + title.dropFirst() : title
        return full == directory || title == (directory as NSString).lastPathComponent
    }
}
