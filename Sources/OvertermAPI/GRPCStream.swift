import AppKit
import Combine

/// A gRPC stream the editor holds open (API-G13): a server stream's replies
/// listed as they come; a client or bidi stream's messages sent one at a
/// time from the request's message box, until the person finishes sending
/// (half-close) or cancels. Memory only, the last `limit` lines, never
/// logged; closed when its tab closes or the request is called again.
@MainActor
package final class GRPCStreamSession: ObservableObject {
    package enum State: Equatable, Sendable {
        case idle
        case connecting
        /// Open both ways: messages may be sent.
        case open
        /// Half-closed: the server's answer awaited.
        case receiving
        /// Over: how, in a few words.
        case ended(String)
    }

    @Published package private(set) var state: State = .idle
    @Published package private(set) var transcript: [APIWebSocketEntry] = []
    /// How many earlier lines the transcript let go of.
    @Published package private(set) var dropped = 0
    @Published package private(set) var method = ""
    /// The method's kind: "server-streaming", "client-streaming", "bidi-streaming".
    @Published package private(set) var kind = ""
    @Published package private(set) var headers: [String] = []
    @Published package private(set) var trailers: [String] = []
    @Published package private(set) var status: Int?
    @Published package private(set) var statusMessage = ""
    package private(set) var sentCount = 0
    package private(set) var receivedCount = 0

    /// The most the transcript keeps; earlier lines go, and it says so.
    package nonisolated static let limit = 1000

    private var call: GRPCCall?
    private var connection: GRPCConnection?
    private var task: Task<Void, Never>?
    private var registry: Protobuf.Registry?
    private var input = ""
    private var output = ""
    private var clientStreams = false
    private var started = Date()
    private var nextID = 0
    /// Which call is the one going on: a late event of one ended before is
    /// not this one's.
    private var generation = 0

    package init() {}

    deinit {
        call?.cancel()
        connection?.close()
        task?.cancel()
    }

    package var isActive: Bool { state == .connecting || state == .open || state == .receiving }
    /// Whether the person can send the next message now.
    package var canSend: Bool { state == .open && clientStreams }

    /// Opens `plan`'s call: its schema (`known`, else read — told to
    /// `learned`), the connection, the stream. A method that takes one
    /// message gets the plan's first, and is half-closed at once.
    package func start(_ plan: GRPCPlan, registry known: Protobuf.Registry?, learned: @escaping (Protobuf.Registry) -> Void = { _ in }) {
        end()
        generation += 1
        let generation = generation
        transcript = []
        dropped = 0
        nextID = 0
        sentCount = 0
        receivedCount = 0
        headers = []
        trailers = []
        status = nil
        statusMessage = ""
        method = plan.method
        kind = ""
        started = Date()
        state = .connecting
        append(.event, "Calling \(plan.method) at \(plan.address)")
        task = Task { [weak self] in
            do {
                let opened = try await Self.open(plan, registry: known)
                guard let self, self.generation == generation, !Task.isCancelled else {
                    opened.call.cancel()
                    opened.connection.close()
                    return
                }
                learned(opened.registry)
                self.call = opened.call
                self.connection = opened.connection
                self.registry = opened.registry
                self.input = opened.method.input
                self.output = opened.method.output
                self.clientStreams = opened.method.clientStreaming
                self.kind = opened.method.kind
                self.state = .open
                self.append(.event, opened.method.clientStreaming ? "Open — send each message, then Finish Sending" : "Open")
                if !opened.method.clientStreaming {
                    self.send(plan.messages.first ?? .object([:]), force: true)
                    self.finish()
                }
                for await event in opened.call.events {
                    guard self.generation == generation else { break }
                    self.took(event)
                }
            } catch {
                guard let self, self.generation == generation else { return }
                self.state = .ended(error.localizedDescription)
                self.append(.error, error.localizedDescription)
                self.release()
            }
        }
    }

    private struct Opened: Sendable {
        var connection: GRPCConnection
        var call: GRPCCall
        var registry: Protobuf.Registry
        var method: Protobuf.Method
    }

    private nonisolated static func open(_ plan: GRPCPlan, registry known: Protobuf.Registry?) async throws -> Opened {
        let registry: Protobuf.Registry
        if let known { registry = known } else { registry = try await APIWorkspace.registry(for: plan) }
        guard !plan.method.isEmpty else { throw GRPCPlan.Problem(message: "Pick a method.") }
        guard let (_, method) = registry.method(path: plan.method) else {
            throw GRPCPlan.Problem(message: "The server has no method \(plan.method) — it has \(registry.paths.joined(separator: ", ")).")
        }
        let (connection, prefix) = try await APIWorkspace.connect(plan)
        do {
            let call = try await connection.open(prefix + plan.method, metadata: plan.metadata)
            return Opened(connection: connection, call: call, registry: registry, method: method)
        } catch {
            connection.close()
            throw error
        }
    }

    private func took(_ event: GRPCCall.Event) {
        switch event {
        case .headers(let fields):
            headers = fields.map { "\($0.name): \($0.value)" }
        case .message(let data):
            receivedCount += 1
            if let registry, let json = try? Protobuf.decode(data, as: output, registry: registry) {
                append(.received, json.pretty)
            } else {
                append(.received, "", bytes: data.count)
            }
        case .ended(let code, let message, let fields):
            status = code
            statusMessage = message
            trailers = fields.map { "\($0.name): \($0.value)" }
            let said = GRPCConnection.statusName(code) + (message.isEmpty ? "" : " · \(message)")
            state = .ended(said)
            append(code == 0 ? .event : .error, "Ended · \(said)")
            release()
        case .failed(let message):
            state = .ended(message)
            append(.error, message)
            release()
        }
    }

    /// Sends one message, encoded by the method's input type; a mistake
    /// in it said in the transcript, nothing sent.
    package func send(_ message: JSONValue) { send(message, force: false) }

    private func send(_ message: JSONValue, force: Bool) {
        guard let call, let registry, state == .open, clientStreams || force else { return }
        do {
            let bytes = try Protobuf.encode(message, as: input, registry: registry)
            call.send(bytes)
            sentCount += 1
            append(.sent, message.pretty)
        } catch {
            append(.error, "Not sent: \(error.localizedDescription)")
        }
    }

    /// Half-closes: the server may now answer and end the call.
    package func finish() {
        guard let call, state == .open else { return }
        call.finish()
        state = .receiving
        if clientStreams { append(.event, "Finished sending") }
    }

    /// Ends it now: the stream reset, the connection closed; the
    /// transcript stays.
    package func cancel() {
        guard isActive else { return }
        generation += 1
        end()
        state = .ended("Cancelled")
        append(.event, "Cancelled")
    }

    /// Its tab closed, or the request called again: closed, saying nothing.
    package func close() {
        generation += 1
        end()
        if isActive { state = .ended("Closed") }
    }

    /// Never opened: why.
    package func fail(_ message: String) {
        generation += 1
        end()
        state = .ended(message)
        append(.error, message)
    }

    package func clear() {
        transcript = []
        dropped = 0
    }

    private func end() {
        task?.cancel()
        task = nil
        call?.cancel()
        release()
    }

    private func release() {
        call = nil
        connection?.close()
        connection = nil
    }

    private func append(_ kind: APIWebSocketEntry.Kind, _ text: String, bytes: Int? = nil) {
        transcript.append(APIWebSocketEntry(id: nextID, kind: kind, text: text, bytes: bytes, at: Date().timeIntervalSince(started) * 1000))
        nextID += 1
        if transcript.count > Self.limit {
            let over = transcript.count - Self.limit
            transcript.removeFirst(over)
            dropped += over
        }
    }
}

