import AppKit
import Combine

/// One line of a WebSocket's transcript: a message sent or received, or
/// what happened to the socket — when, in milliseconds after Connect.
package struct APIWebSocketEntry: Equatable, Sendable, Identifiable {
    package enum Kind: String, Equatable, Sendable {
        case sent, received, event, error
    }

    /// Its place in the session's transcript, from 0 — never reused, so a
    /// transcript cut at its front keeps its ids.
    package var id: Int
    package var kind: Kind
    package var text: String
    /// A binary frame's size; nil for text.
    package var bytes: Int?
    package var at: Double

    package init(id: Int, kind: Kind, text: String, bytes: Int? = nil, at: Double) {
        self.id = id
        self.kind = kind
        self.text = text
        self.bytes = bytes
        self.at = at
    }

    /// As the transcript shows it: JSON indented, a binary frame said.
    package var shown: String {
        if let bytes { return "Binary, \(APIResponse.formatSize(bytes))" + (text.isEmpty ? "" : ": " + text) }
        guard kind == .sent || kind == .received, text.utf8.count <= 64 << 10, let first = text.first(where: { !$0.isWhitespace }),
            first == "{" || first == "["
        else { return text }
        guard (try? JSONSerialization.jsonObject(with: Data(text.utf8), options: [.fragmentsAllowed])) != nil else { return text }
        return APIResponse.indentJSON(text)
    }
}

