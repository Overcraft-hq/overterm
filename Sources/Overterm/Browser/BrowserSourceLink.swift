import Foundation

/// A console line's stack frame → the file at its line in the tab's
/// checkout (Stage 8 (a) of docs/design/browser/analysis.md). The rule,
/// in order:
///
/// 1. A frame is a script's address, a line and maybe a column, as WebKit
///    writes them (`fn@http://localhost:5173/src/app.ts:12:5`, or an
///    uncaught error's `(…/app.js:12:5)`): `frames(in:)`.
/// 2. Only a page on this machine is followed (`isFetchable`: loopback —
///    localhost, 127/8, ::1, `*.localhost` — or a `file:` page): the script
///    is read (`BrowserSourceLinker`), and its source map — the
///    `sourceMappingURL` comment, or the `SourceMap` header — if the map is
///    inline (`data:`) or served by the same origin, never another host.
/// 3. With a map, the original source the map names at that line;
///    without one, the script itself.
/// 4. That source as a path in the checkout (`candidates`): an absolute
///    path inside it, Vite's `/@fs/<absolute path>`, a bundler's
///    `webpack://<name>/./src/x.ts` as `src/x.ts`, else the address's path
///    under the checkout, then under `public/`, `static/`, `src/` or
///    `app/` — the folders dev servers serve from. Never a `..`, never
///    outside the checkout once links are resolved, a regular file only.
/// 5. Nothing found, or a page elsewhere: the Web Inspector's Sources.
///
/// Pure, but for `resolve`, which asks the file system.
package enum BrowserSourceLink {
    package struct Frame: Equatable, Hashable, Sendable {
        package let url: URL
        package let line: Int
        package let column: Int?

        package init(url: URL, line: Int, column: Int?) {
            self.url = url
            self.line = line
            self.column = column
        }

        /// `app.ts:12:5` — what a link in the console says.
        package var label: String {
            let name = url.lastPathComponent.isEmpty ? (url.host ?? url.absoluteString) : url.lastPathComponent
            return "\(name):\(line)" + (column.map { ":\($0)" } ?? "")
        }
    }

    private nonisolated(unsafe) static let framePattern = try? NSRegularExpression(
        pattern: #"((?:https?|file)://[^\s()<>"'`]+?):(\d+)(?::(\d+))?(?=$|[\s)\]>"'`,;])"#)

    /// The frames a console message names, each once, in the order they
    /// first appear — a script's address followed by `:line` and maybe
    /// `:column`.
    package static func frames(in message: String) -> [Frame] {
        var seen: Set<Frame> = []
        return frameRanges(in: message).map(\.frame).filter { seen.insert($0).inserted }
    }

    /// The frames with their places in `message` — where the console
    /// draws each as a link.
    package static func frameRanges(in message: String) -> [(frame: Frame, range: NSRange)] {
        guard let regex = framePattern else { return [] }
        let text = message as NSString
        return regex.matches(in: message, range: NSRange(location: 0, length: text.length)).prefix(200).compactMap { match in
            guard let url = URL(string: text.substring(with: match.range(at: 1))), let line = Int(text.substring(with: match.range(at: 2))), line > 0
            else { return nil }
            let column = match.range(at: 3).location == NSNotFound ? nil : Int(text.substring(with: match.range(at: 3)))
            return (Frame(url: url, line: line, column: column), match.range)
        }
    }

    /// A page whose scripts may be read to follow a frame: this machine's
    /// own (loopback) or a file.
    package static func isFetchable(_ url: URL) -> Bool {
        if url.isFileURL { return true }
        guard ["http", "https"].contains(url.scheme?.lowercased() ?? ""), var host = url.host?.lowercased() else { return false }
        if host.hasPrefix("[") { host = String(host.dropFirst().dropLast()) }
        if host == "localhost" || host.hasSuffix(".localhost") || host == "::1" { return true }
        let parts = host.split(separator: ".")
        return parts.count == 4 && parts[0] == "127" && parts.allSatisfy { Int($0).map { (0...255).contains($0) } ?? false }
    }

    /// The `sourceMappingURL` a script ends with (`//# …` or `//@ …`), the
    /// last one: a bundle may hold its parts' own.
    package static func sourceMappingURL(in script: String) -> String? {
        let tail = script.count > 100_000 ? String(script.suffix(100_000)) : script
        guard let regex = try? NSRegularExpression(pattern: #"(?m)^[ \t]*//[#@][ \t]*sourceMappingURL=([^\s'"]+)[ \t]*$"#) else { return nil }
        let text = tail as NSString
        guard let match = regex.matches(in: tail, range: NSRange(location: 0, length: text.length)).last else { return nil }
        return text.substring(with: match.range(at: 1))
    }

    /// Where a map is, for `reference` in the script at `script`: an inline
    /// `data:` map's bytes, or an address of the same origin (scheme, host
    /// and port) as the script — nil for any other.
    package enum MapPlace: Equatable {
        case inline(Data)
        case remote(URL)
    }

    package static func mapPlace(_ reference: String, script: URL) -> MapPlace? {
        if reference.lowercased().hasPrefix("data:") {
            guard let comma = reference.firstIndex(of: ",") else { return nil }
            let head = reference[..<comma].lowercased()
            let payload = String(reference[reference.index(after: comma)...])
            guard head.contains("json") else { return nil }
            if head.hasSuffix(";base64") { return Data(base64Encoded: payload).map(MapPlace.inline) }
            return payload.removingPercentEncoding.map { .inline(Data($0.utf8)) }
        }
        guard let url = URL(string: reference, relativeTo: script)?.absoluteURL else { return nil }
        guard url.scheme == script.scheme, url.host == script.host, url.port == script.port else { return nil }
        return .remote(url)
    }

    /// A path in the checkout for `source` — an address, an absolute path,
    /// a bundler's name — first that may hold it first; relative paths are
    /// the checkout's, absolute ones must be inside it (`resolve` checks).
    package static func candidates(for source: String, relativeTo base: URL?) -> [String] {
        var text = source
        if let hash = text.firstIndex(of: "#") { text = String(text[..<hash]) }
        if let query = text.firstIndex(of: "?") { text = String(text[..<query]) }
        // webpack://<namespace>/./src/x.ts, webpack:///src/x.ts
        if let scheme = text.range(of: "://") {
            let name = text[..<scheme.lowerBound].lowercased()
            if name == "file" { return URL(string: text).map { [$0.path] } ?? [] }
            if name == "http" || name == "https" { return URL(string: text).map { servedCandidates($0.path) } ?? [] }
            let rest = text[scheme.upperBound...].split(separator: "/", omittingEmptySubsequences: false).dropFirst()
            return relative(rest.joined(separator: "/")).map { [$0] } ?? []
        }
        // A path of the file system — or an address's path on its server.
        if text.hasPrefix("/") { return [text] + servedCandidates(text) }
        // Relative: to the map's (or the script's) address.
        if let base, let url = URL(string: text, relativeTo: base)?.absoluteURL {
            return url.isFileURL ? [url.path] : servedCandidates(url.path)
        }
        return relative(text).map { [$0] } ?? []
    }

    /// An address's path as places in the checkout: Vite's `/@fs/` an
    /// absolute path; else the path itself, then under the folders dev
    /// servers serve from.
    package static func servedCandidates(_ path: String) -> [String] {
        let decoded = path.removingPercentEncoding ?? path
        if decoded.hasPrefix("/@fs/") { return [String(decoded.dropFirst(4))] }
        guard let relative = relative(decoded) else { return [] }
        return [relative] + ["public", "static", "src", "app"].map { "\($0)/\(relative)" }
    }

    /// `./src/x.ts`, `/src/x.ts` → `src/x.ts`; nil for an empty path or one
    /// that climbs (`..`).
    private static func relative(_ path: String) -> String? {
        let parts = path.split(separator: "/").map(String.init).filter { $0 != "." && !$0.isEmpty }
        guard !parts.isEmpty, !parts.contains("..") else { return nil }
        return parts.joined(separator: "/")
    }

    /// The first of `candidates` that is a regular file inside `root` once
    /// links are resolved — never outside it.
    package static func resolve(_ candidates: [String], root: URL, fileManager: FileManager = .default) -> URL? {
        let top = root.resolvingSymlinksInPath().standardizedFileURL.path
        let prefix = top.hasSuffix("/") ? top : top + "/"
        for candidate in candidates {
            guard !candidate.split(separator: "/").contains("..") else { continue }
            let url = candidate.hasPrefix("/") ? URL(fileURLWithPath: candidate) : root.appendingPathComponent(candidate)
            let real = url.resolvingSymlinksInPath().standardizedFileURL
            guard real.path.hasPrefix(prefix) else { continue }
            var isFolder: ObjCBool = false
            guard fileManager.fileExists(atPath: real.path, isDirectory: &isFolder), !isFolder.boolValue else { continue }
            return real
        }
        return nil
    }
}
