import AppKit

/// One of a file's problems as the problems list shows it (EDIT-U9):
/// where it is, its line and column 1-based.
package struct EditorProblemRow: Equatable {
    package let diagnostic: EditorDiagnostic
    package let line: Int
    package let column: Int

    package init(diagnostic: EditorDiagnostic, line: Int, column: Int) {
        self.diagnostic = diagnostic
        self.line = line
        self.column = column
    }
}

/// Where you were before a jump, for ⌃- and ⌃⇧- (Zed's Go Back/Forward).
package struct NavigationHistory {
    package struct Entry: Equatable {
        package let url: URL
        package let location: Int

        package init(url: URL, location: Int) {
            self.url = url
            self.location = location
        }
    }

    package private(set) var back: [Entry] = []
    package private(set) var forward: [Entry] = []

    /// A jump is about to leave `entry`.
    package mutating func record(_ entry: Entry) {
        if back.last == entry { return }
        back.append(entry)
        if back.count > 100 { back.removeFirst() }
        forward = []
    }

    package mutating func goBack(from current: Entry?) -> Entry? {
        guard let entry = back.popLast() else { return nil }
        if let current { forward.append(current) }
        return entry
    }

    package mutating func goForward(from current: Entry?) -> Entry? {
        guard let entry = forward.popLast() else { return nil }
        if let current { back.append(current) }
        return entry
    }
}

/// A definition in the open file: the language server's outline, or the
/// grammar's tags where there is no server.
package struct EditorSymbol {
    package let name: String
    package let kind: String
    /// The whole declaration (the name alone, from tags).
    package let range: NSRange
    package let selection: NSRange
    package let depth: Int

    package init(name: String, kind: String, range: NSRange, selection: NSRange, depth: Int) {
        self.name = name
        self.kind = kind
        self.range = range
        self.selection = selection
        self.depth = depth
    }
}

extension EditorViewController {
    // MARK: History

    private var currentEntry: NavigationHistory.Entry? {
        active?.url.map { NavigationHistory.Entry(url: $0, location: textView.selectedRange().location) }
    }

    package func recordPosition() {
        if let entry = currentEntry { history.record(entry) }
    }

    package func goBack() {
        if let entry = history.goBack(from: currentEntry) { jump(to: entry) }
    }

    package func goForward() {
        if let entry = history.goForward(from: currentEntry) { jump(to: entry) }
    }

    private func jump(to entry: NavigationHistory.Entry) {
        open(entry.url) { [weak self] opened in
            guard opened, let self else { return }
            let location = min(entry.location, (self.textView.string as NSString).length)
            self.reveal(NSRange(location: location, length: 0), flash: false)
        }
    }

    /// Opens `url` (if it isn't the file showing) and selects `range` in it,
    /// remembering where you were.
    package func show(_ url: URL, selecting range: @escaping () -> NSRange?) {
        recordPosition()
        open(url) { [weak self] opened in
            guard opened, let self, let target = range() else { return }
            self.reveal(target)
            self.focus()
        }
    }

    // MARK: Pickers

    private func showPicker(_ picker: EditorPicker) {
        self.picker?.dismiss()
        picker.onDismiss = { [weak self, weak picker] in
            guard let self, self.picker === picker else { return }
            self.picker = nil
            self.focus()
        }
        picker.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(picker)
        NSLayoutConstraint.activate([
            picker.topAnchor.constraint(equalTo: scrollView.topAnchor, constant: 8),
            picker.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            picker.widthAnchor.constraint(equalTo: view.widthAnchor, multiplier: 0.7),
            picker.widthAnchor.constraint(lessThanOrEqualToConstant: 640),
            picker.widthAnchor.constraint(greaterThanOrEqualToConstant: 260),
        ])
        self.picker = picker
        view.layoutSubtreeIfNeeded()
        picker.focus()
    }

