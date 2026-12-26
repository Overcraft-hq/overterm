import AppKit
import SwiftUI

/// ⌘K: one search over what you have run, your snippets, your tabs and
/// worktrees, and the app's own actions.
package struct PaletteView: View {
    @ObservedObject package var model: PaletteModel
    @ObservedObject package var theme: ChromeTheme
    /// (item, run) — the window closes the palette and performs it.
    package let onChoose: (PaletteItem, Bool) -> Void
    package let onDismiss: () -> Void

    package init(model: PaletteModel, theme: ChromeTheme, onChoose: @escaping (PaletteItem, Bool) -> Void, onDismiss: @escaping () -> Void) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
        self.onChoose = onChoose
        self.onDismiss = onDismiss
    }

    /// One size, whatever is selected: the card grew to 860 pt for an item
    /// with a detail and shrank to 580 for one without, and stepping
    /// through the list or the tabs made it jump.
    package static let width: CGFloat = 780
    package static let bodyHeight: CGFloat = 380
    package static let detailWidth: CGFloat = 300

    package var body: some View {
        ZStack(alignment: .top) {
            // Click outside to dismiss.
            Color.black.opacity(0.001)
                .onTapGesture(perform: onDismiss)
            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    Image(systemName: "magnifyingglass").font(.system(size: ChromeMetrics.text(15))).foregroundStyle(theme.text3)
                    PaletteField(
                        text: $model.query,
                        onMove: { model.move($0) },
                        onSubmit: { run in model.selected.map { onChoose($0, run) } },
                        onCancel: onDismiss,
                        onTab: { model.cycleScope($0) },
                        placeholder: model.choosing.map { $0.prompt ?? "Search its values…" } ?? "Search tabs, worktrees, snippets, actions…",
                        textColor: NSColor(theme.text)
                    )
                }
                .frame(height: ChromeMetrics.row(50))
                .padding(.horizontal, 16)
                if let choosing = model.choosing { choosingBar(choosing) } else { scopes }
                Divider().opacity(0.4)
                HStack(alignment: .top, spacing: 0) {
                    results.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                    Divider().opacity(0.4)
                    Group {
                        if let selected = model.selected {
                            PaletteDetail(item: selected, model: model, theme: theme)
                        } else {
                            Color.clear
                        }
                    }
                    .frame(width: Self.detailWidth)
                }
                .frame(height: Self.bodyHeight)
                Divider().opacity(0.4)
                footer
            }
            .frame(width: Self.width)
            .background(RoundedRectangle(cornerRadius: 14).fill(theme.strip))
            .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(theme.dimText.opacity(0.22)))
            .clipShape(RoundedRectangle(cornerRadius: 14))
            .shadow(color: .black.opacity(0.38), radius: 30, y: 12)
            .padding(.top, 70)
        }
    }

    /// All and the groups, each with what the query finds — under the field
    /// as ⌘F's are; ⇥ steps through.
    private var scopes: some View {
        HStack(spacing: 4) {
            ForEach(Array(model.tabs.enumerated()), id: \.offset) { _, group in
                tab(group)
            }
            Spacer()
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
    }

    /// In the scopes' place while a setting's values are listed: which
    /// setting, and the way back.
    private func choosingBar(_ item: PaletteItem) -> some View {
        HStack(spacing: 6) {
            Button {
                model.stopChoosing()
            } label: {
                Image(systemName: "chevron.left").font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                    .frame(width: 24, height: ChromeMetrics.row(24))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.text2)
            .help("Back (esc)")
            .accessibilityLabel("Back")
            Text(verbatim: item.title).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text).lineLimit(1)
            Spacer()
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("palette.choosing")
    }

    private func title(of group: PaletteItem.Group?) -> String {
        switch group {
        case nil: "All"
        case .snippet: "Snippets"
        case .action: "Actions"
        case .tab: "Tabs"
        case .worktree: "Worktrees"
        case .history: "History"
        case .container: "Docker"
        case .kubernetes: "Kubernetes"
        case .terraform: "Terraform"
        case .activity: "Activity"
        case .api: "API"
        case .note: "Notes"
        case .setting: "Settings"
        case .theme: "Themes"
        case .selection: "Selected"
        case .webHistory: "Web History"
        }
    }

    private func tab(_ group: PaletteItem.Group?) -> some View {
        let on = model.scope == group
        return Button {
            model.scope = group
        } label: {
            HStack(spacing: 4) {
                Text(title(of: group)).font(.system(size: ChromeMetrics.text(12), weight: on ? .semibold : .regular))
                Text(verbatim: "\(model.count(of: group))").font(.system(size: ChromeMetrics.text(11))).monospacedDigit()
                    .foregroundStyle(on ? theme.text : theme.text3)
            }
            .foregroundStyle(on ? theme.text : theme.text2)
            .padding(.horizontal, 10)
            .frame(height: ChromeMetrics.row(24))
            .background(Capsule().fill(on ? theme.selected : .clear))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("palette.scope.\(group?.rawValue ?? "all")")
    }

    private var footer: some View {
        VStack(spacing: 0) {
            if let tip = model.tip {
                // Onboarding T3: where ⌘K's old meaning went. No button; it
                // goes after the third showing.
                HStack(spacing: 6) {
                    Image(systemName: "lightbulb").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                    Text(verbatim: tip).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(2)
                    Spacer()
                }
                .padding(.horizontal, 16)
                .padding(.top, 8)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("palette.tip")
            }
            hints
        }
    }

    private var hints: some View {
        HStack(spacing: 16) {
            hint("↩", model.selected.map(Self.verb) ?? "open")
            if let group = model.selected?.group, group == .history || group == .snippet { hint("⌥↩", "type without running") }
            if model.selected?.group == .terraform { hint("⌥↩", "terminal in this root") }
            if model.selected?.group == .activity { hint("⌥↩", "open the port, or go to the tab") }
            if let alternate = model.selected?.alternate { hint("⌥↩", alternate) }
            if model.choosing == nil { hint("⇥", "next tab") }
            Spacer()
            hint("esc", model.choosing == nil ? "close" : "back")
        }
        .padding(.horizontal, 16)
        .frame(height: ChromeMetrics.row(32))
    }

    /// What Return does with it, in a word or three.
    package static func verb(_ item: PaletteItem) -> String {
        if let verb = item.verb { return verb }
        return switch item.group {
        case .history, .snippet: "run in the terminal"
        case .action: "do it"
        case .tab: "go to the tab"
        case .worktree: "open the worktree"
        case .container: "show it on the Docker page"
        case .kubernetes: "show it on the Kubernetes page"
        case .terraform: "show it in the Terraform panel"
        case .activity: "show it on the Activity page"
        case .api: "open the request"
        case .note: item.id == "note.create" ? "make the note" : "open the note"
        case .setting: "open it in Settings"
        case .theme: "use the theme"
        case .selection: item.unavailable == nil ? "do it to the selected row" : "nothing: it can't be done now"
        case .webHistory: "open the page"
        }
    }

    private func hint(_ key: String, _ what: String) -> some View {
        HStack(spacing: 5) {
            Text(verbatim: key)
                .font(.system(size: ChromeMetrics.text(11), weight: .medium))
                .foregroundStyle(theme.text2)
                .padding(.horizontal, 5)
                .frame(height: ChromeMetrics.row(18))
                .background(RoundedRectangle(cornerRadius: 4).fill(theme.iconBg))
            Text(what).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
        }
    }

    private var results: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(model.results.enumerated()), id: \.element.id) { index, item in
                        // With nothing typed the list is in its groups: say which.
                        if model.query.isEmpty, model.scope == nil, index == 0 || model.results[index - 1].group != item.group {
                            Text(title(of: item.group).uppercased())
                                .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                                .foregroundStyle(theme.text3)
                                .padding(.horizontal, 12)
                                .padding(.top, index == 0 ? 4 : 12)
                                .padding(.bottom, 4)
                        }
                        row(item, selected: index == model.selectedIndex)
                            .id(item.id)
                            .onTapGesture { onChoose(item, true) }
                    }
                    if model.results.isEmpty {
                        VStack(spacing: 6) {
                            Image(systemName: "magnifyingglass").font(.system(size: ChromeMetrics.text(20))).foregroundStyle(theme.text3)
                            Text(verbatim: model.query.isEmpty ? "Nothing here" : "Nothing matches “\(model.query)”")
                                .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.top, 60)
                    }
                }
                .padding(6)
            }
            .onChange(of: model.selectedIndex) { _, index in
                if model.results.indices.contains(index) { proxy.scrollTo(model.results[index].id) }
            }
        }
    }

    private func row(_ item: PaletteItem, selected: Bool) -> some View {
        HStack(spacing: 10) {
            Group {
                // History shows how it went last time instead of a clock.
                if let failed = item.failed {
                    Image(systemName: failed ? "xmark.circle.fill" : "checkmark.circle.fill")
                        .foregroundStyle(failed ? TabStatusStyle.failed : TabStatusStyle.done)
                } else {
                    Image(systemName: item.symbol).foregroundStyle(selected ? theme.text : theme.text2)
                }
            }
            .font(.system(size: ChromeMetrics.text(12)))
            .frame(width: 26, height: 26)
            .background(RoundedRectangle(cornerRadius: 6).fill(theme.iconBg))
            VStack(alignment: .leading, spacing: 1) {
                Text(item.title)
                    .font(.system(size: ChromeMetrics.text(13), weight: selected ? .medium : .regular, design: item.group == .history ? .monospaced : .default))
                    .foregroundStyle(theme.text)
                    .lineLimit(1)
                    .truncationMode(.middle)
                if let subtitle = item.subtitle {
                    Text(subtitle)
                        .font(.system(size: ChromeMetrics.text(11), design: item.group == .snippet ? .monospaced : .default))
                        .foregroundStyle(theme.dimText)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            }
            Spacer(minLength: 6)
            // In a search the groups are mixed: say which each one is.
            if !model.query.isEmpty || model.scope != nil {
                Text(title(of: item.group)).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            }
        }
        // Greyed as its menu item is, the reason in its subtitle.
        .opacity(item.unavailable == nil ? 1 : 0.5)
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(item.subtitle == nil ? 36 : 44))
        .background(RoundedRectangle(cornerRadius: 8).fill(selected ? theme.selected : .clear))
        .overlay(alignment: .leading) {
            if selected { Capsule().fill(theme.accent).frame(width: 3, height: 18).offset(x: -1) }
        }
        .contentShape(Rectangle())
    }
}

