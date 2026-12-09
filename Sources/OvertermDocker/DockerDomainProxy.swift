import Foundation
import NIOCore
import NIOPosix
import NIOSSL
import NIOTLS

/// The containers' names, served: a reverse proxy on this Mac's loopback
/// only — 127.0.0.1, and ::1 at the same port, since macOS resolves
/// `*.localhost` to ::1 first — never 0.0.0.0. A request goes by its Host
/// (and, over TLS, its SNI, which must agree) to the published port its name
/// routes to (`DockerDomainRoute`); after the request's head the bytes are
/// relayed both ways untouched, so streaming, server-sent events and
/// WebSockets pass. HTTPS terminates here with a leaf the authority mints
/// for the name, in memory, once a week; the container is spoken to in
/// plain HTTP. Started and stopped by `DockerDomains`, and at quit.
package final class DockerDomainProxy: @unchecked Sendable {
    package enum Scheme: String, Sendable, Equatable { case http, https }

    package let scheme: Scheme
    private let lock = NSLock()
    private var routes: [String: DockerDomainRoute] = [:]
    private let ca: DockerDomainCA?
    private var contexts: [String: (context: NIOSSLContext, leaf: DockerDomainLeaf)] = [:]
    private var listeners: [Channel] = []
    private var connections: [ObjectIdentifier: Channel] = [:]
    private var boundPort = 0
    private var addresses: [String] = []
    private var problem: String?

    /// How many leaves are kept: past it, all are made again as asked.
    package static let leafLimit = 256
    /// A request's head past this is refused (431).
    package static let headLimit = 32 * 1024

    /// `ca` is needed for HTTPS.
    package init(scheme: Scheme, ca: DockerDomainCA?) {
        self.scheme = scheme
        self.ca = ca
    }

    private func locked<T>(_ body: () throws -> T) rethrows -> T {
        lock.lock()
        defer { lock.unlock() }
        return try body()
    }

    /// The port it listens on; 0 while stopped.
    package var port: Int { locked { boundPort } }
    /// The addresses it is bound to, as the sockets say.
    package var boundAddresses: [String] { locked { addresses } }
    package var isRunning: Bool { locked { !listeners.isEmpty } }
    /// What went wrong with ::1 while 127.0.0.1 listens.
    package var warning: String? { locked { problem } }
    package var openConnections: Int { locked { connections.count } }

    package func setRoutes(_ list: [DockerDomainRoute]) {
        let table = Dictionary(list.map { ($0.host, $0) }, uniquingKeysWith: { first, _ in first })
        locked { routes = table }
    }

    package func route(for host: String) -> DockerDomainRoute? { locked { routes[host] } }
    package var hosts: [String] { locked { routes.keys.sorted() } }

    // MARK: Listening

    /// Listens on 127.0.0.1 at `port` (0: one of the system's), then on ::1
    /// at the same one; returns it. Throws when 127.0.0.1's is taken.
    @discardableResult
    package func start(port: Int) throws -> Int {
        if isRunning { return self.port }
        let v4 = try bootstrap().bind(host: "127.0.0.1", port: port).wait()
        let actual = v4.localAddress?.port ?? port
        var bound = [v4]
        var said: String?
        do {
            bound.append(try bootstrap().bind(host: "::1", port: actual).wait())
        } catch {
            // Clients try ::1 first: whatever holds it there is reached in
            // Overterm's place.
            said = "::1 port \(actual) is held by another program: a browser that tries ::1 first may reach it instead"
        }
        let names = bound.compactMap { $0.localAddress?.ipAddress }
        locked {
            listeners = bound
            boundPort = actual
            addresses = names
            problem = said
        }
        return actual
    }

    /// Stops listening and closes every connection it relays.
    package func stop() {
        let (open, live) = locked { () -> ([Channel], [Channel]) in
            defer {
                listeners = []
                connections = [:]
                boundPort = 0
                addresses = []
            }
            return (listeners, Array(connections.values))
        }
        for channel in open { try? channel.close().wait() }
        for channel in live { channel.close(promise: nil) }
    }

    private func bootstrap() -> ServerBootstrap {
        ServerBootstrap(group: MultiThreadedEventLoopGroup.singleton)
            .serverChannelOption(.socketOption(.so_reuseaddr), value: 1)
            .childChannelInitializer { [self] channel in
                channel.eventLoop.makeCompletedFuture {
                    self.track(channel)
                    switch self.scheme {
                    case .http:
                        try channel.pipeline.syncOperations.addHandler(DockerDomainRouter(proxy: self, scheme: .http, sni: nil))
                    case .https:
                        try channel.pipeline.syncOperations.addHandler(ByteToMessageHandler(SNIHandler { result in self.secure(channel, result) }))
                    }
                }
            }
    }

    private func track(_ channel: Channel) {
        let key = ObjectIdentifier(channel)
        locked { connections[key] = channel }
        channel.closeFuture.whenComplete { [weak self] _ in self?.locked { _ = self?.connections.removeValue(forKey: key) } }
    }

    /// The ClientHello's name: TLS with its own leaf, then the router held
    /// to that name. No name, or one outside `.localhost`, is closed.
    private func secure(_ channel: Channel, _ result: SNIResult) -> EventLoopFuture<Void> {
        guard case .hostname(let name) = result, let host = DockerDomainNames.hostKey(name), DockerDomainNames.isLocalName(host),
            let tls = try? context(for: host)
        else { return channel.close() }
        return channel.eventLoop.makeCompletedFuture {
            try channel.pipeline.syncOperations.addHandler(NIOSSLServerHandler(context: tls))
            try channel.pipeline.syncOperations.addHandler(DockerDomainRouter(proxy: self, scheme: .https, sni: host))
        }
    }

    /// A name's TLS context: its leaf minted by the authority, kept a week.
    package func context(for host: String) throws -> NIOSSLContext {
        if let kept = locked({ contexts[host] }), kept.leaf.isFresh() { return kept.context }
        guard let ca else { throw DockerDomainProxyError.noAuthority }
        let leaf = try ca.leaf(for: host)
        var configuration = TLSConfiguration.makeServerConfiguration(
            certificateChain: [
                .certificate(try NIOSSLCertificate(bytes: Array(leaf.certificate), format: .der)),
                .certificate(try NIOSSLCertificate(bytes: Array(ca.certificate), format: .der)),
            ],
            privateKey: .privateKey(try NIOSSLPrivateKey(bytes: Array(leaf.key.pemRepresentation.utf8), format: .pem)))
        configuration.minimumTLSVersion = .tlsv12
        configuration.applicationProtocols = ["http/1.1"]
        let made = try NIOSSLContext(configuration: configuration)
        locked {
            if contexts.count >= Self.leafLimit { contexts = [:] }
            contexts[host] = (made, leaf)
        }
        return made
    }

    /// What a name that routes nowhere is answered.
    package func unknownAnswer(for host: String?) -> String {
        let names = hosts
        var text = host.map { "No running container is named \($0)." } ?? "The request named no host."
        text += names.isEmpty ? "\nNo container has a name now." : "\nThe names Overterm serves now:\n" + names.map { "  \($0)" }.joined(separator: "\n")
        return text + "\n"
    }
}