    package func goToLine() {
        let lines = gutter.lineStarts.count
        let picker = EditorPicker(
            placeholder: "Line number, or line:column", hint: "Current line \(selectedLine) of \(lines)", theme: theme, showsList: false,
            provider: { _ in [] },
            choose: { [weak self] _, text in
                let parts = text.split(separator: ":").compactMap { Int($0.trimmingCharacters(in: .whitespaces)) }
                guard let self, let line = parts.first else { return }
                self.recordPosition()
                self.go(toLine: min(max(1, line), lines), column: parts.count > 1 ? parts[1] : 1)
            })
        picker.identifier = NSUserInterfaceItemIdentifier("goToLine")
        showPicker(picker)
    }

    /// ⌘P: a file of the checkout by name — `name:line` goes to the line.
    /// The list is one `git ls-files` (tracked and untracked, ignored
    /// left out) each time it opens, ranked as ⌘F's file names are. Before
    /// anything is typed, the checkout's files used last come first (the
    /// one showing left out, so ↩ goes back to the one before it); once
    /// something is, they only break ties (EDIT-N3).
    package func goToFile() {
        _ = view
        guard let root = workspaceRoot?() ?? active?.url.flatMap(Self.gitRoot(of:)) else { return NSSound.beep() }
        var files: [String] = []
        let showing = active?.url.flatMap { RecentFilesStore.relativePath(of: $0, in: root) }
        let recent = RecentFilesStore.shared.existing(in: root).filter { $0 != showing }
        func item(_ path: String) -> EditorListItem {
            let folder = (path as NSString).deletingLastPathComponent
            return EditorListItem(title: (path as NSString).lastPathComponent, detail: folder)
        }
        let picker = EditorPicker(
            placeholder: "Go to file in \(root.lastPathComponent) — name, or name:line", theme: theme, showsList: true,
            provider: { text in GoToFileQuery(text).ranked(files, recent: recent).map(item) },
            choose: { [weak self] row, text in
                let query = GoToFileQuery(text)
                let ranked = query.ranked(files, recent: recent)
                guard let self, ranked.indices.contains(row) else { return }
                let url = root.appendingPathComponent(ranked[row])
                self.recordPosition()
                self.open(url) { [weak self] opened in
                    guard opened, let self else { return }
                    if let line = query.line { self.go(toLine: line, column: query.column ?? 1) }
                    self.focus()
                }
            })
        picker.identifier = NSUserInterfaceItemIdentifier("goToFile")
        showPicker(picker)
        Task { [weak self, weak picker] in
            let found = await CheckoutSearch.files(in: root)
            guard self != nil else { return }
            files = found
            picker?.reload()
        }
    }

    package func goToSymbol() {
        guard let buffer = active else { return }
        var symbols: [EditorSymbol] = []
        let picker = EditorPicker(
            placeholder: "Go to symbol in \(buffer.name)", theme: theme, showsList: true,
            provider: { query in
                Self.rankSymbols(symbols, query: query).map { symbol, matched in
                    EditorListItem(
                        title: symbol.name, detail: symbol.kind, badge: Self.symbolBadge(symbol.kind),
                        badgeColor: self.theme.style(for: symbol.kind.contains("class") || symbol.kind.contains("struct") ? "type" : "function")?.color
                            ?? self.theme.text,
                        matched: matched)
                }
            },
            choose: { [weak self] row, text in
                guard let self, row >= 0 else { return }
                let ranked = Self.rankSymbols(symbols, query: text)
                guard ranked.indices.contains(row) else { return }
                self.recordPosition()
                self.reveal(ranked[row].0.selection)
            })
        picker.identifier = NSUserInterfaceItemIdentifier("goToSymbol")
        showPicker(picker)
        loadSymbols(buffer) { [weak picker] found in
            symbols = found
            picker?.reload()
        }
    }

    package static func rankSymbols(_ symbols: [EditorSymbol], query: String) -> [(EditorSymbol, [Int])] {
        guard !query.isEmpty else { return symbols.map { ($0, []) } }
        return symbols.compactMap { symbol in CompletionMatch.score(candidate: symbol.name, query: query).map { (symbol, $0.score, $0.matched) } }
            .sorted { $0.1 > $1.1 }
            .map { ($0.0, $0.2) }
    }

