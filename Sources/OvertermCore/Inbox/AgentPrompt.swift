import Foundation

/// A question an agent is holding the terminal open for, read off the
/// screen.
///
/// Claude Code, Codex and Gemini CLI ask the same shape of question — a
/// sentence, then numbered choices, one of them marked (`❯`, Codex's `›`,
/// Gemini's `●`, inside its round box: `│ ● 1. Allow once │`) — and take
/// a digit's key, or Return for the marked one (`press(for:)`). Never a
/// digit typed as text: `insertText` is a paste, which Codex's list drops,
/// and a Return after it then took the marked "Yes" for a No.
/// opencode's dialog has no numbers and pi asks nothing:
/// no buttons for them (`AgentScreenCheck` still sees opencode's).
/// The inbox needs that shape so it can offer the real choices rather than
/// guessing: it only ever sends a number it actually read, so a prompt it
/// cannot parse gets no buttons instead of the wrong one.
package struct AgentPrompt: Equatable {
    package struct Choice: Equatable {
        /// What to type: "1", "2", …
        package let key: String
        package let label: String
        /// The one the agent has highlighted, which Return would take.
        package let isDefault: Bool
        /// The key alone is known to answer (Gemini CLI), the marked choice
        /// too: no Return, now or later, which would go to its prompt.
        package var confirmsOnKey = false

        package init(key: String, label: String, isDefault: Bool, confirmsOnKey: Bool = false) {
            self.key = key
            self.label = label
            self.isDefault = isDefault
            self.confirmsOnKey = confirmsOnKey
        }

        /// It refuses: its first word is "no" — not its first two letters,
        /// which "Notify me later" has too.
        package var refuses: Bool { label.prefix(while: \.isLetter).lowercased() == "no" }
    }

    /// "Do you want to make this edit?"
    package let question: String
    package let choices: [Choice]
    /// The few lines above the question — the diff, or the command.
    package let preview: [String]

    /// The choice Return takes: the marked one, else the first.
    package var `default`: Choice? { choices.first(where: \.isDefault) ?? choices.first }

    /// The one that means no. Both agents put it last, and both word it
    /// with "no" — matching the word rather than the position, because
    /// "don't ask again" is also not a yes.
    package var deny: Choice? { choices.last(where: \.refuses) }

    /// "…and don't ask again": worth its own button, and never one we
    /// press by guessing at a position. A no isn't one, whatever it says
    /// after it ("No, and don't ask again").
    package var always: Choice? {
        choices.first {
            guard !$0.refuses else { return false }
            let label = $0.label.lowercased()
            return label.contains("don't ask again") || label.contains("dont ask again") || label.contains("for all future sessions")
        }
    }

    /// An approval being asked: a question, one choice marked, and one
    /// that says no — what the screen check (`AgentScreenCheck`) takes for
    /// an agent waiting, and an answer's numbered list never is.
    package var isApproval: Bool {
        question.hasSuffix("?") && choices.contains(where: \.isDefault) && deny != nil
    }

    /// A question being asked, choices to pick from: it ends in "?" and
    /// the agent has one of them marked, as only its own list does. An
    /// answer that ends in a numbered list marks none.
    package var isQuestion: Bool {
        question.hasSuffix("?") && choices.contains(where: \.isDefault)
    }

    /// The question on a pane's screen the Inbox offers answers for: in its
    /// last `window` lines, as the screen check reads them, and a question
    /// with a choice marked (`isQuestion`). An answer that ends in a
    /// numbered list is no question: a button there typed "1" into the
    /// agent's prompt (AGT-G1).
    package static func question(in text: String, window: Int = AgentScreenCheck.window) -> AgentPrompt? {
        guard let prompt = parse(text.components(separatedBy: "\n").suffix(window).joined(separator: "\n")), prompt.isQuestion else { return nil }
        return prompt
    }

    /// An approval on a pane's screen — the screen check's: a question,
    /// a choice marked, one that says no (`isApproval`).
    package static func approval(in text: String, window: Int = AgentScreenCheck.window) -> AgentPrompt? {
        guard let prompt = question(in: text, window: window), prompt.isApproval else { return nil }
        return prompt
    }

    /// What answering with a choice presses first.
    package enum Press: Equatable {
        /// It is the marked one: Return alone takes it.
        case confirm
        /// Its digit, as a key.
        case digit(Int)
    }

    /// What answers this question with `choice`, one key: Return for the
    /// marked choice, else its digit. Nil for a number of two digits that
    /// isn't marked: its first digit alone would take another choice.
    package func press(for choice: Choice) -> Press? {
        if choice.isDefault, !choice.confirmsOnKey, choices.filter(\.isDefault).count == 1 { return .confirm }
        guard choice.key.count == 1, let digit = Int(choice.key) else { return nil }
        return .digit(digit)
    }

    /// Whether `screen` still asks this very question with `choice` marked
    /// now, where another was: the agent's list moved to the digit pressed
    /// and waits for Return. A list that took the digit shows no question,
    /// or its next one — which a Return would answer unseen.
    package func isMarked(_ choice: Choice, on screen: String?) -> Bool {
        guard !choice.isDefault, !choice.confirmsOnKey, let screen, let now = Self.question(in: screen) else { return false }
        return now.question == question && now.preview == preview && now.choices.map(\.key) == choices.map(\.key)
            && now.choices.map(\.label) == choices.map(\.label) && now.choices.filter(\.isDefault).map(\.key) == [choice.key]
    }

    /// Whether `text`, a pane's screen, shows a dialog that takes keys, not
    /// words: opencode's, or numbered choices, one marked as an agent marks
    /// it, in a question that couldn't be read whole. Words typed there are
    /// dropped, and the Return after them takes what is marked.
    package static func showsDialog(in text: String, window: Int = AgentScreenCheck.window) -> Bool {
        let lines = Array(text.components(separatedBy: "\n").suffix(window))
        if AgentScreenCheck.opencodePermission(in: lines) != nil { return true }
        let option = option()
        let markers = lines.compactMap { unboxed($0).wholeMatch(of: option)?.output.marker }
        return markers.count >= 2 && markers.contains { ["❯", "›", "●"].contains($0) }
    }

    /// `❯ 1. Yes` — the marker is optional, the number and the label are
    /// not. Built per call: a `Regex` is not Sendable, so it cannot be a
    /// static on a type this is parsed from.
    private static func option() -> Regex<(Substring, marker: Substring, key: Substring, label: Substring)> {
        /^\s*(?<marker>[❯›●>*]?)\s*(?<key>\d{1,2})[.)]\s+(?<label>\S.*)$/
    }

    /// A box's sides (`│ … │`, nested too) and their padding taken off.
    package static func unboxed(_ line: String) -> String {
        var text = Substring(line.replacingOccurrences(of: "\u{00a0}", with: " "))
        let sides: Set<Character> = ["│", "┃", "║"]
        while true {
            let trimmed = text.trimmingCharacters(in: .whitespaces)
            guard let first = trimmed.first else { return "" }
            var inner = Substring(trimmed)
            var cut = false
            if sides.contains(first) {
                inner = inner.dropFirst()
                cut = true
            }
            if let last = inner.last, sides.contains(last) {
                inner = inner.dropLast()
                cut = true
            }
            guard cut else { return String(text) }
            text = inner
        }
    }

    /// Reads the end of a pane's visible text. Only the last run of
    /// numbered lines counts: earlier ones are output that happens to be
    /// a list, and the question is always the newest thing on screen.
    package static func parse(_ text: String) -> AgentPrompt? {
        let lines = text.components(separatedBy: "\n").map(unboxed)
        // Walk back to the last numbered line, then up while they continue.
        let option = option()
        guard let last = lines.lastIndex(where: { $0.wholeMatch(of: option) != nil }) else { return nil }
        var first = last
        while first > 0, lines[first - 1].wholeMatch(of: option) != nil { first -= 1 }

        var choices: [Choice] = []
        var markers: Set<Substring> = []
        for line in lines[first...last] {
            guard let match = line.wholeMatch(of: option) else { continue }
            markers.insert(match.output.marker)
            choices.append(
                Choice(
                    key: String(match.output.key),
                    label: String(match.output.label).trimmingCharacters(in: .whitespaces),
                    isDefault: !match.output.marker.isEmpty))
        }
        // One choice is a list, not a question.
        guard choices.count >= 2 else { return nil }
        // Gemini CLI's `●`: its list takes a digit with no Return (no
        // longer number fits under ten choices).
        if markers.contains("●"), choices.count < 10 {
            choices = choices.map { Choice(key: $0.key, label: $0.label, isDefault: $0.isDefault, confirmsOnKey: true) }
        }

        let above = Array(lines[..<first].reversed().drop { $0.trimmingCharacters(in: .whitespaces).isEmpty })
        guard let nearest = above.first?.trimmingCharacters(in: .whitespaces), !nearest.isEmpty else { return nil }
        // Codex and Gemini CLI put the command between the question and
        // the choices (`$ terraform apply`, `Reason: …`): the question is
        // the nearest line above ending in "?", a few lines up at most.
        if !nearest.hasSuffix("?"),
            let at = above.prefix(8).firstIndex(where: { $0.trimmingCharacters(in: .whitespaces).hasSuffix("?") })
        {
            let between = above[..<at].filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }.reversed().map {
                $0.trimmingCharacters(in: .whitespaces)
            }
            return AgentPrompt(question: above[at].trimmingCharacters(in: .whitespaces), choices: choices, preview: Array(between))
        }
        // The block above it, skipping the blank line that usually
        // separates the two: the diff, or the command being asked about.
        let preview =
            above
            .dropFirst()
            .drop { $0.trimmingCharacters(in: .whitespaces).isEmpty }
            .prefix { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
            .prefix(8)
            .reversed()
            .map { $0.trimmingCharacters(in: .whitespaces) }
        return AgentPrompt(question: nearest, choices: choices, preview: Array(preview))
    }

    /// A one-line summary for the card's title: "wants to make this edit".
    package var summary: String {
        var text = question
        for prefix in ["Do you want to ", "Would you like to ", "Do you want "] where text.hasPrefix(prefix) {
            text = "wants to " + text.dropFirst(prefix.count)
        }
        // Gemini CLI's "Allow execution of [terraform]?".
        if text.hasPrefix("Allow execution of ") { text = "wants to run " + text.dropFirst("Allow execution of ".count) }
        if text.hasSuffix("?") { text.removeLast() }
        return text
    }
}
