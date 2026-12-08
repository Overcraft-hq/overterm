import AppKit
import Overterm
import SwiftUI

/// Run… on a file (EDIT-N5): the checkout's own entry points — Makefile
/// targets, package.json scripts, justfile recipes, read from its files
/// when the sheet opens — and the snippets about a file, their `{{file}}`,
/// `{{line}}` and `{{selection}}` filled. The line chosen is typed into the
/// selected terminal, never run: Return is the person's.
extension TerminalWindowController {
    /// The sheet's model while it shows; a scenario chooses through it.
    package var runOnFileShown: RunOnFileModel? {
        get { runOnFileHolder.model }
        set { runOnFileHolder.model = newValue }
    }

    /// The tab a Run… line goes to — the selected one — or nil when the
    /// window has none, and a new tab in the checkout takes it.
    private var runOnFileTarget: Tab? { store.selected }

    /// Why nothing is typed into `tab`: Terraform waits for an answer
    /// there, and typing would answer it. nil: it can be typed into.
    package func runOnFileRefusal(_ tab: Tab) -> String? {
        terraformAsking(tab) ? "Terraform is waiting for an answer in “\(tab.title)”: typing there would answer it. Answer it, or pick another tab, then choose Run… again." : nil
    }

    /// The sheet's sentence naming where the line goes.
    package static func runOnFileTargetText(_ tab: Tab?, root: URL, cwd: String?) -> String {
        guard let tab else { return "Typed into a new tab in \(root.lastPathComponent)." }
        let kind = tab.kind == .shell ? "" : " — \(tab.kind.name)"
        let away = FileSnippets.typed("x", root: root, cwd: cwd) == "x" ? "" : " Its shell is in another folder: the line goes to the checkout in a subshell."
        return "Typed into “\(tab.title)”\(kind).\(away)"
    }

    /// Run… on `url`: reads the checkout's files once, off the main thread,
    /// then the sheet. `line` and `selection` come from the editor.
    package func runOnFile(_ url: URL, line: Int? = nil, selection: String? = nil) {
        guard window?.attachedSheet == nil else { return NSSound.beep() }
        if let tab = runOnFileTarget, let refusal = runOnFileRefusal(tab) { return sayRunOnFile(refusal) }
        let root = FileTreeModel.treeRoot(for: url.deletingLastPathComponent().path)
        let values = FileSnippets.values(file: url, root: root, line: line, selection: selection)
        let fileSnippets = snippets.snippets.filter { FileSnippets.isAboutAFile($0.command) }
        Task { @MainActor [weak self] in
            let (tasks, repoFile) = await Task.detached { (RepoTasks.read(in: root), RepoSnippetFile.read(in: root)) }.value
            guard let self, self.window?.attachedSheet == nil else { return }
            // The checkout's own snippets about a file (EDIT-N6), from the same file the panel lists.
            var repoEntries: [RepoSnippet] = []
            if case .contents(let contents) = repoFile { repoEntries = contents.snippets }
            let repoSnippets = RepoSnippets.snippets(repoEntries, root: root).filter { FileSnippets.isAboutAFile($0.command) }
            let choices =
                tasks.map(RunOnFileChoice.init(task:))
                + repoSnippets.map {
                    RunOnFileChoice(snippet: $0, preview: FileSnippets.fill($0.command, values: values), group: "\(root.lastPathComponent)'s Snippets")
                }
                + fileSnippets.map { RunOnFileChoice(snippet: $0, preview: FileSnippets.fill($0.command, values: values)) }
            let tab = self.runOnFileTarget
            let model = RunOnFileModel(
                file: url, root: root, target: Self.runOnFileTargetText(tab, root: root, cwd: tab?.terminal.workingDirectory), choices: choices)
            self.presentSheet(ended: { [weak self, weak model] in
                if let model, self?.runOnFileShown === model { self?.runOnFileShown = nil }
            }) { close in
                model.cancel = close
                model.choose = { [weak self] choice in
                    close()
                    self?.runOnFileChosen(choice, root: root, values: values, into: tab)
                }
                return RunOnFileView(model: model)
            }
            self.runOnFileShown = model
        }
    }

    /// A choice made: a task's line typed; a snippet's filled, and asked
    /// for what is left first.
    package func runOnFileChosen(_ choice: RunOnFileChoice, root: URL, values: [String: String], into tab: Tab?) {
        switch choice.kind {
        case .task(let task):
            typeRunOnFile(task.command, root: root, into: tab)
        case .snippet(let snippet):
            guard FileSnippets.unfilled(snippet.command, values: values).isEmpty else {
                // After the Run… sheet has gone.
                Task { @MainActor [weak self] in
                    self?.presentSheet { close in
                        SnippetFillView(
                            snippet: snippet, preset: values, insertOnly: true,
                            onUse: { [weak self] command, _ in
                                close()
                                self?.typeRunOnFile(command, root: root, into: tab)
                            }, onCancel: close)
                    }
                }
                return
            }
            typeRunOnFile(FileSnippets.fill(snippet.command, values: values), root: root, into: tab)
        }
    }

    /// Typed into the tab the sheet named, still there and not at a
    /// Terraform ask; no Return. Without a tab, a new one in the checkout
    /// with the line at its prompt.
    package func typeRunOnFile(_ command: String, root: URL, into tab: Tab?) {
        guard let tab else {
            newTab(in: root, typing: command)
            return
        }
        guard store.tabs.contains(where: { $0 === tab }) else { return NSSound.beep() }
        if let refusal = runOnFileRefusal(tab) { return sayRunOnFile(refusal) }
        let pane = tab.terminal
        pane.insertText(FileSnippets.typed(command, root: root, cwd: pane.workingDirectory))
        if store.selected === tab { focusSelectedTerminal() }
    }

    private func sayRunOnFile(_ text: String) {
        guard let window else { return NSSound.beep() }
        let alert = NSAlert()
        alert.messageText = "Nothing typed"
        alert.informativeText = text
        alert.beginSheetModal(for: window)
    }

    /// ⌘K's row: Run… on the editor's file, at its cursor and selection.
    package func runOnFilePaletteItems() -> [PaletteItem] {
        guard let editor, let url = editor.runnableFile else { return [] }
        return [
            PaletteItem(
                id: "a.runOnFile", group: .action, title: "Run… on \(url.lastPathComponent)",
                subtitle: "The checkout's targets and scripts, and snippets about the file — typed, not run", symbol: "play.rectangle",
                command: nil
            ) { [weak self, weak editor] _, _ in
                let place = editor?.runPlace()
                self?.runOnFile(url, line: place?.line, selection: place?.selection)
            }
        ]
    }
}

/// Where the window keeps the Run… sheet's model (an extension has no
/// stored property of its own).
@MainActor
package final class RunOnFileHolder {
    package weak var model: RunOnFileModel?
    package init() {}
}
