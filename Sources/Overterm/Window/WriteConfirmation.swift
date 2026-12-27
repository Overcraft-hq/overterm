import AppKit

/// The one confirmation every write is asked with (Kubernetes' rule 3,
/// first DockerMCP's `allow`): a sheet on the window, its title, the
/// context and namespace it changes — in production's red on production —
/// what it does with every character visible, where asked a field for the
/// object's name, then the button and Cancel. Nothing is sent until the
/// button; what was typed goes back for the caller to check.
@MainActor
package struct WriteConfirmation {
    /// How a production scope begins, wherever one is asked.
    package nonisolated static let productionMark = "PRODUCTION · "

    package var title: String
    /// The context and namespace (or another scope) the write changes;
    /// nil when there is none to say.
    package var scope: String?
    package var production = false
    package var detail: String
    package var button: String
    package var cancel = "Cancel"
    /// The name to type, shown as the field's placeholder; nil, no field.
    package var typedName: String?
    /// An image, in a field of its own above the name's: prefilled, and
    /// what it says when the button is pressed goes back with the name.
    package var image: String? = nil
    /// The critical style: production, or a name asked.
    package var critical = false
    /// Who asks, when an agent's MCP call does (`MCPAsker`): the tab and
    /// the agent, "asked through MCP". `ask(on:)` fills it in for a call.
    package var asker: String? = nil
    /// It deletes, or changes what can't be had back (D-1): Return is
    /// Cancel's, the button marked destructive with no key — it takes a
    /// click. With a name to type, Return does it once the name matches.
    package var destroys = false
    /// More ways to allow, each a button between the first and Cancel —
    /// an agent tool's Allow for This Session and Always Allow
    /// (`AgentToolGate`). The one pressed is what goes back, as typed;
    /// the first button gives "" as ever. Not with `destroys`.
    package var choices: [String] = []
    /// Return is Cancel's though it destroys nothing: a sheet an agent
    /// brings up over a terminal the person is typing in. Its button has no
    /// key and takes no click for `settles`, and Return answers nothing
    /// till then, so neither a Return nor a click already on its way
    /// answers it. Not with `choices`.
    package var returnCancels = false
    package nonisolated static let settles: TimeInterval = 0.5
    /// The agent's own words, under a line that says they are its — apart
    /// from `detail`, which is Overterm's.
    package var words: String? = nil

    package init(
        title: String, scope: String? = nil, production: Bool = false, detail: String, button: String, cancel: String = "Cancel", typedName: String? = nil, image: String? = nil,
        critical: Bool = false, asker: String? = nil, destroys: Bool = false
    ) {
        self.destroys = destroys
        self.title = title
        self.scope = scope
        self.production = production
        self.detail = detail
        self.button = button
        self.cancel = cancel
        self.typedName = typedName
        self.image = image
        self.critical = critical
        self.asker = asker
    }

    /// Production's colour, as the Kubernetes page draws it.
    package static let productionRed = ProductionColor.colorNS
    /// The asker's line's identifier, for the scenario.
    package static let askerLabel = "write.asker"
    /// The typed-name field's identifier, for the scenario.
    package static let typedNameField = "write.typedName"
    /// The image field's identifier, for the scenario.
    package static let imageField = "write.image"
    /// A detail longer than this goes in a scroll view, all of it.
    package static let shortDetail = 600
    /// …and `words` of more lines than this, however short.
    package static let shortLines = 12
    package static let wordsField = "write.words"

    /// A detail whose first line is a production scope ("PRODUCTION ·
    /// fake-prod · namespace shop"): that line as the scope, drawn red.
    package static func splittingProduction(title: String, detail: String, button: String) -> WriteConfirmation {
        let lines = detail.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
        guard let first = lines.first, first.hasPrefix(WriteConfirmation.productionMark) else {
            return WriteConfirmation(title: title, detail: detail, button: button)
        }
        return WriteConfirmation(
            title: title, scope: first, production: true, detail: lines.count > 1 ? lines[1] : "", button: button, critical: true)
    }

    /// The alert, and its typed-name field when one is asked.
    package func alert() -> (NSAlert, NSTextField?) {
        let (alert, field, _) = alertWithImage()
        return (alert, field)
    }

    /// The alert, its typed-name field and its image field, each when asked.
    package func alertWithImage() -> (NSAlert, NSTextField?, NSTextField?) {
        let alert = NSAlert()
        alert.messageText = title
        alert.alertStyle = critical || production ? .critical : .warning
        alert.addButton(withTitle: button)
        for choice in choices { alert.addButton(withTitle: choice) }
        let cancelButton = alert.addButton(withTitle: cancel)
        // AppKit gives Escape only to a button titled Cancel: Deny takes it too.
        if !choices.isEmpty { cancelButton.keyEquivalent = "\u{1b}" }
        let width: CGFloat = 320
        var views: [NSView] = []
        if let asker {
            let label = NSTextField(wrappingLabelWithString: asker)
            label.font = .systemFont(ofSize: 11.5, weight: .medium)
            label.textColor = .secondaryLabelColor
            label.setAccessibilityIdentifier(Self.askerLabel)
            views.append(label)
        }
        if let scope {
            let label = NSTextField(wrappingLabelWithString: scope)
            label.font = .systemFont(ofSize: 12, weight: .semibold)
            label.textColor = production ? Self.productionRed : .secondaryLabelColor
            label.setAccessibilityIdentifier("write.scope")
            views.append(label)
        }
        // All of it, never cut: the first 2,000 characters were shown and
        // all of it ran — `ls` and two thousand spaces hid what came after.
        if detail.count > Self.shortDetail {
            alert.informativeText = "\(detail.count) characters — all of it below."
            views.append(Self.scrolling(detail))
        } else if scope != nil || asker != nil || words != nil, !detail.isEmpty {
            // Under the scope, so the context is read first.
            let label = NSTextField(wrappingLabelWithString: detail)
            label.font = .systemFont(ofSize: 11.5)
            views.append(label)
        } else {
            alert.informativeText = detail
        }
        if let words {
            let long = words.count > Self.shortDetail || words.split(separator: "\n", omittingEmptySubsequences: false).count > Self.shortLines
            let note = NSTextField(wrappingLabelWithString: AgentQuestion.wordsNote + (long ? " (\(words.count) characters)" : ""))
            note.font = .systemFont(ofSize: 11.5, weight: .medium)
            note.textColor = .secondaryLabelColor
            views.append(note)
            if long {
                views.append(Self.scrolling(words))
            } else {
                let label = NSTextField(wrappingLabelWithString: words)
                label.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
                label.setAccessibilityIdentifier(Self.wordsField)
                views.append(label)
            }
        }
        var imageField: NSTextField?
        if let image {
            let label = NSTextField(labelWithString: "Image")
            label.font = .systemFont(ofSize: 11, weight: .medium)
            label.textColor = .secondaryLabelColor
            views.append(label)
            let typed = NSTextField(frame: NSRect(x: 0, y: 0, width: width, height: 24))
            typed.stringValue = image
            typed.font = .monospacedSystemFont(ofSize: 11.5, weight: .regular)
            typed.identifier = NSUserInterfaceItemIdentifier(Self.imageField)
            typed.setAccessibilityIdentifier(Self.imageField)
            views.append(typed)
            imageField = typed
        }
        var field: NSTextField?
        if let typedName {
            let typed = NSTextField(frame: NSRect(x: 0, y: 0, width: width, height: 24))
            typed.placeholderString = typedName
            typed.identifier = NSUserInterfaceItemIdentifier(Self.typedNameField)
            typed.setAccessibilityIdentifier(Self.typedNameField)
            views.append(typed)
            field = typed
        }
        if !views.isEmpty {
            let stack = NSStackView(views: views)
            stack.orientation = .vertical
            stack.alignment = .leading
            stack.spacing = 8
            let stackWidth = max(width, views.map { $0 is NSScrollView ? $0.frame.width : 0 }.max() ?? 0)
            for view in views {
                if let label = view as? NSTextField, label !== field, label !== imageField { label.preferredMaxLayoutWidth = stackWidth }
                view.translatesAutoresizingMaskIntoConstraints = false
                view.widthAnchor.constraint(equalToConstant: view is NSScrollView ? view.frame.width : stackWidth).isActive = true
                if view is NSScrollView { view.heightAnchor.constraint(equalToConstant: view.frame.height).isActive = true }
            }
            stack.frame = NSRect(origin: .zero, size: NSSize(width: stackWidth, height: stack.fittingSize.height))
            alert.accessoryView = stack
            if let first = field ?? imageField { alert.window.initialFirstResponder = first }
        }
        if destroys || returnCancels, choices.isEmpty {
            DestructiveKeys.install(on: alert, field: field, name: typedName, destroys: destroys, settles: returnCancels ? Self.settles : 0)
        }
        return (alert, field, imageField)
    }

    /// A text too long for a label, all of it, to read and not to edit.
    private static func scrolling(_ string: String) -> NSScrollView {
        let scroll = NSTextView.scrollableTextView()
        scroll.frame = NSRect(x: 0, y: 0, width: 460, height: 220)
        if let text = scroll.documentView as? NSTextView {
            text.string = string
            text.isEditable = false
            text.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
        }
        return scroll
    }

    /// Asked on `window` as a sheet: `then` gets what was typed ("" when no
    /// name was asked) once the button is pressed; Cancel calls nothing.
    package func present(on window: NSWindow, then: @escaping (String) -> Void) {
        presentAnswer(on: window) { then($0.typed) }
    }

    /// The same, with the image field's text too (nil when it had none).
    package func presentAnswer(on window: NSWindow, then: @escaping (KubeWriteAnswer) -> Void) {
        let (alert, field, imageField) = alertWithImage()
        alert.beginSheetModal(for: window) { response in
            guard response == .alertFirstButtonReturn else { return }
            MainActor.assumeIsolated { then(KubeWriteAnswer(typed: field?.stringValue ?? "", image: imageField?.stringValue)) }
        }
    }

    /// Asked on `window` (else on its own): what was typed, nil when cancelled.
    /// An agent's MCP call's confirmation says so, naming its tab and agent.
    package func ask(on window: NSWindow?) async -> String? {
        var asked = self
        if asked.asker == nil { asked.asker = await MCPAsker.current() }
        let (alert, field) = asked.alert()
        guard let window else { return alert.runModal() == .alertFirstButtonReturn ? field?.stringValue ?? "" : nil }
        let response = await withCheckedContinuation { continuation in
            alert.beginSheetModal(for: window) { continuation.resume(returning: $0) }
        }
        return response == .alertFirstButtonReturn ? field?.stringValue ?? "" : nil
    }
}

