import Foundation

/// A WebSocket request as it is opened: the URL, headers and auth as an
/// HTTP request's plan makes them (`APIRequestPlan`) — the collection's
/// and folders' headers, the request's, its auth, every `{{variable}}`
/// filled in — the scheme `ws`/`wss`, and its messages filled the same way.
/// Pure: nothing is opened.
package struct WebSocketPlan: Sendable {
    package var url: URL
    package var headers: [(name: String, value: String)]
    package var messages: [BruFile.WebSocketMessage]
    /// A ping this often while connected; nil for none.
    package var keepAlive: TimeInterval?

    package func header(_ name: String) -> String? {
        headers.last { $0.name.caseInsensitiveCompare(name) == .orderedSame }?.value
    }

    package struct Problem: LocalizedError, Equatable {
        package let message: String
        package var errorDescription: String? { message }
    }

    package static func make(_ file: BruFile, context: APIRequestPlan.Context) throws -> WebSocketPlan {
        guard !file.url.trimmingCharacters(in: .whitespaces).isEmpty else { throw Problem(message: "Type the server's address first: ws:// or wss://.") }
        let plan = try APIRequestPlan.make(file, context: context)
        guard var components = URLComponents(url: plan.url, resolvingAgainstBaseURL: false) else {
            throw APIRequestPlan.Problem.badURL(plan.url.absoluteString)
        }
        // An address typed without a scheme came back http://; http(s)
        // is upgraded as Bruno's client does.
        switch components.scheme?.lowercased() {
        case "ws", "http": components.scheme = "ws"
        case "wss", "https": components.scheme = "wss"
        default: throw Problem(message: "A WebSocket address starts with ws:// or wss:// — “\(plan.url.absoluteString)” doesn't.")
        }
        guard let url = components.url else { throw APIRequestPlan.Problem.badURL(plan.url.absoluteString) }
        let variables = APIRequestPlan.variables(file, context: context)
        let messages = file.webSocketMessages.map { message in
            var filled = message
            filled.content = variables.interpolate(message.content)
            return filled
        }
        // Bruno's settings name no body for the handshake; a Content-Type
        // left over from the request's body mode means nothing here.
        let headers = plan.headers.filter { $0.name.caseInsensitiveCompare("Content-Type") != .orderedSame }
        return WebSocketPlan(url: url, headers: headers, messages: messages, keepAlive: file.keepAliveInterval.map { TimeInterval($0) / 1000 })
    }
}

