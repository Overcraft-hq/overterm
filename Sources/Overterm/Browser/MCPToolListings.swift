import Combine
import Foundation

/// Which agents' tool lists are behind the settings (MCP-U4). An agent
/// reads `tools/list` when it connects; the bridge announces a change on
/// a session's stream (MCP-N10, `MCPListChanged`), but an agent that
/// opens none or doesn't act on it keeps its list: a switch turned off is
/// refused at the call but stays in the agent's list, one turned on isn't
/// seen until the agent connects again. An agent that reads the list again
/// clears its pane here. So: when an agent tool setting
/// changes after an open pane read its list, the setting says so beside
/// itself, until every such pane has read the list again or closed.
/// Memory only.
@MainActor
package final class MCPToolListings: ObservableObject {
    package static let shared = MCPToolListings(settings: .shared)

    /// What the setting says while an agent's list is behind it.
    package static let note = "Agents already running keep the tools they were given: they see this change after a restart (Claude Code: /mcp, Reconnect)."

    /// The agent tool settings changed since an open pane last read its list.
    @Published package private(set) var behind: Set<String> = []

    /// When each open pane last read the tool list.
    private var listedAt: [String: Date] = [:]
    /// When each agent tool setting last changed.
    private var changedAt: [String: Date] = [:]
    private var subscription: AnyCancellable?

    package init(settings: Settings?) {
        subscription = settings?.changes.sink { [weak self] keys in self?.changed(keys) }
    }

    /// `pane` read the tool list (`tools/list`), now.
    package func listed(pane: String, at now: Date = Date()) {
        listedAt[pane] = now
        recompute()
    }

    /// `pane` closed: its agent's list no longer counts.
    package func forget(pane: String) {
        guard listedAt.removeValue(forKey: pane) != nil else { return }
        recompute()
    }

    /// Settings changed: the agent tool ones among them, now.
    package func changed(_ keys: Set<String>, at now: Date = Date()) {
        let relevant = keys.intersection(AgentToolsSummary.keys)
        guard !relevant.isEmpty else { return }
        for key in relevant { changedAt[key] = now }
        recompute()
    }

    /// Whether `key`'s note shows.
    package func isBehind(_ key: String) -> Bool { behind.contains(key) }

    private func recompute() {
        // The pane whose list is oldest decides: a key changed after it read its list.
        let next: Set<String>
        if let oldest = listedAt.values.min() {
            next = Set(changedAt.filter { $0.value > oldest }.keys)
        } else {
            next = []
        }
        if next != behind { behind = next }
    }
}
