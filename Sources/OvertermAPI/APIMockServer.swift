import Foundation
import NIOCore
import NIOHTTP1
import NIOPosix

/// A collection's mock, served: HTTP/1.1 on 127.0.0.1 only — never
/// 0.0.0.0, nothing on the network reaches it — at a port of the system's
/// unless one is asked for. What it answers is `APIMock.answer`'s; it keeps
/// a log of what it was sent and what it chose. Stopped by its owner (the
/// window's API client, when the window closes) and, whatever is left, at
/// quit (`stopAll`).
package final class APIMockServer: @unchecked Sendable {
    /// One request, as the log lists it.
    package struct LogEntry: Identifiable, Equatable, Sendable {
        package var id: Int
        package var time: Date
        package var method: String
        package var target: String
        package var status: Int
        package var route: String?
        package var example: String?
        package var reason: String
        package var delay: Int
    }

    /// The address every mock listens on.
    package static let host = "127.0.0.1"
    /// The log keeps this many, newest last.
    package static let logLimit = 500
    /// A request body past this is refused (413).
    package static let bodyLimit = 10 * 1024 * 1024

    private let lock = NSLock()
    private var routes: [APIMock.Route]
    private var entries: [LogEntry] = []
    private var counter = 0
    private var channel: Channel?
    private var boundPort = 0
    private var boundHost = ""
    /// Told after each request, off the main thread.
    package var onRequest: (@Sendable (LogEntry) -> Void)? {
        get { locked { listener } }
        set { locked { listener = newValue } }
    }
    private var listener: (@Sendable (LogEntry) -> Void)?

    package init(routes: [APIMock.Route]) {
        self.routes = routes
    }

    private func locked<T>(_ body: () throws -> T) rethrows -> T {
        lock.lock()
        defer { lock.unlock() }
        return try body()
    }

    /// The port it listens on; 0 before `start` and after `stop`.
    package var port: Int { locked { boundPort } }
    /// The address it is bound to, as the socket says: 127.0.0.1.
    package var boundAddress: String { locked { boundHost } }
    package var isRunning: Bool { locked { channel != nil } }
    package var log: [LogEntry] { locked { entries } }
    package var currentRoutes: [APIMock.Route] { locked { routes } }

    /// `http://127.0.0.1:<port>`.
    package var baseURL: String { "http://\(Self.host):\(port)" }

    package func setRoutes(_ routes: [APIMock.Route]) { locked { self.routes = routes } }

    package func clearLog() { locked { entries = [] } }

    // MARK: Every mock of the app

    nonisolated(unsafe) private static var live: [ObjectIdentifier: APIMockServer] = [:]
    private static let liveLock = NSLock()

    /// Every mock still listening, stopped — at quit.
    package static func stopAll() {
        liveLock.lock()
        let all = Array(live.values)
        liveLock.unlock()
        all.forEach { $0.stop() }
    }

    package static var running: Int {
        liveLock.lock()
        defer { liveLock.unlock() }
        return live.count
    }

    // MARK: Serving

    /// Listens on 127.0.0.1 at `port` (0: one of the system's); returns it.
    @discardableResult
    package func start(port: Int = 0) throws -> Int {
        if isRunning { return self.port }
        let bound = try ServerBootstrap(group: MultiThreadedEventLoopGroup.singleton)
            .serverChannelOption(.socketOption(.so_reuseaddr), value: 1)
            .childChannelInitializer { channel in
                channel.eventLoop.makeCompletedFuture {
                    try channel.pipeline.syncOperations.configureHTTPServerPipeline(withPipeliningAssistance: true, withErrorHandling: true)
                    try channel.pipeline.syncOperations.addHandler(APIMockHandler(server: self))
                }
            }
            .bind(host: Self.host, port: port).wait()
        let actual = bound.localAddress?.port ?? 0
        let address = bound.localAddress?.ipAddress ?? ""
        locked {
            channel = bound
            boundPort = actual
            boundHost = address
        }
        Self.liveLock.lock()
        Self.live[ObjectIdentifier(self)] = self
        Self.liveLock.unlock()
        return actual
    }

    /// Stops listening; a request being answered is cut.
    package func stop() {
        let listening = locked {
            defer {
                channel = nil
                boundPort = 0
            }
            return channel
        }
        Self.liveLock.lock()
        Self.live[ObjectIdentifier(self)] = nil
        Self.liveLock.unlock()
        try? listening?.close().wait()
    }

    /// The answer to one request, logged. Called on the event loop.
    package func respond(to request: APIMock.Request) -> APIMock.Answer {
        let answer = APIMock.answer(request, routes: currentRoutes)
        let entry = locked { () -> LogEntry in
            counter += 1
            let entry = LogEntry(
                id: counter, time: Date(), method: request.method, target: request.target, status: answer.status, route: answer.route,
                example: answer.example, reason: answer.reason, delay: answer.delay)
            entries.append(entry)
            if entries.count > Self.logLimit { entries.removeFirst(entries.count - Self.logLimit) }
            return entry
        }
        onRequest?(entry)
        return answer
    }
}

