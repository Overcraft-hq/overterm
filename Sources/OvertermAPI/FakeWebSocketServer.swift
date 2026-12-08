#if E2E
import Foundation
import Network

/// A WebSocket server on 127.0.0.1 for the API client's tests and its E2E
/// scenario — nothing leaves the machine. Network.framework's WebSocket
/// protocol over a listener:
///
/// - a text frame is echoed back as it came;
/// - `burst N`: N frames back, `burst 1` … `burst N`;
/// - `close`: the server closes, code 4000, reason "bye";
/// - the handshake's headers and path kept, for what was sent (`handshakes`).
package final class FakeWebSocketServer: @unchecked Sendable {
    private let queue = DispatchQueue(label: "overterm.fake-websocket")
    private var listener: NWListener?
    package private(set) var port: UInt16 = 0
    private let lock = NSLock()
    private var heard: [[String: String]] = []
    private var received: [String] = []
    private var connections: [NWConnection] = []

    package init() {}

    /// Each handshake's headers, names lowercased.
    package var handshakes: [[String: String]] { lock.withLock { heard } }
    /// Every text frame it was sent, in order.
    package var messages: [String] { lock.withLock { received } }

    package var url: String { "ws://127.0.0.1:\(port)" }

    /// Starts listening and waits until it does.
    package func start() throws {
        let options = NWProtocolWebSocket.Options()
        options.autoReplyPing = true
        options.setClientRequestHandler(queue) { [weak self] subprotocols, headers in
            var seen: [String: String] = [:]
            for (name, value) in headers { seen[name.lowercased()] = value }
            if !subprotocols.isEmpty { seen["sec-websocket-protocol"] = subprotocols.joined(separator: ", ") }
            if let self { self.lock.withLock { self.heard.append(seen) } }
            return NWProtocolWebSocket.Response(status: .accept, subprotocol: subprotocols.first)
        }
        let parameters = NWParameters.tcp
        parameters.defaultProtocolStack.applicationProtocols.insert(options, at: 0)
        parameters.requiredLocalEndpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: .any)
        let listener = try NWListener(using: parameters)
        let ready = DispatchSemaphore(value: 0)
        listener.stateUpdateHandler = { state in
            switch state {
            case .ready, .failed: ready.signal()
            default: break
            }
        }
        listener.newConnectionHandler = { [weak self] connection in self?.accept(connection) }
        listener.start(queue: queue)
        _ = ready.wait(timeout: .now() + 5)
        guard let port = listener.port?.rawValue else { throw URLError(.cannotConnectToHost) }
        self.listener = listener
        self.port = port
    }

    package func stop() {
        listener?.cancel()
        listener = nil
        let open = lock.withLock { connections }
        open.forEach { $0.cancel() }
    }

    private func accept(_ connection: NWConnection) {
        lock.withLock { connections.append(connection) }
        connection.start(queue: queue)
        receive(connection)
    }

    private func receive(_ connection: NWConnection) {
        connection.receiveMessage { [weak self] data, context, _, error in
            guard let self, error == nil else { return connection.cancel() }
            let metadata = context?.protocolMetadata(definition: NWProtocolWebSocket.definition) as? NWProtocolWebSocket.Metadata
            switch metadata?.opcode {
            case .text?:
                let text = String(decoding: data ?? Data(), as: UTF8.self)
                self.lock.withLock { self.received.append(text) }
                if text == "close" {
                    return self.close(connection)
                }
                if text.hasPrefix("burst "), let count = Int(text.dropFirst(6)) {
                    for index in 1...max(1, min(count, 10_000)) { self.send("burst \(index)", on: connection) }
                } else {
                    self.send(text, on: connection)
                }
            case .close?:
                return connection.cancel()
            default:
                break
            }
            self.receive(connection)
        }
    }

    private func send(_ text: String, on connection: NWConnection) {
        let metadata = NWProtocolWebSocket.Metadata(opcode: .text)
        let context = NWConnection.ContentContext(identifier: "text", metadata: [metadata])
        connection.send(content: Data(text.utf8), contentContext: context, isComplete: true, completion: .contentProcessed { _ in })
    }

    private func close(_ connection: NWConnection) {
        let metadata = NWProtocolWebSocket.Metadata(opcode: .close)
        metadata.closeCode = .privateCode(4000)
        let context = NWConnection.ContentContext(identifier: "close", metadata: [metadata])
        connection.send(
            content: Data("bye".utf8), contentContext: context, isComplete: true,
            completion: .contentProcessed { _ in connection.cancel() })
    }
}
#endif
