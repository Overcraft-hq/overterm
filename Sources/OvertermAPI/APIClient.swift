import Foundation

/// What came back: status, headers in their order, the body's bytes, and
/// where the time went.
package struct APIResponse: Equatable, Sendable {
    package var status: Int
    package var headers: [Header]
    /// Setting it formats it again (`display`): where it is set — the
    /// client, a post-response script — is off the main thread, so a large
    /// body is never parsed while the view draws.
    package var body: Data {
        didSet { (display, rawDisplay, isJSON) = Self.format(body) }
    }
    /// From the request leaving to the last byte, in milliseconds.
    package var duration: Double
    package var url: URL?
    package var timeline: Timeline?
    /// The body as the response pane shows it: JSON indented, else its
    /// text; past `displayLimit`, cut there.
    package private(set) var display: String = ""
    /// The body as sent, cut the same way.
    package private(set) var rawDisplay: String = ""
    package private(set) var isJSON = false
    /// An event stream's events as they came (API-G11); nil for any other
    /// body.
    package var events: [APIStreamEvent]?
    /// Milliseconds from the request leaving to its first event.
    package var firstEvent: Double?
    /// Why the stream ended before the server closed it — "Stopped", a
    /// timeout, a dropped connection —; nil when the server ended it.
    package var streamEnd: String?
    /// The `Cookie` header the session added from the collection's cookies
    /// (API-G6), for the timeline; nil when it added none.
    package var sentCookie: String?

    package init(
        status: Int, headers: [Header], body: Data, duration: Double, url: URL? = nil, timeline: Timeline? = nil, events: [APIStreamEvent]? = nil,
        firstEvent: Double? = nil, streamEnd: String? = nil
    ) {
        self.status = status
        self.headers = headers
        self.body = body
        self.duration = duration
        self.url = url
        self.timeline = timeline
        self.events = events
        self.firstEvent = firstEvent
        self.streamEnd = streamEnd
        (display, rawDisplay, isJSON) = Self.format(body)
    }

    /// What the pane shows of a body at most; Copy takes all of it.
    package static let displayLimit = 4_000_000

    package static func format(_ body: Data) -> (shown: String, raw: String, isJSON: Bool) {
        let text = String(decoding: body, as: UTF8.self)
        let isJSON = !body.isEmpty && (try? JSONSerialization.jsonObject(with: body, options: [.fragmentsAllowed])) != nil
        func cut(_ text: String) -> String {
            guard text.utf8.count > displayLimit else { return text }
            let head = String(text.utf8.prefix(displayLimit)) ?? String(text.prefix(displayLimit / 4))
            return head + "\n\n… \(formatSize(body.count)) in all — Copy takes the whole body."
        }
        return (cut(isJSON ? indentJSON(text) : text), cut(text), isJSON)
    }

    package struct Header: Equatable, Hashable, Sendable {
        package var name: String
        package var value: String
    }

    /// Milliseconds spent in each phase, where the system measured it (a
    /// reused connection has no DNS, connect or TLS).
    package struct Timeline: Equatable, Sendable {
        package var dns: Double?
        package var connect: Double?
        package var tls: Double?
        package var firstByte: Double?
        package var download: Double?
        package var redirects: Int
        package var protocolName: String?
        package var remoteAddress: String?
    }

    /// The reason phrase, as RFC 9110 words it — not Foundation's, which
    /// calls 200 "no error".
    package var statusText: String { Self.reasons[status] ?? HTTPURLResponse.localizedString(forStatusCode: status).capitalized }

    package static let reasons: [Int: String] = [
        100: "Continue", 101: "Switching Protocols", 200: "OK", 201: "Created", 202: "Accepted", 203: "Non-Authoritative Information",
        204: "No Content", 205: "Reset Content", 206: "Partial Content", 300: "Multiple Choices", 301: "Moved Permanently", 302: "Found",
        303: "See Other", 304: "Not Modified", 307: "Temporary Redirect", 308: "Permanent Redirect", 400: "Bad Request", 401: "Unauthorized",
        402: "Payment Required", 403: "Forbidden", 404: "Not Found", 405: "Method Not Allowed", 406: "Not Acceptable", 408: "Request Timeout",
        409: "Conflict", 410: "Gone", 411: "Length Required", 412: "Precondition Failed", 413: "Content Too Large", 414: "URI Too Long",
        415: "Unsupported Media Type", 416: "Range Not Satisfiable", 418: "I'm a teapot", 422: "Unprocessable Content", 423: "Locked",
        425: "Too Early", 426: "Upgrade Required", 428: "Precondition Required", 429: "Too Many Requests",
        431: "Request Header Fields Too Large", 451: "Unavailable For Legal Reasons", 500: "Internal Server Error", 501: "Not Implemented",
        502: "Bad Gateway", 503: "Service Unavailable", 504: "Gateway Timeout", 505: "HTTP Version Not Supported",
    ]

    package func header(_ name: String) -> String? {
        headers.first { $0.name.caseInsensitiveCompare(name) == .orderedSame }?.value
    }

    package var contentType: String { header("Content-Type")?.lowercased() ?? "" }

    package var text: String { String(decoding: body, as: UTF8.self) }

    /// The body as JSON, when it is JSON.
    package var json: Any? {
        guard !body.isEmpty else { return nil }
        return try? JSONSerialization.jsonObject(with: body, options: [.fragmentsAllowed])
    }

    /// The body as a person reads it: JSON indented — its keys in the order
    /// the server sent them, nothing in it re-encoded — anything else as it
    /// came. Formatted anew: for the whole of a large body (Copy).
    package var prettyText: String { isJSON ? Self.indentJSON(text) : text }

    /// Re-indents JSON text by two spaces, touching only the whitespace
    /// between tokens: parsing it into a dictionary loses its key order.
    package static func indentJSON(_ text: String) -> String {
        var out = ""
        out.reserveCapacity(text.utf8.count + text.utf8.count / 4)
        var depth = 0
        var inString = false
        var escaped = false
        var pendingNewline = false
        func newline() {
            out.append("\n")
            out.append(String(repeating: "  ", count: depth))
        }
        for char in text {
            if inString {
                out.append(char)
                if escaped {
                    escaped = false
                } else if char == "\\" {
                    escaped = true
                } else if char == "\"" {
                    inString = false
                }
                continue
            }
            if char.isWhitespace { continue }
            if pendingNewline {
                pendingNewline = false
                if char == "}" || char == "]" {
                    // An empty object or array stays {} or [].
                    depth -= 1
                    out.append(char)
                    continue
                }
                newline()
            }
            switch char {
            case "{", "[":
                out.append(char)
                depth += 1
                pendingNewline = true
            case "}", "]":
                depth = max(0, depth - 1)
                newline()
                out.append(char)
            case ",":
                out.append(char)
                newline()
            case ":":
                out.append(": ")
            case "\"":
                inString = true
                out.append(char)
            default:
                out.append(char)
            }
        }
        return out
    }

    /// Size on the wire, as the body counts it.
    package var size: Int { body.count }

    package static func formatSize(_ bytes: Int) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)
    }

    package static func formatDuration(_ milliseconds: Double) -> String {
        milliseconds >= 1000 ? String(format: "%.2f s", milliseconds / 1000) : String(format: "%.0f ms", milliseconds)
    }
}