/// One WebSocket, opened with URLSessionWebSocketTask: the handshake with
/// the plan's headers, then every message that comes told as it comes,
/// text frames sent, pings when the request asks for them. Its own
/// URLSession, for the request's certificate options; nothing of what
/// goes over it is logged.
///
/// Called on the session's queue, never the main actor's — so nothing here
/// is main-actor isolated (CLAUDE.md).
package final class APIWebSocketConnection: NSObject, URLSessionWebSocketDelegate, @unchecked Sendable {
    package enum Event: Equatable, Sendable {
        /// The handshake answered: the subprotocol the server picked, its
        /// status and headers.
        case opened(subprotocol: String?, status: Int?, headers: [String])
        /// A text frame; a binary one as its size (`bytes`) and its text if it is UTF-8.
        case received(String, bytes: Int?)
        /// Closed by either side: the close code and reason.
        case closed(code: Int, reason: String)
        /// Never opened, or broken: why.
        case failed(String)
    }

    private let plan: WebSocketPlan
    private let options: APIClient.Options
    private let onEvent: @Sendable (Event) -> Void
    private let lock = NSLock()
    private var session: URLSession?
    private var task: URLSessionWebSocketTask?
    private var opened = false
    private var ended = false
    private var pinger: DispatchSourceTimer?

    package init(plan: WebSocketPlan, options: APIClient.Options, onEvent: @escaping @Sendable (Event) -> Void) {
        self.plan = plan
        self.options = options
        self.onEvent = onEvent
    }

    deinit {
        pinger?.cancel()
        task?.cancel(with: .goingAway, reason: nil)
        session?.invalidateAndCancel()
    }

    /// Opens it; `onEvent` hears how it went. The handshake has the
    /// request's timeout; once open, it stays open however quiet it is.
    package func connect() {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        configuration.urlCache = nil
        configuration.httpCookieStorage = nil
        // A quiet socket isn't a stalled request: the handshake's own
        // timeout is kept here, not by the session.
        configuration.timeoutIntervalForRequest = 7 * 24 * 3600
        configuration.timeoutIntervalForResource = 7 * 24 * 3600
        configuration.httpAdditionalHeaders = [
            "User-Agent": "Overterm/\(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev")"
        ]
        let session = URLSession(configuration: configuration, delegate: self, delegateQueue: nil)
        var request = URLRequest(url: plan.url, timeoutInterval: 7 * 24 * 3600)
        var protocols: [String] = []
        for header in plan.headers {
            // Subprotocols go through the task, as URLSession wants them.
            if header.name.caseInsensitiveCompare("Sec-WebSocket-Protocol") == .orderedSame {
                protocols += header.value.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
                continue
            }
            request.setValue(header.value, forHTTPHeaderField: header.name)
        }
        if !protocols.isEmpty { request.setValue(protocols.joined(separator: ", "), forHTTPHeaderField: "Sec-WebSocket-Protocol") }
        let task = session.webSocketTask(with: request)
        task.maximumMessageSize = 16 << 20
        lock.withLock {
            self.session = session
            self.task = task
        }
        task.resume()
        let timeout = options.timeout
        DispatchQueue.global().asyncAfter(deadline: .now() + timeout) { [weak self] in
            guard let self, !self.lock.withLock({ self.opened || self.ended }) else { return }
            self.finish(.failed("No answer to the handshake within \(Int(timeout)) s — the request's timeout."))
            task.cancel()
        }
    }

    /// Sends one text frame.
    package func send(_ text: String) async throws {
        guard let task = lock.withLock({ opened && !ended ? self.task : nil }) else {
            throw WebSocketPlan.Problem(message: "Not connected.")
        }
        try await task.send(.string(text))
    }

    /// Closes it, normally: 1000, and the session let go.
    package func close() {
        let task = lock.withLock { self.task }
        task?.cancel(with: .normalClosure, reason: nil)
        finish(.closed(code: 1000, reason: "Disconnected"))
    }

    // MARK: The task's life

    private func receiveNext(_ task: URLSessionWebSocketTask) {
        task.receive { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(.string(let text)):
                self.tell(.received(text, bytes: nil))
                self.receiveNext(task)
            case .success(.data(let data)):
                self.tell(.received(String(data: data, encoding: .utf8) ?? "", bytes: data.count))
                self.receiveNext(task)
            case .success:
                self.receiveNext(task)
            case .failure(let error):
                // The close itself is told by didCloseWith; anything else broke it.
                if task.closeCode != .invalid {
                    self.finish(.closed(code: task.closeCode.rawValue, reason: task.closeReason.flatMap { String(data: $0, encoding: .utf8) } ?? ""))
                } else {
                    self.finish(.failed(Self.describe(error, response: task.response)))
                }
            }
        }
    }

    private func tell(_ event: Event) {
        guard !lock.withLock({ ended }) else { return }
        onEvent(event)
    }

    /// The one end it has: told once, the session let go.
    private func finish(_ event: Event) {
        let (session, pinger) = lock.withLock { () -> (URLSession?, DispatchSourceTimer?) in
            guard !ended else { return (nil, nil) }
            ended = true
            defer {
                self.session = nil
                self.pinger = nil
            }
            return (self.session, self.pinger)
        }
        guard let session else { return }
        pinger?.cancel()
        session.invalidateAndCancel()
        onEvent(event)
    }

    private func startPings(_ task: URLSessionWebSocketTask) {
        guard let every = plan.keepAlive else { return }
        let timer = DispatchSource.makeTimerSource(queue: .global())
        timer.schedule(deadline: .now() + every, repeating: every)
        timer.setEventHandler { task.sendPing { _ in } }
        lock.withLock { pinger = timer }
        timer.resume()
    }

    package static func describe(_ error: Error, response: URLResponse?) -> String {
        if let http = response as? HTTPURLResponse, http.statusCode != 101 {
            return "The server answered the handshake \(http.statusCode) \(HTTPURLResponse.localizedString(forStatusCode: http.statusCode))."
        }
        return error.localizedDescription
    }

    // MARK: URLSessionWebSocketDelegate

    package func urlSession(_ session: URLSession, webSocketTask: URLSessionWebSocketTask, didOpenWithProtocol subprotocol: String?) {
        let fresh = lock.withLock { () -> Bool in
            guard !ended, !opened else { return false }
            opened = true
            return true
        }
        guard fresh else { return }
        let http = webSocketTask.response as? HTTPURLResponse
        let headers = (http?.allHeaderFields ?? [:]).compactMap { key, value -> String? in (key as? String).map { "\($0): \(value)" } }.sorted {
            $0.lowercased() < $1.lowercased()
        }
        onEvent(.opened(subprotocol: subprotocol, status: http?.statusCode, headers: headers))
        startPings(webSocketTask)
        receiveNext(webSocketTask)
    }

    package func urlSession(
        _ session: URLSession, webSocketTask: URLSessionWebSocketTask, didCloseWith closeCode: URLSessionWebSocketTask.CloseCode, reason: Data?
    ) {
        finish(.closed(code: closeCode.rawValue, reason: reason.flatMap { String(data: $0, encoding: .utf8) } ?? ""))
    }

    package func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let error else { return }
        finish(.failed(Self.describe(error, response: task.response)))
    }

    package func urlSession(
        _ session: URLSession, task: URLSessionTask, didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        if options.trusts(challenge.protectionSpace.host), challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
            let trust = challenge.protectionSpace.serverTrust
        {
            completionHandler(.useCredential, URLCredential(trust: trust))
        } else {
            completionHandler(.performDefaultHandling, nil)
        }
    }
}
