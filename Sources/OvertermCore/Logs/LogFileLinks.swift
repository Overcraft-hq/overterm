import Foundation

/// Where a log's paths are looked for (FLOW-G9): the checkout the log
/// belongs to — a compose project's working folder, a pod's bound
/// checkout — and the folders its container mounted, container path →
/// this Mac's.
package struct LogLinkPlace: Equatable, Sendable {
    package struct Mount: Equatable, Sendable {
        /// Inside the container.
        package var destination: String
        /// On this Mac.
        package var source: String

        package init(destination: String, source: String) {
            self.destination = destination
            self.source = source
        }
    }

    package var checkout: String?
    /// Whether `checkout` is one Overterm knows (a pod's bound checkout);
    /// else — a container's working-folder label, anybody's to set — it is
    /// looked in only where it is inside a git checkout
    /// (`LogFileLinks.usableCheckout`).
    package var checkoutKnown: Bool
    package var mounts: [Mount]

    /// A mount's source as this Mac's: Docker Desktop's `/host_mnt/Users/…`
    /// unwrapped; one that is `/`, a whole volume, the home folder or
    /// above is never a place to look.
    package init(checkout: String?, checkoutKnown: Bool = true, mounts: [Mount] = [], home: String = NSHomeDirectory()) {
        self.checkout = checkout.flatMap { $0.isEmpty ? nil : $0 }
        self.checkoutKnown = checkoutKnown
        self.mounts = mounts.compactMap { mount in
            var mount = mount
            if mount.source.hasPrefix("/host_mnt/") { mount.source = String(mount.source.dropFirst("/host_mnt".count)) }
            let source = LogFileLinks.normalized(mount.source)
            guard mount.destination.hasPrefix("/"), mount.source.hasPrefix("/"), LSPWatchedFiles.watchable(source, home: home) else { return nil }
            return mount
        }
    }

    /// Nothing to look in: no link is offered.
    package var isEmpty: Bool { checkout == nil && mounts.isEmpty }
}

