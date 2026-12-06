import Foundation

/// A pane header's port pills (docs/design/activity/analysis.md, 6.12):
/// how many are drawn before a "+N" holds the rest, and what Open This
/// Pane's Server does with the pane's ports. Pure.
package enum PanePills {
    /// At most this many pills a header; past it, one fewer and a "+N".
    package static let limit = 3

    /// The pills drawn and those the "+N" pill lists: every one when they
    /// fit, else the first `limit - 1` — a port being freed from here moved
    /// among them, so what its pill says stays in sight — and the rest.
    package static func split(_ ports: [ListeningPort], freeing: [PortFreeing] = []) -> (shown: [ListeningPort], more: [ListeningPort]) {
        guard ports.count > limit else { return (ports, []) }
        let watched = { (port: ListeningPort) in freeing.contains { $0.port == port.port && $0.proto == port.proto } }
        let ordered = ports.filter(watched) + ports.filter { !watched($0) }
        let shown = Array(ordered.prefix(limit - 1))
        let kept = Set(shown.map(\.id))
        return (ports.filter { kept.contains($0.id) }, ports.filter { !kept.contains($0.id) })
    }

    /// The "+N" pill's words.
    package static func moreTitle(_ more: [ListeningPort]) -> String { "+\(more.count)" }

    /// What Open This Pane's Server does: nothing to open, the one server,
    /// or a choice among several.
    package enum Open: Equatable {
        case none
        case one(ListeningPort)
        case choose([ListeningPort])
    }

    /// `ports`' openable ones — a URL to open; a link-local address has none.
    package static func open(_ ports: [ListeningPort]) -> Open {
        let openable = ports.filter { $0.url != nil }
        switch openable.count {
        case 0: return .none
        case 1: return .one(openable[0])
        default: return .choose(openable)
        }
    }

    /// A choice's line: ":5173 vite — http://localhost:5173".
    package static func choiceTitle(_ port: ListeningPort) -> String {
        let who = port.forward.map { "→ \($0.pod ?? $0.target)" } ?? port.process
        return ":\(port.port) \(who)" + (port.url.map { " — \($0.absoluteString)" } ?? "")
    }
}
