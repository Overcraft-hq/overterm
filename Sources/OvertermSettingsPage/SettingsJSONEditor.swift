import AppKit
import SwiftUI

/// What a key or a value typed in the JSON view can be, from the schema
/// (SET-U11): settings.json's keys and each choice's values, a toggle's
/// true and false; keybindings.json's fields and command ids. Pure: the
/// line before the caret in, the word typed and what it may become out.
package enum SettingsJSONCompletion {
    package struct Candidate: Equatable, Sendable {
        package let label: String
        package let detail: String
        /// "key", "val", "cmd".
        package let badge: String
    }

    package struct Answer: Equatable, Sendable {
        /// What of the word is typed already: the completion replaces it.
        package let typed: String
        package let candidates: [Candidate]
    }

    /// A word's characters: a key, a value, a command id.
    private static func isWord(_ character: Character) -> Bool {
        character.isLetter || character.isNumber || "._-+".contains(character)
    }

    @MainActor package static func complete(_ before: String, keybindings: Bool, limit: Int = 200) -> Answer? {
        guard !before.trimmingCharacters(in: .whitespaces).hasPrefix("//"), let place = place(before) else { return nil }
        let all: [Candidate]
        switch place.slot {
        case .key:
            all =
                keybindings
                ? [Candidate(label: "key", detail: "The key, as \"cmd+shift+d\"", badge: "key"), Candidate(label: "command", detail: "A command's id", badge: "key")]
                : SettingsSchema.all.map { Candidate(label: $0.key, detail: $0.title, badge: "key") }
        case .value(let key, let quoted):
            if keybindings {
                guard key == "command", quoted else { return nil }
                all = KeyCommands.all.map { Candidate(label: $0.id, detail: $0.title, badge: "cmd") }
            } else {
                guard let spec = SettingsSchema.all.first(where: { $0.key == key }) else { return nil }
                switch spec.kind {
                case .choice(let options) where quoted: all = options.map { Candidate(label: $0.value, detail: $0.label, badge: "val") }
                case .toggle where !quoted: all = ["true", "false"].map { Candidate(label: $0, detail: spec.title, badge: "val") }
                default: return nil
                }
            }
        }
        let typed = place.typed.lowercased()
        let starting = all.filter { $0.label.lowercased().hasPrefix(typed) }
        let inside = typed.isEmpty ? [] : all.filter { !$0.label.lowercased().hasPrefix(typed) && $0.label.lowercased().contains(typed) }
        let found = Array((starting + inside).prefix(limit))
        // Nothing to offer, or only what is typed already.
        guard !found.isEmpty, !(found.count == 1 && found[0].label == place.typed) else { return nil }
        return Answer(typed: place.typed, candidates: found)
    }

    /// The rest of the word after the caret (`Size` in `"appearance.font|Size"`):
    /// a completion replaces it too, never the closing quote or colon past it.
    package static func rest(_ after: String) -> String {
        String(after.prefix(while: isWord))
    }

    enum Slot: Equatable {
        case key
        /// After `"key":` — in a string (`quoted`) or bare (a toggle's).
        case value(key: String, quoted: Bool)
    }

    /// Where the caret is on its line: inside a key's string, inside or at
    /// a value's. Nil anywhere else (a comment, a number, past a value).
    static func place(_ before: String) -> (slot: Slot, typed: String)? {
        let characters = Array(before)
        // The strings so far: an open one is the word being typed.
        var open: Int?
        var index = 0
        while index < characters.count {
            let character = characters[index]
            if open != nil, character == "\\" {
                index += 2
                continue
            }
            if character == "\"" {
                open = open == nil ? index : nil
            } else if open == nil, character == "/", index + 1 < characters.count, characters[index + 1] == "/" {
                return nil
            }
            index += 1
        }
        if let open {
            let typed = String(characters[(open + 1)...])
            guard typed.allSatisfy(isWord) else { return nil }
            let prefix = String(characters[..<open]).trimmingCharacters(in: .whitespaces)
            if prefix.isEmpty || prefix.hasSuffix("{") || prefix.hasSuffix(",") { return (.key, typed) }
            guard prefix.hasSuffix(":"), let key = lastString(in: String(prefix.dropLast())) else { return nil }
            return (.value(key: key, quoted: true), typed)
        }
        // Bare: a toggle's true or false after its key.
        var typedStart = characters.count
        while typedStart > 0, characters[typedStart - 1].isLetter { typedStart -= 1 }
        let typed = String(characters[typedStart...])
        let prefix = String(characters[..<typedStart]).trimmingCharacters(in: .whitespaces)
        guard prefix.hasSuffix(":"), let key = lastString(in: String(prefix.dropLast())) else { return nil }
        return (.value(key: key, quoted: false), typed)
    }

    /// The string the text ends with (`"general.tips"`), unquoted.
    private static func lastString(in text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard trimmed.hasSuffix("\""), trimmed.count >= 2 else { return nil }
        let body = trimmed.dropLast()
        guard let quote = body.lastIndex(of: "\"") else { return nil }
        let key = String(body[body.index(after: quote)...])
        return key.isEmpty ? nil : key
    }
}

