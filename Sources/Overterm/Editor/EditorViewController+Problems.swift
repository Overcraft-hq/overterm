import AppKit

/// The problems list while it shows: which scope, and the rows it was
/// filled with — filled again as problems arrive, never by a read.
@MainActor
package final class EditorProblemsListState {
    package enum Scope {
        /// The file showing (EDIT-U9).
        case file
        /// Every open file (EDIT-N9).
        case openFiles
    }

    package let scope: Scope
    /// The file scope's: the file, and its rows by line.
    weak var buffer: EditorBuffer?
    var fileRows: [EditorProblemRow] = []
    /// The scope's problems grouped — what Ask an Agent to Fix These… hands over.
    package var list = EditorProblems.List()
    /// The buffers `list`'s file ids index.
    var files: [() -> EditorBuffer?] = []
    var refreshScheduled = false
    package weak var footer: EditorProblemsFooter?

    init(scope: Scope) { self.scope = scope }

    /// What the list shows for `query`.
    package func shown(_ query: String) -> EditorProblems.List { EditorProblems.matching(list, query: query) }
}

/// The row under the problems list: This File | All Open Files, what is
/// listed, and Ask an Agent to Fix These….
@MainActor
package final class EditorProblemsFooter: NSView {
    package let scope = NSSegmentedControl(labels: ["This File", "All Open Files"], trackingMode: .selectOne, target: nil, action: nil)
    package let summary = NSTextField(labelWithString: "")
    package let ask = NSButton(title: "Ask an Agent to Fix These…", target: nil, action: nil)
    var onScope: ((EditorProblemsListState.Scope) -> Void)?
    var onAsk: (() -> Void)?

    init(theme: EditorTheme, scope shown: EditorProblemsListState.Scope, fileHasProblems: Bool, canAsk: Bool) {
        super.init(frame: .zero)
        scope.controlSize = .small
        scope.font = .systemFont(ofSize: 11)
        scope.selectedSegment = shown == .file ? 0 : 1
        scope.setEnabled(fileHasProblems, forSegment: 0)
        scope.target = self
        scope.action = #selector(scopeChosen)
        scope.identifier = NSUserInterfaceItemIdentifier("problemsScope")
        scope.setAccessibilityLabel("Problems of")
        scope.toolTip = "This file's problems, or every open file's (Tab)"
        summary.font = .systemFont(ofSize: 11)
        summary.textColor = theme.text.withAlphaComponent(0.55)
        summary.lineBreakMode = .byTruncatingTail
        summary.identifier = NSUserInterfaceItemIdentifier("problemsSummary")
        summary.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        ask.controlSize = .small
        ask.font = .systemFont(ofSize: 11)
        ask.bezelStyle = .rounded
        ask.image = NSImage(systemSymbolName: "sparkles", accessibilityDescription: nil)
        ask.imagePosition = .imageLeading
        ask.target = self
        ask.action = #selector(askPressed)
        ask.identifier = NSUserInterfaceItemIdentifier("problemsAsk")
        ask.toolTip = "The problems listed, to an agent — shown first, nothing is sent until you send it"
        ask.isHidden = !canAsk
        let stack = NSStackView(views: [scope, summary, ask])
        stack.orientation = .horizontal
        stack.spacing = 10
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            heightAnchor.constraint(equalToConstant: 22),
        ])
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    @objc private func scopeChosen() { onScope?(scope.selectedSegment == 0 ? .file : .openFiles) }
    @objc private func askPressed() { onAsk?() }
}

extension EditorViewController {
    // MARK: The list

    /// The problems list: the file's (the status bar's counts, EDIT-U9) or
    /// every open file's grouped by file (EDIT-N9) — filtered as you type,
    /// the one chosen gone to, as F8 goes to the next. Tab or the switch
    /// under the list changes the scope. A file without problems asked
    /// for its own shows every open file's.
    package func showProblems(_ wanted: EditorProblemsListState.Scope = .file, query: String = "") {
        let fileHasProblems = !(active?.diagnostics.isEmpty ?? true)
        let scope: EditorProblemsListState.Scope = wanted == .file && !fileHasProblems ? .openFiles : wanted
        let state = EditorProblemsListState(scope: scope)
        state.buffer = scope == .file ? active : nil
        fill(state)
        guard !state.list.isEmpty else { return NSSound.beep() }
        let theme = self.theme
        let footer = EditorProblemsFooter(theme: theme, scope: scope, fileHasProblems: fileHasProblems, canAsk: onAskAgent != nil)
        state.footer = footer
        let placeholder =
            scope == .file
            ? "Problems in \(active?.name ?? "this file") — filter by text, line or severity"
            : "Problems in the open files — filter by text, file, line or severity"
        let picker = EditorPicker(
            placeholder: placeholder, theme: theme, showsList: true, initial: query,
            provider: { query in Self.problemItems(state, query: query, theme: theme) },
            choose: { [weak self] row, text in self?.chooseProblem(row, query: text, in: state) },
            footer: footer)
        picker.identifier = NSUserInterfaceItemIdentifier("problems")
        let other: EditorProblemsListState.Scope = scope == .file ? .openFiles : .file
        picker.onTab = { [weak self, weak picker] in
            guard other == .openFiles || fileHasProblems else { return NSSound.beep() }
            self?.showProblems(other, query: picker?.query ?? "")
        }
        footer.onScope = { [weak self, weak picker] chosen in
            guard chosen != scope else { return }
            self?.showProblems(chosen, query: picker?.query ?? "")
        }
        footer.onAsk = { [weak self] in self?.askToFixProblems() }
        showPicker(picker)
        problemsList = state
        updateProblemsSummary(state)
    }

