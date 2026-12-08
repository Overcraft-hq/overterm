import Combine
import Foundation

/// Tells a running agent its tools changed (MCP-N10): when a setting
/// changes — any of them; what decides is the list, not the key — each
/// pane with a session's stream open has its `tools/list` made again and
/// handed to the bridge, which tells only the sessions whose agent last
/// read a different one (`BridgeServer.announce`). A stream that opens
/// is looked at at once, for a change made while none was open. Checks
/// that pile up while one runs are one more. Memory only.
@MainActor
package final class MCPListChanged {
    private weak var server: BridgeServer?
    private let list: @MainActor (String) async -> [[String: Any]]
    private var subscription: AnyCancellable?
    private var running: Task<Void, Never>?
    private var again = false

    /// `list(pane)`: what `tools/list` would answer that pane now.
    package init(server: BridgeServer, settings: Settings, list: @escaping @MainActor (String) async -> [[String: Any]]) {
        self.server = server
        self.list = list
        subscription = settings.changes.sink { [weak self] _ in self?.recheck() }
    }

    /// Looks at every streaming pane's list again, soon.
    package func recheck() {
        guard running == nil else {
            again = true
            return
        }
        running = Task { @MainActor [weak self] in
            // After the change has landed: `changes` may be sent before the values are read back.
            await Task.yield()
            repeat {
                guard let self else { return }
                self.again = false
                await self.check()
            } while self?.again == true
            self?.running = nil
        }
    }

    private func check() async {
        guard let server else { return }
        for pane in server.streamingPanes().sorted() {
            guard let tools = BridgeServer.fingerprint(await list(pane)) else { continue }
            server.announce(pane: pane, tools: tools)
        }
    }

    package func stop() {
        subscription = nil
        running?.cancel()
    }
}
