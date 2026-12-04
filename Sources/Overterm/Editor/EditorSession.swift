import Foundation

/// The editor's open files as the session keeps them (EDIT-G2): each
/// file's path, caret and scroll, which one showed, and whether the pane
/// was open. Paths only — an unsaved buffer's edits are never written
/// anywhere; it comes back as the file on disk is. Text that is no file
/// (a cluster object's YAML, a pane's output, a comparison, a new API
/// request not saved yet) is never kept.
///
/// Every field is optional in the session file: one written before it
/// existed reads as no editor, and an older version reading a newer file
/// ignores the key.
package struct EditorSession: Codable, Equatable, Sendable {
    package struct File: Codable, Equatable, Sendable {
        package var path: String
        /// The caret (UTF-16 offset) and the selection's length from it.
        package var caret: Int?
        package var selectionLength: Int?
        /// The clip view's origin, where the file was scrolled to.
        package var scrollX: Double?
        package var scrollY: Double?

        package init(path: String, caret: Int? = nil, selectionLength: Int? = nil, scrollX: Double? = nil, scrollY: Double? = nil) {
            self.path = path
            self.caret = caret
            self.selectionLength = selectionLength
            self.scrollX = scrollX
            self.scrollY = scrollY
        }

        /// The selection to put back, clamped later to the text as it is then.
        package var selection: NSRange? {
            caret.map { NSRange(location: max($0, 0), length: max(selectionLength ?? 0, 0)) }
        }

        package var scroll: NSPoint? {
            guard let scrollX, let scrollY else { return nil }
            return NSPoint(x: scrollX, y: scrollY)
        }
    }

    package var files: [File]
    /// Which of `files` showed.
    package var selected: Int?
    /// Whether the editor's column was open (absent: it was).
    package var shown: Bool?

    package init(files: [File], selected: Int? = nil, shown: Bool? = nil) {
        self.files = files
        self.selected = selected
        self.shown = shown
    }

    /// What comes back: the files still there, in their order, the one to
    /// show among them — the saved one, else its nearest neighbour still
    /// there — and the names of those gone. Pure but for `exists`.
    package func restorable(exists: (String) -> Bool) -> (files: [File], selected: Int?, gone: [String]) {
        var kept: [File] = []
        var gone: [String] = []
        var seen: Set<String> = []
        var selectedKept: Int?
        var lastKeptBeforeSelected: Int?
        var firstKeptAfterSelected: Int?
        for (index, file) in files.enumerated() {
            let key = URL(fileURLWithPath: file.path).standardizedFileURL.path
            guard !file.path.isEmpty, file.path.hasPrefix("/"), seen.insert(key).inserted else { continue }
            guard exists(file.path) else {
                gone.append(URL(fileURLWithPath: file.path).lastPathComponent)
                continue
            }
            if let selected {
                if index == selected {
                    selectedKept = kept.count
                } else if index < selected {
                    lastKeptBeforeSelected = kept.count
                } else if firstKeptAfterSelected == nil {
                    firstKeptAfterSelected = kept.count
                }
            }
            kept.append(file)
        }
        let shown = kept.isEmpty ? nil : selectedKept ?? firstKeptAfterSelected ?? lastKeptBeforeSelected ?? 0
        return (kept, shown, gone)
    }

    /// What the editor says about files the session had open that are gone
    /// from disk — said, never an error.
    package static func goneSentence(_ names: [String]) -> String? {
        guard let first = names.first else { return nil }
        if names.count == 1 { return "“\(first)”, open when Overterm last quit, is no longer on disk." }
        let listed = names.prefix(3).map { "“\($0)”" }.joined(separator: ", ")
        let more = names.count > 3 ? " and \(names.count - 3) more" : ""
        return "\(names.count) files open when Overterm last quit are no longer on disk: \(listed)\(more)."
    }

    /// A regular file (or a link to one) at `path` — what the editor reopens.
    package static func fileExists(_ path: String) -> Bool {
        var isDirectory: ObjCBool = false
        return FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory) && !isDirectory.boolValue
    }
}
