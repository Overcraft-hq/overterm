import AppKit

/// Two keys, one after the other, as keybindings.json writes them:
/// "cmd+j t" — VS Code's chord.
package struct KeySequence: Hashable, Sendable {
    package let first: KeyCombo
    package let second: KeyCombo

    package init(first: KeyCombo, second: KeyCombo) {
        self.first = first
        self.second = second
    }

    /// Exactly two keys with a space between; else nil.
    package init?(_ text: String) {
        let steps = text.split(whereSeparator: \.isWhitespace).map(String.init)
        guard steps.count == 2, let first = KeyCombo(steps[0]), let second = KeyCombo(steps[1]) else { return nil }
        self.init(first: first, second: second)
    }

    package var text: String { first.text + " " + second.text }
    package var display: String { first.display + " " + second.display }

    /// Why it can't be bound whatever else is; nil when it can. The first
    /// key is taken from the terminal, so it is one with ⌘, ⌃ or ⌥ (or an F
    /// key); Esc is how a held one is given up.
    package var refusal: String? {
        let isFunctionKey = first.key.hasPrefix("f") && first.key.count > 1
        if !first.command, !first.control, !first.option, !isFunctionKey { return "its first key needs Command, Control or Option" }
        if second.key == "escape" { return "Esc gives a held key up, so it can't be the second" }
        return nil
    }
}

/// A sequence and what it does.
package struct KeySequenceBinding: Equatable, Sendable, Identifiable {
    package let sequence: KeySequence
    package let command: String

    package init(sequence: KeySequence, command: String) {
        self.sequence = sequence
        self.command = command
    }

    package var id: String { sequence.text }
    package var title: String { KeyCommands.byID[command]?.title ?? command }
}

extension Keybindings {
    /// The two-step keys keybindings.json gives, in its order, each beside
    /// its command's single key: "-command" takes one away again.
    package var allSequences: [KeySequenceBinding] {
        var found: [KeySequenceBinding] = []
        for entry in entries {
            guard let sequence = KeySequence(entry.key) else { continue }
            if entry.command.hasPrefix("-") {
                found.removeAll { $0.sequence == sequence && $0.command == String(entry.command.dropFirst()) }
            } else {
                found.removeAll { $0.sequence == sequence && $0.command == entry.command }
                found.append(KeySequenceBinding(sequence: sequence, command: entry.command))
            }
        }
        return found
    }

    /// Those that act: bindable, their first key nobody's own — a single
    /// key always keeps what it does —, the last word on each.
    package var sequences: [KeySequenceBinding] {
        let all = allSequences
        guard !all.isEmpty else { return [] }
        var acting: [KeySequenceBinding] = []
        for binding in all where refusal(of: binding) == nil {
            acting.removeAll { $0.sequence == binding.sequence }
            acting.append(binding)
        }
        return acting
    }

    /// What of the file's two-step keys doesn't act, and why.
    package var sequenceProblems: [String] {
        let all = allSequences
        return all.enumerated().compactMap { index, binding in
            if let why = refusal(of: binding) { return "“\(binding.sequence.text)” (\(binding.title)) is off: \(why)." }
            if let later = all[(index + 1)...].last(where: { $0.sequence == binding.sequence && refusal(of: $0) == nil }) {
                return "“\(binding.sequence.text)” is given twice: it does \(later.title), not \(binding.title)."
            }
            return nil
        }
    }

    private func refusal(of binding: KeySequenceBinding) -> String? {
        if let refusal = binding.sequence.refusal { return refusal }
        guard let command = KeyCommands.byID[binding.command], command.menu, !command.browser else {
            return "only a menu's command takes two keys"
        }
        let first = binding.sequence.first
        if let holder = KeyCommands.all.first(where: { key(for: $0) == first })?.title ?? fixedMenuKeys[first.menuSignature] {
            return "\(first.display) is \(holder)’s — give that another key, or begin with a free one"
        }
        return nil
    }

    /// A command's key as a row or a tooltip says it: its own, else the two
    /// steps that do it.
    package func display(for command: KeyCommand) -> String? {
        key(for: command)?.display ?? sequences.first { $0.command == command.id }?.sequence.display
    }
}

extension KeyCombo {
    /// The key as a menu item holds it, one way of writing for each.
    package var menuSignature: String {
        let (key, modifiers) = menuKey
        return Self.menuSignature(key: key, modifiers: modifiers)
    }

    package static func menuSignature(key: String, modifiers: NSEvent.ModifierFlags) -> String {
        // An upper-case letter carries its ⇧ in the letter.
        let shifted = modifiers.contains(.shift) || key != key.lowercased()
        let mask = modifiers.intersection([.command, .control, .option]).union(shifted ? .shift : [])
        return "\(mask.rawValue) \(key.lowercased())"
    }
}

/// The first of two keys pressed and the second waited for. Pure but for
/// its clock, which the window runs.
@MainActor
package final class KeySequenceModel: ObservableObject {
    /// The key held and what may follow it.
    package struct Pending: Equatable {
        package let first: KeyCombo
        package let next: [KeySequenceBinding]
    }

    package enum Outcome: Equatable {
        /// Not ours: as if there were no sequences.
        case pass
        /// Taken: the first step, a repeat of it, or a key given up on.
        case taken
        /// Taken, and it is no second step.
        case unknown
        case run(String)
    }

    @Published package private(set) var pending: Pending?
    package var timeout: TimeInterval = 5
    private var timer: Timer?

    package init() {}

    /// A key down. `sequences` is asked only for a key that could begin one.
    package func press(_ key: KeyCombo?, isRepeat: Bool, sequences: () -> [KeySequenceBinding]) -> Outcome {
        if let pending {
            // The first key still down.
            if isRepeat { return .taken }
            cancel()
            guard let key else { return .unknown }
            if key.key == "escape" { return .taken }
            return pending.next.first { $0.sequence.second == key }.map { .run($0.command) } ?? .unknown
        }
        guard !isRepeat, let key else { return .pass }
        let next = sequences().filter { $0.sequence.first == key }
        guard !next.isEmpty else { return .pass }
        pending = Pending(first: key, next: next.sorted { $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending })
        timer = Timer.scheduledTimer(withTimeInterval: timeout, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.cancel() }
        }
        return .taken
    }

    package func cancel() {
        timer?.invalidate()
        timer = nil
        if pending != nil { pending = nil }
    }
}
