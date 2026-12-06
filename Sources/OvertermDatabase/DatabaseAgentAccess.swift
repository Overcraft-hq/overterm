import Foundation

/// What agents may do on one connection (DB-G3), under Settings ▸
/// Database's switches — which still turn agents off everywhere, and
/// writes off everywhere. Kept in the connection (`agentAccess`); unset,
/// production asks and any other connection reads.
package enum DatabaseAgentAccess: String, Codable, CaseIterable, Identifiable, Sendable {
    /// Not listed, not named: an agent's call is refused.
    case off
    /// Its schema only — tables, columns, a bucket's listing; no row and no file.
    case schema
    /// Reads freely; a write as Settings ▸ Database says.
    case read
    /// Every call that reads rows or files, or the server's sessions, asked first.
    case ask

    package var id: String { rawValue }

    package var title: String {
        switch self {
        case .off: "Off"
        case .schema: "Schema only"
        case .read: "Read"
        case .ask: "Ask every time"
        }
    }

    /// As an agent's list says it.
    package var said: String {
        switch self {
        case .off: "closed to agents"
        case .schema: "schema only"
        case .read: "reads"
        case .ask: "each read asked"
        }
    }

    /// Unset: production asks (D-3), any other connection reads.
    package static func standard(production: Bool) -> DatabaseAgentAccess { production ? .ask : .read }

    /// Whether a call that reads rows, files or the server goes ahead,
    /// is asked, or is refused — and the refusal's words. Pure.
    package enum Gate: Equatable, Sendable {
        case allowed, asked
        case refused(String)
    }

    package func gate(reading what: String, on name: String) -> Gate {
        switch self {
        case .read: .allowed
        case .ask: .asked
        case .schema: .refused("“\(name)” is open to agents for its schema only: \(what) isn't. The user can change that in the connection's form.")
        case .off: .refused(Self.closed(name))
        }
    }

    package static func closed(_ name: String) -> String {
        "“\(name)” is closed to agents. The user can open it in the connection's form."
    }
}

extension DatabaseConnection {
    /// What agents may do here: set in its form, else its class's default.
    package var effectiveAgentAccess: DatabaseAgentAccess { agentAccess ?? .standard(production: isProduction) }
}