    /// The scope's problems as the editor holds them now: nothing read.
    private func fill(_ state: EditorProblemsListState) {
        switch state.scope {
        case .file:
            guard let buffer = state.buffer else {
                state.fileRows = []
                state.list = EditorProblems.List()
                return
            }
            state.fileRows = Self.problemRows(buffer.diagnostics, lineStarts: LineIndex.starts(of: buffer.storage.string as NSString))
            let read = openFilesProblems(only: buffer)
            state.list = read.list
            state.files = read.files
        case .openFiles:
            let read = openFilesProblems()
            state.list = read.list
            state.files = read.files
        }
    }

    /// Every open buffer's problems (or `only`'s) as one grouped list, and
    /// the buffer each file id names. From what the buffers hold: no server
    /// asked, no file read.
    package func openFilesProblems(only: EditorBuffer? = nil) -> (list: EditorProblems.List, files: [() -> EditorBuffer?]) {
        let root = workspaceRoot?()
        var files: [EditorProblems.File] = []
        var held: [() -> EditorBuffer?] = []
        for buffer in buffers where only == nil || buffer === only {
            let id = held.count
            held.append { [weak buffer] in buffer }
            // Each family with who says it, where a problem doesn't say so itself.
            let families: [(problems: [EditorDiagnostic], source: String?)] = [
                (buffer.serverDiagnostics, heldServerName(of: buffer)), (buffer.kubeDiagnostics, "kubernetes"),
                (buffer.terraformDiagnostics, "terraform"), (buffer.dockerfileDiagnostics, "docker"),
                (buffer.consoleDiagnostics, "database"),
            ]
            guard families.contains(where: { !$0.problems.isEmpty }) else { continue }
            let path = problemsPath(of: buffer, root: root)
            let starts = LineIndex.starts(of: buffer.storage.string as NSString)
            let problems = families.flatMap { family in
                Self.problemRows(family.problems, lineStarts: starts).map { row in
                    EditorProblems.Problem(
                        file: id, path: path, line: row.line, column: row.column, severity: row.diagnostic.severity, message: row.diagnostic.message,
                        source: row.diagnostic.source ?? family.source, location: row.diagnostic.range.location)
                }
            }
            files.append(EditorProblems.File(id: id, path: path, problems: problems))
        }
        return (EditorProblems.list(files), held)
    }

    /// The server a buffer already has, by name — never one started for the asking.
    private func heldServerName(of buffer: EditorBuffer) -> String? {
        guard let server = buffer.server else { return nil }
        var name = server.command.executable.lastPathComponent
        if name == "node", let script = server.command.arguments.first { name = (script as NSString).lastPathComponent }
        return Self.displayName(ofServer: name)
    }

    /// A buffer's path as the list and the brief say it: under the
    /// window's checkout, else under the file's own (when already known),
    /// else whole with `~` for home. A cluster object's YAML is its name.
    private func problemsPath(of buffer: EditorBuffer, root: URL?) -> String {
        guard let url = buffer.url, url.isFileURL, !buffer.document.isVirtual else { return buffer.name }
        let path = url.standardizedFileURL.path
        if let root, let relative = FileTreeMarks.relative(path, to: root.standardizedFileURL.path) { return relative }
        if let cached = buffer.checkoutRoot, cached.url == url, let own = cached.root,
            let relative = FileTreeMarks.relative(path, to: own.standardizedFileURL.path)
        {
            return relative
        }
        let home = NSHomeDirectory()
        return path.hasPrefix(home + "/") ? "~" + path.dropFirst(home.count) : path
    }

    private static func problemItems(_ state: EditorProblemsListState, query: String, theme: EditorTheme) -> [EditorListItem] {
        switch state.scope {
        case .file: return problemRows(state.fileRows, matching: query).map { problemItem($0, theme: theme) }
        case .openFiles: return EditorProblems.rows(state.shown(query)).map { problemItem($0, theme: theme) }
        }
    }

