import Foundation

/// A note an agent asks to add (`notes_add`, NOTE-N2, D-14 (b)): what the
/// file will hold and what the person is asked with. Pure.
///
/// The file is new — its name made from the title, never a path — headed
/// with properties saying which agent, checkout and branch wrote it; the
/// title and body have what looks like a secret masked (`Secrets`) before
/// they are shown or written.
package struct NoteAddition: Equatable {
    /// Who wrote it, as the header says; nil parts left out.
    package struct Author: Equatable {
        package var agent: String?
        package var checkout: String?
        package var branch: String?

        package init(agent: String? = nil, checkout: String? = nil, branch: String? = nil) {
            self.agent = agent
            self.checkout = checkout
            self.branch = branch
        }
    }

    /// The note's name: the file's, without `.md`.
    package let name: String
    /// The body, masked.
    package let body: String
    package let author: Author

    /// The longest body an agent may add.
    package static let maxBody = 200_000
    /// How many of its first lines the question shows.
    package static let shownLines = 8

    package init(title: String, body: String, author: Author) {
        name = Self.name(Self.masked(title))
        self.body = Self.masked(body)
        self.author = author
    }

    /// A title as a file's name: one line, no slash or colon to leave the
    /// folder by, no leading dot to hide it; "Note" when nothing is left.
    package static func name(_ title: String) -> String {
        var name = String(title.map { $0.isNewline || $0 == "\t" ? " " : $0 })
        for bad in ["/", ":", "\\", "\0"] { name = name.replacingOccurrences(of: bad, with: "-") }
        name = name.trimmingCharacters(in: .whitespaces)
        while name.hasPrefix(".") { name.removeFirst() }
        if name.lowercased().hasSuffix(".md") { name = String(name.dropLast(3)) }
        name = String(name.prefix(120)).trimmingCharacters(in: .whitespaces)
        return name.isEmpty ? "Note" : name
    }

    /// What an agent wrote, with credentials and URLs' passwords masked.
    package static func masked(_ text: String) -> String {
        Secrets.scrubCredentials(Secrets.maskURLs(in: text))
    }

    /// The file's text: the header's properties, then the body.
    package func text(added: Date) -> String {
        var lines = ["---"]
        if let agent = author.agent { lines.append("added-by: \(Self.quoted(agent))") }
        if let checkout = author.checkout { lines.append("checkout: \(Self.quoted(checkout))") }
        if let branch = author.branch { lines.append("branch: \(Self.quoted(branch))") }
        let format = ISO8601DateFormatter()
        lines.append("added: \(format.string(from: added))")
        lines.append("---")
        let body = body.hasSuffix("\n") ? body : body + "\n"
        return lines.joined(separator: "\n") + "\n" + body
    }

    /// A YAML double-quoted string: one line, `\` and `"` escaped.
    package static func quoted(_ value: String) -> String {
        let line = String(value.map { $0.isNewline || $0 == "\t" ? " " : $0 }).filter { !($0.asciiValue.map { $0 < 0x20 } ?? false) }
        return "\"" + line.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "\"", with: "\\\"", options: .literal) + "\""
    }

    /// The body's first lines, as the question shows them.
    package var firstLines: String {
        let all = body.split(separator: "\n", omittingEmptySubsequences: false)
        var shown = all.prefix(Self.shownLines).map { String($0.prefix(200)) }
        while shown.last?.trimmingCharacters(in: .whitespaces).isEmpty == true { shown.removeLast() }
        let more = all.count - Self.shownLines
        return shown.joined(separator: "\n") + (more > 0 ? "\n… (\(more) more lines)" : "")
    }

    /// The question's text: the title, the folder, who it will be headed
    /// with, and the first lines.
    package func question(folder: String) -> String {
        let place = folder.isEmpty ? "the vault's top folder" : "\(folder)/"
        let who = [author.agent, author.checkout, author.branch].compactMap { $0 }.joined(separator: " · ")
        return "“\(name)” in \(place)\n"
            + (who.isEmpty ? "" : "Headed with: \(who)\n")
            + "\nIt begins:\n\(firstLines)\n\nA new note: never over one that is there."
    }
}
