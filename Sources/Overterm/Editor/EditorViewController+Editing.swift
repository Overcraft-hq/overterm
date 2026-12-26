import AppKit

/// What the completion list holds: the word being completed and the
/// candidates for it — the language server's, then the file's own words.
package struct CompletionState {
    package struct Candidate {
        package let label: String
        package let filterText: String
        package let insertText: String
        package let isSnippet: Bool
        package let badge: String
        package let badgeColor: NSColor
        package let detail: String
        package let edit: LSP.TextEdit?
        package let additionalEdits: [LSP.TextEdit]
        package let sortText: String
        package let fromServer: Bool

        package init(
            label: String, filterText: String, insertText: String, isSnippet: Bool, badge: String, badgeColor: NSColor, detail: String, edit: LSP.TextEdit?, additionalEdits: [LSP.TextEdit],
            sortText: String, fromServer: Bool
        ) {
            self.label = label
            self.filterText = filterText
            self.insertText = insertText
            self.isSnippet = isSnippet
            self.badge = badge
            self.badgeColor = badgeColor
            self.detail = detail
            self.edit = edit
            self.additionalEdits = additionalEdits
            self.sortText = sortText
            self.fromServer = fromServer
        }
    }

    /// Where the word being completed starts.
    package var anchor: Int
    /// The caret when the server was asked: its edits are about that text.
    package var requestedAt: Int
    /// The file asked about — an answer for another is dropped.
    package weak var buffer: EditorBuffer?
    /// The server said the list isn't all: typing on asks again.
    package var incomplete = false
    package var candidates: [Candidate]
    /// Indices into `candidates`, as the list shows them.
    package var shown: [Int] = []
    /// Answers for an older request are dropped.
    package var generation: Int
    /// A note's `[[link` or `#tag`, not code: filtered and accepted by
    /// EditorViewController+Notes.
    package var isNote = false
    /// A console's tables and columns, from its connection's catalog
    /// (EditorViewController+Database): filtered there, accepted as any.
    package var isSQL = false
    /// A Kubernetes manifest's fields, from its cluster's docs
    /// (EditorViewController+Kubernetes): filtered there, accepted as any.
    package var isKube = false

    package init(
        anchor: Int, requestedAt: Int, buffer: EditorBuffer? = nil, incomplete: Bool = false, candidates: [Candidate], shown: [Int] = [], generation: Int, isNote: Bool = false, isSQL: Bool = false,
        isKube: Bool = false
    ) {
        self.anchor = anchor
        self.requestedAt = requestedAt
        self.buffer = buffer
        self.incomplete = incomplete
        self.candidates = candidates
        self.shown = shown
        self.generation = generation
        self.isNote = isNote
        self.isSQL = isSQL
        self.isKube = isKube
    }
}

extension EditorViewController: CodeTextViewHost {
    // MARK: Keys

    package func codeTextView(_ view: CodeTextView, handleKey event: NSEvent, equivalent: Bool) -> Bool {
        if !equivalent, completionPopup.isVisible, handleCompletionKey(event) { return true }
        let combo = KeyCombo(pressed: event)
        // Before the menu only ⌘ keys: the rest come back through keyDown,
        // and answering them twice would run them twice.
        if equivalent, combo?.command != true { return false }
        // The editor's shortcuts before vim: they all carry a modifier or are
        // function keys, which vim's normal mode would swallow (⇧⎋ is the
        // keyboard's only way out of zoom).
        if let combo, let command = KeyCommands.all.first(where: { $0.editor && Keybindings.shared.key(for: $0) == combo }) {
            return perform(command.id)
        }
        if !equivalent, combo == KeyCombo(key: "escape"), hover != nil {
            hideTransientUI()
            return true
        }
        // The parameter hints go; vim still hears its Esc.
        if !equivalent, combo == KeyCombo(key: "escape"), signatureHelpActive {
            dismissSignatureHelp()
            if vim == nil { return true }
        }
        if !equivalent, let vim, let key = Self.vimKey(event), vim.handle(key) {
            updateVimChrome()
            return true
        }
        return false
    }

