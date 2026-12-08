import Foundation

/// A snippet about a file (EDIT-N5): `{{file}}`, `{{line}}` and
/// `{{selection}}` filled from where Run… was chosen — the file tree's row,
/// the editor's cursor and selection — each quoted for the shell; any
/// other placeholder is still asked.
package enum FileSnippets {
    /// The three fields Run… fills itself.
    package static let fields = ["file", "line", "selection"]

    /// Placeholder names in `command`, in order, without repeats — as
    /// `Snippet.placeholders` reads them.
    package static func placeholders(in command: String) -> [String] {
        var names: [String] = []
        for token in tokens(in: command) where !names.contains(token.name) { names.append(token.name) }
        return names
    }

    /// Whether a snippet is about a file: it has one of the three fields.
    package static func isAboutAFile(_ command: String) -> Bool {
        placeholders(in: command).contains(where: fields.contains)
    }

    /// The fields' values: the path relative to the checkout (as
    /// `ShellPaths` writes one), the 1-based line, the selected text —
    /// each quoted where the shell would read it otherwise. A field with
    /// nothing to fill it (no line from the tree, nothing selected) is left
    /// out, so it is asked.
    package static func values(file: URL, root: URL?, line: Int?, selection: String?) -> [String: String] {
        var values = ["file": ShellPaths.shellQuoted(ShellPaths.relativePath(file, cwd: root?.path))]
        if let line, line > 0 { values["line"] = String(line) }
        if let selection, !selection.isEmpty { values["selection"] = ShellPaths.shellQuoted(selection) }
        return values
    }

    /// The placeholders `values` doesn't fill, to be asked.
    package static func unfilled(_ command: String, values: [String: String]) -> [String] {
        placeholders(in: command).filter { values[$0] == nil }
    }

    /// `command` with each `{{name}}` that `values` has replaced, in one
    /// pass: a value that itself holds `{{…}}` (a file named so) is never
    /// read again as a placeholder. Missing ones are left as they are.
    package static func fill(_ command: String, values: [String: String]) -> String {
        var result = ""
        var cursor = command.startIndex
        for token in tokens(in: command) {
            guard let value = values[token.name] else { continue }
            result += command[cursor..<token.range.lowerBound]
            result += value
            cursor = token.range.upperBound
        }
        result += command[cursor...]
        return result
    }

    /// The line typed for a command relative to the checkout `root`, into
    /// a shell in `cwd`: as it is there, else in a subshell that goes there
    /// first — so the shell's own folder is left as it was.
    package static func typed(_ command: String, root: URL, cwd: String?) -> String {
        let here = cwd.map { URL(fileURLWithPath: $0).standardizedFileURL.resolvingSymlinksInPath().path }
        let there = root.standardizedFileURL.resolvingSymlinksInPath().path
        if here == there { return command }
        return "(cd \(ShellPaths.shellQuoted(root.standardizedFileURL.path)) && \(command))"
    }

    private static func tokens(in text: String) -> [(name: String, range: Range<String.Index>)] {
        var found: [(String, Range<String.Index>)] = []
        var rest = text.startIndex
        while let open = text.range(of: "{{", range: rest..<text.endIndex),
            let close = text.range(of: "}}", range: open.upperBound..<text.endIndex)
        {
            let name = text[open.upperBound..<close.lowerBound].trimmingCharacters(in: .whitespaces)
            if !name.isEmpty, name.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "_" || $0 == "-" }) {
                found.append((name, open.lowerBound..<close.upperBound))
            }
            rest = close.upperBound
        }
        return found
    }
}
