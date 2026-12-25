import Foundation

/// An agent driving a page (browser UX, stage 3): the band that says so
/// while its call runs and a moment after, and the person's two ways in —
/// Take Over, which holds the agent's next calls until Give Back, and
/// Stop, which ends the calls in flight. Pure: the words, when the band
/// shows, which calls still run while the person holds the page.
package enum BrowserDriving {
    /// How long the band stays after the agent's last action.
    package static let linger: TimeInterval = 3

    /// `browser.drivingBandPosition`: where the band sits.
    package enum Position: String, CaseIterable, Sendable {
        case top, bottom

        package var label: String { self == .top ? "Above the page" : "Below the page" }
    }

    /// Who drives the page now, and what they did last.
    package struct State: Equatable, Sendable {
        /// `MCPAsker.actor`'s words: "Claude Code in the tab “feat/x”".
        package var asker: String
        /// The last action, as the Agent tab's row says it ("clicked “Save”").
        package var lastAction: String?
        /// A call runs now (else the band lingers after the last one).
        package var running: Bool

        package init(asker: String, lastAction: String? = nil, running: Bool) {
            self.asker = asker
            self.lastAction = lastAction
            self.running = running
        }
    }

    /// The band's sentence.
    package static func words(_ state: State, takenOver: Bool) -> String {
        if takenOver { return "You have taken over this page — \(state.asker) waits until you give it back." }
        let who = state.asker.prefix(1).uppercased() + state.asker.dropFirst()
        guard let action = state.lastAction, !action.isEmpty else { return "\(who) is using this page." }
        return "\(who) is using this page — \(action)."
    }

    /// The band shows while an agent drives the page, or the person holds it.
    package static func shows(_ state: State?, takenOver: Bool) -> Bool { state != nil || takenOver }

    /// What an agent's call reads while the person holds the page.
    package static let takenOverRefusal =
        "The person has taken over this page and is using it now. Wait until they give it back; browser_tabs still lists this tab's pages."

    /// What an agent's call in flight ends with when the person stops it.
    package static let stoppedByPerson = "The person stopped this call from the browser. Ask them before trying again."

    /// What an agent's call in flight ends with when the person takes over.
    package static let takenOverInFlight = "The person took over this page while the call ran: it was ended. Wait until they give it back."

    /// The tools that still run while the person holds the page: they only list.
    package static func allowsWhileTakenOver(_ tool: String) -> Bool { tool == "browser_tabs" }

    /// The status line's word on a run just ended.
    package static func summary(actions: Int, refused: Int, failed: Int) -> String {
        BrowserStatusLine.actions(actions, refused: refused, failed: failed)
    }
}