    /// Runs an editor command; false when it doesn't apply here (so the key
    /// does what it would have).
    @discardableResult
    package func perform(_ id: String) -> Bool {
        // A file to open needs no file open.
        if id == "editor.goToFile" {
            goToFile()
            return true
        }
        guard let buffer = active, buffer.document.unavailable == nil || ["editor.closeFile", "editor.toggleZoom"].contains(id) else {
            return false
        }
        let text = textView.string as NSString
        let selections = textView.selectedRanges.map(\.rangeValue)
        switch id {
        case "editor.goToLine": goToLine()
        case "editor.goToSymbol": goToSymbol()
        case "editor.goToDefinition": goToDefinition(at: textView.selectedRange().location)
        case "editor.findReferences": findReferences()
        case "editor.goBack": goBack()
        case "editor.goForward": goForward()
        case "editor.nextProblem": goToProblem(forward: true)
        case "editor.previousProblem": goToProblem(forward: false)
        case "editor.problems": showProblems(.openFiles)
        case "editor.fixProblems": askToFixProblems()
        case "editor.nextConflict", "editor.previousConflict":
            guard !conflictHunks.isEmpty else { return false }
            stepConflict(forward: id == "editor.nextConflict")
        case "editor.acceptOurs", "editor.acceptTheirs", "editor.acceptBoth":
            guard !conflictHunks.isEmpty else { return false }
            acceptConflict(id == "editor.acceptOurs" ? .ours : id == "editor.acceptTheirs" ? .theirs : .both)
        case "editor.markResolved":
            guard activeIsConflicted else { return false }
            markConflictResolved()
        case "editor.conflictPanes":
            guard !conflictHunks.isEmpty || buffer.showsConflictPanes else { return false }
            toggleConflictPanes()
        case "editor.showHover": showHover(at: textView.selectedRange().location, fromKeyboard: true)
        case "editor.complete": triggerCompletion(manual: true)
        case "editor.parameterHints":
            guard server(for: buffer)?.capabilities?.signatureHelp == true else { return false }
            signatureAnchor = nil
            requestSignatureHelp(trigger: nil, isRetrigger: false)
        case "editor.format":
            if !Self.hooks.format.contains(where: { $0(self, buffer) }) { formatDocument {} }
        case "editor.toggleComment":
            guard let style = commentStyle(for: buffer) else { return true }
            apply(EditCommands.toggleLineComment(in: text, selections: selections, style: style))
        case "editor.moveLineUp": apply(EditCommands.moveLines(.up, in: text, selections: selections))
        case "editor.moveLineDown": apply(EditCommands.moveLines(.down, in: text, selections: selections))
        case "editor.duplicateLineUp": apply(EditCommands.duplicateLines(.up, in: text, selections: selections))
        case "editor.duplicateLineDown": apply(EditCommands.duplicateLines(.down, in: text, selections: selections))
        case "editor.deleteLine": apply(EditCommands.deleteLines(in: text, selections: selections))
        case "editor.insertLineBelow":
            // ⌘↩ in a console runs, as DataGrip's does.
            if let taken = Self.hooks.command.firstAnswer({ $0(self, id, buffer) }) { return taken }
            apply(EditCommands.insertLineBelow(in: text, selections: selections, style: buffer.indentStyle, languageID: buffer.languageID))
        case "editor.insertLineAbove": apply(EditCommands.insertLineAbove(in: text, selections: selections))
        case "editor.selectNext":
            guard let next = EditCommands.selectNextOccurrence(in: text, selections: selections, wholeWord: occurrenceWholeWord) else { return true }
            select(next)
        case "editor.selectAll":
            guard let all = EditCommands.selectAllOccurrences(in: text, selections: selections, wholeWord: occurrenceWholeWord) else { return true }
            select(all)
        case "editor.joinLines": apply(EditCommands.joinLines(in: text, selections: selections))
        case "editor.indent": apply(EditCommands.indent(in: text, selections: selections, style: buffer.indentStyle))
        case "editor.outdent":
            apply(EditCommands.outdent(in: text, selections: selections, style: buffer.indentStyle, tabWidth: Settings.shared.editorTabSize))
        case "editor.toggleSoftWrap":
            buffer.wrapOverride = !(textView.textContainer?.widthTracksTextView ?? false)
            applyWrap()
        case "editor.toggleZoom": onToggleZoom?()
        case "editor.fold", "editor.unfold", "editor.foldAll", "editor.unfoldAll", "editor.foldLevel1", "editor.foldLevel2", "editor.foldLevel3":
            guard foldingApplies(to: buffer) else { return false }
            switch id {
            case "editor.fold": foldAtCarets()
            case "editor.unfold": unfoldAtCarets()
            case "editor.foldAll": foldAll()
            case "editor.unfoldAll": unfoldAll()
            default: foldAll(level: Int(id.suffix(1)))
            }
        // NOTE-N6: the file and the selection's lines, as a note names code.
        case "editor.copyNoteLink":
            guard let url = buffer.url else { return false }
            copyNoteLink(of: url, selection: textView.selectedRange(), in: text)
        case "editor.notesMentioning":
            guard let url = buffer.url, let onNotesMentioning else { return false }
            onNotesMentioning(NoteCodeReference.relativePath(of: url, in: workspaceRoot?()) ?? url.lastPathComponent)
        case "terraform.validate", "database.runAll", "database.nextResult", "database.previousResult", "database.focusResults",
            "database.filterRows", "database.columns", "database.record", "database.goToError":
            return Self.hooks.command.firstAnswer({ $0(self, id, buffer) }) ?? false
        case "editor.markdownPreview":
            guard buffer.language?.id == "markdown" else { return false }
            toggleMarkdownPreview()
        case "editor.markdownBold", "editor.markdownItalic", "editor.markdownToggleTask":
            guard buffer.language?.id == "markdown", !buffer.isReadOnly else { return false }
            let edit =
                id == "editor.markdownToggleTask"
                ? NoteWriting.toggleTask(in: text, selections: selections)
                : NoteWriting.emphasis(id == "editor.markdownBold" ? "**" : "_", in: text, selections: selections)
            if let edit { apply(edit) }
        case "editor.inlineDiff":
            guard canShowInlineDiff(buffer) else { return false }
            toggleInlineDiff()
        // The inline diff's changes, else the gutter's against HEAD (EDIT-G10).
        case "editor.nextChange", "editor.previousChange":
            guard buffer.inlineDiff != nil || buffer.gitBase != nil else { return false }
            stepInlineDiff(forward: id == "editor.nextChange")
        case "editor.revertHunk":
            guard buffer.inlineDiff != nil || buffer.gitBase != nil else { return false }
            revertInlineHunk()
        case "editor.closeFile":
            guard !closeFilePassesOn else { return false }
            closeBuffer(at: activeIndex)
        case "editor.nextFile": activate((activeIndex + 1) % buffers.count)
        case "editor.previousFile": activate((activeIndex - 1 + buffers.count) % buffers.count)
        case "editor.recentFile":
            guard buffers.count > 1 else { return false }
            stepRecentFile()
        default: return false
        }
        return true
    }

