import Foundation

/// What the Browser panel's Servers and the new-page view list (browser UX,
/// stage 1): a tab's listeners as servers a person opens, named by what
/// runs them — `vite :5173`, not `127.0.0.1:50060 · 2.1.358` — and the
/// agents' own listeners left out. Pure.
package enum BrowserServers {
    /// Whether a listener is an agent's own rather than a server of the
    /// person's: an agent's process by name (`Agent.of(processName:)`),
    /// Claude Code's title — its version number, `2.1.358` —, or an MCP
    /// server's (a name holding `mcp`). Overterm's own bridge is the app's
    /// listener, never a tab's, so it never comes here.
    package static func isAgentListener(process: String) -> Bool {
        let name = process.trimmingCharacters(in: .whitespaces)
        if Agent.of(processName: name) != nil { return true }
        if looksLikeVersion(name) { return true }
        let lower = name.lowercased()
        return lower.contains("mcp")
    }

    /// `2.1.358`, `1.0`: digits and dots only, a dot between digits.
    package static func looksLikeVersion(_ name: String) -> Bool {
        let parts = name.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count >= 2 else { return false }
        return parts.allSatisfy { !$0.isEmpty && $0.allSatisfy(\.isNumber) }
    }

    /// One listener as the panel and the new-page view name it.
    package struct Named: Equatable, Sendable {
        /// What runs it: the command (`vite`, `node`), a container's
        /// service, a forward's target.
        package var name: String
        /// `:5173` on localhost, else the endpoint (`127.0.0.1:8080`).
        package var place: String
        /// What kind of thing serves it, said after the place: `docker`,
        /// `port-forward`; empty for a process of the tab's.
        package var via: String
    }

    /// `process`'s listener named: the command, its port — `:5173` when it
    /// is on this Mac — and what it comes through.
    package static func name(process: String, endpoint: String, port: Int, container: String?, isForward: Bool) -> Named {
        let local = endpoint.hasPrefix("localhost:") || endpoint.hasPrefix("127.0.0.1:") || endpoint.hasPrefix("[::1]:")
        let place = local ? ":\(port)" : endpoint
        let name = process.trimmingCharacters(in: .whitespaces)
        if isForward { return Named(name: name.isEmpty ? "forward" : name, place: place, via: "port-forward") }
        if let container { return Named(name: name.isEmpty ? container : name, place: place, via: "docker") }
        return Named(name: name.isEmpty ? "server" : name, place: place, via: "")
    }

    /// A tab's listener — its own, a container's, a forward's — as a
    /// server; nil when it has no address to open.
    package static func server(of port: ListeningPort) -> BrowserPanel.Server? {
        guard let url = port.url else { return nil }
        let kind: BrowserPanel.Server.Kind = port.forward != nil ? .forward : port.container != nil ? .container : .process
        // A forward's process is kubectl: it is named by what it forwards (`svc/web`).
        let name = port.forward.map { $0.target.isEmpty ? port.process : $0.target } ?? port.process
        return BrowserPanel.Server(url: url, endpoint: port.endpoint, process: name, port: port.port, kind: kind, container: port.container)
    }
}
