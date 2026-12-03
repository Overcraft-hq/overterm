import Foundation

/// `:` over a list page whose sections have names but no kinds to name
/// (Docker's, Activity's — Kubernetes' bar is its own, `KubeCommandBar`,
/// which reads kinds and contexts): a section by its name, then a filter.
/// `:images` goes to Images; `:containers status:running` goes there
/// filtered; `:/web` filters the section shown. The section's word
/// completes (Tab, or ↩ on a word that isn't whole yet), ↑↓ move, Esc
/// closes. What the filter says is the page's own filter syntax (`/`'s),
/// handed over as typed (CON-G4). Pure.
package struct ResourceCommandBar: Equatable {
    /// A section the bar can go to: its name as typed, and what it's called.
    package struct Section: Equatable, Sendable {
        /// Lowercased, one word: `containers`, `leftbehind`.
        package var name: String
        package var title: String
        /// Other words that mean it: `container`, `left`.
        package var aliases: [String]

        package init(name: String, title: String, aliases: [String] = []) {
            let name = name.lowercased()
            // The singular too: `image` for `images`.
            var words = aliases.map { $0.lowercased() }
            if name.count > 2, name.hasSuffix("s") { words.append(String(name.dropLast())) }
            self.name = name
            self.title = title
            self.aliases = words.filter { $0 != name }
        }

        package var words: [String] { [name] + aliases }
    }

    package struct Completion: Equatable, Identifiable, Sendable {
        package var text: String
        package var detail: String
        package var id: String { text }
    }

    /// What ↩ does: a section (nil: the one shown) and a filter (nil: as it is).
    package struct Command: Equatable, Sendable {
        package var section: String?
        package var filter: String?

        package init(section: String? = nil, filter: String? = nil) {
            self.section = section
            self.filter = filter
        }
    }

    package let sections: [Section]
    package var text = "" {
        didSet {
            index = 0
            problem = nil
        }
    }
    package var index = 0
    /// Why the last ↩ did nothing.
    package var problem: String?

    package init(sections: [Section]) { self.sections = sections }

    /// The section's word while it is typed; nil once a space or a `/` follows.
    package var currentWord: String? {
        let typed = text.hasPrefix(":") ? String(text.dropFirst()) : text
        guard !typed.contains(where: \.isWhitespace), !typed.hasPrefix("/") else { return nil }
        return typed
    }

    /// The sections the word may become: whole names first, then those a
    /// word starts with, then the rest that contain it.
    package var results: [Completion] {
        guard let word = currentWord?.lowercased() else { return [] }
        let ranked = sections.enumerated().compactMap { offset, section -> (Completion, Int, Int)? in
            let rank: Int? =
                word.isEmpty
                ? 0
                : section.words.contains(word)
                    ? 0
                    : section.words.contains { $0.hasPrefix(word) }
                        ? 1
                        : section.words.contains { $0.contains(word) } ? 2 : nil
            return rank.map { (Completion(text: section.name, detail: section.title), $0, offset) }
        }
        return ranked.sorted { ($0.1, $0.2) < ($1.1, $1.2) }.map(\.0)
    }

    package var selected: Completion? {
        let results = results
        return results.indices.contains(index) ? results[index] : nil
    }

    package mutating func move(_ offset: Int) {
        let count = results.count
        guard count > 0 else { return }
        index = ((index + offset) % count + count) % count
    }

    /// Tab: the word becomes the highlighted section, a space after it for the filter.
    package mutating func complete() {
        guard currentWord != nil, let completion = selected else { return }
        text = completion.text + " "
    }

    /// ↩: the word completed when it isn't a whole name yet, then read;
    /// nil, with `problem` said, when it names no section.
    package mutating func command() -> Command? {
        if let word = currentWord?.lowercased(), !word.isEmpty, section(named: word) == nil, selected != nil {
            complete()
        }
        let parsed = Self.parse(text, sections: sections)
        if parsed == nil {
            let first = Self.words(text).first ?? ""
            problem = first.isEmpty ? nil : "No section called \(first) — \(sections.map(\.name).joined(separator: ", "))"
        }
        return parsed
    }

    /// The section a whole word names.
    package func section(named word: String) -> Section? {
        sections.first { $0.words.contains(word.lowercased()) }
    }

    /// `<section>[ [/]filter…]` or `/filter…`. nil when the first word is
    /// no section's, or nothing is typed.
    package static func parse(_ text: String, sections: [Section]) -> Command? {
        var line = text.trimmingCharacters(in: .whitespaces)
        if line.hasPrefix(":") { line = String(line.dropFirst()).trimmingCharacters(in: .whitespaces) }
        guard !line.isEmpty else { return nil }
        if line.hasPrefix("/") { return Command(filter: String(line.dropFirst()).trimmingCharacters(in: .whitespaces)) }
        let first = words(line).first ?? ""
        guard let section = sections.first(where: { $0.words.contains(first.lowercased()) }) else { return nil }
        var rest = line.dropFirst(first.count).trimmingCharacters(in: .whitespaces)
        if rest.hasPrefix("/") { rest = String(rest.dropFirst()).trimmingCharacters(in: .whitespaces) }
        return Command(section: section.name, filter: rest.isEmpty ? nil : rest)
    }

    private static func words(_ text: String) -> [String] {
        let line = text.hasPrefix(":") ? String(text.dropFirst()) : text
        return line.split(whereSeparator: \.isWhitespace).map(String.init)
    }
}