    /// The editor's commands ⌘K lists while a file is open (EDIT-U8), each
    /// only where `perform` would do it: a conflict's only in a file with
    /// conflicts, Toggle Comment only in a language with comments,
    /// Markdown's preview only in Markdown, Validate Terraform
    /// only in a Terraform file, the edits not in a read-only tab, Next and
    /// Previous File only with another open. Go to File is left out: ⌘K has
    /// its own row for it, with or without a file open.
    package var paletteCommands: [KeyCommand] {
        guard let buffer = active else { return [] }
        let edits: Set<String> = [
            "editor.format", "editor.toggleComment", "editor.moveLineUp", "editor.moveLineDown", "editor.duplicateLineUp",
            "editor.duplicateLineDown", "editor.deleteLine", "editor.insertLineBelow", "editor.insertLineAbove", "editor.joinLines",
            "editor.indent", "editor.outdent", "editor.acceptOurs", "editor.acceptTheirs", "editor.acceptBoth", "editor.revertHunk",
            "editor.markdownBold", "editor.markdownItalic", "editor.markdownToggleTask",
        ]
        return KeyCommands.all.filter { command in
            guard command.editor, command.id != "editor.goToFile" else { return false }
            if buffer.document.unavailable != nil { return ["editor.closeFile", "editor.toggleZoom"].contains(command.id) }
            if buffer.isReadOnly, edits.contains(command.id) { return false }
            switch command.id {
            case "editor.nextConflict", "editor.previousConflict", "editor.acceptOurs", "editor.acceptTheirs", "editor.acceptBoth":
                return !conflictHunks.isEmpty
            case "editor.markResolved": return activeIsConflicted
            case "editor.conflictPanes": return !conflictHunks.isEmpty
            case "editor.toggleComment": return commentStyle(for: buffer) != nil
            case "editor.markdownPreview", "editor.markdownBold", "editor.markdownItalic", "editor.markdownToggleTask":
                return buffer.language?.id == "markdown"
            case "editor.inlineDiff": return canShowInlineDiff(buffer)
            case "editor.nextChange", "editor.previousChange", "editor.revertHunk": return buffer.inlineDiff != nil || !buffer.gitMarks.isEmpty
            case "terraform.validate": return buffer.terraformPart != nil
            // A console's: only under a `.sql` file's console.
            case "database.runAll", "database.nextResult", "database.previousResult", "database.focusResults", "database.filterRows", "database.columns",
                "database.record", "database.goToError":
                return buffer.consolePart != nil
            case "editor.nextFile", "editor.previousFile", "editor.recentFile": return buffers.count > 1
            case "editor.nextProblem", "editor.previousProblem": return !buffer.diagnostics.isEmpty
            case "editor.problems": return buffers.contains { !$0.diagnostics.isEmpty }
            case "editor.fixProblems": return onAskAgent != nil && buffers.contains { !$0.diagnostics.isEmpty }
            case "editor.parameterHints": return server(for: buffer)?.capabilities?.signatureHelp == true
            case "editor.fold", "editor.foldAll", "editor.foldLevel1", "editor.foldLevel2", "editor.foldLevel3": return foldingApplies(to: buffer)
            case "editor.unfold", "editor.unfoldAll": return foldingApplies(to: buffer) && !buffer.folds.isEmpty
            case "editor.copyNoteLink": return buffer.url != nil && !buffer.isNote
            case "editor.notesMentioning": return buffer.url != nil && !buffer.isNote && onNotesMentioning != nil && Settings.shared.notesEnabled
            default: return true
            }
        }
    }

    /// Copy Link for Notes (NOTE-N6): `` `Sources/a.swift:42` `` — the
    /// file under the window's checkout and the selection's lines (one
    /// line, or a range) — to paste into a note, where a click opens it.
    private func copyNoteLink(of url: URL, selection: NSRange, in text: NSString) {
        func line(at location: Int) -> Int {
            var count = 1
            var index = 0
            let end = min(location, text.length)
            while index < end {
                let found = text.range(of: "\n", options: [], range: NSRange(location: index, length: end - index))
                guard found.location != NSNotFound else { break }
                count += 1
                index = found.upperBound
            }
            return count
        }
        let first = line(at: selection.location)
        // A selection ending at a line's start doesn't take that line.
        let last = selection.length > 0 ? line(at: NSMaxRange(selection) - 1) : first
        let link = NoteCodeReference.link(file: url, root: workspaceRoot?(), lines: first...max(first, last))
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(link, forType: .string)
    }

    private func select(_ occurrences: OccurrenceSelection) {
        textView.selectedRanges = occurrences.selections.map { NSValue(range: $0) }
        occurrenceWholeWord = occurrences.wholeWord
        if let last = occurrences.selections.last { textView.scrollRangeToVisible(last) }
    }

    private func commentStyle(for buffer: EditorBuffer) -> CommentStyle? {
        EditCommands.commentPrefix(forLanguageID: buffer.languageID)
            ?? buffer.language.flatMap { language in
                language.lineComment.map { .line($0) } ?? language.blockComment.map { .block(open: $0.open + " ", close: " " + $0.close) }
            }
    }

    /// An editing command's result, as one undoable change.
    package func apply(_ edit: TextEdit?) {
        guard let edit else { return }
        textView.apply(edit.changes.map { (range: $0.range, text: $0.replacement) }, selecting: edit.selections)
    }