/// Sends plans. One per collection, so its cookies stay together while the
/// app runs (Bruno keeps a cookie jar the same way) and no other
/// collection, nor Safari, sees them.
package final class APIClient: Sendable {
    package struct Options: Equatable, Sendable {
        package var timeout: TimeInterval = 30
        package var followRedirects = true
        package var verifyTLS = true
        /// Hosts whose certificates aren't checked though `verifyTLS` is on:
        /// the collection's own exceptions (APITLSExceptions), lowercased.
        package var unverifiedHosts: Set<String> = []

        package init(timeout: TimeInterval = 30, followRedirects: Bool = true, verifyTLS: Bool = true, unverifiedHosts: Set<String> = []) {
            self.timeout = timeout
            self.followRedirects = followRedirects
            self.verifyTLS = verifyTLS
            self.unverifiedHosts = unverifiedHosts
        }

        /// Whether `host`'s certificate is taken as it is.
        package func trusts(_ host: String) -> Bool { !verifyTLS || unverifiedHosts.contains(host.lowercased()) }
    }

    /// What the requests before trusted, to tell when trust was taken back.
    package struct TrustLedger: Sendable {
        private var verifyTLS = true
        private var hosts: Set<String> = []

        package init() {}

        /// Records `options`' trust; whether something trusted before — a
        /// host, or every host while Settings checked none — no longer is.
        package mutating func revokes(_ options: Options) -> Bool {
            let revoked = options.verifyTLS && (!verifyTLS || !hosts.isSubset(of: options.unverifiedHosts))
            verifyTLS = options.verifyTLS
            hosts = options.unverifiedHosts
            return revoked
        }
    }

    private let session: URLSession
    private let delegate: APISessionDelegate
    /// What earlier requests trusted, and the flush the last revocation
    /// started — kept together, behind one lock, so a request that starts
    /// while another revokes either came before it or waits for its flush.
    private struct TrustState {
        var ledger = TrustLedger()
        var flush: Task<Void, Never>?
    }
    private let trust = Locked(TrustState())

    package init() {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpCookieAcceptPolicy = .always
        configuration.httpShouldSetCookies = true
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        configuration.urlCache = nil
        configuration.httpAdditionalHeaders = ["User-Agent": "Overterm/\(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev")"]
        let delegate = APISessionDelegate()
        self.delegate = delegate
        session = URLSession(configuration: configuration, delegate: delegate, delegateQueue: nil)
    }

    deinit {
        session.invalidateAndCancel()
    }

    package var cookies: [HTTPCookie] { session.configuration.httpCookieStorage?.cookies ?? [] }

    package func clearCookies() {
        session.configuration.httpCookieStorage?.removeCookies(since: .distantPast)
    }

    package func deleteCookie(_ cookie: HTTPCookie) {
        session.configuration.httpCookieStorage?.deleteCookie(cookie)
    }

    /// The `Cookie` header the session adds to a request for `url` from
    /// what it keeps; nil when it keeps none for it.
    package func cookieHeader(for url: URL) -> String? {
        guard let cookies = session.configuration.httpCookieStorage?.cookies(for: url), !cookies.isEmpty else { return nil }
        return HTTPCookie.requestHeaderFields(with: cookies)["Cookie"]
    }

    /// Sends `plan`; cancelling the calling task cancels the request — or,
    /// once an event stream has begun, ends it with what came so far.
    /// - Parameter onEvent: each event of a `text/event-stream` response
    ///   as it comes (API-G11), on the session's thread.
    package func send(
        _ plan: APIRequestPlan, options: Options = Options(), onEvent: (@Sendable (APIStreamEvent) -> Void)? = nil
    ) async throws -> APIResponse {
        var request = URLRequest(url: plan.url, timeoutInterval: options.timeout)
        request.httpMethod = plan.method
        for header in plan.headers { request.setValue(header.value, forHTTPHeaderField: header.name) }
        request.httpBody = plan.body
        // An exception taken off (APITLSExceptions) or Settings checking
        // again: a kept-alive connection was trusted when it was made, so
        // the next request makes a new one, and its certificate is checked.
        // The cookies stay.
        // The flush is made and published with the ledger's change, under
        // the lock: every request that starts after it — this one, and any
        // other sent at the same moment to the same collection — waits for
        // it before it can reuse a connection.
        let session = self.session
        let flush = trust.withLock { state -> Task<Void, Never>? in
            if state.ledger.revokes(options) { state.flush = Task { await session.flush() } }
            return state.flush
        }
        await flush?.value
        // What the session adds from the collection's cookies, for the
        // timeline (API-G6) — unless the request sets its own.
        let sentCookie = plan.header("Cookie") == nil ? cookieHeader(for: plan.url) : nil
        let started = Date()
        let task = APITaskDelegate(options: options)
        // Read as it comes: an event stream's events are shown before it
        // ends, which may be never (API-G11); any other body is gathered.
        let (bytes, response) = try await session.bytes(for: request, delegate: task)
        let http = response as? HTTPURLResponse
        var data = Data()
        var events: [APIStreamEvent]?
        var firstEvent: Double?
        var streamEnd: String?
        if APIEventParser.isEventStream(http?.value(forHTTPHeaderField: "Content-Type") ?? "") {
            var parser = APIEventParser()
            var found: [APIStreamEvent] = []
            var line: [UInt8] = []
            func took(_ event: APIStreamEvent?) {
                guard let event else { return }
                if firstEvent == nil { firstEvent = event.at }
                found.append(event)
                onEvent?(event)
            }
            do {
                for try await byte in bytes {
                    data.append(byte)
                    guard byte == 0x0A else {
                        line.append(byte)
                        continue
                    }
                    if line.last == 0x0D { line.removeLast() }
                    took(parser.feed(String(decoding: line, as: UTF8.self), at: Date().timeIntervalSince(started) * 1000))
                    line.removeAll(keepingCapacity: true)
                }
                if !line.isEmpty { took(parser.feed(String(decoding: line, as: UTF8.self), at: Date().timeIntervalSince(started) * 1000)) }
                took(parser.finish(at: Date().timeIntervalSince(started) * 1000))
            } catch {
                // Begun, then ended here: what came is the response.
                streamEnd = Self.streamEnd(error)
            }
            events = found
        } else {
            var buffer: [UInt8] = []
            if let expected = http?.expectedContentLength, expected > 0 { buffer.reserveCapacity(Int(min(expected, 64 << 20))) }
            for try await byte in bytes { buffer.append(byte) }
            data = Data(buffer)
        }
        let duration = Date().timeIntervalSince(started) * 1000
        guard let http else {
            return APIResponse(status: 0, headers: [], body: data, duration: duration, url: response.url, timeline: task.timeline)
        }
        // allHeaderFields is a dictionary: order and case as the server sent
        // them are gone, so they are listed by name.
        let headers = http.allHeaderFields.compactMap { key, value -> APIResponse.Header? in
            guard let name = key as? String else { return nil }
            return APIResponse.Header(name: name, value: "\(value)")
        }.sorted { $0.name.lowercased() < $1.name.lowercased() }
        var answer = APIResponse(
            status: http.statusCode, headers: headers, body: data, duration: duration, url: http.url, timeline: task.timeline, events: events,
            firstEvent: firstEvent, streamEnd: streamEnd)
        answer.sentCookie = sentCookie
        return answer
    }

    /// Why a stream that had begun ended here, in a few words.
    package static func streamEnd(_ error: Error) -> String {
        if error is CancellationError { return "Stopped" }
        switch (error as? URLError)?.code {
        case .cancelled?: return "Stopped"
        case .timedOut?: return "Ended: nothing came for the request's timeout"
        default: return "Ended: \(error.localizedDescription)"
        }
    }
}