    package static func symbolBadge(_ kind: String) -> String {
        switch kind {
        case "function", "method", "constructor": "fn"
        case "class", "struct", "interface", "enum", "type", "protocol": "T"
        case "module", "namespace", "package": "mod"
        case "field", "property": "fld"
        case "constant": "K"
        default: "•"
        }
    }

    /// The file's symbols: the language server's outline, else the
    /// grammar's tags.
    package func loadSymbols(_ buffer: EditorBuffer, _ done: @escaping ([EditorSymbol]) -> Void) {
        if let server = server(for: buffer), let url = buffer.url, server.capabilities?.documentSymbol != false {
            flushServerChange(buffer)
            Task { [weak self] in
                let found = (try? await server.documentSymbols(url)) ?? []
                guard let self else { return }
                if found.isEmpty {
                    self.loadTags(buffer, done)
                } else {
                    let symbols = found.map {
                        EditorSymbol(
                            name: $0.name, kind: Self.symbolKindName($0.kind), range: self.range(of: $0.range, in: buffer),
                            selection: self.range(of: $0.selectionRange, in: buffer),
                            depth: $0.depth)
                    }
                    if buffer === self.active { self.currentSymbols = symbols }
                    done(symbols)
                }
            }
        } else {
            loadTags(buffer, done)
        }
    }

    private func loadTags(_ buffer: EditorBuffer, _ done: @escaping ([EditorSymbol]) -> Void) {
        if let symbols = Self.hooks.symbols.firstAnswer({ $0(self, buffer) }) {
            if buffer === active { currentSymbols = symbols }
            return done(symbols)
        }
        guard let syntax = buffer.syntax else { return done([]) }
        // Called back on the main queue (SyntaxDocument.symbols).
        nonisolated(unsafe) let done = done
        syntax.symbols { found in
            MainActor.assumeIsolated {
                done(found.map { EditorSymbol(name: $0.name, kind: $0.kind, range: $0.range, selection: $0.range, depth: 0) })
            }
        }
    }

    package static func symbolKindName(_ kind: Int) -> String {
        switch kind {
        case 1: "file"
        case 2: "module"
        case 3: "namespace"
        case 4: "package"
        case 5: "class"
        case 6: "method"
        case 7: "property"
        case 8: "field"
        case 9: "constructor"
        case 10: "enum"
        case 11: "interface"
        case 12: "function"
        case 13: "variable"
        case 14: "constant"
        case 22: "case"
        case 23: "struct"
        case 26: "type"
        default: "symbol"
        }
    }

    /// The innermost declaration around the caret, for the breadcrumb.
    package func symbolAtCaret() -> EditorSymbol? {
        let caret = textView.selectedRange().location
        return currentSymbols.filter { NSLocationInRange(caret, $0.range) || NSMaxRange($0.range) == caret }.max { $0.depth < $1.depth }
    }

