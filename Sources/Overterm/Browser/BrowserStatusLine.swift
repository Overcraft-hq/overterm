import Foundation

/// The line under a page (browser UX): what its console, network log and
/// agents have to say, in words — "127 requests, 3 failed", never a bare
/// number — and whether there is anything to say at all. Pure.
package enum BrowserStatusLine {
    /// `browser.statusLine`: when the line shows.
    package enum Mode: String, CaseIterable, Sendable {
        /// Only while it has something to say, or the drawer is open.
        case auto
        case always
        /// Never while the drawer is shut: it opens from ⋯; open, its tabs
        /// and controls show.
        case never

        package var label: String {
            switch self {
            case .auto: "When the page has something to say"
            case .always: "Always"
            case .never: "Never"
            }
        }
    }

    /// What the page has to say.
    package struct Facts: Equatable, Sendable {
        package var errors = 0
        package var warnings = 0
        package var logged = 0
        package var requests = 0
        package var failed = 0
        /// Whether the network log is kept for the page at all.
        package var networkAvailable = true
        package var actions = 0
        package var refused = 0
        package var actionsFailed = 0
        /// Whether an agent can reach the page (its access chip is ✦).
        package var agentsReach = true

        package init() {}
    }

    /// The console's part: errors and warnings, else how much was logged.
    package static func console(errors: Int, warnings: Int, logged: Int) -> String {
        var parts: [String] = []
        if errors > 0 { parts.append("✕ \(errors)") }
        if warnings > 0 { parts.append("⚠ \(warnings)") }
        if parts.isEmpty { return logged == 1 ? "1 logged" : "\(logged) logged" }
        return parts.joined(separator: "  ")
    }

    /// The network log's part, in words.
    package static func requests(total: Int, failed: Int, available: Bool = true) -> String {
        guard available else { return "requests unavailable" }
        let count = total == 1 ? "1 request" : "\(total) requests"
        return failed > 0 ? "\(count), \(failed) failed" : count
    }

    /// The agents' part: "✦ 6 actions · 1 refused · 1 failed".
    package static func actions(_ count: Int, refused: Int, failed: Int) -> String {
        var text = "✦ " + (count == 1 ? "1 action" : "\(count) actions")
        if refused > 0 { text += " · \(refused) refused" }
        if failed > 0 { text += " · \(failed) failed" }
        return text
    }

    /// One part of the line: which drawer tab it opens, and its words.
    package struct Part: Equatable, Sendable {
        package var tab: Tab
        package var text: String
        /// Drawn in the error's colour.
        package var alarming: Bool
    }

    /// The drawer's tabs, in order.
    package enum Tab: String, CaseIterable, Sendable {
        case console, network, storage, agent

        package var title: String {
            switch self {
            case .console: "Console"
            case .network: "Network"
            case .storage: "Storage"
            case .agent: "Agent"
            }
        }
    }

    /// The parts the line shows: only those with news — problems logged,
    /// requests made, an agent's actions on a page agents reach.
    package static func parts(_ facts: Facts) -> [Part] {
        var parts: [Part] = []
        if facts.errors > 0 || facts.warnings > 0 {
            parts.append(Part(tab: .console, text: console(errors: facts.errors, warnings: facts.warnings, logged: facts.logged), alarming: facts.errors > 0))
        }
        if !facts.networkAvailable || facts.requests > 0 {
            parts.append(
                Part(tab: .network, text: requests(total: facts.requests, failed: facts.failed, available: facts.networkAvailable), alarming: facts.failed > 0))
        }
        if facts.agentsReach, facts.actions > 0 {
            parts.append(
                Part(
                    tab: .agent, text: actions(facts.actions, refused: facts.refused, failed: facts.actionsFailed),
                    alarming: facts.actionsFailed > 0))
        }
        return parts
    }

    /// The whole line as words, the parts joined.
    package static func text(_ facts: Facts) -> String { parts(facts).map(\.text).joined(separator: "  ·  ") }

    /// Whether the line shows: as `mode` says, `auto` only with news or
    /// with the drawer open.
    package static func shows(_ mode: Mode, facts: Facts, drawerOpen: Bool) -> Bool {
        switch mode {
        case .always: true
        case .never: drawerOpen
        case .auto: drawerOpen || !parts(facts).isEmpty
        }
    }

    /// The drawer's tabs a page offers: Agent only where agents reach it.
    package static func tabs(agentsReach: Bool) -> [Tab] {
        Tab.allCases.filter { $0 != .agent || agentsReach }
    }
}
