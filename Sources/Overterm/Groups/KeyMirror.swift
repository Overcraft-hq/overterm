import Foundation

/// Mirror Keys (TERM-N8): every key typed into one pane goes live to the
/// others of a set — this tab's panes, or an island's tabs — answering the
/// same prompt on three servers at once. Broadcast (⌃⌘B) sends a line;
/// this sends keystrokes, as they are pressed, which is what an
/// interactive program needs.
///
/// Which panes get them is decided again at every key, by the guard
/// broadcast uses (TERM-G1, `BroadcastModel.Held`): a pane pinned to
/// production, suspended, locked, or with a question on its screen —
/// its agent's or terraform's — never gets one, and the bar says which
/// and why. Production can't be let in here: a keystroke has no line to
/// read first.
///
/// What is mirrored is the key event the surface itself is given
/// (`TerminalView.onKeySent`), so translation — the keyboard layout, the
/// IME's committed text, ⌥ as Alt, ⌃ keys, arrows, Return, Tab, Esc —
/// stays in one place: libghostty encodes it in each pane for that pane's
/// own modes. Not mirrored: keys with ⌘ (bindings and menu commands),
/// a key that is a binding in the receiving pane, the IME's preedit, and
/// what Overterm types itself — pastes, drops, snippets.
@MainActor
package final class KeyMirrorModel: ObservableObject {
    package init() {}

    /// What is mirrored to.
    package enum Scope: Equatable {
        /// Every pane of one tab.
        case tab(Tab.ID)
        /// The focused pane of every tab in an island.
        case group(TabGroup.ID)
    }

    /// A pane of the scope, with what the bar calls it.
    package struct Member {
        package let pane: TerminalView
        package let tab: Tab
        package let title: String

        package init(pane: TerminalView, tab: Tab, title: String) {
            self.pane = pane
            self.tab = tab
            self.title = title
        }
    }

    @Published package private(set) var scope: Scope?
    /// The tab's title or the island's name, as the bar says it.
    @Published package private(set) var name = ""
    /// The panes keys go to and come from.
    @Published package private(set) var targets: [TerminalView] = []
    /// The scope's panes left out, and why.
    @Published package private(set) var held: [(title: String, reason: BroadcastModel.Held)] = []
    /// Key events handed to another pane — for the E2E scenario.
    package private(set) var mirrored = 0

    /// The window's: the scope's panes now (nil when the scope is gone).
    package var members: @MainActor (Scope) -> [Member]? = { _ in nil }
    /// The window's: why a pane is left out — broadcast's guard.
    package var hold: @MainActor (TerminalView, Tab) -> BroadcastModel.Held? = { _, _ in nil }
    /// The window's: the panes whose frame changed (on or off).
    package var onChange: @MainActor ([TerminalView]) -> Void = { _ in }

    package var isOn: Bool { scope != nil }

    /// What the bar says.
    package var summary: String {
        guard isOn else { return "" }
        let n = targets.count
        let said = "Mirroring keys to \(n) pane\(n == 1 ? "" : "s") of \(name)"
        guard !held.isEmpty else { return said }
        return said + " — not to " + held.map { "“\($0.title)” (\($0.reason.said))" }.joined(separator: ", ")
    }

    package func isMirrored(_ pane: TerminalView) -> Bool { targets.contains { $0 === pane } }

    /// Turns it on for `scope`; false, and nothing on, when the scope has
    /// fewer than two panes a key could go between.
    @discardableResult
    package func begin(_ scope: Scope, name: String) -> Bool {
        stop()
        guard let found = members(scope), found.count > 1 else { return false }
        self.scope = scope
        self.name = name
        settle(found)
        return true
    }

    /// The scope's panes read again, each held or not; stopped when the
    /// scope is gone or down to one pane.
    package func refresh() {
        guard let scope else { return }
        guard let found = members(scope), found.count > 1 else { return stop() }
        settle(found)
    }

    package func stop() {
        let was = targets
        for pane in was { pane.onKeySent = nil; pane.onTextSent = nil; pane.isMirrored = false }
        scope = nil
        name = ""
        targets = []
        held = []
        if !was.isEmpty { onChange(was) }
    }

    /// Which of `candidates` get keys and which are held, in order. Pure.
    package static func settle<P>(_ candidates: [(pane: P, title: String, hold: BroadcastModel.Held?)]) -> (
        going: [P], held: [(title: String, reason: BroadcastModel.Held)]
    ) {
        var going: [P] = []
        var held: [(title: String, reason: BroadcastModel.Held)] = []
        for candidate in candidates {
            if let reason = candidate.hold { held.append((candidate.title, reason)) } else { going.append(candidate.pane) }
        }
        return (going, held)
    }

    /// Where a key typed in `source` goes: every target but itself — none
    /// when `source` isn't a target (a held pane typed into mirrors
    /// nothing). Pure.
    package static func receivers<P: AnyObject>(of source: P, targets: [P]) -> [P] {
        guard targets.contains(where: { $0 === source }) else { return [] }
        return targets.filter { $0 !== source }
    }

    private func settle(_ found: [Member]) {
        let (going, left) = Self.settle(found.map { ($0.pane, $0.title, hold($0.pane, $0.tab)) })
        let before = targets
        if going.map(ObjectIdentifier.init) != before.map(ObjectIdentifier.init) {
            for pane in before where !going.contains(where: { $0 === pane }) {
                pane.onKeySent = nil
                pane.onTextSent = nil
                pane.isMirrored = false
            }
            for pane in going {
                pane.isMirrored = true
                pane.onKeySent = { [weak self, weak pane] event in
                    guard let self, let pane else { return }
                    self.mirror(from: pane) { $0.receiveMirroredKey(event) }
                }
                pane.onTextSent = { [weak self, weak pane] text in
                    guard let self, let pane else { return }
                    self.mirror(from: pane) { $0.receiveMirroredText(text) }
                }
            }
            targets = going
            let changed = before.filter { old in !going.contains { $0 === old } } + going.filter { new in !before.contains { $0 === new } }
            onChange(changed)
        }
        if left.map(\.title) != held.map(\.title) || left.map(\.reason) != held.map(\.reason) { held = left }
    }

    /// A key `source` just sent its surface, handed to the others — the
    /// guard read again first.
    private func mirror(from source: TerminalView, _ deliver: (TerminalView) -> Bool) {
        refresh()
        for target in Self.receivers(of: source, targets: targets) where deliver(target) { mirrored += 1 }
    }
}