private final class APIMockHandler: ChannelInboundHandler, @unchecked Sendable {
    typealias InboundIn = HTTPServerRequestPart
    typealias OutboundOut = HTTPServerResponsePart

    let server: APIMockServer
    private var head: HTTPRequestHead?
    private var body = Data()
    private var tooLarge = false

    init(server: APIMockServer) {
        self.server = server
    }

    func channelRead(context: ChannelHandlerContext, data: NIOAny) {
        switch unwrapInboundIn(data) {
        case .head(let head):
            self.head = head
            body = Data()
            tooLarge = false
        case .body(let buffer):
            if body.count + buffer.readableBytes > APIMockServer.bodyLimit {
                tooLarge = true
            } else {
                body.append(contentsOf: buffer.readableBytesView)
            }
        case .end:
            guard let head else { return }
            self.head = nil
            respond(context, head)
        }
    }

    /// RFC 9110's token: what a header's name may be.
    static func isToken(_ name: String) -> Bool {
        !name.isEmpty
            && name.unicodeScalars.allSatisfy { scalar in
                scalar.isASCII && (CharacterSet.alphanumerics.contains(scalar) || "!#$%&'*+-.^_`|~".unicodeScalars.contains(scalar))
            }
    }

    private func respond(_ context: ChannelHandlerContext, _ request: HTTPRequestHead) {
        let answer: APIMock.Answer
        if tooLarge {
            let text = Data(#"{"error": "The request's body is larger than the mock takes (10 MB)."}"#.utf8)
            answer = APIMock.Answer(
                status: 413, headers: [(name: "Content-Type", value: "application/json")], body: text, delay: 0, route: nil, example: nil,
                reason: "body too large")
        } else {
            answer = server.respond(
                to: APIMock.Request(
                    method: request.method.rawValue, target: request.uri, headers: request.headers.map { (name: $0.name, value: $0.value) }, body: body))
        }
        var head = HTTPResponseHead(version: request.version, status: HTTPResponseStatus(statusCode: answer.status))
        // A header an example holds that HTTP can't carry (a space in its
        // name, a newline in its value) is left out: NIO refuses the whole
        // answer for one.
        for header in answer.headers
        where !["content-length", "connection", "transfer-encoding"].contains(header.name.lowercased()) && Self.isToken(header.name)
            && !header.value.contains(where: { $0 == "\r" || $0 == "\n" })
        {
            head.headers.add(name: header.name, value: header.value)
        }
        head.headers.add(name: "Content-Length", value: "\(answer.body.count)")
        let keepAlive = request.isKeepAlive
        if !keepAlive { head.headers.add(name: "Connection", value: "close") }
        let channel = context.channel
        let parts: [HTTPServerResponsePart] =
            [.head(head)] + (answer.body.isEmpty ? [] : [.body(.byteBuffer(ByteBuffer(bytes: answer.body)))]) + [.end(nil)]
        let send: @Sendable () -> Void = {
            for part in parts.dropLast() { channel.write(part, promise: nil) }
            channel.writeAndFlush(parts.last!).whenComplete { result in
                // A failed write leaves no answer to wait for: closed.
                if case .failure = result { return channel.close(promise: nil) }
                if !keepAlive { channel.close(promise: nil) }
            }
        }
        if answer.delay > 0 {
            context.eventLoop.scheduleTask(in: .milliseconds(Int64(answer.delay))) { send() }
        } else {
            send()
        }
    }
}