/// The search field. AppKit, because arrow keys, Return vs ⌥Return and
/// Escape need the field editor's commands (written when Overterm still
/// ran on macOS 13, before SwiftUI's onKeyPress).
/// Shared by the palette and the ⌘F overlay.
package struct PaletteField: NSViewRepresentable {
    @Binding package var text: String
    package let onMove: (Int) -> Void
    package let onSubmit: (_ run: Bool) -> Void
    package let onCancel: () -> Void
    /// ⇥ (1) and ⇧⇥ (-1), where a list has tabs to step through — or
    /// completes (the Kubernetes `:` bar); nil, ⇥ moves the keyboard on.
    package var onTab: ((Int) -> Void)? = nil
    /// Whether ⇧⇥ goes to `onTab` too (-1). A field whose ⇥ only completes
    /// (the `:` bar) leaves ⇧⇥ to move the keyboard back, as usual.
    package var backtabSteps = true
    package var placeholder = "Search tabs, worktrees, snippets, actions…"
    /// The chrome is dark whatever the system appearance; the field's default
    /// label colour would follow the system and go dark-on-dark.
    package var textColor: NSColor = .white
    /// Takes the keyboard once it is in a window (a picker over a page);
    /// the palette's is given it by the window.
    package var focusesOnAppear = false
    package var fontSize: CGFloat = 16
    /// ⌘↩, where the list takes it (⌘F's Open in App, EDIT-G12): a key
    /// equivalent, so the field takes it before the menus; nil, it goes on.
    package var onCommandSubmit: (() -> Void)? = nil
    /// ⇧⌘↩ (⌘F's Open Results in a Tab, EDIT-N8), taken as ⌘↩ is.
    package var onShiftCommandSubmit: (() -> Void)? = nil

    package init(
        text: Binding<String>, onMove: @escaping (Int) -> Void, onSubmit: @escaping (_ run: Bool) -> Void, onCancel: @escaping () -> Void, onTab: ((Int) -> Void)? = nil, backtabSteps: Bool = true,
        placeholder: String = "Search tabs, worktrees, snippets, actions…", textColor: NSColor = .white, focusesOnAppear: Bool = false, fontSize: CGFloat = 16,
        onCommandSubmit: (() -> Void)? = nil, onShiftCommandSubmit: (() -> Void)? = nil
    ) {
        self._text = text
        self.onMove = onMove
        self.onSubmit = onSubmit
        self.onCancel = onCancel
        self.onTab = onTab
        self.backtabSteps = backtabSteps
        self.placeholder = placeholder
        self.textColor = textColor
        self.focusesOnAppear = focusesOnAppear
        self.fontSize = fontSize
        self.onCommandSubmit = onCommandSubmit
        self.onShiftCommandSubmit = onShiftCommandSubmit
    }

    package func makeNSView(context: Context) -> NSTextField {
        let field = PaletteTextField()
        field.onCommandSubmit = onCommandSubmit
        field.onShiftCommandSubmit = onShiftCommandSubmit
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = .systemFont(ofSize: ChromeMetrics.text(fontSize))
        field.textColor = textColor
        field.placeholderAttributedString = placeholderText
        field.delegate = context.coordinator
        if focusesOnAppear { Self.focus(field) }
        return field
    }

    /// The keyboard to the field once it is in a window — SwiftUI puts it
    /// there after making it; tried again shortly.
    package static func focus(_ field: NSTextField, attempts: Int = 10) {
        DispatchQueue.main.asyncAfter(deadline: .now() + (attempts == 10 ? 0 : 0.05)) { [weak field] in
            guard let field else { return }
            if let window = field.window {
                window.makeFirstResponder(field)
            } else if attempts > 0 {
                focus(field, attempts: attempts - 1)
            }
        }
    }

    private var placeholderText: NSAttributedString {
        NSAttributedString(
            string: placeholder,
            attributes: [.foregroundColor: textColor.withAlphaComponent(0.4), .font: NSFont.systemFont(ofSize: ChromeMetrics.text(fontSize))])
    }

    package func updateNSView(_ field: NSTextField, context: Context) {
        if field.stringValue != text { field.stringValue = text }
        if field.placeholderAttributedString?.string != placeholder { field.placeholderAttributedString = placeholderText }
        (field as? PaletteTextField)?.onCommandSubmit = onCommandSubmit
        (field as? PaletteTextField)?.onShiftCommandSubmit = onShiftCommandSubmit
        context.coordinator.parent = self
    }

    package func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    /// What ⇥ or ⇧⇥ gives `onTab`: 1, -1, or nil to let the key move the
    /// keyboard as usual.
    package static func tabStep(_ selector: Selector, backtabSteps: Bool) -> Int? {
        switch selector {
        case #selector(NSResponder.insertTab(_:)): 1
        case #selector(NSResponder.insertBacktab(_:)): backtabSteps ? -1 : nil
        default: nil
        }
    }

    package final class Coordinator: NSObject, NSTextFieldDelegate {
        package var parent: PaletteField

        package init(parent: PaletteField) { self.parent = parent }

        package func controlTextDidChange(_ notification: Notification) {
            guard let field = notification.object as? NSTextField else { return }
            parent.text = field.stringValue
        }

        package func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            switch selector {
            case #selector(NSResponder.moveUp(_:)):
                parent.onMove(-1)
            case #selector(NSResponder.moveDown(_:)):
                parent.onMove(1)
            case #selector(NSResponder.insertNewline(_:)):
                parent.onSubmit(!(NSApp.currentEvent?.modifierFlags.contains(.option) ?? false))
            case #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:)):
                // ⌥Return
                parent.onSubmit(false)
            case #selector(NSResponder.cancelOperation(_:)):
                parent.onCancel()
            case #selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertBacktab(_:)):
                guard let onTab = parent.onTab,
                    let step = PaletteField.tabStep(selector, backtabSteps: parent.backtabSteps)
                else { return false }
                onTab(step)
            default:
                return false
            }
            return true
        }
    }
}

