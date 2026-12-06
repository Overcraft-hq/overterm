import Foundation

/// One concept, one name an agent may use in every tool group (MCP-U7).
/// The groups grew their own names for the same thing — a text filter is
/// Docker's `contains`, Kubernetes' `grep` and `filter`; a count `limit`
/// or `tail`; a size `max_chars`, `max_body_chars`, `max_bytes` — so an
/// agent that learnt one in a group was refused in the next. A tool keeps
/// its own name, in its schema and its code; the others of its group are
/// read as it, before the call. Nothing renamed, nothing removed. Pure.
package enum MCPArgumentAliases {
    /// Names that mean the same, each group the names some tool takes.
    package static let groups: [[String]] = [
        ["contains", "grep", "filter"],
        ["limit", "tail"],
        ["max_chars", "max_body_chars", "max_bytes"],
        ["sql", "statement"],
    ]

    /// What the server's instructions say of them.
    package static let instructions =
        "Argument names are shared across these tools: one that takes contains, grep or filter takes any of the three; limit or tail, either; max_chars, max_body_chars or max_bytes, any; db_query's sql is also statement."

    /// `arguments` with another name of its group read as the one the tool
    /// takes (`properties`, its schema's). The tool's own name wins when
    /// both are given; a group of which the tool takes two names, or none,
    /// is left alone.
    package static func normalized(_ arguments: [String: Any], properties: Set<String>) -> [String: Any] {
        var arguments = arguments
        for group in groups {
            let own = group.filter { properties.contains($0) }
            guard own.count == 1, let name = own.first else { continue }
            for alias in group where alias != name {
                guard let value = arguments.removeValue(forKey: alias) else { continue }
                if arguments[name] == nil { arguments[name] = value }
            }
        }
        return arguments
    }
}