/// The keys of a destructive sheet (D-1, CON-U2): Return is Cancel's and
/// the action has none, so a Return meant for the terminal, or pressed out
/// of habit after Delete, deletes nothing. AppKit gives Escape to the
/// button titled Cancel and loses it when that button takes Return, so a
/// zero-size button in the accessory keeps Escape on Cancel. A name to
/// type arms Return once it matches (trimmed, as the callers check it).
/// Set by hand, never left to AppKit: whether it gives Return to a button
/// marked destructive is not something to rely on. The action's button
/// stays greyed until the name matches.
@MainActor
package final class DestructiveKeys: NSObject, NSTextFieldDelegate {
    private weak var action: NSButton?
    private weak var cancel: NSButton?
    private let name: String?
    /// The button takes no click yet (`WriteConfirmation.settles`).
    private var settling = false
    private static var key = 0

    private init(action: NSButton, cancel: NSButton, name: String?) {
        self.action = action
        self.cancel = cancel
        self.name = name
    }

    /// The first button the action, the second Cancel — `alertWithImage`'s
    /// order, which every caller's `alertFirstButtonReturn` reads.
    /// `destroys: false`: the same keys for a sheet that only mustn't be
    /// answered by a Return meant for the terminal. `settles`: the button
    /// takes no click for that long.
    package static func install(on alert: NSAlert, field: NSTextField?, name: String?, destroys: Bool = true, settles: TimeInterval = 0) {
        guard alert.buttons.count >= 2 else { return }
        let keys = DestructiveKeys(action: alert.buttons[0], cancel: alert.buttons[1], name: name)
        alert.buttons[0].hasDestructiveAction = destroys
        let escape = NSButton(title: "", target: alert.buttons[1], action: #selector(NSButton.performClick(_:)))
        escape.keyEquivalent = "\u{1b}"
        escape.isBordered = false
        escape.frame = .zero
        escape.setAccessibilityElement(false)
        escape.refusesFirstResponder = true
        let holder = alert.accessoryView ?? NSView(frame: .zero)
        holder.addSubview(escape)
        alert.accessoryView = holder
        if let field, name != nil { field.delegate = keys }
        keys.settling = settles > 0
        keys.update(field?.stringValue ?? "")
        if settles > 0 {
            Task { @MainActor [weak keys, weak field] in
                try? await Task.sleep(for: .seconds(settles))
                keys?.settling = false
                keys?.update(field?.stringValue ?? "")
            }
        }
        objc_setAssociatedObject(alert, &key, keys, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }

    /// Whether `typed` arms Return: only a name asked and matched. Pure.
    package nonisolated static func arms(_ typed: String, name: String?) -> Bool {
        guard let name else { return false }
        return typed.trimmingCharacters(in: .whitespacesAndNewlines) == name
    }

    /// Whether the action's button can be pressed: always without a name
    /// to type; with one, only once it matches — a press before then did
    /// nothing anyway, so the button no longer pretends it would. Pure.
    package nonisolated static func enables(_ typed: String, name: String?) -> Bool {
        name == nil || arms(typed, name: name)
    }

    private func update(_ typed: String) {
        let armed = Self.arms(typed, name: name)
        action?.keyEquivalent = armed ? "\r" : ""
        action?.isEnabled = !settling && Self.enables(typed, name: name)
        // Set once the sheet is up: AppKit takes it off as the sheet comes
        // down, and a Return already typed then answers nothing, not even No.
        cancel?.keyEquivalent = settling ? "" : armed ? "\u{1b}" : "\r"
    }

    package func controlTextDidChange(_ notification: Notification) {
        update((notification.object as? NSTextField)?.stringValue ?? "")
    }
}

/// What a write's confirmation answered, once its button was pressed: the
/// name typed ("" when none was asked), and the image field's text where
/// it had one. A string literal is a typed name alone.
package struct KubeWriteAnswer: Equatable, Sendable, ExpressibleByStringLiteral {
    package var typed: String
    package var image: String?

    package init(typed: String, image: String? = nil) {
        self.typed = typed
        self.image = image
    }

    package init(stringLiteral value: String) { self.init(typed: value) }
}
