import AppKit

/// Quick Note (NOTE-N4): a one-line field over the terminal — Notes ▸
/// Quick Note…, ⌘K, no key by default (`notes.quickNote`). Return puts the
/// line at the end of today's note, or the tab's branch note, under the
/// time with the tab's checkout (`QuickNote`); the keyboard goes back to
/// the terminal and the note isn't opened. Every write is `appendToNote`'s:
/// the open buffer, else the file through `NoteFiles`.
extension TerminalWindowController {
    @objc package func showQuickNote(_ sender: Any?) {
        guard Settings.shared.notesEnabled else { return NSSound.beep() }
        quickNotePopover?.close()
        let tab = store.selected
        let controller = QuickNoteViewController(
            target: quickNoteChoice.target, task: quickNoteChoice.task, hasCheckout: tab?.checkoutSource != nil)
        controller.onSubmit = { [weak self, weak tab] text, target, task in
            guard let self else { return }
            self.quickNoteChoice = (target, task)
            self.closeQuickNote()
            Task { await self.submitQuickNote(text, target: target, task: task, from: tab) }
        }
        controller.onCancel = { [weak self] in self?.closeQuickNote() }
        let popover = NSPopover()
        popover.behavior = .transient
        if let theme { popover.appearance = NSAppearance(named: theme.isDark ? .darkAqua : .aqua) }
        popover.contentViewController = controller
        // Over the selected pane, near its top: where the eyes already are.
        guard let anchor: NSView = tab?.terminal ?? window?.contentView else { return }
        let rect = NSRect(x: anchor.bounds.midX - 1, y: anchor.isFlipped ? 4 : anchor.bounds.maxY - 6, width: 2, height: 2)
        popover.show(relativeTo: rect, of: anchor, preferredEdge: anchor.isFlipped ? .maxY : .minY)
        quickNotePopover = popover
        popover.contentViewController?.view.window?.makeFirstResponder(controller.field)
    }

    /// The popover gone, the terminal given the keyboard back.
    package func closeQuickNote() {
        quickNotePopover?.close()
        quickNotePopover = nil
        focusSelectedTerminal()
    }

    /// The line written: where it went, or nil when nothing was (an empty
    /// line, notes off, a branch note with no checkout or branch).
    @discardableResult
    package func submitQuickNote(_ text: String, target: QuickNote.Target, task: Bool, from tab: Tab?) async -> URL? {
        guard Settings.shared.notesEnabled, let line = QuickNote.line(text, task: task) else { return nil }
        let root = tab?.checkoutSource?.root
        let timeFormat = notes.vault.settings.templateTimeFormat
        let url: URL
        let heading: String
        switch target {
        case .today:
            do {
                url = try notes.dailyNote()
            } catch {
                reportNotesError(error)
                return nil
            }
            var branch: String?
            if let root {
                branch = (try? await Git.run(["rev-parse", "--abbrev-ref", "HEAD"], in: root))?
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                if branch == "HEAD" { branch = nil }
            }
            heading = QuickNote.heading(date: Date(), timeFormat: timeFormat, checkout: root?.path, branch: branch)
        case .branch:
            guard let root else {
                NSSound.beep()
                return nil
            }
            guard let found = await branchNote(in: root) else { return nil }
            url = found
            heading = QuickNote.heading(date: Date(), timeFormat: timeFormat, checkout: nil, branch: nil)
        }
        appendToNote(url) { QuickNote.append(line, under: heading, to: $0) }
        return url
    }
}

/// The popover's content: the line, where it goes, and whether it is a task.
@MainActor
package final class QuickNoteViewController: NSViewController, NSTextFieldDelegate {
    package var onSubmit: ((String, QuickNote.Target, Bool) -> Void)?
    package var onCancel: (() -> Void)?
    package let field = NSTextField()
    package let targets = NSSegmentedControl()
    package let taskBox = NSButton(checkboxWithTitle: "Task", target: nil, action: nil)
    private let initialTarget: QuickNote.Target
    private let initialTask: Bool
    private let hasCheckout: Bool

    package init(target: QuickNote.Target, task: Bool, hasCheckout: Bool) {
        // No checkout, no branch note: today's it is.
        initialTarget = hasCheckout ? target : .today
        initialTask = task
        self.hasCheckout = hasCheckout
        super.init(nibName: nil, bundle: nil)
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    package override func loadView() {
        field.placeholderString = "A thought, a link, a to-do — Return to add it"
        field.font = .systemFont(ofSize: 13)
        field.delegate = self
        field.identifier = NSUserInterfaceItemIdentifier("quickNoteField")
        field.setAccessibilityLabel("Quick note")
        field.lineBreakMode = .byTruncatingHead
        field.cell?.isScrollable = true

        targets.segmentCount = QuickNote.Target.allCases.count
        for (index, target) in QuickNote.Target.allCases.enumerated() {
            targets.setLabel(target.title, forSegment: index)
        }
        targets.trackingMode = .selectOne
        targets.selectedSegment = QuickNote.Target.allCases.firstIndex(of: initialTarget) ?? 0
        targets.setEnabled(hasCheckout, forSegment: QuickNote.Target.allCases.firstIndex(of: .branch) ?? 1)
        targets.controlSize = .small
        targets.identifier = NSUserInterfaceItemIdentifier("quickNoteTarget")
        targets.setAccessibilityLabel("Add to")
        // Only the field takes the keyboard: Tab doesn't wander off it.
        targets.refusesFirstResponder = true

        taskBox.state = initialTask ? .on : .off
        taskBox.controlSize = .small
        taskBox.identifier = NSUserInterfaceItemIdentifier("quickNoteTask")
        taskBox.toolTip = "Add it as a task: - [ ]"
        taskBox.refusesFirstResponder = true

        let options = NSStackView(views: [targets, taskBox])
        options.spacing = 10
        let stack = NSStackView(views: [field, options])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        stack.edgeInsets = NSEdgeInsets(top: 10, left: 10, bottom: 10, right: 10)
        field.widthAnchor.constraint(equalToConstant: 380).isActive = true
        view = stack
    }

    package var target: QuickNote.Target {
        let all = QuickNote.Target.allCases
        return all.indices.contains(targets.selectedSegment) ? all[targets.selectedSegment] : .today
    }

    package func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)):
            submit()
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            onCancel?()
            return true
        default:
            return false
        }
    }

    /// Return: the line, unless there is none — then the field just closes.
    package func submit() {
        let text = field.stringValue
        guard QuickNote.line(text, task: false) != nil else {
            onCancel?()
            return
        }
        onSubmit?(text, target, taskBox.state == .on)
    }
}