    package static func gitRoot(of url: URL) -> URL? {
        var dir = url.standardizedFileURL.deletingLastPathComponent()
        // Bounded and stopping at "/" (whose parent is "/../", not "/").
        for _ in 0..<256 where dir.pathComponents.count > 1 {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent(".git").path) { return dir }
            dir = dir.deletingLastPathComponent().standardizedFileURL
        }
        return nil
    }

    // MARK: Definitions and references

    package func goToDefinition(at index: Int) {
        // Terraform without terraform-ls: the module's own index.
        if let buffer = active, server(for: buffer) == nil, Self.hooks.definition.contains(where: { $0(self, buffer, index) }) { return }
        guard let buffer = active, let server = server(for: buffer), let url = buffer.url else { return NSSound.beep() }
        flushServerChange(buffer)
        let position = lspPosition(of: index)
        Task { [weak self] in
            let locations = (try? await server.definition(url, at: position)) ?? []
            guard let self else { return }
            if locations.count == 1 {
                self.show(locations[0])
            } else if locations.count > 1 {
                self.showLocations(locations, title: "Definitions")
            } else {
                NSSound.beep()
            }
        }
    }

    package func findReferences() {
        guard let buffer = active, let server = server(for: buffer), let url = buffer.url else { return NSSound.beep() }
        flushServerChange(buffer)
        let position = lspPosition(of: textView.selectedRange().location)
        Task { [weak self] in
            let locations = (try? await server.references(url, at: position)) ?? []
            guard let self else { return }
            locations.isEmpty ? NSSound.beep() : self.showLocations(locations, title: "References")
        }
    }

    private func show(_ location: LSP.Location) {
        let range = location.range
        show(location.url, selecting: { [weak self] in self?.range(of: range) })
    }

    private func showLocations(_ locations: [LSP.Location], title: String) {
        let root = workspaceRoot?() ?? active?.url.flatMap(Self.gitRoot(of:))
        let rows = locations.map { location -> EditorListItem in
            var path = location.url.path
            if let root, path.hasPrefix(root.path + "/") { path = String(path.dropFirst(root.path.count + 1)) }
            return EditorListItem(title: "\(path):\(location.range.start.line + 1)", detail: Self.line(location.range.start.line, of: location.url))
        }
        let picker = EditorPicker(
            placeholder: "\(title) — \(locations.count)", theme: theme, showsList: true,
            provider: { query in
                query.isEmpty ? rows : rows.filter { $0.title.localizedCaseInsensitiveContains(query) || $0.detail.localizedCaseInsensitiveContains(query) }
            },
            choose: { [weak self] row, text in
                let shown =
                    text.isEmpty
                    ? Array(locations.indices) : locations.indices.filter { rows[$0].title.localizedCaseInsensitiveContains(text) || rows[$0].detail.localizedCaseInsensitiveContains(text) }
                guard let self, shown.indices.contains(row) else { return }
                self.show(locations[shown[row]])
            })
        picker.identifier = NSUserInterfaceItemIdentifier("locations")
        showPicker(picker)
    }

    /// One line of a file, trimmed, for a reference's row.
    private static func line(_ index: Int, of url: URL) -> String {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return "" }
        var current = 0
        for line in text.split(separator: "\n", omittingEmptySubsequences: false) {
            if current == index { return line.trimmingCharacters(in: .whitespaces) }
            current += 1
        }
        return ""
    }

    // MARK: Problems

    /// The status bar's counts (EDIT-U9): the file's problems in a list —
    /// severity, line and message, filtered as you type — and the one
    /// chosen gone to, as F8 goes to the next.
    package func showProblems() {
        guard let buffer = active, !buffer.diagnostics.isEmpty else { return NSSound.beep() }
        let rows = Self.problemRows(buffer.diagnostics, lineStarts: gutter.lineStarts)
        let theme = self.theme
        let picker = EditorPicker(
            placeholder: "Problems in \(buffer.name) — filter by text, line or severity", theme: theme, showsList: true,
            provider: { query in Self.problemRows(rows, matching: query).map { Self.problemItem($0, theme: theme) } },
            choose: { [weak self] row, text in
                let shown = Self.problemRows(rows, matching: text)
                guard let self, shown.indices.contains(row), self.active === buffer else { return }
                let location = min(shown[row].diagnostic.range.location, (self.textView.string as NSString).length)
                self.recordPosition()
                self.reveal(NSRange(location: location, length: 0), flash: false)
                self.showHover(at: location, fromKeyboard: true)
            })
        picker.identifier = NSUserInterfaceItemIdentifier("problems")
        showPicker(picker)
    }

    /// A file's problems as the list has them: by line, then column, the
    /// worst first where two share a place. Pure.
    package static func problemRows(_ diagnostics: [EditorDiagnostic], lineStarts: [Int]) -> [EditorProblemRow] {
        let starts = lineStarts.isEmpty ? [0] : lineStarts
        return diagnostics.map { diagnostic in
            let line = LineIndex.line(of: diagnostic.range.location, in: starts)
            let column = diagnostic.range.location - starts[line - 1] + 1
            return EditorProblemRow(diagnostic: diagnostic, line: line, column: max(1, column))
        }
        .sorted { ($0.line, $0.column, $0.diagnostic.severity.rawValue) < ($1.line, $1.column, $1.diagnostic.severity.rawValue) }
    }

    /// The rows every word of `query` is found in — its severity, its
    /// `line:column`, its message or its source. Pure.
    package static func problemRows(_ rows: [EditorProblemRow], matching query: String) -> [EditorProblemRow] {
        let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return rows }
        return rows.filter { row in
            let text = "\(severityName(row.diagnostic.severity)) \(row.line):\(row.column) \(row.diagnostic.message) \(row.diagnostic.source ?? "")"
            return words.allSatisfy { text.localizedCaseInsensitiveContains($0) }
        }
    }

    package static func problemItem(_ row: EditorProblemRow, theme: EditorTheme) -> EditorListItem {
        let diagnostic = row.diagnostic
        let (badge, color): (String, NSColor) =
            switch diagnostic.severity {
            case .error: ("err", .systemRed)
            case .warning: ("warn", .systemYellow)
            case .info: ("info", theme.info)
            case .hint: ("hint", theme.text.withAlphaComponent(0.5))
            }
        let message = diagnostic.message.split(separator: "\n", maxSplits: 1).first.map(String.init) ?? diagnostic.message
        let place = "Line \(row.line):\(row.column)"
        return EditorListItem(
            title: message, detail: diagnostic.source.map { "\(place) · \($0)" } ?? place, badge: badge, badgeColor: color)
    }

    package func goToProblem(forward: Bool) {
        guard let buffer = active, !buffer.diagnostics.isEmpty else { return NSSound.beep() }
        let caret = textView.selectedRange().location
        let sorted = buffer.diagnostics.sorted { $0.range.location < $1.range.location }
        let target =
            forward
            ? sorted.first { $0.range.location > caret } ?? sorted.first
            : sorted.last { $0.range.location < caret } ?? sorted.last
        guard let target else { return }
        recordPosition()
        reveal(NSRange(location: target.range.location, length: 0), flash: false)
        showHover(at: target.range.location, fromKeyboard: true)
    }

    // MARK: Hover

    /// `inKeyWindowOnly` false: an end-to-end run's, whose window is never
    /// made key while another app is in front (macOS 14's cooperative
    /// activation) — the hover itself is what it checks.
    package func showHover(at index: Int, fromKeyboard: Bool, inKeyWindowOnly: Bool = true) {
        guard let buffer = active, view.window?.isKeyWindow == true || !inKeyWindowOnly else { return }
        let problems = buffer.diagnostics.filter {
            NSLocationInRange(index, $0.range) || ($0.range.length == 0 && $0.range.location == index)
        }
        let anchor = Self.wordRange(at: index, in: textView.string as NSString) ?? NSRange(location: index, length: 1)
        let present: (String) -> Void = { [weak self] text in
            guard let self, !(text.isEmpty && problems.isEmpty) else { return }
            self.hover?.close()
            // The worst problem there, to an agent — a file's, never a pane's output or a comparison.
            let worst = problems.min { $0.severity < $1.severity }
            let ask: (() -> Void)? =
                worst != nil && self.onAskAgent != nil && buffer.url != nil && !buffer.isReadOnly
                ? { [weak self] in
                    guard let self, let worst, self.active === buffer else { return }
                    self.closeHover()
                    if let asked = self.askAbout(worst) { self.onAskAgent?(asked) } else { NSSound.beep() }
                } : nil
            let popover = EditorHover.popover(
                text: text, problems: problems, theme: self.theme, font: self.textView.font ?? Self.font, ask: ask)
            guard let window = self.view.window else { return }
            let screen = self.textView.screenRect(forCharacterAt: anchor.location)
            let rect = self.textView.convert(window.convertFromScreen(screen), from: nil)
            popover.show(relativeTo: rect, of: self.textView, preferredEdge: .maxY)
            self.hover = popover
        }
        // A feature's own answer first: a manifest's field, its cluster's docs (3.15).
        let fallback: @MainActor () -> Void = { [weak self] in
            self?.serverHover(buffer, at: index, anchor: anchor, problems: problems, fromKeyboard: fromKeyboard, present: present)
        }
        let still: @MainActor () -> Bool = { [weak self] in fromKeyboard || self?.mouseIsStill(over: anchor, index) == true }
        if Self.hooks.hover.contains(where: { $0(self, buffer, index, !fromKeyboard, fallback, still, present) }) { return }
        serverHover(buffer, at: index, anchor: anchor, problems: problems, fromKeyboard: fromKeyboard, present: present)
    }

    private func serverHover(
        _ buffer: EditorBuffer, at index: Int, anchor: NSRange, problems: [EditorDiagnostic], fromKeyboard: Bool, present: @escaping (String) -> Void
    ) {
        guard let server = server(for: buffer), let url = buffer.url, server.capabilities?.hover != false else {
            if !problems.isEmpty { present("") }
            return
        }
        let position = lspPosition(of: index)
        let version = buffer.version
        Task { [weak self] in
            let answer = try? await server.hover(url, at: position)
            guard let self, buffer.version == version, buffer === self.active else { return }
            // The mouse moved on while the server thought: don't show a stale one.
            guard fromKeyboard || self.mouseIsStill(over: anchor, index) else { return }
            present(answer?.contents.trimmingCharacters(in: .whitespacesAndNewlines) ?? "")
        }
    }

    /// Whether the mouse is still over what a hover was asked for.
    private func mouseIsStill(over anchor: NSRange, _ index: Int) -> Bool {
        guard let window = view.window else { return true }
        let mouse = textView.convert(window.mouseLocationOutsideOfEventStream, from: nil)
        guard let now = textView.characterIndex(at: mouse) else { return false }
        return NSLocationInRange(now, anchor) || now == index
    }

    // MARK: Formatting

    /// Formats `buffer` (the file showing, by default) with its server's
    /// formatter — the one being saved, under format on save, even when it
    /// isn't the one on screen.
    package func formatDocument(_ target: EditorBuffer? = nil, _ done: @escaping () -> Void) {
        guard let buffer = target ?? active, let server = server(for: buffer), let url = buffer.url, server.capabilities?.formatting != false
        else {
            return done()
        }
        flushServerChange(buffer)
        let version = buffer.version
        Task { [weak self] in
            defer { done() }
            guard let edits = try? await server.formatting(url, tabSize: buffer.indentWidth, insertSpaces: !buffer.usesTabs),
                let self, !edits.isEmpty, buffer.version == version
            else { return }
            if buffer === self.active {
                let caret = self.textView.selectedRange()
                self.textView.apply(edits.map { (range: self.range(of: $0.range), text: $0.newText) }, selecting: [caret])
            } else {
                // Not on screen: straight into its storage, last edit first.
                let storage = buffer.storage
                let starts = LineIndex.starts(of: storage.string as NSString)
                let ranges = edits.map { edit -> (NSRange, String) in
                    let start = Self.offset(of: edit.range.start, starts: starts, length: storage.length)
                    let end = max(start, Self.offset(of: edit.range.end, starts: starts, length: storage.length))
                    return (NSRange(location: start, length: end - start), edit.newText)
                }
                storage.beginEditing()
                for (range, text) in ranges.sorted(by: { $0.0.location > $1.0.location }) { storage.replaceCharacters(in: range, with: text) }
                storage.endEditing()
                buffer.document.markEdited()
            }
        }
    }

    // MARK: Git

    /// What the last commit has for the file, then the gutter's marks.
    package func refreshGitBase(_ buffer: EditorBuffer) {
        guard Settings.shared.editorGitGutter, let url = buffer.url, !buffer.document.isVirtual else {
            buffer.gitBase = nil
            buffer.gitMarks = []
            if buffer === active { gutter.gitMarks = [] }
            return
        }
        let dir = url.deletingLastPathComponent()
        Task { [weak self] in
            let base = try? await Git.run(["show", "HEAD:./" + url.lastPathComponent], in: dir, timeout: 10, outputLimit: 16 * 1024 * 1024)
            guard let self else { return }
            buffer.gitBase = base
            self.computeGitMarks(buffer)
        }
    }

    package func scheduleGitMarks(_ buffer: EditorBuffer) {
        guard buffer.gitBase != nil else { return }
        pendingGitWork?.cancel()
        let work = DispatchWorkItem { [weak self, weak buffer] in
            MainActor.assumeIsolated {
                guard let self, let buffer else { return }
                self.computeGitMarks(buffer)
            }
        }
        pendingGitWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3, execute: work)
    }

    private func computeGitMarks(_ buffer: EditorBuffer) {
        guard let base = buffer.gitBase else {
            buffer.gitMarks = []
            if buffer === active { gutter.gitMarks = [] }
            return
        }
        let current = buffer.storage.string
        let version = buffer.version
        Task.detached(priority: .utility) {
            let hunks = LineDiff.hunks(base: base, current: current)
            let marks = hunks.map { hunk -> GitGutterMark in
                let kind: GitGutterMark.Kind =
                    switch hunk.kind {
                    case .added: .added
                    case .modified: .modified
                    case .deleted: .deleted
                    }
                return GitGutterMark(kind: kind, lines: hunk.lines)
            }
            await MainActor.run { [weak self] in
                guard let self, buffer.version == version else { return }
                buffer.gitMarks = marks
                if buffer === self.active { self.gutter.gitMarks = marks }
            }
        }
    }
}