/// A WebSocket request's socket, while its tab is open: how it stands, and
/// what went over it — memory only, the last `limit` messages, never logged.
@MainActor
package final class APIWebSocketSession: ObservableObject {
    package enum State: Equatable, Sendable {
        case idle
        case connecting
        case open
        /// Ended: how, in a few words.
        case closed(String)
    }

    @Published package private(set) var state: State = .idle
    @Published package private(set) var transcript: [APIWebSocketEntry] = []
    /// How many earlier lines the transcript let go of.
    @Published package private(set) var dropped = 0
    /// Where it is connected, the subprotocol the server picked, and the
    /// handshake's answer.
    @Published package private(set) var address: String?
    @Published package private(set) var subprotocol: String?
    @Published package private(set) var handshake: [String] = []
    package private(set) var sentCount = 0
    package private(set) var receivedCount = 0

    /// The most the transcript keeps; earlier lines go, and it says so.
    package nonisolated static let limit = 1000

    // The socket, closed when the session goes (its tab closed, the window).
    nonisolated(unsafe) private var connection: APIWebSocketConnection?
    private var started = Date()
    private var nextID = 0
    /// Which connection is the one going on: a late event of one closed
    /// before is not this one's.
    private var generation = 0

    package init() {}

    deinit {
        connection?.close()
    }

    package var isOpen: Bool { state == .open }
    package var isActive: Bool { state == .open || state == .connecting }

    /// Opens `plan`; the transcript starts again.
    package func connect(_ plan: WebSocketPlan, options: APIClient.Options) {
        connection?.close()
        generation += 1
        let generation = generation
        transcript = []
        dropped = 0
        nextID = 0
        sentCount = 0
        receivedCount = 0
        handshake = []
        subprotocol = nil
        started = Date()
        address = plan.url.absoluteString
        state = .connecting
        append(.event, "Connecting to \(plan.url.absoluteString)")
        let connection = APIWebSocketConnection(plan: plan, options: options, onEvent: Self.relay(to: self, generation: generation))
        self.connection = connection
        connection.connect()
    }

    /// The connection's events, from its queue to the main actor — built
    /// here, outside the main actor, as CLAUDE.md asks of such closures.
    private nonisolated static func relay(to session: APIWebSocketSession, generation: Int) -> @Sendable (APIWebSocketConnection.Event) -> Void {
        { [weak session] event in
            Task { @MainActor in session?.took(event, generation: generation) }
        }
    }

    private func took(_ event: APIWebSocketConnection.Event, generation: Int) {
        guard generation == self.generation else { return }
        switch event {
        case .opened(let subprotocol, let status, let headers):
            state = .open
            self.subprotocol = subprotocol
            handshake = (status.map { ["HTTP \($0)"] } ?? []) + headers
            append(.event, "Connected" + (subprotocol.map { " · subprotocol \($0)" } ?? ""))
        case .received(let text, let bytes):
            receivedCount += 1
            append(.received, text, bytes: bytes)
        case .closed(let code, let reason):
            let said = "Closed · \(code)" + (reason.isEmpty ? "" : " \(reason)")
            state = .closed(said)
            append(.event, said)
            connection = nil
        case .failed(let message):
            state = .closed(message)
            append(.error, message)
            connection = nil
        }
    }

    /// Sends `text` as one text frame; what went wrong said in the transcript.
    package func send(_ text: String) {
        guard let connection, state == .open else { return }
        sentCount += 1
        append(.sent, text)
        let generation = generation
        Task { [weak self] in
            do {
                try await connection.send(text)
            } catch {
                guard let self, self.generation == generation else { return }
                self.append(.error, "Not sent: \(error.localizedDescription)")
            }
        }
    }

    /// Closes it, normally (1000); the transcript stays.
    package func disconnect() {
        guard let connection else { return }
        self.connection = nil
        connection.close()
        generation += 1
        state = .closed("Disconnected")
        append(.event, "Disconnected")
    }

    package func clear() {
        transcript = []
        dropped = 0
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

/// WebSocket requests (Bruno's `ws`): the plan made as an HTTP request's —
/// its collection, folders, environment, secrets — the socket opened on
/// Connect, asked first on production, and closed with its tab.
extension APIWorkspace {
    /// The request's session, made the first time it is asked for.
    package func webSocket(for url: URL) -> APIWebSocketSession {
        let key = Self.key(url)
        if let session = webSockets[key] { return session }
        let session = APIWebSocketSession()
        webSockets[key] = session
        return session
    }

    /// The request as Connect would open it, read now — the keychain too.
    package func webSocketPlan(_ file: BruFile, at url: URL, environment: EnvironmentChoice = .panel) throws -> WebSocketPlan {
        let setup = setup(for: url, file: file, environment: environment)
        var context = APIRequestPlan.Context()
        context.collectionRoot = setup.collectionRoot
        context.collectionFile = setup.collectionFile
        context.folderFiles = setup.folderFiles
        context.variables.environment = setup.environment
        context.variables.runtime = setup.runtime
        context.variables.processEnv = setup.processEnv
        var plan = try WebSocketPlan.make(file, context: context)
        // The collection's cookies, as an HTTP request to the same host gets them.
        if plan.header("Cookie") == nil, var http = URLComponents(url: plan.url, resolvingAgainstBaseURL: false) {
            http.scheme = plan.url.scheme == "wss" ? "https" : "http"
            if let address = http.url, let cookie = client(for: setup.collectionRoot).cookieHeader(for: address) {
                plan.headers.append(("Cookie", cookie))
            }
        }
        return plan
    }

    /// The question a person's Connect is asked first, if any: every
    /// connection to production.
    package func webSocketQuestion(_ file: BruFile, at url: URL) -> (WriteConfirmation, environment: String)? {
        guard file.isWebSocket, let target = productionEnvironment(for: url) else { return nil }
        let question = APIEnvironmentClass.webSocketQuestion(
            url: file.url, request: file.name.isEmpty ? url.deletingPathExtension().lastPathComponent : file.name, environment: target.environment,
            collection: target.collection.name)
        return (question, target.environment)
    }

    /// Opens the request's socket: on production only once it is
    /// confirmed, the environment's name typed.
    package func connectWebSocket(_ file: BruFile, at url: URL) {
        guard let (question, environment) = webSocketQuestion(file, at: url) else { return dispatchWebSocket(file, at: url) }
        guard let confirm = actions?.confirm else { return NSSound.beep() }
        confirm(question) { [weak self] typed in
            guard DestructiveKeys.arms(typed, name: environment) else { return NSSound.beep() }
            self?.dispatchWebSocket(file, at: url, environment: .named(environment))
        }
    }

    private func dispatchWebSocket(_ file: BruFile, at url: URL, environment: EnvironmentChoice = .panel) {
        let session = webSocket(for: url)
        do {
            let plan = try webSocketPlan(file, at: url, environment: environment)
            let collection = collection(containing: url)
            session.connect(plan, options: requestOptions(for: file, collection: collection?.root))
        } catch {
            session.fail(error.localizedDescription)
        }
    }

    /// Sends the message at `index` of `file`, its variables filled in as
    /// they are now.
    package func sendWebSocketMessage(_ file: BruFile, index: Int, at url: URL) {
        let session = webSocket(for: url)
        do {
            let plan = try webSocketPlan(file, at: url)
            guard plan.messages.indices.contains(index) else { return }
            session.send(plan.messages[index].content)
        } catch {
            session.note(error.localizedDescription)
        }
    }

    package func disconnectWebSocket(_ url: URL) {
        webSockets[Self.key(url)]?.disconnect()
    }

    /// Its tab closed: the socket closed and the transcript let go.
    package func closeWebSocket(_ url: URL) {
        let key = Self.key(url)
        webSockets[key]?.disconnect()
        webSockets[key] = nil
    }
}

extension APIWebSocketSession {
    /// Never opened: why, in the transcript and the status line.
    package func fail(_ message: String) {
        state = .closed(message)
        append(.error, message)
    }

    /// Something to say that changes nothing of the socket.
    package func note(_ message: String) { append(.error, message) }
}