    // MARK: Typing

    package func codeTextView(_ view: CodeTextView, willInsert text: String) -> Bool {
        guard let buffer = active else { return false }
        let selections = textView.selectedRanges.map(\.rangeValue)
        var handled = false
        if text.count == 1, let edit = EditCommands.typeCharacter(text, in: textView.string as NSString, selections: selections, languageID: buffer.languageID) {
            apply(edit)
            handled = true
        }
        // After the text view has typed it, when it types it.
        DispatchQueue.main.async { [weak self] in
            MainActor.assumeIsolated {
                self?.didType(text)
                self?.signatureHelpAfterTyping(text)
            }
        }
        return handled
    }

    package func codeTextViewInsertNewline(_ view: CodeTextView) -> Bool {
        guard let buffer = active else { return false }
        // A note's list, task or quote goes on (or ends on an empty item), as Obsidian's does.
        if buffer.isNote, textView.selectedRanges.count == 1,
            let edit = NoteWriting.newline(in: textView.string as NSString, selection: textView.selectedRange())
        {
            apply(edit)
            return true
        }
        apply(
            EditCommands.newline(
                in: textView.string as NSString, selections: textView.selectedRanges.map(\.rangeValue), style: buffer.indentStyle,
                languageID: buffer.languageID))
        return true
    }

    package func codeTextView(_ view: CodeTextView, indent backwards: Bool) -> Bool {
        guard let buffer = active else { return false }
        let text = textView.string as NSString
        let selections = textView.selectedRanges.map(\.rangeValue)
        let multiline = selections.contains { text.substring(with: $0).contains("\n") }
        if backwards {
            apply(EditCommands.outdent(in: text, selections: selections, style: buffer.indentStyle, tabWidth: Settings.shared.editorTabSize))
        } else if multiline {
            apply(EditCommands.indent(in: text, selections: selections, style: buffer.indentStyle))
        } else {
            apply(EditCommands.insertTab(in: text, selections: selections, style: buffer.indentStyle, tabWidth: Settings.shared.editorTabSize))
        }
        return true
    }

    package func codeTextViewDeleteBackward(_ view: CodeTextView) -> Bool {
        defer { DispatchQueue.main.async { [weak self] in MainActor.assumeIsolated { self?.refilterCompletion() } } }
        guard let edit = EditCommands.deleteBackward(in: textView.string as NSString, selections: textView.selectedRanges.map(\.rangeValue))
        else { return false }
        apply(edit)
        return true
    }

    package func codeTextView(_ view: CodeTextView, commandClickAt index: Int) -> Bool {
        guard let buffer = active, server(for: buffer) != nil || buffer.consolePart?.goesToDefinitions == true else { return false }
        textView.setSelectedRange(NSRange(location: index, length: 0))
        goToDefinition(at: index)
        return true
    }

    package func codeTextView(_ view: CodeTextView, liveClickAt index: Int) -> Bool {
        Self.notes?.liveClick(at: index, in: self) ?? false
    }

    package func codeTextView(_ view: CodeTextView, paste pasteboard: NSPasteboard) -> Bool {
        guard let buffer = active, buffer.isNote else { return false }
        return Self.notes?.paste(pasteboard, in: self) ?? false
    }

    package func codeTextView(_ view: CodeTextView, hoverAt index: Int?) {
        guard let index else { return }
        showHover(at: index, fromKeyboard: false)
    }

