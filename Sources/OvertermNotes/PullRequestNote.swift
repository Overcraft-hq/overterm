import Foundation

/// A pull request's review note (NOTE-N7): `Reviews/<repo>/PR <number>.md`
/// in the vault, started with the pull request's title, link and its
/// changed files as a checklist; posted back as a comment only after the
/// whole text is shown. Pure.
package enum PullRequestNote {
    /// What gh says of the pull request.
    package struct Facts: Equatable, Sendable {
        package var number: Int
        package var title: String
        package var url: String
        package var author: String?
        package var base: String?
        package var head: String?
        package var files: [String]

        package init(number: Int, title: String, url: String, author: String? = nil, base: String? = nil, head: String? = nil, files: [String] = []) {
            self.number = number
            self.title = title
            self.url = url
            self.author = author
            self.base = base
            self.head = head
            self.files = files
        }
    }

    /// `gh pr view`'s fields for it.
    package static let viewFields = "number,title,url,author,baseRefName,headRefName,files"

    /// The note's place in the vault: one a pull request.
    package static func path(repo: String, number: Int) -> String {
        let clean = repo.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-").trimmingCharacters(in: .whitespaces)
        return "Reviews/\(clean.isEmpty ? "repository" : clean)/PR \(number).md"
    }

    /// `gh pr view --json …`'s answer read; nil when it isn't one.
    package static func facts(fromJSON data: Data) -> Facts? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let number = object["number"] as? Int,
            let title = object["title"] as? String, let url = object["url"] as? String
        else { return nil }
        let files = (object["files"] as? [[String: Any]] ?? []).compactMap { $0["path"] as? String }
        let author = (object["author"] as? [String: Any])?["login"] as? String
        return Facts(
            number: number, title: title, url: url, author: author, base: object["baseRefName"] as? String, head: object["headRefName"] as? String,
            files: files)
    }

    /// The note's first text: properties gh and the checkout say, the
    /// title and link, every changed file a task to tick, then room for notes.
    package static func text(_ facts: Facts, repo: String, checkout: String, date: Date) -> String {
        func quoted(_ value: String) -> String { "\"" + value.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "\"", with: "\\\"", options: .literal) + "\"" }
        var lines = [
            "---", "pr: \(facts.number)", "url: \(facts.url)", "repo: \(quoted(repo))",
            "checkout: \((checkout as NSString).abbreviatingWithTildeInPath)",
        ]
        if let head = facts.head { lines.append("branch: \(quoted(head))") }
        if let base = facts.base { lines.append("base: \(quoted(base))") }
        lines.append("reviewed: \(ISO8601DateFormatter.string(from: date, timeZone: .current, formatOptions: [.withFullDate]))")
        lines.append("tags: [review]")
        lines += ["---", "", "# PR #\(facts.number): \(facts.title)", "", "[\(facts.url)](\(facts.url))"]
        if let author = facts.author { lines.append("by @\(author)" + (facts.base.map { " into `\($0)`" } ?? "")) }
        lines += ["", "## Files", ""]
        lines += facts.files.isEmpty ? ["(none listed)"] : facts.files.map { "- [ ] `\($0)`" }
        lines += ["", "## Notes", "", ""]
        return lines.joined(separator: "\n")
    }

    /// The pull request a note is about — its `pr` property — and the
    /// link it was written for.
    package static func pullRequest(of text: String) -> (number: Int, url: String?)? {
        let properties = NoteParser.parse(text).properties
        guard let value = properties["pr"]?.display, let number = Int(value.trimmingCharacters(in: .whitespaces)), number > 0 else { return nil }
        return (number, properties["url"]?.display)
    }

    /// GitHub's limit for a comment's body.
    package static let commentLimit = 65_536

    /// What a post sends: the note without its properties, trimmed, cut to
    /// GitHub's size (said at the cut); nil when nothing is left.
    package static func comment(from text: String) -> String? {
        let body = NoteSections.stripFrontmatter(text).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty else { return nil }
        let marker = "\n\n… (cut: the note is longer than a comment can be)"
        guard body.count > commentLimit else { return body }
        return String(body.prefix(commentLimit - marker.count)) + marker
    }

    /// Two links name one pull request: compared without a trailing slash, case aside.
    /// A pull request's link as `owner/repo#N`: what a post names, so the
    /// question says which repository's pull request it goes to. Nil for
    /// a link that isn't a pull request's. Pure.
    package static func reference(_ link: String) -> String? {
        guard let url = URL(string: link.trimmingCharacters(in: .whitespaces)), url.scheme == "https", url.host != nil else { return nil }
        let parts = url.path.split(separator: "/").map(String.init)
        guard parts.count >= 4, parts[2] == "pull", let number = Int(parts[3]), number > 0 else { return nil }
        return "\(parts[0])/\(parts[1])#\(number)"
    }

    package static func sameLink(_ a: String?, _ b: String?) -> Bool {
        guard let a, let b else { return false }
        func clean(_ link: String) -> String {
            var link = link.trimmingCharacters(in: .whitespaces).lowercased()
            while link.hasSuffix("/") { link.removeLast() }
            return link
        }
        return clean(a) == clean(b)
    }
}