/// The JSON view's editor: the app's embedded one (as Kubernetes' YAML
/// tab's), showing a Settings page's buffer — highlighted as JSON, line
/// numbers in its gutter, completed from the schema, ⌘S its page's Save.
@MainActor
package enum SettingsJSONEditing {
    private final class Held {
        weak var model: SettingsPageModel?
        init(_ model: SettingsPageModel) { self.model = model }
    }

    private static var pages: [Held] = []

    /// A page whose JSON buffer the editor's hooks answer for.
    package static func register(_ model: SettingsPageModel) {
        pages.removeAll { $0.model == nil || $0.model === model }
        pages.append(Held(model))
    }

    package static func page(of buffer: EditorBuffer) -> SettingsPageModel? {
        pages.first { $0.model?.jsonBuffer === buffer }?.model
    }
}

/// The page's part in the editor, set once (`OvertermFeatures`).
package enum SettingsPageFeature {
    package static func install() {
        // ⌘S in the JSON view: the page's Save, never a write of its own.
        EditorViewController.hooksStorage.draft.append { _, buffer, done in
            guard let page = SettingsJSONEditing.page(of: buffer) else { return false }
            let saved = page.saveDraft(settings: .shared, keybindings: .shared)
            if !saved { NSSound.beep() }
            done?(saved)
            return true
        }
        EditorViewController.hooksStorage.typed.append { editor, buffer, _ in
            guard let page = SettingsJSONEditing.page(of: buffer) else { return false }
            if !Settings.shared.editorCompletions || !editor.updateSettingsJSONCompletion(keybindings: page.section == .shortcuts) {
                editor.dismissCompletion()
            }
            return true
        }
        EditorViewController.hooksStorage.trigger.append { editor, buffer, _, _, _ in
            guard let page = SettingsJSONEditing.page(of: buffer) else { return false }
            return editor.updateSettingsJSONCompletion(keybindings: page.section == .shortcuts)
        }
        EditorViewController.hooksStorage.refilter.append { editor, state in
            guard let buffer = state.buffer, let page = SettingsJSONEditing.page(of: buffer) else { return false }
            if !editor.updateSettingsJSONCompletion(keybindings: page.section == .shortcuts) { editor.dismissCompletion() }
            return true
        }
    }
}

extension EditorViewController {
    /// The schema's keys or values for the word at the caret, as a list;
    /// false when there is nothing to offer.
    @discardableResult
    package func updateSettingsJSONCompletion(keybindings: Bool) -> Bool {
        guard let buffer = active, textView.selectedRanges.count == 1, textView.selectedRange().length == 0, let window = view.window else {
            return false
        }
        let text = textView.string as NSString
        let caret = textView.selectedRange().location
        let lineStart = text.lineRange(for: NSRange(location: caret, length: 0)).location
        let before = text.substring(with: NSRange(location: lineStart, length: caret - lineStart))
        guard let answer = SettingsJSONCompletion.complete(before, keybindings: keybindings) else { return false }
        let lineEnd = NSMaxRange(text.lineRange(for: NSRange(location: caret, length: 0)))
        let rest = SettingsJSONCompletion.rest(text.substring(with: NSRange(location: caret, length: lineEnd - caret)))
        let keyColor = theme.style(for: "property")?.color ?? theme.info
        let valueColor = theme.style(for: "string")?.color ?? theme.hint
        let anchor = caret - (answer.typed as NSString).length
        // The whole word, the part after the caret too: accepted with the
        // caret inside a key, its tail isn't left behind it.
        let word = LSP.Range(start: lspPosition(of: anchor), end: lspPosition(of: caret + (rest as NSString).length))
        let candidates = answer.candidates.map { found in
            CompletionState.Candidate(
                label: found.label, filterText: found.label, insertText: found.label, isSnippet: false, badge: found.badge,
                badgeColor: found.badge == "key" ? keyColor : valueColor, detail: found.detail, edit: LSP.TextEdit(range: word, newText: found.label),
                additionalEdits: [], sortText: found.label, fromServer: false)
        }
        completionRequests += 1
        var state = CompletionState(anchor: anchor, requestedAt: caret, buffer: buffer, candidates: candidates, generation: completionRequests)
        state.shown = Array(candidates.indices)
        completion = state
        let items = candidates.map { EditorListItem(title: $0.label, detail: $0.detail, badge: $0.badge, badgeColor: $0.badgeColor, matched: []) }
        completionPopup.show(items, details: candidates.map(\.detail), at: textView.screenRect(forCharacterAt: anchor), in: window)
        return true
    }
}

/// The page's editor in the JSON view: its view moved into this one,
/// showing the page's buffer and only it (Kubernetes' `KubeEmbeddedEditor`'s way).
struct SettingsEmbeddedEditor: NSViewRepresentable {
    let editor: EditorViewController
    let buffer: EditorBuffer

    func makeNSView(context: Context) -> NSView {
        let host = NSView()
        host.clipsToBounds = true
        place(in: host)
        return host
    }

    func updateNSView(_ host: NSView, context: Context) {
        place(in: host)
        editor.showOnly(buffer)
    }

    static func dismantleNSView(_ host: NSView, coordinator: ()) {
        for view in host.subviews { view.removeFromSuperview() }
    }

    private func place(in host: NSView) {
        let view = editor.view
        guard view.superview !== host else { return }
        view.removeFromSuperview()
        view.translatesAutoresizingMaskIntoConstraints = false
        host.addSubview(view)
        NSLayoutConstraint.activate([
            view.topAnchor.constraint(equalTo: host.topAnchor), view.bottomAnchor.constraint(equalTo: host.bottomAnchor),
            view.leadingAnchor.constraint(equalTo: host.leadingAnchor), view.trailingAnchor.constraint(equalTo: host.trailingAnchor),
        ])
    }
}
