import AppKit

/// What VoiceOver is told, said in one place (A11Y-G4): a tab that comes to
/// need you or fails, a write's outcome. `Motion`'s pattern — the system
/// read live (VoiceOver running), `records` a test's or a scenario's say in
/// place of it: an isolated run posts nothing and keeps what it would have
/// said in `recorded`.
///
/// The text is short and masked (`spoken`): one line, no URL's password,
/// capped — never a secret, never a pane's output as it printed it. Callers
/// build it from names the app already shows. Repeats and bursts are held
/// back (`admits`): a chatty tab must not talk over the person.
@MainActor
package final class Announcer {
    package static let shared = Announcer(records: AppEnvironment.isIsolated)

    /// How much it matters: a tab that needs you, or a write that failed,
    /// interrupts what VoiceOver is saying; the rest waits its turn.
    package enum Priority: Equatable, Sendable {
        case medium
        case high

        var level: NSAccessibilityPriorityLevel { self == .high ? .high : .medium }
    }

    package struct Announcement: Equatable, Sendable {
        package var text: String
        package var priority: Priority
        package var at: Date
    }

    /// Record instead of posting: an isolated run, a unit test.
    package var records: Bool
    /// What was said (or would have been, when recording), oldest first;
    /// the last `keep` of them.
    package private(set) var recorded: [Announcement] = []
    /// Announcements held back by `admits`.
    package private(set) var dropped = 0
    /// Whether a tab's agent coming to need you, or a tab failing, is said
    /// (Settings ▸ Accessibility ▸ Announce agents). Off, only what answers
    /// the person's own action (a write's outcome) is.
    package var announcesMarks = true

    private let voiceOver: () -> Bool
    private let clock: () -> Date
    private let post: (String, Priority) -> Void
    /// What was let through lately, for `admits`.
    private var history: [Announcement] = []

    /// Kept of `recorded`, so a long run doesn't grow it for ever.
    package nonisolated static let keep = 200
    /// The same words again within this long are not said again.
    package nonisolated static let repeatWindow: TimeInterval = 10
    /// At most `burst` medium announcements within `burstWindow`.
    package nonisolated static let burst = 3
    package nonisolated static let burstWindow: TimeInterval = 10
    /// The longest an announcement is, in characters.
    package nonisolated static let longest = 120

    package init(
        records: Bool = false,
        voiceOver: @escaping () -> Bool = { NSWorkspace.shared.isVoiceOverEnabled },
        clock: @escaping () -> Date = Date.init,
        post: ((String, Priority) -> Void)? = nil
    ) {
        self.records = records
        self.voiceOver = voiceOver
        self.clock = clock
        self.post = post ?? Self.postToVoiceOver
    }

    /// Says `text` to VoiceOver, masked and shortened, unless it repeats
    /// or comes in a burst. Recording, it is kept instead.
    package func announce(_ text: String, priority: Priority = .medium) {
        let spoken = Self.spoken(text)
        guard !spoken.isEmpty else { return }
        let now = clock()
        history.removeAll { now.timeIntervalSince($0.at) > max(Self.repeatWindow, Self.burstWindow) }
        guard Self.admits(spoken, priority: priority, at: now, after: history) else {
            dropped += 1
            return
        }
        let announcement = Announcement(text: spoken, priority: priority, at: now)
        history.append(announcement)
        if records {
            recorded.append(announcement)
            if recorded.count > Self.keep { recorded.removeFirst(recorded.count - Self.keep) }
            return
        }
        guard voiceOver() else { return }
        post(spoken, priority)
    }

    /// A scenario's or a test's fresh start.
    package func reset() {
        recorded = []
        history = []
        dropped = 0
    }

    private static func postToVoiceOver(_ text: String, _ priority: Priority) {
        let element: Any = NSApp.keyWindow ?? NSApp.mainWindow ?? NSApp as Any
        NSAccessibility.post(
            element: element, notification: .announcementRequested,
            userInfo: [.announcement: text, .priority: priority.level.rawValue])
    }

    // MARK: The decisions

    /// Whether `text` is said now, after `history` (what was said lately):
    /// never the same words twice within `repeatWindow`; a medium one only
    /// while fewer than `burst` were said within `burstWindow` — a high one
    /// (a tab that needs you) is not held back by a burst.
    package nonisolated static func admits(_ text: String, priority: Priority, at now: Date, after history: [Announcement]) -> Bool {
        if history.contains(where: { $0.text == text && now.timeIntervalSince($0.at) < repeatWindow }) { return false }
        if priority == .high { return true }
        return history.filter { now.timeIntervalSince($0.at) < burstWindow }.count < burst
    }

    /// What is said of `text`: one line, its whitespace collapsed, control
    /// characters gone, every URL's password masked, at most `longest`
    /// characters.
    package nonisolated static func spoken(_ text: String) -> String {
        let printable = String(String.UnicodeScalarView(text.unicodeScalars.map { CharacterSet.controlCharacters.contains($0) ? " " : $0 }))
        let line = printable.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        let masked = Secrets.maskURLs(in: line)
        guard masked.count > longest else { return masked }
        return String(masked.prefix(longest - 1)) + "…"
    }

    /// A tab's name as said: the name given it, else its shell's title with
    /// every argument that could be a secret masked (a title is often the
    /// command line running), shortened.
    package nonisolated static func tabName(custom: String?, shellTitle: String) -> String {
        if let custom, !custom.isEmpty { return String(custom.prefix(40)) }
        let words = shellTitle.split(whereSeparator: \.isWhitespace).map(String.init)
        let masked = Secrets.maskArguments(words).joined(separator: " ")
        let name = Secrets.maskURLs(in: masked)
        if name.isEmpty { return "A tab" }
        return name.count > 40 ? String(name.prefix(39)) + "…" : name
    }

    /// What is said when a tab's mark goes up: only "needs you" and
    /// "failed" — a tab finishing is not worth interrupting for. Never the
    /// mark's note: it is the pane's or the agent's own text.
    package nonisolated static func markText(tab: String, agent: String?, mark: TabActivity.Mark) -> (String, Priority)? {
        switch mark {
        case .waiting:
            (agent.map { "\(tab): \($0) needs you" } ?? "\(tab) needs you", .high)
        case .failed:
            ("\(tab) failed", .medium)
        case .done, .none:
            nil
        }
    }
}

extension Announcer {
    /// A tab's mark went up (`notifyUnlessHeld`): said when it is one worth
    /// saying.
    package func announceMark(on tab: Tab, mark: TabActivity.Mark? = nil) {
        guard announcesMarks else { return }
        let name = Self.tabName(custom: tab.customTitle, shellTitle: tab.shellTitle)
        guard let (text, priority) = Self.markText(tab: name, agent: tab.agent?.name, mark: mark ?? tab.activity.mark) else { return }
        announce(text, priority: priority)
    }
}
