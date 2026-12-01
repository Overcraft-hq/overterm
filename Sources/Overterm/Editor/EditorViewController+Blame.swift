import AppKit

/// The caret line's blame in the status bar (GIT-G7): who last changed it,
/// when, in which commit — a press opens that commit in the right-hand
/// pane. Read with `git blame -L n,n` once the caret rests, only while the
/// editor is on screen and its file is saved (an edited buffer's lines are
/// not the file's); a file git doesn't know shows nothing.
extension EditorViewController {
    /// How long the caret rests before a line's blame is read.
    static let blamePause: UInt64 = 250_000_000

    func readBlame(line: Int, of buffer: EditorBuffer) {
        let document = buffer.document
        guard let url = document.url, !document.isVirtual, !document.isDirty, document.unavailable == nil,
            view.window != nil, !view.isHiddenOrHasHiddenAncestor
        else { return clearBlame() }
        let key = "\(url.path)\u{0}\(line)\u{0}\(document.diskModification?.timeIntervalSince1970 ?? 0)"
        guard key != blameKey else { return }
        blameKey = key
        blameTask?.cancel()
        let folder = url.deletingLastPathComponent()
        let file = url.lastPathComponent
        blameTask = Task { @MainActor [weak self] in
            try? await Task.sleep(nanoseconds: Self.blamePause)
            guard !Task.isCancelled else { return }
            let output = try? await Git.run(LineBlame.arguments(file: file, line: line), in: folder)
            guard !Task.isCancelled, let self, self.blameKey == key else { return }
            guard let blame = output.flatMap(LineBlame.parse) else { return self.clearBlame(keepingKey: true) }
            self.shownBlame = (folder, blame)
            let help =
                blame.isUncommitted
                ? "This line has changes not committed yet."
                : "\(blame.summary)\n\(blame.author) · \(String(blame.sha.prefix(8)))\nClick to open the commit"
            self.statusBar.update(blame: blame.said(), help: help)
        }
    }

    func clearBlame(keepingKey: Bool = false) {
        if !keepingKey {
            blameTask?.cancel()
            blameKey = nil
        }
        shownBlame = nil
        statusBar?.update(blame: nil, help: nil)
    }

    /// The bar's blame pressed: its commit in the right-hand pane.
    package func showBlamedCommit() {
        guard let shown = shownBlame, !shown.blame.isUncommitted else { return NSSound.beep() }
        onShowCommit?(shown.folder, shown.blame.sha)
    }
}