    /// A row of every open file's problems: a file's path and counts, or
    /// a problem's message with `path:line:column · source`.
    package static func problemItem(_ row: EditorProblems.Row, theme: EditorTheme) -> EditorListItem {
        switch row {
        case .file(let group):
            return EditorListItem(title: group.path, detail: EditorProblems.counts(group))
        case .problem(let problem):
            let (badge, color): (String, NSColor) =
                switch problem.severity {
                case .error: ("err", .systemRed)
                case .warning: ("warn", .systemYellow)
                case .info: ("info", theme.info)
                case .hint: ("hint", theme.text.withAlphaComponent(0.5))
                }
            let message = problem.message.split(separator: "\n", maxSplits: 1).first.map(String.init) ?? problem.message
            return EditorListItem(
                title: message, detail: problem.source.map { "\(problem.place) · \($0)" } ?? problem.place, badge: badge, badgeColor: color)
        }
    }

    private func chooseProblem(_ row: Int, query: String, in state: EditorProblemsListState) {
        switch state.scope {
        case .file:
            let shown = Self.problemRows(state.fileRows, matching: query)
            guard shown.indices.contains(row), let buffer = state.buffer, active === buffer else { return }
            goToProblem(at: shown[row].diagnostic.range.location)
        case .openFiles:
            let shown = EditorProblems.rows(state.shown(query))
            guard shown.indices.contains(row) else { return }
            // A file's title: its first problem.
            let target: EditorProblems.Problem? =
                switch shown[row] {
                case .file(let group): group.problems.first
                case .problem(let problem): problem
                }
            guard let target, state.files.indices.contains(target.file), let buffer = state.files[target.file](),
                let index = buffers.firstIndex(where: { $0 === buffer })
            else { return NSSound.beep() }
            if buffer !== active {
                activate(index, recordHistory: true)
                goToProblem(at: target.location, recording: false)
            } else {
                goToProblem(at: target.location)
            }
        }
    }

    private func goToProblem(at offset: Int, recording: Bool = true) {
        let location = min(offset, (textView.string as NSString).length)
        if recording { recordPosition() }
        reveal(NSRange(location: location, length: 0), flash: false)
        showHover(at: location, fromKeyboard: true)
    }

    // MARK: Problems arriving

    /// A buffer's problems changed while the list shows: listed again on
    /// the next turn of the main queue, once however many changed.
    package func problemsListNeedsRefresh() {
        guard let state = problemsList, !state.refreshScheduled else { return }
        state.refreshScheduled = true
        DispatchQueue.main.async { [weak self, weak state] in
            MainActor.assumeIsolated {
                guard let state else { return }
                state.refreshScheduled = false
                guard let self, self.problemsList === state, let picker = self.picker else { return }
                self.fill(state)
                // None left: nothing to list.
                guard !state.list.isEmpty else { return picker.dismiss() }
                picker.reloadKeepingSelection()
                self.updateProblemsSummary(state)
            }
        }
    }

    private func updateProblemsSummary(_ state: EditorProblemsListState) {
        let list = state.list
        var text = EditorProblems.counts(errors: list.errors, warnings: list.warnings, total: list.count)
        if state.scope == .openFiles { text += list.groups.count == 1 ? " in 1 file" : " in \(list.groups.count) files" }
        if list.omitted > 0 { text += " · \(list.omitted) more not listed" }
        state.footer?.summary.stringValue = text
    }

    // MARK: Ask an Agent to Fix These…

    /// The problems an agent would be handed now: the list's rows as
    /// filtered while it shows, else every open file's.
    package func problemsBrief() -> EditorProblemsBrief? {
        if let state = problemsList, let picker { return EditorProblemsBrief(state.shown(picker.query)) }
        return EditorProblemsBrief(openFilesProblems().list)
    }

    /// Ask an Agent to Fix These… (EDIT-N9): the brief in the window's Ask
    /// Agent sheet — read there before anything is sent, and never typed
    /// into a tab waiting at a Terraform ask (the window's targets).
    package func askToFixProblems() {
        guard onAskAgent != nil, let brief = problemsBrief() else { return NSSound.beep() }
        // Where a new agent tab would open: the window's checkout, else the first file's.
        var folder = workspaceRoot?()
        if folder == nil, let buffer = buffers.first(where: { !$0.diagnostics.isEmpty }), let url = buffer.url, !buffer.document.isVirtual {
            folder = buffer.checkoutRoot.flatMap { $0.url == url ? $0.root : nil } ?? url.deletingLastPathComponent()
        }
        if let picker, picker.identifier?.rawValue == "problems" { picker.dismiss() }
        onAskAgent?(EditorAsk(text: brief.text, subject: brief.subject, folder: folder, message: brief.message, showsBrief: true))
    }
}