/// A log line's `file:line` opened in the editor (FLOW-G9): the paths a
/// line names, a container's path mapped through its mounts, else looked
/// for inside the checkout — its tail tried at the checkout's top, then a
/// bounded walk *down* the checkout, never up out of it. Only a file
/// inside the checkout or a mount's folder is opened.
package enum LogFileLinks {
    /// The most a line offers.
    package static let perLine = 3
    /// The walk's bounds: entries looked at, and depth.
    package static let searchLimit = 20_000
    package static let searchDepth = 12
    /// Folders the walk never enters: built, fetched, not the source.
    package static let skipped: Set<String> = ["node_modules", ".build", "DerivedData", "Pods", "vendor", "target", "dist", "build", "__pycache__"]

    /// Python's traceback — `File "/app/x.py", line 42` — and
    /// `path:line(:column)`, a name with an extension, not inside a word or
    /// a URL's authority (`https://acme.test:8443`).
    private static let patterns = [
        try! NSRegularExpression(pattern: #"File "([^"\n]+)", line (\d+)"#),
        try! NSRegularExpression(
            pattern: #"(?<![\w/.~@:-])((?:~|\.{1,2})?/?(?:[\w@+.-]+/)*[\w@+-][\w@+.-]*\.[A-Za-z][A-Za-z0-9]{0,9}):(\d+)(?::\d+)?"#),
    ]

    /// Each match in `line`: its UTF-16 range and its `path:line`.
    private static func matches(in line: String) -> [(range: NSRange, token: String)] {
        let text = line as NSString
        var found: [(range: NSRange, token: String)] = []
        for pattern in patterns {
            for match in pattern.matches(in: line, range: NSRange(location: 0, length: text.length)) where match.numberOfRanges >= 3 {
                found.append((match.range, text.substring(with: match.range(at: 1)) + ":" + text.substring(with: match.range(at: 2))))
            }
        }
        return found.sorted { $0.range.location < $1.range.location }
    }

    /// The `path:line` texts a line names, in order, each once.
    package static func tokens(in line: String) -> [String] {
        var seen = Set<String>()
        return Array(matches(in: line).map(\.token).filter { seen.insert($0).inserted }.prefix(perLine))
    }

    /// The token under a UTF-16 offset of `line`: the one whose match
    /// covers it.
    package static func token(at offset: Int, in line: String) -> String? {
        matches(in: line).first { offset >= $0.range.location && offset <= NSMaxRange($0.range) }?.token
    }

    /// A container's absolute path on this Mac: through the mount whose
    /// destination is its longest prefix. Pure.
    package static func mapped(_ path: String, mounts: [LogLinkPlace.Mount]) -> String? {
        guard path.hasPrefix("/") else { return nil }
        let best = mounts.filter { path == $0.destination || path.hasPrefix($0.destination == "/" ? "/" : $0.destination + "/") }
            .max { $0.destination.count < $1.destination.count }
        guard let best else { return nil }
        let rest = path.dropFirst(best.destination == "/" ? 1 : best.destination.count)
        let trimmed = rest.hasPrefix("/") ? String(rest.dropFirst()) : String(rest)
        return trimmed.isEmpty ? best.source : (best.source as NSString).appendingPathComponent(trimmed)
    }

    /// Where `path` may be, in order, before any walk: mapped through the
    /// mounts; itself when absolute; under the checkout; then its tails —
    /// `/app/src/a.ts` as `src/a.ts` and `a.ts` at the checkout's top. Pure.
    package static func candidates(_ path: String, place: LogLinkPlace) -> [String] {
        var out: [String] = []
        if let mapped = mapped(path, mounts: place.mounts) { out.append(mapped) }
        if path.hasPrefix("/") { out.append(path) }
        if let checkout = place.checkout {
            let parts = path.split(separator: "/").map(String.init).filter { $0 != "." && $0 != ".." && $0 != "~" }
            for start in parts.indices {
                out.append((checkout as NSString).appendingPathComponent(parts[start...].joined(separator: "/")))
            }
        }
        var seen = Set<String>()
        return out.map(normalized).filter { seen.insert($0).inserted }
    }

    /// Whether `file` is somewhere a link may open: inside the checkout or
    /// a mount's folder — never `..` out of them. Pure.
    package static func allowed(_ file: String, place: LogLinkPlace) -> Bool {
        let path = normalized(file)
        let roots = ([place.checkout].compactMap { $0 } + place.mounts.map(\.source)).map(normalized)
        return roots.contains { root in root != "/" && (path == root || path.hasPrefix(root + "/")) }
    }

    /// `.` and `..` taken out, and nothing else: no `/private` dropped, no
    /// link followed. Pure.
    package static func normalized(_ path: String) -> String {
        var parts: [Substring] = []
        for part in path.split(separator: "/") {
            switch part {
            case ".": continue
            case "..": if !parts.isEmpty { parts.removeLast() }
            default: parts.append(part)
            }
        }
        return (path.hasPrefix("/") ? "/" : "") + parts.joined(separator: "/")
    }

    /// `token` as a file to open, or nil: the candidates, then the walk.
    /// Only a regular file whose real path is inside a root's real path —
    /// a link out of the checkout is never followed out. Reads the disk:
    /// never on the main thread.
    package static func resolve(_ token: String, place given: LogLinkPlace, home: String = NSHomeDirectory()) -> FileLink? {
        let (path, line) = FileLink.split(token)
        var place = given
        place.checkout = usableCheckout(given, home: home)
        guard let path, !place.isEmpty else { return nil }
        let roots = ([place.checkout].compactMap { $0 } + place.mounts.map(\.source)).compactMap(realPath)
        let expanded = (path as NSString).expandingTildeInPath
        for candidate in candidates(expanded, place: place) where allowed(candidate, place: place) {
            if let real = openable(candidate, roots: roots) { return FileLink(url: URL(fileURLWithPath: real), line: line) }
        }
        guard let checkout = place.checkout, let found = search(expanded, in: checkout), let real = openable(found, roots: roots) else { return nil }
        return FileLink(url: URL(fileURLWithPath: real), line: line)
    }

    /// The checkout to look in: a known one as it is; a container's label
    /// never `/`, a folder right under it, a volume, `~` or above, and only
    /// inside a git checkout — its `.git` found walking up, never at the
    /// home folder (a dotfiles repository there is no checkout of this
    /// log's) nor right under `/`. Reads the disk.
    package static func usableCheckout(_ place: LogLinkPlace, home: String = NSHomeDirectory()) -> String? {
        guard let checkout = place.checkout, let real = realPath(checkout) else { return nil }
        let realHome = realPath(home) ?? home
        guard LSPWatchedFiles.watchable(real, home: realHome) else { return nil }
        if place.checkoutKnown { return checkout }
        var folder = URL(fileURLWithPath: real)
        for _ in 0..<64 {
            let path = folder.path
            guard folder.pathComponents.count > 2, path != realHome, !realHome.hasPrefix(path + "/") else { return nil }
            if FileManager.default.fileExists(atPath: folder.appendingPathComponent(".git").path) { return checkout }
            folder = folder.deletingLastPathComponent()
        }
        return nil
    }

    /// `path`'s real path — every link resolved — when it is a regular file
    /// inside one of `roots` (real paths too); nil otherwise.
    private static func openable(_ path: String, roots: [String]) -> String? {
        guard let real = realPath(path), roots.contains(where: { $0 != "/" && (real == $0 || real.hasPrefix($0 + "/")) }),
            (try? URL(fileURLWithPath: real).resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true
        else { return nil }
        return real
    }

    /// `realpath(3)`: nil when it doesn't exist.
    package static func realPath(_ path: String) -> String? {
        guard let resolved = realpath(path, nil) else { return nil }
        defer { free(resolved) }
        return String(cString: resolved)
    }

    /// The file under `checkout` whose path ends with the most of `path`'s
    /// components — its name at least — walking down only, bounded by
    /// `limit` entries and `depth`; ties to the shorter path.
    package static func search(_ path: String, in checkout: String, limit: Int = searchLimit, depth: Int = searchDepth) -> String? {
        let parts = path.split(separator: "/").map(String.init).filter { $0 != "." && $0 != ".." }
        guard let name = parts.last, !name.isEmpty else { return nil }
        let root = URL(fileURLWithPath: checkout).standardizedFileURL
        guard
            let walk = FileManager.default.enumerator(
                at: root, includingPropertiesForKeys: [.isRegularFileKey, .isDirectoryKey], options: [.skipsHiddenFiles, .skipsPackageDescendants])
        else { return nil }
        var seen = 0
        var best: (score: Int, path: String)?
        while let url = walk.nextObject() as? URL {
            seen += 1
            if seen > limit { break }
            let values = try? url.resourceValues(forKeys: [.isRegularFileKey, .isDirectoryKey])
            if values?.isDirectory == true {
                if skipped.contains(url.lastPathComponent) || walk.level >= depth { walk.skipDescendants() }
                continue
            }
            guard url.lastPathComponent == name, values?.isRegularFile == true else { continue }
            let found = url.standardizedFileURL.path
            let score = matchingTail(found, parts)
            if let current = best, score < current.score || (score == current.score && found.count >= current.path.count) { continue }
            best = (score, found)
        }
        return best?.path
    }

    /// How many of `parts`' last components `path` ends with. Pure.
    package static func matchingTail(_ path: String, _ parts: [String]) -> Int {
        let components = path.split(separator: "/").map(String.init)
        var count = 0
        while count < parts.count, count < components.count, components[components.count - 1 - count] == parts[parts.count - 1 - count] { count += 1 }
        return count
    }
}