    package func codeTextViewContextMenu(_ view: CodeTextView, for menu: NSMenu) -> NSMenu {
        var items: [(String, String)] = [
            ("Go to Definition", "editor.goToDefinition"), ("Find All References", "editor.findReferences"),
            ("Go to Symbol in File…", "editor.goToSymbol"), ("Format Document", "editor.format"),
            ("Toggle Line Comment", "editor.toggleComment"),
        ]
        if active?.terraformPart != nil { items.append(("Validate Terraform", "terraform.validate")) }
        // NOTE-N6: code to a note, and the notes that name it.
        if let buffer = active, buffer.url != nil, !buffer.isNote, Settings.shared.notesEnabled {
            items.append(("Copy Link for Notes", "editor.copyNoteLink"))
            if onNotesMentioning != nil { items.append(("Notes Mentioning This File", "editor.notesMentioning")) }
        }
        if !conflictHunks.isEmpty {
            items.insert(contentsOf: ConflictHunk.Choice.allCases.map { ($0.title, $0.commandID) } + [("Three Panes", "editor.conflictPanes")], at: 0)
        } else if activeIsConflicted {
            items.insert(("Mark Resolved", "editor.markResolved"), at: 0)
        }
        var index = 0
        for (title, id) in items {
            let item = NSMenuItem(title: title, action: #selector(runMenuCommand(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = id
            if let command = KeyCommands.byID[id], let key = Keybindings.shared.key(for: command) {
                (item.keyEquivalent, item.keyEquivalentModifierMask) = key.menuKey
            }
            menu.insertItem(item, at: index)
            index += 1
        }
        // EDIT-N10: the folds, in a submenu of their own.
        if let buffer = active, foldingApplies(to: buffer) {
            let folding = NSMenu(title: "Folding")
            for (title, id) in [
                ("Fold", "editor.fold"), ("Unfold", "editor.unfold"), ("Fold All", "editor.foldAll"), ("Unfold All", "editor.unfoldAll"),
                ("Fold Level 1", "editor.foldLevel1"), ("Fold Level 2", "editor.foldLevel2"), ("Fold Level 3", "editor.foldLevel3"),
            ] {
                let item = NSMenuItem(title: title, action: #selector(runMenuCommand(_:)), keyEquivalent: "")
                item.target = self
                item.representedObject = id
                if let command = KeyCommands.byID[id], let key = Keybindings.shared.key(for: command) {
                    (item.keyEquivalent, item.keyEquivalentModifierMask) = key.menuKey
                }
                folding.addItem(item)
            }
            let item = NSMenuItem(title: "Folding", action: nil, keyEquivalent: "")
            item.submenu = folding
            menu.insertItem(item, at: index)
            index += 1
        }
        menu.insertItem(.separator(), at: index)
        Self.notes?.addTemplateItems(to: menu, in: self)
        return menu
    }

    @objc private func runMenuCommand(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String else { return }
        perform(id)
    }

    // MARK: Completion

    private func didType(_ text: String) {
        guard let buffer = active, textView.selectedRanges.count == 1 else { return dismissCompletion() }
        // A note completes what Obsidian does — a `[[link`, a `#tag` — and
        // nothing else: the file's words, offered two letters into every
        // word of prose, took the Return that ended a line.
        if buffer.isNote {
            if Self.notes?.updateCompletion(in: self) != true { dismissCompletion() }
            return
        }
        if completion?.isNote == true { dismissCompletion() }
        if Self.hooks.typed.contains(where: { $0(self, buffer, text) }) { return }
        if let state = completion {
            if text.unicodeScalars.allSatisfy({ Self.isWordUnit(unichar(min($0.value, 0xFFFF))) }) {
                // An incomplete list is the server's first answer, not its
                // last: ask again for the longer word (the list stays meanwhile).
                if state.incomplete, server(for: buffer) != nil { return triggerCompletion(manual: true) }
                return refilterCompletion()
            }
            dismissCompletion()
        }
        let triggers = server(for: buffer)?.capabilities?.completionTriggerCharacters ?? []
        if triggers.contains(text) {
            triggerCompletion(manual: false, character: text)
            return
        }
        guard Settings.shared.editorCompletions, text.count == 1,
            text.unicodeScalars.allSatisfy({ Self.isWordUnit(unichar(min($0.value, 0xFFFF))) })
        else { return }
        let caret = textView.selectedRange().location
        let word = wordStart(before: caret)
        // A letter or two in: a word, not every keystroke.
        if caret - word >= 2 { triggerCompletion(manual: false) }
    }

    private func wordStart(before caret: Int) -> Int {
        let text = textView.string as NSString
        var start = min(caret, text.length)
        while start > 0, Self.isWordUnit(text.character(at: start - 1)) { start -= 1 }
        return start
    }

    /// `skipKube`: a manifest's cluster had no fields to offer (its docs
    /// couldn't be read): the language server's and the buffer's words instead.
    package func triggerCompletion(manual: Bool, character: String? = nil, skipKube: Bool = false) {
        guard let buffer = active, textView.selectedRanges.count == 1, textView.selectedRange().length == 0 else { return }
        // A manifest's key: its cluster's fields (read on ⌃Space, else as cached).
        if Self.hooks.trigger.contains(where: { $0(self, buffer, manual, character, skipKube) }) { return }
        let caret = textView.selectedRange().location
        let anchor = wordStart(before: caret)
        // Never reused, not even after a dismissal: an answer to an older
        // request (another file's, maybe) must not land on this one.
        completionRequests += 1
        let generation = completionRequests
        let words = CompletionMatch.bufferWords(in: textView.string as NSString, near: caret).prefix(2000).map { word in
            CompletionState.Candidate(
                label: word, filterText: word, insertText: word, isSnippet: false, badge: "abc", badgeColor: theme.hint, detail: "",
                edit: nil, additionalEdits: [], sortText: word, fromServer: false)
        }
        // Asking again for the same word: the server's last list stays up
        // until its new one arrives, so the list doesn't flicker to words.
        let kept = completion.flatMap { $0.buffer === buffer && $0.anchor == anchor ? $0.candidates.filter(\.fromServer) : nil } ?? []
        completion = CompletionState(anchor: anchor, requestedAt: caret, buffer: buffer, candidates: kept + Array(words), generation: generation)
        refilterCompletion(manual: manual)
        guard let server = server(for: buffer), let url = buffer.url else { return }
        flushServerChange(buffer)
        let position = lspPosition(of: caret)
        Task { [weak self] in
            let list = try? await server.completion(url, at: position, trigger: character)
            guard let self, let list, self.completion?.generation == generation, self.completion?.buffer === buffer,
                buffer === self.active
            else { return }
            let items = list.items.prefix(1500).map { self.candidate(from: $0) }
            let words = self.completion?.candidates.filter { !$0.fromServer } ?? []
            self.completion?.candidates = items + words
            self.completion?.incomplete = list.isIncomplete
            self.refilterCompletion(manual: true)
        }
    }

    private func candidate(from item: LSP.CompletionItem) -> CompletionState.Candidate {
        let (badge, color) = Self.badge(forCompletionKind: item.kind, theme: theme)
        return CompletionState.Candidate(
            label: item.label, filterText: item.filterText ?? item.label, insertText: item.text, isSnippet: item.isSnippet,
            badge: badge, badgeColor: color, detail: item.detail ?? "", edit: item.textEdit, additionalEdits: item.additionalTextEdits,
            sortText: item.sortText ?? item.label, fromServer: true)
    }

    /// Re-ranks the list for the word as it now is; gone when the caret
    /// left the word or nothing matches.
    package func refilterCompletion(manual: Bool = false) {
        guard var state = completion else { return }
        if state.isNote {
            if Self.notes?.updateCompletion(in: self) != true { dismissCompletion() }
            return
        }
        if Self.hooks.refilter.contains(where: { $0(self, state) }) { return }
        let text = textView.string as NSString
        let caret = textView.selectedRange().location
        guard textView.selectedRanges.count == 1, caret >= state.anchor, caret <= text.length else { return dismissCompletion() }
        let query = text.substring(with: NSRange(location: state.anchor, length: caret - state.anchor))
        if query.contains(where: { !$0.isLetter && !$0.isNumber && $0 != "_" && $0 != "$" }) { return dismissCompletion() }
        var ranked: [(index: Int, score: Int, matched: [Int])] = []
        for (i, candidate) in state.candidates.enumerated() {
            if query.isEmpty {
                // Right after a "." — the server's list as it ordered it.
                if candidate.fromServer { ranked.append((i, 0, [])) }
                continue
            }
            if !candidate.fromServer, candidate.label == query { continue }
            guard let match = CompletionMatch.score(candidate: candidate.filterText, query: query) else { continue }
            ranked.append((i, match.score + (candidate.fromServer ? 8 : 0), candidate.filterText == candidate.label ? match.matched : []))
        }
        ranked.sort {
            if $0.score != $1.score { return $0.score > $1.score }
            return state.candidates[$0.index].sortText < state.candidates[$1.index].sortText
        }
        ranked = Array(ranked.prefix(200))
        state.shown = ranked.map(\.index)
        completion = state
        guard !ranked.isEmpty, let window = view.window else { return completionPopup.hide() }
        if !manual, query.isEmpty { return completionPopup.hide() }
        let items = ranked.map { entry -> EditorListItem in
            let candidate = state.candidates[entry.index]
            return EditorListItem(
                title: candidate.label, detail: candidate.detail, badge: candidate.badge, badgeColor: candidate.badgeColor,
                matched: entry.matched)
        }
        let details = ranked.map { state.candidates[$0.index].detail }
        completionPopup.show(items, details: details, at: textView.screenRect(forCharacterAt: state.anchor), in: window)
    }

    package func updateCompletionForSelection() {
        guard let state = completion else { return }
        let caret = textView.selectedRange().location
        if textView.selectedRanges.count != 1 || textView.selectedRange().length > 0 || caret < state.anchor { dismissCompletion() }
    }

    package func dismissCompletion() {
        completion = nil
        completionPopup.hide()
    }

    private func handleCompletionKey(_ event: NSEvent) -> Bool {
        let control = event.modifierFlags.contains(.control)
        switch event.keyCode {
        case 125: completionPopup.move(1)
        case 126: completionPopup.move(-1)
        case 36, 76, 48: acceptCompletion(at: completionPopup.selectedIndex)
        case 53: dismissCompletion()
        case 45 where control: completionPopup.move(1)  // ⌃N
        case 35 where control: completionPopup.move(-1)  // ⌃P
        default: return false
        }
        return true
    }

    package func acceptCompletion(at index: Int) {
        guard let state = completion, state.shown.indices.contains(index), active != nil else { return dismissCompletion() }
        let candidate = state.candidates[state.shown[index]]
        dismissCompletion()
        if state.isNote { return Self.notes?.acceptCompletion(candidate, anchor: state.anchor, in: self) ?? () }
        let caret = textView.selectedRange().location
        var start = state.anchor
        var end = caret
        if let edit = candidate.edit {
            // The server's range is in the text it saw: what was typed since
            // (at the caret, inside the range) moves its end along.
            start = min(offset(of: edit.range.start), caret)
            end = max(caret, offset(of: edit.range.end) + (caret - state.requestedAt))
            end = min(end, (textView.string as NSString).length)
        }
        let (text, cursor) = candidate.isSnippet ? Self.expandSnippet(candidate.insertText) : (candidate.insertText, nil)
        var changes = [(range: NSRange(location: start, length: end - start), text: text)]
        var shift = 0
        for extra in candidate.additionalEdits {
            let range = range(of: extra.range)
            // Auto-imports land above the word; keep them off it.
            guard NSMaxRange(range) <= start || range.location >= end else { continue }
            changes.append((range: range, text: extra.newText))
            if NSMaxRange(range) <= start { shift += (extra.newText as NSString).length - range.length }
        }
        let caretAfter = start + shift + (cursor ?? (text as NSString).length)
        textView.apply(changes, selecting: [NSRange(location: caretAfter, length: 0)])
    }

    /// A snippet as plain text: placeholders keep their default, the
    /// caret goes to `$0` (else the first stop, else the end).
    package static func expandSnippet(_ snippet: String) -> (String, Int?) {
        var out = ""
        var firstStop: Int?
        var finalStop: Int?
        var chars = Array(snippet)
        var i = 0
        func utf16Count() -> Int { (out as NSString).length }
        while i < chars.count {
            let c = chars[i]
            if c == "\\", i + 1 < chars.count {
                out.append(chars[i + 1])
                i += 2
                continue
            }
            if c == "$", i + 1 < chars.count {
                if chars[i + 1].isNumber {
                    var j = i + 1
                    var number = ""
                    while j < chars.count, chars[j].isNumber {
                        number.append(chars[j])
                        j += 1
                    }
                    if number == "0" { finalStop = utf16Count() } else if firstStop == nil { firstStop = utf16Count() }
                    i = j
                    continue
                }
                if chars[i + 1] == "{" {
                    var j = i + 2
                    var number = ""
                    while j < chars.count, chars[j].isNumber {
                        number.append(chars[j])
                        j += 1
                    }
                    if !number.isEmpty {
                        if number == "0" { finalStop = utf16Count() } else if firstStop == nil { firstStop = utf16Count() }
                        if j < chars.count, chars[j] == ":" {
                            // The default, up to the matching brace (nested ones kept as text).
                            var depth = 1
                            j += 1
                            var inner = ""
                            while j < chars.count {
                                if chars[j] == "{" { depth += 1 }
                                if chars[j] == "}" {
                                    depth -= 1
                                    if depth == 0 { break }
                                }
                                inner.append(chars[j])
                                j += 1
                            }
                            out += expandSnippet(inner).0
                        } else if j < chars.count, chars[j] == "|" {
                            // A choice: its first option.
                            var option = ""
                            j += 1
                            while j < chars.count, chars[j] != ",", chars[j] != "|" {
                                option.append(chars[j])
                                j += 1
                            }
                            out += option
                            while j < chars.count, chars[j] != "}" { j += 1 }
                        } else {
                            while j < chars.count, chars[j] != "}" { j += 1 }
                        }
                        i = j + 1
                        continue
                    }
                }
            }
            out.append(c)
            i += 1
        }
        chars = []
        return (out, finalStop ?? firstStop)
    }

    package static func badge(forCompletionKind kind: Int?, theme: EditorTheme) -> (String, NSColor) {
        let keyword = theme.style(for: "keyword")?.color ?? theme.text
        let function = theme.style(for: "function")?.color ?? theme.text
        let type = theme.style(for: "type")?.color ?? theme.text
        let property = theme.style(for: "variable.other.member")?.color ?? theme.text
        let constant = theme.style(for: "constant")?.color ?? theme.text
        switch kind {
        case 2, 3, 4: return ("fn", function)
        case 5, 10: return ("fld", property)
        case 6: return ("var", theme.text)
        case 7, 22: return ("T", type)
        case 8: return ("I", type)
        case 9: return ("mod", type)
        case 13: return ("enum", type)
        case 14: return ("kw", keyword)
        case 15: return ("snip", theme.hint)
        case 20: return ("case", function)
        case 21: return ("K", constant)
        case 25: return ("T", type)
        default: return ("•", theme.hint)
        }
    }

    // MARK: Vim

    package func startVim() {
        let engine = VimEngine(buffer: self)
        engine.onModeChange = { [weak self] _ in self?.updateVimChrome() }
        engine.onStatusChange = { [weak self] _ in self?.updateVimChrome() }
        engine.exCommand = { [weak self] command in self?.exCommand(command) }
        vim = engine
        engine.reset()
        updateVimChrome()
    }

    package func stopVim() {
        vim = nil
        updateVimChrome()
    }

    package func updateVimChrome() {
        guard isViewLoaded else { return }
        guard let vim else {
            textView.blockCursor = false
            statusBar.update(mode: "")
            return
        }
        textView.blockCursor = vim.mode != .insert && vim.mode != .replace && vim.mode != .commandLine
        statusBar.update(mode: vim.statusText.isEmpty ? "-- NORMAL --" : vim.statusText)
    }

    private func exCommand(_ command: String) -> String? {
        switch command.trimmingCharacters(in: .whitespaces) {
        case "w", "write":
            saveDocument(nil)
        case "q", "quit", "q!":
            closeBuffer(at: activeIndex)
        case "wq", "x", "xit":
            saveDocument(nil)
            closeBuffer(at: activeIndex)
        case "wa", "wall":
            saveAll()
        case "qa", "qall":
            requestClose()
        case "noh", "nohlsearch":
            break
        default:
            return "Not an editor command: \(command)"
        }
        return nil
    }

    package static func vimKey(_ event: NSEvent) -> VimKey? {
        var modifiers: VimKey.Modifiers = []
        let flags = event.modifierFlags
        if flags.contains(.control) { modifiers.insert(.control) }
        if flags.contains(.option) { modifiers.insert(.option) }
        if flags.contains(.command) { modifiers.insert(.command) }
        if flags.contains(.shift) { modifiers.insert(.shift) }
        let named: VimKey.Named?
        switch event.keyCode {
        case 53: named = .escape
        case 36, 76: named = .enter
        case 51: named = .backspace
        case 117: named = .delete
        case 48: named = .tab
        case 123: named = .left
        case 124: named = .right
        case 125: named = .down
        case 126: named = .up
        case 115: named = .home
        case 119: named = .end
        case 116: named = .pageUp
        case 121: named = .pageDown
        default: named = nil
        }
        if let named { return VimKey(named, modifiers: modifiers) }
        // Option applied (a Turkish Q types { with ⌥); with ⌃, the bare key.
        let characters = flags.contains(.control) ? event.charactersIgnoringModifiers : event.characters
        guard let characters, !characters.isEmpty else { return nil }
        return VimKey(characters, modifiers: modifiers)
    }
}

extension EditorViewController: VimBuffer {
    package var text: NSString { textView.string as NSString }

    package var selection: NSRange {
        get { textView.selectedRange() }
        set {
            settingSelection = true
            textView.setSelectedRange(newValue)
            textView.scrollRangeToVisible(newValue)
            settingSelection = false
        }
    }

    package func replace(_ range: NSRange, with string: String) {
        textView.apply([(range: range, text: string)], selecting: nil)
    }

    /// Vim's transactions are not undo groups held open: the undo manager
    /// groups by event, and closes the top group when each key's event ends —
    /// vim's, from an insert, leaving its own open (and undo then raised).
    /// One key's command is one event, so one group already; an insert's
    /// typing coalesces into one step, cut at its start and end here.
    package func beginUndoGroup() { textView.breakUndoCoalescing() }

    package func endUndoGroup() { textView.breakUndoCoalescing() }

    package func undo() { active?.undo.undo() }
    package func redo() { active?.undo.redo() }

    package var visibleCharacterRange: NSRange {
        guard let layout = textView.layoutManager, let container = textView.textContainer else { return NSRange(location: 0, length: 0) }
        return layout.characterRange(forGlyphRange: layout.glyphRange(forBoundingRect: textView.visibleRect, in: container), actualGlyphRange: nil)
    }

    package func scroll(_ request: VimScroll) {
        let line = textView.lineRect(at: textView.selectedRange().location)
        let clip = scrollView.contentView
        var origin = clip.bounds.origin
        switch request {
        case .cursorToCenter: origin.y = line.midY - clip.bounds.height / 2
        case .cursorToTop: origin.y = line.minY
        case .cursorToBottom: origin.y = line.maxY - clip.bounds.height
        case .lines(let count): origin.y += CGFloat(count) * max(line.height, 1)
        }
        origin.y = max(-clip.contentInsets.top, origin.y)
        clip.scroll(to: origin)
        scrollView.reflectScrolledClipView(clip)
    }

    package func indentUnit() -> String { active?.indentUnit ?? "    " }

    package var clipboard: String? {
        get { NSPasteboard.general.string(forType: .string) }
        set {
            NSPasteboard.general.clearContents()
            if let newValue { NSPasteboard.general.setString(newValue, forType: .string) }
        }
    }
}

extension EditorViewController {
    /// Replaces what changed between the buffer's text and `text` — only
    /// that range, through the text view when the buffer is the one showing,
    /// so undo, the dirty mark and the git gutter see an ordinary edit.
    package func replaceText(of buffer: EditorBuffer, with text: String) {
        let old = buffer.storage.string as NSString
        let new = text as NSString
        guard old as String != text else { return }
        var prefix = 0
        let shorter = min(old.length, new.length)
        while prefix < shorter, old.character(at: prefix) == new.character(at: prefix) { prefix += 1 }
        var suffix = 0
        while suffix < shorter - prefix, old.character(at: old.length - 1 - suffix) == new.character(at: new.length - 1 - suffix) {
            suffix += 1
        }
        let range = NSRange(location: prefix, length: old.length - prefix - suffix)
        let replacement = new.substring(with: NSRange(location: prefix, length: new.length - prefix - suffix))
        if buffer === active, textView.shouldChangeText(in: range, replacementString: replacement) {
            buffer.storage.replaceCharacters(in: range, with: NSAttributedString(string: replacement, attributes: baseAttributes))
            textView.didChangeText()
        } else {
            buffer.storage.replaceCharacters(in: range, with: NSAttributedString(string: replacement, attributes: baseAttributes))
            buffer.document.markEdited()
            refreshChrome()
        }
    }
}

extension EditorViewController {
    /// `styled` into the storage at `location` — only the runs whose
    /// attributes differ. Setting the same ones again still lays the text out
    /// again, and with lines of every height (headings, markup laid out as
    /// nothing) the lines above the screen were estimated anew on every
    /// keystroke: a long note jumped while its last lines were typed.
    package static func write(_ styled: NSAttributedString, at location: Int, into storage: NSTextStorage) {
        var refont: NSRange?
        styled.enumerateAttributes(in: NSRange(location: 0, length: styled.length)) { attributes, run, _ in
            let target = NSRange(location: run.location + location, length: run.length)
            var position = target.location
            while position < NSMaxRange(target) {
                var current = NSRange()
                let existing = storage.attributes(at: position, longestEffectiveRange: &current, in: target)
                let end = min(NSMaxRange(current), NSMaxRange(target))
                if !sameAttributes(existing, attributes) {
                    let range = NSRange(location: position, length: end - position)
                    if !sameFont(existing[.font], attributes[.font]) { refont = refont.map { NSUnionRange($0, range) } ?? range }
                    storage.setAttributes(attributes, range: range)
                }
                position = end
            }
        }
        // A font changed under glyphs made for the old one: made again.
        // Left to the layout manager, a character typed in the code font and
        // restyled in the note's kept the code font's glyph — the number of
        // ".", drawn in the system font, was an "e" until the next keystroke.
        if let refont {
            for layout in storage.layoutManagers {
                layout.invalidateGlyphs(forCharacterRange: refont, changeInLength: 0, actualCharacterRange: nil)
                layout.invalidateLayout(forCharacterRange: refont, actualCharacterRange: nil)
            }
        }
    }

    package static func sameAttributes(_ a: [NSAttributedString.Key: Any], _ b: [NSAttributedString.Key: Any]) -> Bool {
        guard a.count == b.count else { return false }
        for (key, value) in a {
            guard let other = b[key] else { return false }
            // A Swift enum boxed for Objective-C compares by identity there.
            if let left = value as? NoteDecoration {
                guard let right = other as? NoteDecoration, left == right else { return false }
                continue
            }
            guard (value as AnyObject).isEqual(other) else { return false }
        }
        return true
    }
    package static func sameFont(_ a: Any?, _ b: Any?) -> Bool {
        switch (a as? NSFont, b as? NSFont) {
        case (nil, nil): true
        case (let x?, let y?): x == y
        default: false
        }
    }
}
