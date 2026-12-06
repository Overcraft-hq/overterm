import Foundation

/// What typing in a note asks to complete — a `[[link`, its `#heading`, or
/// a `#tag` — and what the vault offers for it. Pure.
package enum NoteCompletion {
    package enum Context: Equatable {
        /// `[[Pla|`: the query, and where it starts (UTF-16, in the line).
        case link(query: String, start: Int)
        /// `[[Plan#Go|`: the note, the heading typed so far, where that starts.
        case heading(target: String, query: String, start: Int)
        /// `#pro|`: after the `#`.
        case tag(query: String, start: Int)
        /// `/tab|` at a line's start: a command to put there (`NoteSlashCommands`).
        case slash(query: String, start: Int)
        /// `sta|` at a line's start in the properties block: a key the
        /// vault's notes use (NOTE-G11).
        case property(query: String, start: Int)
        /// `tags: [work, pro|` in the properties block: a tag, no `#`.
        case propertyTag(query: String, start: Int)
    }

    package struct Candidate: Equatable {
        package var label: String
        package var insert: String
        package var detail: String

        package init(label: String, insert: String, detail: String) {
            self.label = label
            self.insert = insert
            self.detail = detail
        }
    }

    /// From the line up to the caret. In the properties block
    /// (`inFrontmatter`) a key at the line's start, a tag in `tags:`'s
    /// value, or a link — `#` is YAML's comment there, `/` a path.
    package static func context(before line: String, inFrontmatter: Bool = false) -> Context? {
        let ns = line as NSString
        if inFrontmatter {
            let all = NSRange(location: 0, length: ns.length)
            if let key = cache.regex(#"^([\p{L}\p{N}_\-]+)$"#, []), let m = key.firstMatch(in: line, range: all) {
                return .property(query: ns.substring(with: m.range(at: 1)), start: m.range(at: 1).location)
            }
            if let tags = cache.regex(#"^(?:tags|tag):[ \t]*\[?(?:[^,\]\n]*,[ \t]*)*#?([\p{L}\p{N}_/\-]*)$"#, [.caseInsensitive]),
                let m = tags.firstMatch(in: line, range: all)
            {
                return .propertyTag(query: ns.substring(with: m.range(at: 1)), start: m.range(at: 1).location)
            }
            if let context = context(before: line), case .link = context { return context }
            if let context = context(before: line), case .heading = context { return context }
            return nil
        }
        if let slash = cache.regex(#"^[ \t]*/([\p{L}\p{N}]*)$"#, []), let m = slash.firstMatch(in: line, range: NSRange(location: 0, length: ns.length)) {
            return .slash(query: ns.substring(with: m.range(at: 1)), start: m.range(at: 1).location)
        }
        let open = ns.range(of: "[[", options: .backwards)
        if open.location != NSNotFound {
            let after = ns.substring(from: NSMaxRange(open))
            if !after.contains("]]"), !after.contains("|") {
                if let hash = after.firstIndex(of: "#") {
                    let target = String(after[..<hash])
                    let query = String(after[after.index(after: hash)...])
                    return .heading(target: target, query: query, start: NSMaxRange(open) + (target as NSString).length + 1)
                }
                return .link(query: after, start: NSMaxRange(open))
            }
        }
        guard let regex = cache.regex(#"(?:^|[\s(])#([\p{L}\p{N}_/\-]*)$"#, []),
            let match = regex.firstMatch(in: line, range: NSRange(location: 0, length: ns.length))
        else { return nil }
        let query = match.range(at: 1)
        // A heading's `# ` is not a tag; `#` at the line's start followed by nothing is either.
        if query.location == 1 && query.length == 0 { return nil }
        return .tag(query: ns.substring(with: query), start: query.location)
    }

    private static let cache = RegexCache()

    /// Whether `caret` is in the note's properties block: the note opens
    /// with a `---` line and no closing `---` (or `...`) comes before the
    /// caret's line — one still being written counts. Reads only up to it.
    package static func isInFrontmatter(_ text: NSString, at caret: Int) -> Bool {
        guard caret <= text.length, text.hasPrefix("---") else { return false }
        let first = text.lineRange(for: NSRange(location: 0, length: 0))
        guard text.substring(with: first).trimmingCharacters(in: .whitespacesAndNewlines) == "---", caret >= NSMaxRange(first) else { return false }
        var position = NSMaxRange(first)
        let caretLine = text.lineRange(for: NSRange(location: caret, length: 0)).location
        while position < caretLine {
            let line = text.lineRange(for: NSRange(location: position, length: 0))
            let content = text.substring(with: line).trimmingCharacters(in: .whitespacesAndNewlines)
            if content == "---" || content == "..." { return false }
            position = max(NSMaxRange(line), position + 1)
        }
        return true
    }

    package static func candidates(_ context: Context, index: NotesIndex, source: String, settings: ObsidianSettings) -> [Candidate] {
        switch context {
        case .link(let query, _):
            var paths = index.notes(matching: query, limit: 40)
            // Attachments too (images, PDFs) once a name is typed.
            if !query.isEmpty {
                let files = index.resolver.files.filter { !$0.lowercased().hasSuffix(".md") && $0.localizedCaseInsensitiveContains(query) }
                paths += files.prefix(max(0, 50 - paths.count))
            }
            return paths.map { path in
                let text = index.resolver.linkText(for: path, from: source, format: settings.newLinkFormat)
                let folder = LinkResolver.folder(of: path)
                return Candidate(label: (LinkResolver.name(of: path) as NSString).deletingPathExtension, insert: text, detail: folder)
            }
        case .heading(let target, let query, _):
            let path = target.isEmpty ? source : index.resolver.resolve(target, from: source)
            guard let path, let doc = index.document(path) else { return [] }
            return doc.headings.filter { query.isEmpty || $0.text.localizedCaseInsensitiveContains(query) }
                .map { Candidate(label: $0.text, insert: $0.text, detail: String(repeating: "#", count: $0.level)) }
        case .slash(let query, _):
            return NoteSlashCommands.matching(query).map { Candidate(label: $0.label, insert: $0.insert, detail: $0.detail) }
        case .property(let query, _):
            return index.propertyKeys.filter { query.isEmpty || $0.key.localizedCaseInsensitiveContains(query) }
                .sorted { $0.value != $1.value ? $0.value > $1.value : $0.key < $1.key }
                .prefix(50)
                .map { Candidate(label: $0.key, insert: $0.key + ": ", detail: "\($0.value)") }
        case .tag(let query, _), .propertyTag(let query, _):
            return index.tags.filter { query.isEmpty || $0.key.localizedCaseInsensitiveContains(query) }
                .sorted { $0.value != $1.value ? $0.value > $1.value : $0.key < $1.key }
                .prefix(50)
                .map { Candidate(label: $0.key, insert: $0.key, detail: "\($0.value)") }
        }
    }
}
