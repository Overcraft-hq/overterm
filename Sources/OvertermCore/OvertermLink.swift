import Foundation

/// An `overterm://` link, read. Any page, message or document can hold one,
/// so it is untrusted text: a link only selects or opens — never runs, types
/// or changes anything —, the ones that open a folder or a review are asked
/// about by the window, and whatever isn't exactly one of the four forms is
/// no link at all. Pure.
///
///     overterm://tab?id=<uuid>  or  overterm://tab?name=<its name>  (or both)
///     overterm://open?path=/an/absolute/folder
///     overterm://settings  or  overterm://settings/<key or section>
///     overterm://review?repo=<owner>/<name>&number=<n>
package enum OvertermLink: Equatable, Sendable {
    /// By its id, else by its name.
    case tab(id: UUID?, name: String?)
    case folder(path: String)
    /// A setting's key or a section's name; nil for the page as it was.
    case setting(String?)
    case review(repository: String, number: Int)

    package static let scheme = "overterm"
    package static let longest = 2048

    /// Why a link isn't one, in words a person can read. Never quotes it.
    package enum Problem: Error, Equatable, Sendable {
        case malformed
        case unknown
        case parameter(String)

        package var text: String {
            switch self {
            case .malformed: "It isn't written as an Overterm link is."
            case .unknown: "Overterm has no link of that kind."
            case .parameter(let name): "Its “\(name)” is missing or can't be used."
            }
        }
    }

    package static func isOne(_ url: URL) -> Bool { url.scheme?.lowercased() == scheme }

    package static func parse(_ text: String) -> Result<OvertermLink, Problem> {
        do { return .success(try read(text)) } catch let problem as Problem { return .failure(problem) } catch { return .failure(.malformed) }
    }

    private static func read(_ text: String) throws -> OvertermLink {
        guard text.utf8.count <= longest, text.utf8.allSatisfy({ $0 > 0x20 && $0 < 0x7F }), let parts = URLComponents(string: text),
            parts.scheme?.lowercased() == scheme, let kind = parts.host?.lowercased(), !kind.isEmpty,
            // URLComponents quotes a lone % itself: half an escape is no link.
            text.range(of: "%(?![0-9A-Fa-f]{2})", options: .regularExpression) == nil,
            parts.user == nil, parts.password == nil, parts.port == nil, parts.fragment == nil
        else { throw Problem.malformed }
        let path = parts.percentEncodedPath == "/" ? "" : parts.percentEncodedPath
        switch kind {
        case "tab":
            let given = try parameters(parts, path, allowed: ["id", "name"])
            let id = try given["id"].map { text in
                guard let id = UUID(uuidString: text) else { throw Problem.parameter("id") }
                return id
            }
            guard id != nil || given["name"] != nil else { throw Problem.parameter("name") }
            return .tab(id: id, name: given["name"])
        case "open":
            let given = try parameters(parts, path, allowed: ["path"])
            guard let folder = given["path"].flatMap(folder) else { throw Problem.parameter("path") }
            return .folder(path: folder)
        case "settings":
            guard parts.percentEncodedQuery == nil else { throw Problem.malformed }
            if path.isEmpty { return .setting(nil) }
            let key = path.dropFirst()
            guard key.utf8.count <= 80, key.utf8.allSatisfy({ isWord($0) || $0 == 0x2E }) else { throw Problem.parameter("setting") }
            return .setting(String(key))
        case "review":
            let given = try parameters(parts, path, allowed: ["repo", "number"])
            guard let repository = given["repo"], isRepository(repository) else { throw Problem.parameter("repo") }
            guard let digits = given["number"], (1...9).contains(digits.utf8.count), digits.utf8.allSatisfy({ (0x30...0x39).contains($0) }),
                let number = Int(digits), number > 0
            else { throw Problem.parameter("number") }
            return .review(repository: repository, number: number)
        default:
            throw Problem.unknown
        }
    }

    /// The query's parameters, each once, each one this kind takes, decoded
    /// and safe to show.
    private static func parameters(_ parts: URLComponents, _ path: String, allowed: Set<String>) throws -> [String: String] {
        guard path.isEmpty else { throw Problem.malformed }
        var given: [String: String] = [:]
        for item in parts.percentEncodedQueryItems ?? [] {
            guard allowed.contains(item.name), given[item.name] == nil else { throw Problem.malformed }
            guard let value = item.value?.removingPercentEncoding, isShowable(value) else { throw Problem.parameter(item.name) }
            given[item.name] = value
        }
        return given
    }

    /// Text a question can show as it is: no control character, nothing that
    /// hides or turns what is around it (a bidirectional override, a
    /// zero-width space), nor anything unassigned.
    package static func isShowable(_ text: String) -> Bool {
        !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && text.unicodeScalars.allSatisfy {
                switch $0.properties.generalCategory {
                case .control, .format, .lineSeparator, .paragraphSeparator, .surrogate, .privateUse, .unassigned: false
                default: true
                }
            }
    }

    /// An absolute path to a local folder, spelled plainly. Those macOS
    /// mounts a server at the moment one is looked at are refused.
    package static func folder(_ path: String) -> String? {
        var path = path
        while path.count > 1, path.hasSuffix("/") { path.removeLast() }
        guard path.hasPrefix("/"), path.count > 1, path.utf8.count <= 1024 else { return nil }
        let parts = path.dropFirst().split(separator: "/", omittingEmptySubsequences: false)
        guard parts.allSatisfy({ !$0.isEmpty && $0 != "." && $0 != ".." }) else { return nil }
        guard !["net", "network"].contains(parts[0].lowercased()) else { return nil }
        return path
    }

    /// GitHub's own rule for an owner and a repository's name.
    private static func isRepository(_ text: String) -> Bool {
        let parts = text.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2, (1...39).contains(parts[0].utf8.count), (1...100).contains(parts[1].utf8.count) else { return false }
        guard parts[0].utf8.allSatisfy({ isWord($0) && $0 != 0x5F || $0 == 0x2D }), parts[0].first != "-" else { return false }
        return parts[1].utf8.allSatisfy { isWord($0) || $0 == 0x2D || $0 == 0x2E } && parts[1] != "." && parts[1] != ".."
    }

    private static func isWord(_ byte: UInt8) -> Bool {
        (0x30...0x39).contains(byte) || (0x41...0x5A).contains(byte) || (0x61...0x7A).contains(byte) || byte == 0x5F
    }

    /// The link to a tab: its id while Overterm runs, its name after.
    package static func toTab(id: UUID, name: String) -> String {
        var parts = URLComponents()
        parts.scheme = scheme
        parts.host = "tab"
        parts.queryItems = [URLQueryItem(name: "id", value: id.uuidString)]
        if isShowable(name), name.utf8.count <= 200 { parts.queryItems?.append(URLQueryItem(name: "name", value: name)) }
        return parts.string ?? "\(scheme)://tab?id=\(id.uuidString)"
    }

    /// The repository `gh` reads pull requests of in a checkout, from `git
    /// config --get-regexp ^remote\.`: the remote gh was told is the base,
    /// else `upstream`, `github`, `origin`, else the first — gh's own order.
    /// A number means nothing without it: a fork's #12 isn't its parent's.
    package static func reviewed(remotes config: String) -> GitRemoteURL? {
        var urls: [(name: String, url: GitRemoteURL)] = []
        var base: String?
        for line in config.split(whereSeparator: \.isNewline) {
            guard let space = line.firstIndex(of: " ") else { continue }
            let key = line[..<space]
            let value = String(line[line.index(after: space)...])
            guard key.hasPrefix("remote.") else { continue }
            if key.hasSuffix(".url"), let url = GitRemoteURL(value) {
                let name = String(key.dropFirst("remote.".count).dropLast(".url".count))
                if !urls.contains(where: { $0.name == name }) { urls.append((name, url)) }
            } else if key.hasSuffix(".gh-resolved") {
                if value == "base" {
                    base = String(key.dropFirst("remote.".count).dropLast(".gh-resolved".count))
                } else {
                    return GitRemoteURL("https://github.com/\(value)")
                }
            }
        }
        for name in [base, "upstream", "github", "origin"].compactMap({ $0 }) {
            if let found = urls.first(where: { $0.name == name }) { return found.url }
        }
        return urls.first?.url
    }
}