package enum DockerDomainProxyError: Error, LocalizedError {
    case noAuthority

    package var errorDescription: String? { "Overterm's certificate authority isn't there: HTTPS names can't be served." }
}

/// A connection's first request head: which name, so which port; then the
/// bytes relayed both ways (`DockerDomainGlue`) and this handler gone.
final class DockerDomainRouter: ChannelInboundHandler, RemovableChannelHandler, @unchecked Sendable {
    typealias InboundIn = ByteBuffer
    typealias OutboundOut = ByteBuffer

    private enum State { case reading, connecting, relaying }

    private let proxy: DockerDomainProxy
    private let scheme: DockerDomainProxy.Scheme
    private let sni: String?
    private var buffer: ByteBuffer?
    private var state = State.reading

    init(proxy: DockerDomainProxy, scheme: DockerDomainProxy.Scheme, sni: String?) {
        self.proxy = proxy
        self.scheme = scheme
        self.sni = sni
    }

    func channelRead(context: ChannelHandlerContext, data: NIOAny) {
        var incoming = unwrapInboundIn(data)
        if buffer == nil {
            buffer = incoming
        } else {
            buffer?.writeBuffer(&incoming)
        }
        guard state == .reading, let held = buffer else { return }
        guard let head = Self.head(held) else {
            if held.readableBytes > DockerDomainProxy.headLimit { answer(context, 431, "Request Header Fields Too Large", "The request's head is too long.\n") }
            return
        }
        let host = Self.host(in: head).flatMap(DockerDomainNames.hostKey)
        if let sni, host != sni {
            return answer(context, 421, "Misdirected Request", "This connection is for \(sni), not \(host ?? "no host").\n")
        }
        guard let host, let route = proxy.route(for: host) else {
            return answer(context, 404, "Not Found", proxy.unknownAnswer(for: host))
        }
        state = .connecting
        _ = context.channel.setOption(ChannelOptions.autoRead, value: false)
        let bound = NIOLoopBound(context, eventLoop: context.eventLoop)
        let address: SocketAddress
        do {
            address = try SocketAddress(ipAddress: route.address, port: route.port)
        } catch {
            return answer(context, 502, "Bad Gateway", "\(host) goes to \(route.address):\(route.port), which isn't an address.\n")
        }
        ClientBootstrap(group: context.eventLoop)
            .connectTimeout(.seconds(5))
            .connect(to: address)
            .whenComplete { result in
                let context = bound.value
                switch result {
                case .failure:
                    self.answer(
                        context, 502, "Bad Gateway",
                        "\(host) goes to \(route.containerName)'s port \(route.containerPort), published on \(route.address):\(route.port) — nothing answered there.\n"
                    )
                case .success(let upstream):
                    self.relay(context, upstream)
                }
            }
    }