/// The session's own delegate: nothing to do but exist — every task carries
/// its options in its own delegate (APITaskDelegate).
package final class APISessionDelegate: NSObject, URLSessionDelegate, Sendable {}

/// One request's delegate: its redirect and TLS options, and the metrics
/// the system collects for it. Called on the session's queue, never the
/// main actor's — so nothing here is main-actor isolated (CLAUDE.md).
package final class APITaskDelegate: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    package let options: APIClient.Options
    private let lock = NSLock()
    private var collected: APIResponse.Timeline?

    package init(options: APIClient.Options) {
        self.options = options
    }

    package var timeline: APIResponse.Timeline? { lock.withLock { collected } }

    package func urlSession(
        _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void
    ) {
        completionHandler(options.followRedirects ? request : nil)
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

    package func urlSession(_ session: URLSession, task: URLSessionTask, didFinishCollecting metrics: URLSessionTaskMetrics) {
        guard let last = metrics.transactionMetrics.last else { return }
        func span(_ start: Date?, _ end: Date?) -> Double? {
            guard let start, let end else { return nil }
            return end.timeIntervalSince(start) * 1000
        }
        let timeline = APIResponse.Timeline(
            dns: span(last.domainLookupStartDate, last.domainLookupEndDate),
            connect: span(last.connectStartDate, last.connectEndDate),
            tls: span(last.secureConnectionStartDate, last.secureConnectionEndDate),
            firstByte: span(last.requestStartDate, last.responseStartDate),
            download: span(last.responseStartDate, last.responseEndDate),
            redirects: metrics.redirectCount, protocolName: last.networkProtocolName,
            remoteAddress: last.remoteAddress.map { address in last.remotePort.map { "\(address):\($0)" } ?? address })
        lock.withLock { collected = timeline }
    }
}

/// A value behind a lock, for a Sendable class's one mutable part.
private final class Locked<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Value

    init(_ value: Value) { self.value = value }

    func withLock<Result>(_ body: (inout Value) -> Result) -> Result {
        lock.withLock { body(&value) }
    }
}
