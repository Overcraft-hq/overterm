import AppKit

extension EditorViewController {
    /// Where Run… on the file stands (EDIT-N5): the cursor's line, 1-based,
    /// and the selected text — nil when nothing is selected.
    package func runPlace() -> (line: Int?, selection: String?) {
        guard isViewLoaded, let textView else { return (nil, nil) }
        let string = textView.string as NSString
        let range = textView.selectedRange()
        guard range.location != NSNotFound, range.location <= string.length else { return (nil, nil) }
        var line = 1
        var index = 0
        while index < range.location {
            let found = string.range(of: "\n", options: .literal, range: NSRange(location: index, length: range.location - index))
            if found.location == NSNotFound { break }
            line += 1
            index = found.location + 1
        }
        let selection = range.length > 0 && NSMaxRange(range) <= string.length ? string.substring(with: range) : nil
        return (line, selection)
    }

    /// The file showing, when it is one on disk: what ⌘K's Run… acts on.
    package var runnableFile: URL? {
        guard let buffer = active, let url = buffer.url, !buffer.document.isVirtual, url.isFileURL else { return nil }
        return url
    }
}