// MARK: Recent files (EDIT-N3)

extension EditorViewController {
    /// `buffer` was shown: first in ⌃`'s order, and first among its
    /// checkout's recent files.
    package func noteUsed(_ buffer: EditorBuffer) {
        fileUseClock += 1
        fileUse[ObjectIdentifier(buffer)] = fileUseClock
        guard let url = buffer.url, url.isFileURL, !buffer.document.isVirtual else { return }
        var root = workspaceRoot?()
        if let candidate = root, RecentFilesStore.relativePath(of: url, in: candidate) == nil { root = nil }
        guard let root = root ?? checkoutRoot(of: buffer) else { return }
        RecentFilesStore.shared.used(url, in: root)
    }

    /// The open files, the one shown last first.
    package var filesByUse: [EditorBuffer] {
        let order = RecentFileCycle.order(buffers.map { (ObjectIdentifier($0), fileUse[ObjectIdentifier($0)] ?? 0) })
        return order.compactMap { id in buffers.first { ObjectIdentifier($0) == id } }
    }

    /// ⌃`: the open file used before this one; pressed again while the
    /// modifier is held, the one before that. Let go, the file it stopped
    /// on is the most recent — so a press and a release go back and forth
    /// between the last two, as ⌃Tab does in VS Code and Zed.
    package func stepRecentFile() {
        if recentCycle == nil {
            recentCycle = RecentFileCycle(order: filesByUse.map(ObjectIdentifier.init))
        }
        let open = Set(buffers.map(ObjectIdentifier.init))
        guard let id = recentCycle?.next(open: open), let index = buffers.firstIndex(where: { ObjectIdentifier($0) == id }) else {
            return endRecentCycle()
        }
        activate(index)
        let held = heldModifiers().intersection([.control, .option, .command, .shift])
        guard !held.isEmpty else { return endRecentCycle() }
        guard recentCycleMonitor == nil else { return }
        recentCycleMonitor = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { [weak self] event in
            if event.modifierFlags.intersection([.control, .option, .command, .shift]).isEmpty {
                MainActor.assumeIsolated { self?.endRecentCycle() }
            }
            return event
        }
    }

    /// The walk ends: the file showing becomes the most recent.
    package func endRecentCycle() {
        if let monitor = recentCycleMonitor { NSEvent.removeMonitor(monitor) }
        recentCycleMonitor = nil
        guard recentCycle != nil else { return }
        recentCycle = nil
        if let active { noteUsed(active) }
    }
}
