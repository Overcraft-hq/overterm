import Foundation

/// Suspend Tab (pure): which pages may let their page go to free memory,
/// and why one can't. A suspended page keeps its address, title, name and
/// pin; it loads again from its address when it shows
/// (`BrowserWorkspace.suspend`, `BrowserSession.wake`).
package enum BrowserPageSuspension {
    /// What a page is, as the rule reads it.
    package struct Facts: Equatable, Sendable {
        package var isPrivate = false
        package var isSuspended = false
        package var isShowing = false
        package var agentActing = false
        package var hasAddress = true
        package var waitsOnPerson = false

        package init(
            isPrivate: Bool = false, isSuspended: Bool = false, isShowing: Bool = false, agentActing: Bool = false, hasAddress: Bool = true,
            waitsOnPerson: Bool = false
        ) {
            self.isPrivate = isPrivate
            self.isSuspended = isSuspended
            self.isShowing = isShowing
            self.agentActing = agentActing
            self.hasAddress = hasAddress
            self.waitsOnPerson = waitsOnPerson
        }
    }

    /// Why the page can't be suspended — the greyed item's words — or nil
    /// when it can. A Private Page's cookies and storage live only in its
    /// web view's store, so letting it go would lose them; an agent's call
    /// on it would lose its page; the page showing is the one looked at.
    package static func refusal(_ page: Facts) -> String? {
        if page.isSuspended { return "It is suspended: it loads again when it shows." }
        if page.isPrivate { return "A Private Page can't be suspended: its cookies and storage are only in memory, and would be lost." }
        if page.agentActing { return "An agent's call is running on it." }
        if page.waitsOnPerson { return "It is waiting on you: a question of the page's is open." }
        if page.isShowing { return "It is the page showing." }
        if !page.hasAddress { return "Nothing is loaded in it." }
        return nil
    }

    /// Whether a background page has gone unseen long enough for
    /// `browser.suspendAfter` (`minutes`; 0 is off).
    package static func isIdle(lastShown: Date, now: Date, after minutes: Int) -> Bool {
        minutes > 0 && now.timeIntervalSince(lastShown) >= TimeInterval(minutes) * 60
    }

    /// Asked of the page before it is let go: anything typed into a form
    /// field and not sent, or a page that asks before it unloads. Answers
    /// "clean" only when it is sure of both.
    package static let inputScript = """
        if (typeof window.onbeforeunload === 'function') return 'asks';
        for (const field of document.querySelectorAll('input, textarea, select')) {
            if (field.disabled || field.type === 'hidden') continue;
            if (field.tagName === 'SELECT') {
                for (const option of field.options) if (option.selected !== option.defaultSelected) return 'edited';
            } else if (field.type === 'checkbox' || field.type === 'radio') {
                if (field.checked !== field.defaultChecked) return 'edited';
            } else if (field.value !== field.defaultValue) {
                return 'edited';
            }
        }
        for (const editable of document.querySelectorAll('[contenteditable=""], [contenteditable="true"]')) {
            if (editable === document.activeElement) return 'edited';
        }
        return 'clean';
        """

    /// The page's answer to `inputScript` (nil: no answer — a script
    /// error, a dialog, too slow): anything but "clean" keeps the page,
    /// since it isn't sure nothing would be lost.
    package static func losesInput(_ answer: String?) -> Bool { answer != "clean" }

    /// What the browser's foot says when pages were kept for what they
    /// held: one, or `count`.
    package static func keptSaying(_ count: Int) -> String {
        count == 1
            ? "Not suspended: the page has something typed, or asks before it closes."
            : "\(count) tabs not suspended: each has something typed, or asks before it closes."
    }
}

extension BrowserSession {
    /// Whether letting this page go could lose what the person typed:
    /// asked of the page (`BrowserPageSuspension.inputScript`), "yes" when
    /// it can't say within two seconds or a question of its own is open.
    package func mayLoseInput() async -> Bool {
        guard dialogs.isEmpty else { return true }
        let once = SuspensionAnswer()
        return await withCheckedContinuation { continuation in
            Task { @MainActor [weak self] in
                var answer: String?
                if let self { answer = try? await self.pageScript(BrowserPageSuspension.inputScript) }
                once.give(BrowserPageSuspension.losesInput(answer), to: continuation)
            }
            Task { @MainActor in
                try? await Task.sleep(nanoseconds: 2_000_000_000)
                once.give(true, to: continuation)
            }
        }
    }
}

/// The first of the page's answer and the timeout, given once.
@MainActor
private final class SuspensionAnswer {
    private var given = false

    func give(_ value: Bool, to continuation: CheckedContinuation<Bool, Never>) {
        guard !given else { return }
        given = true
        continuation.resume(returning: value)
    }
}