/// The palette's field, taking ⌘↩ while it has the keyboard: ⌘↩ is a
/// key equivalent, offered to the views before the menus (the editor's
/// Insert Line Below is bound to it), and never reaches the field editor's
/// `doCommandBy` otherwise.
package final class PaletteTextField: NSTextField {
    package var onCommandSubmit: (() -> Void)?
    package var onShiftCommandSubmit: (() -> Void)?

    /// ⇧⌘↩ (Return or Enter), with ⇧⌘ and nothing else held. Pure.
    package nonisolated static func isShiftCommandReturn(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) -> Bool {
        (keyCode == 36 || keyCode == 76) && modifiers.intersection([.command, .control, .option, .shift]) == [.command, .shift]
    }

    /// ⌘↩ alone (Return or Enter), with ⌘ and nothing else held. Pure.
    package nonisolated static func isCommandReturn(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) -> Bool {
        (keyCode == 36 || keyCode == 76) && modifiers.intersection([.command, .control, .option, .shift]) == .command
    }

    package override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if let onShiftCommandSubmit, event.type == .keyDown, let editor = currentEditor(), window?.firstResponder === editor,
            Self.isShiftCommandReturn(keyCode: event.keyCode, modifiers: event.modifierFlags)
        {
            onShiftCommandSubmit()
            return true
        }
        if let onCommandSubmit, event.type == .keyDown, let editor = currentEditor(), window?.firstResponder === editor,
            Self.isCommandReturn(keyCode: event.keyCode, modifiers: event.modifierFlags)
        {
            onCommandSubmit()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}

/// What the selected thing is, beside the list: a snippet's fields to fill
/// in, and when a command last ran and how it went.
private struct PaletteDetail: View {
    let item: PaletteItem
    @ObservedObject var model: PaletteModel
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Image(systemName: item.symbol)
                    .font(.system(size: ChromeMetrics.text(16)))
                    .foregroundStyle(theme.text2)
                    .frame(width: 36, height: 36)
                    .background(RoundedRectangle(cornerRadius: 8).fill(theme.iconBg))
                Text(item.group.rawValue.uppercased())
                    .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                    .foregroundStyle(theme.text3)
            }
            Text(item.title)
                .font(.system(size: ChromeMetrics.text(14), weight: .semibold, design: item.group == .history ? .monospaced : .default))
                .foregroundStyle(theme.text)
                .lineLimit(3)
            if let subtitle = item.subtitle, item.group != .snippet {
                Text(subtitle)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(theme.text2)
                    .lineLimit(4)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let subtitle = item.subtitle, item.group == .snippet {
                Text(subtitle)
                    .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                    .foregroundStyle(theme.text)
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(theme.term))
            }
            ForEach(item.placeholders, id: \.self) { name in
                VStack(alignment: .leading, spacing: 4) {
                    Text(name).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                    TextField(
                        name, text: Binding(get: { model.values[name] ?? "" }, set: { model.values[name] = $0 })
                    )
                    .textFieldStyle(.plain)
                    .font(.system(size: ChromeMetrics.text(13), design: .monospaced))
                    .padding(.horizontal, 8)
                    .frame(height: ChromeMetrics.row(28))
                    .background(RoundedRectangle(cornerRadius: 6).fill(theme.term))
                }
            }
            Spacer(minLength: 0)
            if let detail = item.detail {
                Text(detail).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            }
            if let forget = item.forget {
                Button("Forget") { forget() }
                    .buttonStyle(.link)
                    .font(.system(size: ChromeMetrics.text(11)))
                    .help("Out of Overterm's command history — the shell's own is left alone")
                    .accessibilityIdentifier("palette.forget")
            }
            Text(verbatim: "↩ \(PaletteView.verb(item))")
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.text3)
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