    private func relay(_ context: ChannelHandlerContext, _ upstream: Channel) {
        guard context.channel.isActive else {
            upstream.close(promise: nil)
            return
        }
        let (mine, theirs) = DockerDomainGlue.pair()
        do {
            try context.pipeline.syncOperations.addHandler(mine)
            try upstream.pipeline.syncOperations.addHandler(theirs)
        } catch {
            upstream.close(promise: nil)
            context.close(promise: nil)
            return
        }
        if let held = buffer, held.readableBytes > 0 { upstream.writeAndFlush(held, promise: nil) }
        buffer = nil
        state = .relaying
        context.pipeline.syncOperations.removeHandler(context: context, promise: nil)
        _ = context.channel.setOption(ChannelOptions.autoRead, value: true)
    }

    private func answer(_ context: ChannelHandlerContext, _ status: Int, _ reason: String, _ text: String) {
        state = .relaying
        buffer = nil
        let body = Array(text.utf8)
        let head = "HTTP/1.1 \(status) \(reason)\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: \(body.count)\r\nConnection: close\r\n\r\n"
        let channel = context.channel
        context.writeAndFlush(wrapOutboundOut(ByteBuffer(bytes: Array(head.utf8) + body))).whenComplete { _ in channel.close(promise: nil) }
    }

    func channelInactive(context: ChannelHandlerContext) {
        buffer = nil
        context.fireChannelInactive()
    }

    func errorCaught(context: ChannelHandlerContext, error: Error) {
        context.close(promise: nil)
    }

    /// The head's text, once all of it is in: up to the blank line.
    static func head(_ buffer: ByteBuffer) -> String? {
        let bytes = buffer.readableBytesView
        guard bytes.count >= 4 else { return nil }
        var index = bytes.startIndex
        let last = bytes.index(bytes.endIndex, offsetBy: -3)
        while index < last {
            if bytes[index] == 13, bytes[index + 1] == 10, bytes[index + 2] == 13, bytes[index + 3] == 10 {
                return String(decoding: bytes[bytes.startIndex..<index], as: UTF8.self)
            }
            index += 1
        }
        return nil
    }

    /// The Host header's value (HTTP/1.1 requires one).
    static func host(in head: String) -> String? {
        for line in head.split(separator: "\r\n").dropFirst() {
            guard let colon = line.firstIndex(of: ":") else { continue }
            if line[..<colon].trimmingCharacters(in: .whitespaces).lowercased() == "host" {
                return String(line[line.index(after: colon)...]).trimmingCharacters(in: .whitespaces)
            }
        }
        return nil
    }
}

/// One side of a relayed connection, paired with the other's: what one
/// reads the other writes, read only while the other can take it, and a
/// close passed on once what was written has gone.
final class DockerDomainGlue: ChannelDuplexHandler, @unchecked Sendable {
    typealias InboundIn = NIOAny
    typealias OutboundIn = NIOAny
    typealias OutboundOut = NIOAny

    private var partner: DockerDomainGlue?
    private var context: ChannelHandlerContext?
    private var pendingRead = false

    static func pair() -> (DockerDomainGlue, DockerDomainGlue) {
        let first = DockerDomainGlue()
        let second = DockerDomainGlue()
        first.partner = second
        second.partner = first
        return (first, second)
    }

    func handlerAdded(context: ChannelHandlerContext) { self.context = context }

    func handlerRemoved(context: ChannelHandlerContext) {
        self.context = nil
        partner = nil
    }

    func channelRead(context: ChannelHandlerContext, data: NIOAny) { partner?.partnerWrite(data) }

    func channelReadComplete(context: ChannelHandlerContext) { partner?.partnerFlush() }

    func channelInactive(context: ChannelHandlerContext) {
        partner?.partnerClose()
        context.fireChannelInactive()
    }

    func errorCaught(context: ChannelHandlerContext, error: Error) {
        partner?.partnerClose()
        context.close(promise: nil)
    }

    func channelWritabilityChanged(context: ChannelHandlerContext) {
        if context.channel.isWritable { partner?.partnerBecameWritable() }
        context.fireChannelWritabilityChanged()
    }

    func read(context: ChannelHandlerContext) {
        if partner?.partnerWritable ?? false {
            context.read()
        } else {
            pendingRead = true
        }
    }

    private func partnerWrite(_ data: NIOAny) { context?.write(data, promise: nil) }
    private func partnerFlush() { context?.flush() }
    private var partnerWritable: Bool { context?.channel.isWritable ?? false }

    private func partnerBecameWritable() {
        guard pendingRead else { return }
        pendingRead = false
        context?.read()
    }

    /// Closed after the writes before it: an empty write completes once
    /// they have gone.
    private func partnerClose() {
        guard let context else { return }
        let channel = context.channel
        context.writeAndFlush(NIOAny(ByteBuffer())).whenComplete { _ in channel.close(promise: nil) }
    }
}