extension APIWorkspace {
    /// Whether a method of `kind` is held open in the editor, not called
    /// once and shown whole.
    package nonisolated static func isStreaming(_ kind: String) -> Bool {
        ["server-streaming", "client-streaming", "bidi-streaming"].contains(kind)
    }

    /// The request's stream, made the first time it is asked for.
    package func grpcStream(for url: URL) -> GRPCStreamSession {
        let key = Self.key(url)
        if let session = grpcStreams[key] { return session }
        let session = GRPCStreamSession()
        grpcStreams[key] = session
        return session
    }

    /// Sends the message at `index` of `file` on its open stream, its
    /// variables filled in as they are now.
    package func sendGRPCStreamMessage(_ file: BruFile, index: Int, at url: URL) {
        guard let session = grpcStreams[Self.key(url)], session.canSend else { return }
        do {
            let plan = try grpcPlan(file, at: url)
            guard plan.messages.indices.contains(index) else { return }
            session.send(plan.messages[index])
        } catch {
            session.note(error.localizedDescription)
        }
    }

    /// Half-closes the request's open stream.
    package func finishGRPCStream(_ url: URL) {
        grpcStreams[Self.key(url)]?.finish()
    }

    /// Its tab closed: the stream closed and its transcript let go.
    package func closeGRPCStream(_ url: URL) {
        let key = Self.key(url)
        grpcStreams[key]?.close()
        grpcStreams[key] = nil
    }
}

extension GRPCStreamSession {
    /// Something to say that changes nothing of the call.
    package func note(_ message: String) { append(.error, message) }
}
