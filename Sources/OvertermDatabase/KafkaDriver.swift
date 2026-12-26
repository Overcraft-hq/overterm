import Foundation
import NIOCore
import NIOPosix
import NIOSSL

/// Apache Kafka over its own protocol on SwiftNIO, no client library
/// (`KafkaWire`): the bootstrap servers, then each partition's leader as
/// Metadata names it — or, through an SSH tunnel, the one address given
/// for everything (a single broker; another's advertised address can't be
/// reached that way, said). TLS from the first byte or none; SASL PLAIN or
/// SCRAM-SHA-256/512 (the connection's `authSource`), the password from the
/// keychain.
///
/// Never a consumer group of its own: PEEK fetches by offset, so nobody's
/// committed offset moves. The tree: topics (partitions below, their
/// offsets) and consumer groups (their lag). docs/architecture.md, Kafka.
package actor KafkaDriver: DatabaseDriver {
    package let config: DatabaseConnection
    private let password: String?
    /// By broker id; the bootstrap server under `bootstrapID` until
    /// Metadata says which it is.
    private var connections: [Int32: KafkaConnection] = [:]
    private var bootstrap: KafkaConnection?
    /// Opens in flight, by broker id.
    private var opening: [Int32: Task<KafkaConnection, Error>] = [:]
    private var versions: [Int16: ClosedRange<Int16>] = [:]
    package private(set) var metadata: KafkaWire.Metadata?

    /// SASL mechanisms the form offers; none is no SASL.
    package static let mechanisms = ["PLAIN", "SCRAM-SHA-256", "SCRAM-SHA-512", "OAUTHBEARER", "GSSAPI"]

    /// The connection's Schema Registry, when it names one: PEEK reads
    /// Confluent-framed values through it.
    package let registry: KafkaSchemaRegistry?
    /// mTLS: the client's key or PKCS#12 bundle and its passphrase, from
    /// the keychain.
    private let clientKey: String?
    private let clientPassphrase: String?
    /// OAUTHBEARER's tokens: fetched, kept and refreshed before they end.
    package let oauth: KafkaOAuth?

    /// The newest version of each API this may speak — the tests' way to
    /// talk to a new broker as on an old one (the classic versions); none
    /// in the app.
    private let ceilings: [KafkaWire.API: Int16]

    package init(
        _ connection: DatabaseConnection, password: String?, secrets: [DatabaseSecretKind: String] = [:], ceilings: [KafkaWire.API: Int16] = [:],
        sharing registry: KafkaSchemaRegistry? = nil
    ) {
        config = connection
        self.password = password
        self.ceilings = ceilings
        self.registry = registry ?? KafkaSchemaRegistry(connection, password: secrets[.registry])
        clientKey = secrets[.clientKey]
        clientPassphrase = secrets[.clientPassphrase]
        oauth = connection.kafkaMechanism == "OAUTHBEARER" ? KafkaOAuth(connection, secret: password) : nil
    }

    /// The version this speaks of an API with the broker it is connected to.
    package func spoken(_ api: KafkaWire.API) -> Int16? { try? version(api) }

    /// Through a tunnel: only the address given is reachable.
    private var oneAddress: Bool { config.usesTunnel }

    // MARK: Connecting

    /// The bootstrap servers: `host` may list several (`a:9092,b:9092`).
    package static func seeds(_ connection: DatabaseConnection) -> [(host: String, port: Int)] {
        let port = connection.port ?? DatabaseKind.kafka.defaultPort ?? 9092
        let seeds = connection.host.split(separator: ",").map { item -> (String, Int) in
            let (host, own) = MongoURL.split(String(item).trimmingCharacters(in: .whitespaces))
            return (host.isEmpty ? "127.0.0.1" : host, own ?? port)
        }
        return seeds.isEmpty ? [("127.0.0.1", port)] : seeds
    }

    package func connect() async throws {
        guard bootstrap == nil else { return }
        var failures: [String] = []
        for seed in Self.seeds(config) {
            do {
                let connection = try await open(seed.host, seed.port)
                bootstrap = connection
                try await refresh()
                return
            } catch let error as DatabaseError {
                await close()
                // A password refused is refused by every broker: said at once.
                if case .failed(let message, _) = error, message.hasPrefix("Authentication failed") { throw error }
                failures.append(error.localizedDescription)
            } catch {
                await close()
                failures.append(error.localizedDescription)
            }
        }
        throw DatabaseError.failed(failures.count == 1 ? failures[0] : failures.joined(separator: "\n"))
    }

    /// A socket to one broker, its versions read and signed in.
    private func open(_ host: String, _ port: Int) async throws -> KafkaConnection {
        let address = "\(host):\(port)"
        let tls = try tlsHandler(serverName: config.serverName ?? host)
        let connection = KafkaConnection(address: address)
        let bootstrapper = ClientBootstrap(group: MultiThreadedEventLoopGroup.singleton)
            .connectTimeout(.seconds(8))
            .channelInitializer { channel in
                channel.eventLoop.makeCompletedFuture {
                    if let tls { try channel.pipeline.syncOperations.addHandler(tls) }
                    try channel.pipeline.syncOperations.addHandler(connection.handler)
                }
            }
        do {
            connection.channel = try await bootstrapper.connect(host: host, port: port).get()
        } catch {
            throw DatabaseError.failed("Couldn't reach Kafka at \(address) — \(MongoDriver.describe(error))")
        }
        do {
            let answer = try await connection.send(.apiVersions, version: 0, body: [], timeout: .seconds(10))
            let theirs = try KafkaWire.apiVersions(answer)
            if versions.isEmpty { versions = theirs }
        } catch let error as NIOSSLError {
            await connection.close()
            throw DatabaseError.failed("TLS with \(address) failed — \(MongoDriver.tlsWords(error))")
        } catch {
            await connection.close()
            throw DatabaseError.failed(
                config.sslMode == .disable
                    ? "\(address) didn't answer as Kafka — if its listener wants TLS, turn TLS on. (\(error.localizedDescription))"
                    : "\(address) didn't answer as Kafka over TLS — it may not speak TLS on this port: try with TLS off. (\(error.localizedDescription))")
        }
        do {
            try await authenticate(connection, host: host)
        } catch {
            await connection.close()
            throw error
        }
        return connection
    }

    /// mTLS's certificate and key, from the keychain (and a PEM chain's
    /// file); nil when the connection presents none.
    private func clientIdentity() throws -> KafkaClientIdentity.Loaded? {
        guard config.clientCertificate != .none else { return nil }
        var chain: [UInt8]? = nil
        if config.clientCertificate == .pem {
            let path = (config.clientCertificateFile.trimmingCharacters(in: .whitespaces) as NSString).expandingTildeInPath
            guard let data = FileManager.default.contents(atPath: path), data.count <= KafkaClientIdentity.largest else {
                throw DatabaseError.failed("The client certificate \(config.clientCertificateFile) can't be read — choose it again in Edit Connection….")
            }
            chain = Array(data)
        }
        return try KafkaClientIdentity.load(config.clientCertificate, stored: clientKey, passphrase: clientPassphrase, chainPEM: chain)
    }

    private func tlsHandler(serverName: String) throws -> NIOSSLClientHandler? {
        var configuration = TLSConfiguration.makeClientConfiguration()
        switch config.sslMode {
        case .disable, .prefer: return nil
        case .require: configuration.certificateVerification = .none
        case .verifyFull:
            let path = (config.caFile.trimmingCharacters(in: .whitespaces) as NSString).expandingTildeInPath
            if !path.isEmpty {
                guard FileManager.default.isReadableFile(atPath: path) else {
                    throw DatabaseError.failed("The CA bundle \(config.caFile) can't be read — choose it again in Edit Connection….")
                }
                configuration.trustRoots = .file(path)
            }
        }
        if let identity = try clientIdentity() {
            configuration.certificateChain = identity.chain.map { .certificate($0) }
            configuration.privateKey = .privateKey(identity.key)
        }
        let isAddress = serverName.allSatisfy { $0.isNumber || $0 == "." } || serverName.contains(":")
        do {
            return try NIOSSLClientHandler(
                // SNI even unverified: managed clusters route by it.
                context: NIOSSLContext(configuration: configuration), serverHostname: isAddress ? nil : serverName)
        } catch {
            throw DatabaseError.failed("TLS couldn't be set up: \(MongoDriver.describe(error))")
        }
    }

    /// SASL: the mechanism the connection names, through SaslHandshake
    /// then SaslAuthenticate's rounds. None named: no SASL.
    private func authenticate(_ connection: KafkaConnection, host: String) async throws {
        let mechanism = config.kafkaMechanism
        guard !mechanism.isEmpty else { return }
        let password = password ?? ""
        if mechanism != "GSSAPI", password.isEmpty {
            throw DatabaseError.failed(
                mechanism == "OAUTHBEARER"
                    ? "Kafka signs in with OAUTHBEARER and the client secret, and none was given (authMechanismRequiresPassword)."
                    : "Kafka signs \(config.user) in with \(mechanism) and a password, and none was given (authMechanismRequiresPassword).")
        }
        let handshake = try KafkaWire.saslHandshake(
            try await connection.send(.saslHandshake, version: 1, body: KafkaWire.saslHandshakeRequest(mechanism: mechanism), timeout: .seconds(10)))
        guard handshake.error == 0 else {
            throw DatabaseError.failed(
                "Authentication failed: the broker doesn't take \(mechanism) on this listener — it takes \(handshake.mechanisms.joined(separator: ", ")).")
        }
        let version = try version(.saslAuthenticate)
        let wrong =
            switch mechanism {
            case "OAUTHBEARER": "the broker refused the token"
            case "GSSAPI": "the broker refused the Kerberos ticket"
            default: "the user or the password is wrong"
            }
        func round(_ token: [UInt8]) async throws -> [UInt8] {
            do {
                let (answer, lifetime) = try KafkaWire.saslSession(
                    try await connection.send(
                        .saslAuthenticate, version: version, body: KafkaWire.saslAuthenticateRequest(token, version: version), timeout: .seconds(15)),
                    version: version)
                connection.session(lasting: lifetime)
                return answer
            } catch let failure as KafkaWire.Failure {
                let said = failure.message.hasPrefix("Authentication failed") ? failure.message : "Authentication failed: \(failure.message)"
                throw DatabaseError.failed("\(said) — \(wrong).")
            }
        }
        if mechanism == "OAUTHBEARER", let oauth {
            let token = try await oauth.current()
            let challenge = try await round(KafkaOAuth.initialResponse(token.value))
            // A refusal comes as a challenge first (RFC 7628, 3.2.2): ^A
            // ends the exchange, and the broker's error follows.
            if !challenge.isEmpty {
                await oauth.forget()
                let why = KafkaOAuth.refusal(challenge)
                _ = try? await round([1])
                throw DatabaseError.failed("Authentication failed: \(why) — check the token URL, the client and the scope the broker wants.")
            }
            // Never longer than the token: the next connection fetches anew.
            connection.session(until: token.expires)
            return
        }
        if mechanism == "GSSAPI" {
            try await KafkaKerberos.authenticate(service: config.kerberosService, host: host, principal: config.user, round: round)
            return
        }
        if mechanism == "PLAIN" {
            _ = try await round([0] + Array(config.user.utf8) + [0] + Array(password.utf8))
            return
        }
        guard let scramMechanism = MongoSCRAM.Mechanism(rawValue: mechanism), scramMechanism != .sha1 else {
            throw DatabaseError.failed("Overterm signs in to Kafka with PLAIN, SCRAM-SHA-256, SCRAM-SHA-512, OAUTHBEARER or GSSAPI, not \(mechanism).")
        }
        // Kafka's ScramFormatter takes the password's UTF-8 as it is: no SASLprep.
        let nonce = Data((0..<24).map { _ in UInt8.random(in: 0...255) }).base64EncodedString()
        let scram = MongoSCRAM(mechanism: scramMechanism, user: config.user, rawSecret: password, nonce: nonce)
        do {
            let first = try await round(Array(scram.clientFirst.utf8))
            let final = try scram.clientFinal(serverFirst: String(decoding: first, as: UTF8.self))
            let last = try await round(Array(final.message.utf8))
            try MongoSCRAM.verify(serverFinal: String(decoding: last, as: UTF8.self), expected: final.serverSignature)
        } catch let failure as MongoSCRAM.Failure {
            throw DatabaseError.failed("Authentication failed: \(failure.message)")
        }
    }

    package func close() async {
        for task in opening.values { task.cancel() }
        opening = [:]
        for connection in connections.values where connection !== bootstrap { await connection.close() }
        await bootstrap?.close()
        connections = [:]
        bootstrap = nil
    }

    // MARK: Sending

    private func version(_ api: KafkaWire.API, upTo: Int16? = nil) throws -> Int16 {
        do {
            let cap = [upTo, ceilings[api]].compactMap { $0 }.min()
            return try KafkaWire.version(of: api, broker: versions, upTo: cap)
        } catch let failure as KafkaWire.Failure {
            throw DatabaseError.failed(failure.message)
        }
    }

    /// The bootstrap connection, opened again when the broker closed it — a
    /// broker drops a connection idle for `connections.max.idle.ms` (10 min).
    private func liveBootstrap() async throws -> KafkaConnection {
        if let bootstrap, bootstrap.isActive { return bootstrap }
        await close()
        try await connect()
        guard let bootstrap else { throw DatabaseError.notConnected }
        return bootstrap
    }

    /// A broker's connection: the bootstrap's when it is that broker, or
    /// when only the address given can be reached. One open at a time a
    /// broker: a second asker waits for the first's.
    private func connection(to id: Int32) async throws -> KafkaConnection {
        let bootstrap = try await liveBootstrap()
        if oneAddress { return bootstrap }
        if let open = connections[id], open.isActive { return open }
        if let pending = opening[id] { return try await pending.value }
        guard let broker = metadata?.brokers.first(where: { $0.id == id }) else {
            throw DatabaseError.failed("Broker \(id) isn't in the cluster's metadata.")
        }
        if bootstrap.address == "\(broker.host):\(broker.port)" { return bootstrap }
        let task = Task { try await self.open(broker.host, Int(broker.port)) }
        opening[id] = task
        defer { opening[id] = nil }
        do {
            let opened = try await task.value
            if let old = connections[id], old !== opened { await old.close() }
            connections[id] = opened
            return opened
        } catch {
            throw DatabaseError.failed(
                "\(error.localizedDescription)\n\nBroker \(id) advertises \(broker.host):\(broker.port), which this Mac can't reach — the cluster's advertised.listeners name addresses for inside its network."
            )
        }
    }

    /// One request, at the newest version both speak (at most `upTo`):
    /// its answer's body and the version it was asked in.
    private func call(
        _ api: KafkaWire.API, upTo: Int16? = nil, _ body: (Int16) -> [UInt8], on connection: KafkaConnection? = nil
    ) async throws -> ([UInt8], Int16) {
        let target: KafkaConnection
        if let connection { target = connection } else { target = try await liveBootstrap() }
        let version = try version(api, upTo: upTo)
        do {
            return (try await target.send(api, version: version, body: body(version), timeout: .seconds(30)), version)
        } catch let failure as KafkaWire.Failure {
            throw DatabaseError.failed(failure.message)
        }
    }

    private func decode<T>(_ read: () throws -> T) throws -> T {
        do {
            return try read()
        } catch let failure as KafkaWire.Failure {
            throw DatabaseError.failed(failure.message)
        }
    }

    /// The cluster's brokers and topics, read again.
    @discardableResult
    package func refresh() async throws -> KafkaWire.Metadata {
        let (body, version) = try await call(.metadata, { KafkaWire.metadataRequest(version: $0, topics: nil) })
        let read = try decode { try KafkaWire.metadata(body, version: version) }
        metadata = read
        return read
    }

    private func topic(_ name: String) async throws -> KafkaWire.Topic {
        let metadata = try await refresh()
        guard let topic = metadata.topics.first(where: { $0.name == name }) else { throw DatabaseError.failed("No topic “\(name)” in this cluster.") }
        guard topic.error == 0 else { throw DatabaseError.failed("“\(name)”: \(KafkaWire.error(topic.error)).") }
        return topic
    }

    /// The topic a PUBLISH writes to: made by the broker when it is missing
    /// and the cluster makes topics on first use, as a producer's would be —
    /// its partitions given a moment to have leaders.
    private func topicToWrite(_ name: String) async throws -> KafkaWire.Topic {
        if let known = try await refresh().topics.first(where: { $0.name == name && $0.error == 0 }) { return known }
        for attempt in 0..<10 {
            let (body, version) = try await call(.metadata, { KafkaWire.metadataRequest(version: $0, topics: [name], create: true) })
            let read = try decode { try KafkaWire.metadata(body, version: version) }
            if let made = read.topics.first(where: { $0.name == name }) {
                if made.error == 0, !made.partitions.isEmpty, made.partitions.allSatisfy({ $0.leader >= 0 }) {
                    metadata = try await refresh()
                    return made
                }
                // Only "not yet" is waited out; anything else is the answer.
                if ![3, 5].contains(made.error) { throw DatabaseError.failed("“\(name)”: \(KafkaWire.error(made.error)).") }
            }
            try await Task.sleep(nanoseconds: UInt64(200_000_000 * (attempt + 1)))
        }
        throw DatabaseError.failed("No topic “\(name)” in this cluster, and it doesn't make topics on first use (auto.create.topics.enable) — create it first.")
    }

    /// Partitions' offsets, asked of each leader: the next one's
    /// (`latest`) or the first kept (`earliest`).
    package func offsets(_ partitions: [String: [KafkaWire.Partition]], at timestamp: Int64) async throws -> [String: [Int32: Int64]] {
        var byLeader: [Int32: [String: [(partition: Int32, timestamp: Int64)]]] = [:]
        for (topic, list) in partitions {
            for partition in list where partition.leader >= 0 {
                byLeader[partition.leader, default: [:]][topic, default: []].append((partition.index, timestamp))
            }
        }
        var out: [String: [Int32: Int64]] = [:]
        for (leader, asks) in byLeader.sorted(by: { $0.key < $1.key }) {
            let connection = try await connection(to: leader)
            let (body, version) = try await call(.listOffsets, { KafkaWire.listOffsetsRequest(version: $0, asks) }, on: connection)
            for (topic, answers) in try decode({ try KafkaWire.listOffsets(body, version: version) }) {
                for case (let index, .success(let offset)) in answers { out[topic, default: [:]][index] = offset }
            }
        }
        return out
    }

    // MARK: Running

    package func execute(_ text: String, limit: Int) async throws -> QueryResult {
        let started = Date()
        let command: KafkaText.Command
        do {
            command = try KafkaText.parse(text)
        } catch let problem as KafkaText.Problem {
            throw DatabaseError.failed(problem.message)
        }
        if config.readOnly, command.writes { throw DatabaseError.readOnly(command.verb) }
        if bootstrap == nil { try await connect() }
        var result: QueryResult
        switch command {
        case .topics: result = try await topics()
        case .describe(let name): result = try await describe(name)
        case .peek(let topic, let count, let partition, let from): result = try await peek(topic, count: min(count, max(limit, 1)), partition: partition, from: from)
        case .tail(let topic, let partition, let from): result = try await tailCheck(topic, partition: partition, from: from)
        case .publish(let topic, let partition, let key, let value): result = try await publish(topic, partition: partition, key: key, value: value)
        case .groups: result = try await groups()
        case .lag(let group): result = try await lag(group)
        case .configs(let topic): result = try await configs(topic)
        case .createTopic(let topic): result = try await createTopic(topic)
        case .alterTopic(let topic, let changes): result = try await alterTopic(topic, changes)
        case .deleteTopic(let topic): result = try await deleteTopic(topic)
        case .resetOffsets(let group, let topic, let to, let execute): result = try await resetOffsets(group, topic: topic, to: to, execute: execute)
        }
        if result.rows.count > limit {
            result.rows = Array(result.rows.prefix(limit))
            result.truncated = true
        }
        result.duration = Date().timeIntervalSince(started)
        return result
    }

    private func topics() async throws -> QueryResult {
        let metadata = try await refresh()
        let listed = metadata.topics.filter { $0.error == 0 }
        let partitions = Dictionary(listed.map { ($0.name, $0.partitions) }, uniquingKeysWith: { first, _ in first })
        let latest = try await offsets(partitions, at: KafkaWire.latest)
        let earliest = try await offsets(partitions, at: KafkaWire.earliest)
        var result = QueryResult()
        result.columns = ["topic", "partitions", "replication", "messages", "internal"]
        result.types = ["string", "int", "int", "int", "bool"]
        result.rows = listed.sorted { ($0.isInternal ? 1 : 0, $0.name) < ($1.isInternal ? 1 : 0, $1.name) }.map { topic in
            let count = topic.partitions.reduce(Int64(0)) { sum, p in
                sum + max(0, (latest[topic.name]?[p.index] ?? 0) - (earliest[topic.name]?[p.index] ?? 0))
            }
            return [topic.name, "\(topic.partitions.count)", "\(topic.partitions.first?.replicas.count ?? 0)", "\(count)", topic.isInternal ? "true" : "false"]
        }
        return result
    }

    private func describe(_ name: String) async throws -> QueryResult {
        let topic = try await topic(name)
        let latest = try await offsets([name: topic.partitions], at: KafkaWire.latest)[name] ?? [:]
        let earliest = try await offsets([name: topic.partitions], at: KafkaWire.earliest)[name] ?? [:]
        var result = QueryResult()
        result.columns = ["partition", "leader", "replicas", "in sync", "earliest", "latest", "messages"]
        result.types = ["int", "int", "string", "string", "int", "int", "int"]
        result.rows = topic.partitions.map { p in
            let first = earliest[p.index]
            let next = latest[p.index]
            return [
                "\(p.index)", p.leader >= 0 ? "\(p.leader)" : "none", p.replicas.map(String.init).joined(separator: ", "),
                p.inSync.map(String.init).joined(separator: ", "), first.map(String.init), next.map(String.init),
                first.flatMap { f in next.map { String(max(0, $0 - f)) } },
            ]
        }
        return result
    }

    /// The newest `count` messages of the topic (of one partition), or the
    /// first `count` from the beginning or an offset: fetched by offset from
    /// each leader, never as a group.
    private func peek(_ name: String, count: Int, partition: Int32?, from: KafkaText.Start) async throws -> QueryResult {
        let topic = try await topic(name)
        var partitions = topic.partitions
        if let partition {
            guard let one = partitions.first(where: { $0.index == partition }) else {
                throw DatabaseError.failed("“\(name)” has partitions 0–\(max(0, partitions.count - 1)); there is no \(partition).")
            }
            partitions = [one]
        }
        let latest = try await offsets([name: partitions], at: KafkaWire.latest)[name] ?? [:]
        let earliest = try await offsets([name: partitions], at: KafkaWire.earliest)[name] ?? [:]
        var messages: [KafkaWire.Message] = []
        var notes: [String] = []
        // Kept to `count` across partitions as they come: never every partition's `count`.
        func keep(_ more: [KafkaWire.Message]) {
            messages += more
            guard messages.count > count else { return }
            if case .newest = from {
                messages.sort { ($0.timestamp, $0.partition, $0.offset) > ($1.timestamp, $1.partition, $1.offset) }
            } else {
                messages.sort { ($0.partition, $0.offset) < ($1.partition, $1.offset) }
            }
            messages = Array(messages.prefix(count))
        }
        for p in partitions {
            guard let end = latest[p.index], let first = earliest[p.index] else {
                notes.append("partition \(p.index): its offsets couldn't be read — its leader may be moving; run it again.")
                continue
            }
            guard end > first else { continue }
            let start: Int64
            switch from {
            case .newest: start = max(first, end - Int64(count))
            case .beginning: start = first
            case .offset(let offset): start = max(first, min(offset, end))
            }
            do {
                keep(try await fetch(topic, partition: p, from: start, until: min(end, start + Int64(count)), count: count))
            } catch let error as DatabaseError {
                notes.append("partition \(p.index): \(error.localizedDescription)")
            }
        }
        // The newest first when reading the newest; else in offset order.
        if case .newest = from {
            messages.sort { ($0.timestamp, $0.partition, $0.offset) > ($1.timestamp, $1.partition, $1.offset) }
        } else {
            messages.sort { ($0.partition, $0.offset) < ($1.partition, $1.offset) }
        }
        var result = await rows(for: Array(messages.prefix(count)))
        if let said = result.message { notes.append(said) }
        if !notes.isEmpty {
            if result.rows.isEmpty { throw DatabaseError.failed(notes.joined(separator: "\n")) }
            result.message = notes.joined(separator: "\n")
        }
        return result
    }

    /// PEEK's grid: each message's row, its key and value read through the
    /// registry when the connection has one (a `schema` column then says
    /// how each was read); what couldn't be, said once in `message`.
    package func rows(for messages: [KafkaWire.Message]) async -> QueryResult {
        var result = QueryResult()
        result.columns = ["partition", "offset", "timestamp", "key", "value", "headers"]
        result.types = ["int", "int", "timestamp", "bytes", "bytes", "string"]
        let shown = messages
        let decoded = await schemaValues(shown)
        if registry != nil {
            result.columns.append("schema")
            result.types.append("string")
        }
        result.rows = shown.enumerated().map { i, m in
            let headers = m.headers.map { "\($0.key)=\(KafkaText.text($0.value, cut: 200) ?? "null")" }.joined(separator: ", ")
            var row: [String?] = [
                "\(m.partition)", "\(m.offset)", Self.time(m.timestamp), decoded[i].key ?? KafkaText.text(m.key),
                decoded[i].value ?? KafkaText.text(m.value, size: m.valueSize), headers.isEmpty ? nil : headers,
            ]
            if registry != nil { row.append(decoded[i].said) }
            return row
        }
        let problems = decoded.compactMap(\.problem).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
        if !problems.isEmpty { result.message = problems.joined(separator: "\n") }
        return result
    }

    /// Each message's key and value as their schemas read them, when the
    /// connection has a registry and they are Confluent-framed; nil leaves
    /// the bytes to `KafkaText.text`. `said`, the schema column's words.
    private func schemaValues(_ messages: [KafkaWire.Message]) async -> [(key: String?, value: String?, said: String?, problem: String?)] {
        guard let registry else { return messages.map { _ in (nil, nil, nil, nil) } }
        var out: [(key: String?, value: String?, said: String?, problem: String?)] = []
        for message in messages {
            var parts: [String] = []
            var problems: [String] = []
            let value = await schemaRead(registry, message.value, whole: message.valueSize <= (message.value?.count ?? 0), label: "value")
            let key = await schemaRead(registry, message.key, whole: true, label: "key")
            for read in [value, key] {
                if let said = read.said { parts.append(said) }
                if let problem = read.problem { problems.append(problem) }
            }
            out.append((key.json, value.json, parts.isEmpty ? nil : parts.joined(separator: "; "), problems.first))
        }
        return out
    }

    /// One key's or value's bytes through the registry: its JSON, the
    /// schema column's words, a problem; all nil when it isn't framed.
    private func schemaRead(_ registry: KafkaSchemaRegistry, _ bytes: [UInt8]?, whole: Bool, label: String) async -> (
        json: String?, said: String?, problem: String?
    ) {
        guard let (id, payload) = KafkaSchemaValue.frame(bytes) else { return (nil, nil, nil) }
        let prefix = label == "value" ? "" : "\(label): "
        guard whole else { return (nil, "\(prefix)schema #\(id) — cut at 64 KB, not decoded", nil) }
        do {
            let decoded = KafkaSchemaValue.decode(payload, id: id, schema: try await registry.schema(id))
            return (decoded.json, prefix + decoded.said, decoded.problem)
        } catch {
            let why = (error as? KafkaDecodeFailure)?.message ?? error.localizedDescription
            return (nil, "\(prefix)schema #\(id) — not decoded: \(why)", "Schema \(id): \(why) — those values are shown as bytes.")
        }
    }

    /// A partition's messages from `start` until `end` (exclusive), at most
    /// `count`, a fetch at a time from its leader.
    private func fetch(_ topic: KafkaWire.Topic, partition: KafkaWire.Partition, from start: Int64, until end: Int64, count: Int) async throws -> [KafkaWire.Message] {
        guard partition.leader >= 0 else { throw DatabaseError.failed("it has no leader now") }
        let connection = try await connection(to: partition.leader)
        var offset = start
        var out: [KafkaWire.Message] = []
        var maxBytes: Int32 = 1 << 20
        var rounds = 0
        while offset < end, out.count < count, rounds < 64 {
            rounds += 1
            // By name up to 12, by id from 13 — only when Metadata gave the id.
            let (body, version) = try await call(
                .fetch, upTo: topic.id == nil ? KafkaWire.lastFetchByName : nil,
                { KafkaWire.fetchRequest(version: $0, topic: topic.name, topicID: topic.id, partitions: [(partition.index, offset)], maxBytes: maxBytes) },
                on: connection)
            guard let answer = try decode({ try KafkaWire.fetch(body, version: version) }).first(where: { $0.partition == partition.index }) else { break }
            guard answer.error == 0 else { throw DatabaseError.failed(KafkaWire.error(answer.error)) }
            let read = try decode { try KafkaWire.messages(answer.records, from: offset, wanted: count - out.count, inflate: KafkaCompression.inflate) }
            guard let next = read.next else {
                // Nothing whole: a batch bigger than what was asked for — ask for more, up to 16 MB.
                guard !answer.records.isEmpty, maxBytes < 16 << 20 else { break }
                maxBytes *= 4
                continue
            }
            for var message in read.messages where message.offset >= offset && message.offset < end {
                message.partition = partition.index
                out.append(message)
            }
            guard next > offset else { break }
            offset = next
        }
        return Array(out.prefix(count))
    }

    private func publish(_ name: String, partition: Int32?, key: String?, value: String) async throws -> QueryResult {
        let (index, offset) = try await produce(name, partition: partition, key: key.map { Array($0.utf8) }, value: Array(value.utf8))
        var result = QueryResult()
        result.affected = 1
        result.message = "Published to \(name), partition \(index), offset \(offset)."
        return result
    }

    /// One record of any bytes, `acks=all`: PUBLISH's, and the tests' framed values.
    package func produce(_ name: String, partition: Int32?, key: [UInt8]?, value: [UInt8]) async throws -> (partition: Int32, offset: Int64) {
        if config.readOnly { throw DatabaseError.readOnly("PUBLISH") }
        if bootstrap == nil { try await connect() }
        let batch = KafkaWire.batch(key: key, value: value, timestamp: Int64(Date().timeIntervalSince1970 * 1000))
        var attempt = 0
        while true {
            let topic = try await topicToWrite(name)
            let index: Int32
            if let partition {
                guard topic.partitions.contains(where: { $0.index == partition }) else {
                    throw DatabaseError.failed("“\(name)” has partitions 0–\(max(0, topic.partitions.count - 1)); there is no \(partition).")
                }
                index = partition
            } else if let key {
                index = KafkaWire.partition(forKey: key, of: topic.partitions.count)
            } else {
                index = topic.partitions.randomElement()?.index ?? 0
            }
            guard let target = topic.partitions.first(where: { $0.index == index }), target.leader >= 0 else {
                throw DatabaseError.failed("Partition \(index) of “\(name)” has no leader now.")
            }
            let connection = try await connection(to: target.leader)
            let (body, version) = try await call(
                .produce, upTo: topic.id == nil ? KafkaWire.lastProduceByName : nil,
                { KafkaWire.produceRequest(version: $0, topic: name, topicID: topic.id, partition: index, batch: batch) }, on: connection)
            do {
                return (index, try KafkaWire.produce(body, version: version))
            } catch let failure as KafkaWire.Failure {
                // A leader moving (a topic just made, a broker restarting) wrote
                // nothing: asked again of the leader Metadata names now, as a
                // producer retries. Anything else is the answer.
                guard let code = failure.code, [5, 6].contains(code), attempt < 5 else { throw DatabaseError.failed(failure.message) }
                attempt += 1
                try await Task.sleep(nanoseconds: UInt64(200_000_000 * attempt))
            }
        }
    }

    // MARK: Groups

    /// Every consumer group: ListGroups asks each broker for the ones it coordinates.
    package func groupList() async throws -> [KafkaWire.GroupListing] {
        let metadata = try await refresh()
        var seen: [String: KafkaWire.GroupListing] = [:]
        let brokers = oneAddress ? [metadata.brokers.first?.id ?? -1] : metadata.brokers.map(\.id)
        for id in brokers {
            let connection = oneAddress ? bootstrap : try await self.connection(to: id)
            let (body, version) = try await call(.listGroups, { KafkaWire.listGroupsRequest(version: $0) }, on: connection)
            for group in try decode({ try KafkaWire.listGroups(body, version: version) }) { seen[group.id] = group }
        }
        return seen.values.sorted { $0.id < $1.id }
    }

    private func coordinator(_ group: String) async throws -> KafkaConnection {
        let (body, version) = try await call(.findCoordinator, { KafkaWire.findCoordinatorRequest(version: $0, group: group) })
        let broker = try decode { try KafkaWire.findCoordinator(body, version: version) }
        if oneAddress, let bootstrap { return bootstrap }
        if metadata?.brokers.contains(where: { $0.id == broker.id }) != true {
            metadata?.brokers.append(broker)
        }
        return try await connection(to: broker.id)
    }

    package func describeGroup(_ group: String) async throws -> KafkaWire.Group? {
        let connection = try await coordinator(group)
        let (body, version) = try await call(.describeGroups, { KafkaWire.describeGroupsRequest(version: $0, groups: [group]) }, on: connection)
        return try decode { try KafkaWire.describeGroups(body, version: version) }.first
    }

    /// A group's committed offsets, by topic and partition.
    package func committed(_ group: String) async throws -> [String: [Int32: Int64]] {
        let connection = try await coordinator(group)
        let (body, version) = try await call(.offsetFetch, { KafkaWire.offsetFetchRequest(version: $0, group: group) }, on: connection)
        return try decode { try KafkaWire.offsetFetch(body, version: version) }
    }

    private func groups() async throws -> QueryResult {
        var result = QueryResult()
        result.columns = ["group", "state", "protocol", "members"]
        result.types = ["string", "string", "string", "int"]
        for listing in try await groupList() {
            // One the user may not describe, or a KIP-848 group the classic API doesn't: a dash, not "0 members".
            let described = (try? await describeGroup(listing.id)).flatMap { $0?.error == 0 ? $0 : nil }
            result.rows.append([
                listing.id, described.map { $0.state.isEmpty ? "—" : $0.state } ?? "—",
                listing.protocolType.isEmpty ? (described?.protocolType ?? "") : listing.protocolType,
                described.map { "\($0.members.count)" },
            ])
        }
        return result
    }

    /// Each partition the group has committed for: its offset, the end, the lag.
    package func lagRows(_ group: String, metadata known: KafkaWire.Metadata? = nil) async throws -> [(
        topic: String, partition: Int32, committed: Int64, end: Int64?
    )] {
        let committed = try await committed(group)
        guard !committed.isEmpty else { return [] }
        let metadata: KafkaWire.Metadata
        if let known { metadata = known } else { metadata = try await refresh() }
        var partitions: [String: [KafkaWire.Partition]] = [:]
        for topic in metadata.topics where committed[topic.name] != nil { partitions[topic.name] = topic.partitions }
        let ends = try await offsets(partitions, at: KafkaWire.latest)
        var rows: [(String, Int32, Int64, Int64?)] = []
        for (topic, offsets) in committed.sorted(by: { $0.key < $1.key }) {
            for (partition, offset) in offsets.sorted(by: { $0.key < $1.key }) { rows.append((topic, partition, offset, ends[topic]?[partition])) }
        }
        return rows.map { (topic: $0.0, partition: $0.1, committed: $0.2, end: $0.3) }
    }

    private func lag(_ group: String) async throws -> QueryResult {
        // A group nobody has made: said so — a cluster with none yet has no
        // coordinator to ask either.
        guard try await groupList().contains(where: { $0.id == group }) else {
            throw DatabaseError.failed("No consumer group “\(group)” in this cluster.")
        }
        let rows = try await lagRows(group)
        guard !rows.isEmpty else { throw DatabaseError.failed("“\(group)” has committed no offsets.") }
        var result = QueryResult()
        result.columns = ["topic", "partition", "committed", "end", "lag"]
        result.types = ["string", "int", "int", "int", "int"]
        result.rows = rows.map { row in
            [row.topic, "\(row.partition)", "\(row.committed)", row.end.map(String.init), row.end.map { String(max(0, $0 - row.committed)) }]
        }
        return result
    }

    // MARK: The catalog

    package func schemas() async throws -> [String] { [KafkaText.topicsSchema, KafkaText.groupsSchema] }

    package func tables(in schema: String) async throws -> [CatalogTable] {
        if schema == KafkaText.groupsSchema {
            return try await groupList().map { CatalogTable(schema: schema, name: $0.id, detail: $0.protocolType.isEmpty ? nil : $0.protocolType) }
        }
        let metadata = try await refresh()
        return metadata.topics.filter { $0.error == 0 }.sorted { ($0.isInternal ? 1 : 0, $0.name) < ($1.isInternal ? 1 : 0, $1.name) }.map { topic in
            let partitions = "\(topic.partitions.count) partition\(topic.partitions.count == 1 ? "" : "s")"
            return CatalogTable(schema: schema, name: topic.name, detail: topic.isInternal ? "\(partitions), internal" : partitions)
        }
    }

    /// A topic's partitions with their offsets; a group's partitions with their lag.
    package func columns(in schema: String) async throws -> [CatalogColumn] {
        if schema == KafkaText.groupsSchema {
            var columns: [CatalogColumn] = []
            let groups = try await groupList()
            let metadata = try await refresh()
            // One group this user may not read leaves the others; none read is a failure.
            var refused: Error?
            for group in groups.prefix(200) {
                do {
                    for row in try await lagRows(group.id, metadata: metadata) {
                        let lag = row.end.map { "lag \(max(0, $0 - row.committed))" } ?? "at \(row.committed)"
                        columns.append(CatalogColumn(table: group.id, name: "\(row.topic)/\(row.partition)", type: lag))
                    }
                } catch {
                    refused = error
                }
            }
            if columns.isEmpty, let refused { throw refused }
            return columns
        }
        let metadata = try await refresh()
        let listed = metadata.topics.filter { $0.error == 0 }
        let partitions = Dictionary(listed.map { ($0.name, $0.partitions) }, uniquingKeysWith: { first, _ in first })
        let latest = try await offsets(partitions, at: KafkaWire.latest)
        let earliest = try await offsets(partitions, at: KafkaWire.earliest)
        return listed.flatMap { topic in
            topic.partitions.map { p in
                let first = earliest[topic.name]?[p.index].map(String.init) ?? "?"
                let next = latest[topic.name]?[p.index].map(String.init) ?? "?"
                return CatalogColumn(table: topic.name, name: "partition \(p.index)", type: "\(first)–\(next) · leader \(p.leader)")
            }
        }
    }

    private static let timeFormat: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd HH:mm:ss.SSS"
        return formatter
    }()

    package static func time(_ milliseconds: Int64) -> String {
        milliseconds < 0 ? "—" : timeFormat.string(from: Date(timeIntervalSince1970: Double(milliseconds) / 1000))
    }
}

/// A topic made, deleted, its configs read and changed: CreateTopics and
/// DeleteTopics asked of the controller Metadata names, DescribeConfigs
/// and IncrementalAlterConfigs of any broker (a KRaft cluster forwards
/// them). Every write is refused on a read-only connection before this
/// (`execute`), asked of an agent as PUBLISH is, and a delete confirmed by
/// the topic's name typed (`KafkaText.typedName`). docs/architecture.md, Kafka.
extension KafkaDriver {
    /// The controller's connection, else the bootstrap's.
    private func controllerConnection() async throws -> KafkaConnection? {
        let metadata = try await refresh()
        guard metadata.controller >= 0, metadata.brokers.contains(where: { $0.id == metadata.controller }) else { return nil }
        return try await connection(to: metadata.controller)
    }

    func createTopic(_ topic: KafkaWire.NewTopic) async throws -> QueryResult {
        let target = try await controllerConnection()
        let (body, version) = try await call(.createTopics, { KafkaWire.createTopicsRequest(version: $0, topic) }, on: target)
        let made = try decode { try KafkaWire.createTopics(body, version: version) }
        try await refresh()
        var result = QueryResult()
        result.affected = 1
        let partitions = made.partitions ?? (topic.partitions > 0 ? topic.partitions : nil)
        let replication = made.replication ?? (topic.replication > 0 ? topic.replication : nil)
        result.message =
            "Created topic \(topic.name)"
            + (partitions.map { ": \($0) partition\($0 == 1 ? "" : "s")" } ?? "")
            + (replication.map { ", replication \($0)" } ?? "") + "."
        return result
    }

    func deleteTopic(_ name: String) async throws -> QueryResult {
        _ = try await topic(name)
        let target = try await controllerConnection()
        let (body, version) = try await call(.deleteTopics, { KafkaWire.deleteTopicsRequest(version: $0, name: name) }, on: target)
        try decode { try KafkaWire.deleteTopics(body, version: version) }
        try await refresh()
        var result = QueryResult()
        result.affected = 1
        result.message = "Deleted topic \(name)."
        return result
    }

    /// A topic's configs: every one, its value (a sensitive one never
    /// shown), where it comes from, whether it can be changed.
    package func topicConfigs(_ name: String) async throws -> [KafkaWire.Config] {
        _ = try await topic(name)
        let (body, version) = try await call(.describeConfigs, { KafkaWire.describeConfigsRequest(version: $0, topic: name) }, on: nil)
        return try decode { try KafkaWire.describeConfigs(body, version: version) }
    }

    func configs(_ name: String) async throws -> QueryResult {
        let configs = try await topicConfigs(name)
        var result = QueryResult()
        result.columns = ["config", "value", "source", "read-only"]
        result.types = ["string", "string", "string", "bool"]
        // Those set on the topic first, then the rest by name.
        result.rows = configs.sorted { ($0.isOwn ? 0 : 1, $0.name) < ($1.isOwn ? 0 : 1, $1.name) }.map { config in
            [config.name, config.sensitive ? "(sensitive — not shown)" : config.value, config.origin, config.readOnly ? "true" : "false"]
        }
        return result
    }

    func alterTopic(_ name: String, _ changes: [KafkaWire.ConfigChange]) async throws -> QueryResult {
        _ = try await topic(name)
        let (body, version) = try await call(
            .incrementalAlterConfigs, { KafkaWire.incrementalAlterConfigsRequest(version: $0, topic: name, changes) }, on: nil)
        try decode { try KafkaWire.incrementalAlterConfigs(body, version: version) }
        var result = QueryResult()
        result.affected = changes.count
        result.message =
            "Changed \(name): "
            + changes.map { change in
                switch change {
                case .set(let key, let value): "\(key)=\(value)"
                case .reset(let key): "\(key) reset to what it inherits"
                }
            }.joined(separator: ", ") + "."
        return result
    }
}

/// A group's offsets reset: what moves where, read from the group's
/// commits and each partition's bounds (ListOffsets) — then, with EXECUTE,
/// committed as an admin's OffsetCommit. Only while DescribeGroups (or,
/// for a group the classic API doesn't describe, ListGroups) says the
/// group is empty, checked again just before the commit; refused on a
/// read-only connection before this (`execute`). PEEK never joins a group,
/// and nor does this. docs/architecture.md, Kafka.
extension KafkaDriver {
    /// Why the group's offsets can't be moved now, thrown; nothing when it is empty.
    private func requireEmpty(_ group: String) async throws {
        guard let listing = try await groupList().first(where: { $0.id == group }) else {
            throw DatabaseError.failed("No consumer group “\(group)” in this cluster.")
        }
        if let described = (try? await describeGroup(group)) ?? nil, described.error == 0, !described.state.isEmpty, described.state != "Dead" {
            if let why = KafkaWire.resetRefusal(group: group, state: described.state, members: described.members.count) { throw DatabaseError.failed(why) }
            return
        }
        // A group the classic API doesn't describe (KIP-848's): ListGroups' state.
        if let why = KafkaWire.resetRefusal(group: group, state: listing.state, members: 0) { throw DatabaseError.failed(why) }
    }

    func resetOffsets(_ group: String, topic name: String?, to target: KafkaWire.ResetTarget, execute: Bool) async throws -> QueryResult {
        try await requireEmpty(group)
        let metadata = try await refresh()
        let current = try await committed(group)
        var partitions: [String: [KafkaWire.Partition]] = [:]
        if let name {
            partitions[name] = try await topic(name).partitions
        } else {
            guard !current.isEmpty else {
                throw DatabaseError.failed(
                    "“\(group)” has committed no offsets — RESET OFFSETS \(KafkaText.quoted(group)) TOPIC <topic> TO … names the topic to start it on.")
            }
            for topic in metadata.topics where current[topic.name] != nil && topic.error == 0 { partitions[topic.name] = topic.partitions }
        }
        let leaderless = partitions.flatMap { topic, list in list.filter { $0.leader < 0 }.map { "\(topic)[\($0.index)]" } }.sorted()
        guard leaderless.isEmpty else {
            throw DatabaseError.failed("No leader for \(leaderless.joined(separator: ", ")) — nothing is reset while a partition can't be read.")
        }
        let earliest = try await offsets(partitions, at: KafkaWire.earliest)
        let latest = try await offsets(partitions, at: KafkaWire.latest)
        var found: [String: [Int32: Int64]] = [:]
        if case .timestamp(let ms) = target { found = try await offsets(partitions, at: ms) }
        let indexes = partitions.mapValues { $0.map(\.index) }
        let moves = KafkaWire.resetPlan(partitions: indexes, current: current, earliest: earliest, latest: latest, found: found, to: target)
        let wanted = indexes.values.reduce(0) { $0 + $1.count }
        guard moves.count == wanted else {
            throw DatabaseError.failed("Only \(moves.count) of \(wanted) partitions' offsets could be read — nothing is reset on a part of the group.")
        }
        // Topics it committed for that are gone: said, not moved.
        let gone = current.keys.filter { partitions[$0] == nil && name == nil }.sorted()

        var result = QueryResult()
        result.columns = ["topic", "partition", "current", "new", "change"]
        result.types = ["string", "int", "int", "int", "int"]
        result.rows = moves.map { move in
            [move.topic, "\(move.partition)", move.current.map(String.init), "\(move.new)", move.current.map { Self.signed(move.new - $0) }]
        }
        let where_: String =
            switch target {
            case .earliest: "the earliest"
            case .latest: "the latest"
            case .timestamp(let ms): "the first at or after \(Self.time(ms))"
            case .offset(let n): "offset \(n) (or the nearest each partition holds)"
            }
        let goneNote = gone.isEmpty ? "" : " Not moved: \(gone.joined(separator: ", ")), no longer in the cluster."
        guard execute else {
            result.message = "What would move to \(where_) — nothing moved yet; EXECUTE moves it.\(goneNote)"
            return result
        }
        // Checked again just before: a consumer may have joined since.
        try await requireEmpty(group)
        var commit: [String: [Int32: Int64]] = [:]
        for move in moves { commit[move.topic, default: [:]][move.partition] = move.new }
        let refused = try await commitOffsets(group, commit)
        guard refused.isEmpty else {
            let which = refused.map { "\($0.topic)[\($0.partition)]: \(KafkaWire.error($0.error))" }
            throw DatabaseError.failed(
                "\(refused.count) of \(moves.count) partitions weren't moved — \(which.prefix(5).joined(separator: "; "))\(which.count > 5 ? "…" : ""). LAG \(KafkaText.quoted(group)) shows where it is now."
            )
        }
        result.affected = moves.count
        result.message = "Reset “\(group)”: \(moves.count) partition\(moves.count == 1 ? "" : "s") moved to \(where_).\(goneNote)"
        return result
    }

    /// An admin's OffsetCommit to the group's coordinator — no member,
    /// generation -1, which a coordinator takes only for an empty group
    /// (and makes one that is missing: the tests' groups). The partitions
    /// it refused, and why.
    package func commitOffsets(_ group: String, _ offsets: [String: [Int32: Int64]]) async throws -> [(topic: String, partition: Int32, error: Int16)] {
        if bootstrap == nil { try await connect() }
        let connection = try await coordinator(group)
        let (body, version) = try await call(.offsetCommit, { KafkaWire.offsetCommitRequest(version: $0, group: group, offsets) }, on: connection)
        return try decode { try KafkaWire.offsetCommit(body, version: version) }
    }

    private static func signed(_ n: Int64) -> String { n > 0 ? "+\(n)" : "\(n)" }
}

/// One broker's socket: requests out, each answer to the one that waits
/// for its correlation id.
package final class KafkaConnection: @unchecked Sendable {
    package let address: String
    let handler: KafkaAnswerHandler
    var channel: Channel?
    private let lock = NSLock()
    private var next: Int32 = 1

    init(address: String) {
        self.address = address
        handler = KafkaAnswerHandler(address: address)
    }

    /// When the SASL session the broker opened ends — after it a broker
    /// with `connections.max.reauth.ms` closes the connection, so it is
    /// given up just before and a new one signed in.
    private var sessionEnds: Date?

    var isActive: Bool {
        guard channel?.isActive == true else { return false }
        return lock.withLock { sessionEnds.map { Date().addingTimeInterval(10) < $0 } ?? true }
    }

    func session(lasting milliseconds: Int64) {
        guard milliseconds > 0 else { return }
        session(until: Date().addingTimeInterval(TimeInterval(milliseconds) / 1000))
    }

    func session(until end: Date) {
        lock.withLock { sessionEnds = min(sessionEnds ?? end, end) }
    }

    func send(_ api: KafkaWire.API, version: Int16, body: [UInt8], timeout: TimeAmount) async throws -> [UInt8] {
        guard let channel else { throw DatabaseError.notConnected }
        guard channel.isActive else { throw DatabaseError.failed("\(address) closed the connection.") }
        let id = nextID()
        let frame = KafkaWire.request(api, version: version, correlation: id, body: body)
        let promise = channel.eventLoop.makePromise(of: [UInt8].self)
        let handler = handler
        let late = DatabaseError.failed("\(address) didn't answer \(api.name) in time.")
        channel.eventLoop.execute {
            handler.expect(id, promise)
            channel.writeAndFlush(channel.allocator.buffer(bytes: frame), promise: nil)
            channel.eventLoop.scheduleTask(in: timeout) { handler.fail(id, late) }
        }
        // A flexible answer's header ends in tagged fields: passed over here.
        return try KafkaWire.body(of: try await promise.futureResult.get(), api: api, version: version)
    }

    private func nextID() -> Int32 {
        lock.lock()
        defer { lock.unlock() }
        let id = next
        next = next == Int32.max ? 1 : next + 1
        return id
    }

    func close() async {
        try? await channel?.close().get()
        channel = nil
    }
}

/// The socket's end: bytes in, each answer to its request. Touched only on
/// its channel's event loop.
package final class KafkaAnswerHandler: ChannelInboundHandler, @unchecked Sendable {
    package typealias InboundIn = ByteBuffer

    private let address: String
    private var bytes: [UInt8] = []
    private var waiting: [Int32: EventLoopPromise<[UInt8]>] = [:]

    init(address: String) { self.address = address }

    func expect(_ id: Int32, _ promise: EventLoopPromise<[UInt8]>) { waiting[id] = promise }

    func fail(_ id: Int32, _ error: Error) { waiting.removeValue(forKey: id)?.fail(error) }

    package func channelRead(context: ChannelHandlerContext, data: NIOAny) {
        var buffer = unwrapInboundIn(data)
        bytes += buffer.readBytes(length: buffer.readableBytes) ?? []
        do {
            while let (correlation, body, length) = try KafkaWire.answer(bytes) {
                bytes.removeFirst(length)
                waiting.removeValue(forKey: correlation)?.succeed(body)
            }
        } catch {
            failAll(DatabaseError.failed("\(address) answered something that isn't Kafka's protocol: \(error.localizedDescription)"))
            context.close(promise: nil)
        }
    }

    package func errorCaught(context: ChannelHandlerContext, error: Error) {
        failAll(error)
        context.close(promise: nil)
    }

    package func channelInactive(context: ChannelHandlerContext) {
        failAll(DatabaseError.failed("\(address) closed the connection."))
        context.fireChannelInactive()
    }

    private func failAll(_ error: Error) {
        let pending = waiting
        waiting = [:]
        for promise in pending.values { promise.fail(error) }
    }
}

/// TAIL (KAFKA-7): a topic's new records followed by offset from each
/// partition's leader, a long fetch at a time — never as a group, nothing
/// committed. A tail reads on a driver of its own (`sibling`), so its
/// fetches, held up to a second by the leader, never wait in line with the
/// console's commands on one connection. docs/architecture.md, Kafka.
extension KafkaDriver {
    /// A driver like this one — the same address (a tunnel's local end),
    /// password and registry (its schemas kept once) — with connections of its own.
    package func sibling() -> KafkaDriver {
        var secrets: [DatabaseSecretKind: String] = [:]
        secrets[.clientKey] = clientKey
        secrets[.clientPassphrase] = clientPassphrase
        return KafkaDriver(config, password: password, secrets: secrets, ceilings: ceilings, sharing: registry)
    }

    /// TAIL in the console: the topic and partition checked; the tab follows it.
    func tailCheck(_ name: String, partition: Int32?, from: KafkaTail.Start) async throws -> QueryResult {
        let topic = try await tailTopic(name, partition: partition)
        var result = QueryResult()
        result.message = "Following " + KafkaTail.said(topic: name, partitions: topic.partitions.count, partition: partition, start: from)
        return result
    }

    /// The topic as Metadata says now — its partitions' leaders — and the
    /// one partition named, which must be there.
    package func tailTopic(_ name: String, partition: Int32?) async throws -> KafkaWire.Topic {
        var topic = try await topic(name)
        guard let partition else { return topic }
        guard let one = topic.partitions.first(where: { $0.index == partition }) else {
            throw DatabaseError.failed("“\(name)” has partitions 0–\(max(0, topic.partitions.count - 1)); there is no \(partition).")
        }
        topic.partitions = [one]
        return topic
    }

    /// Where each partition starts (`KafkaTail.positions`): its ends, its
    /// first kept, and — from a time — ListOffsets by that timestamp.
    package func tailStarts(_ topic: KafkaWire.Topic, from start: KafkaTail.Start) async throws -> [Int32: Int64] {
        let parts = [topic.name: topic.partitions]
        let latest = try await offsets(parts, at: KafkaWire.latest)[topic.name] ?? [:]
        let earliest = try await offsets(parts, at: KafkaWire.earliest)[topic.name] ?? [:]
        var atTime: [Int32: Int64] = [:]
        if case .time(let ms) = start { atTime = try await offsets(parts, at: ms)[topic.name] ?? [:] }
        return KafkaTail.positions(start, partitions: topic.partitions.map(\.index), earliest: earliest, latest: latest, atTime: atTime)
    }

    /// Each partition's end now, or its first kept.
    package func tailEnds(_ topic: KafkaWire.Topic, earliest: Bool = false) async throws -> [Int32: Int64] {
        try await offsets([topic.name: topic.partitions], at: earliest ? KafkaWire.earliest : KafkaWire.latest)[topic.name] ?? [:]
    }

    /// One round: a fetch to each leader at once for its partitions from
    /// their positions, held by the leader up to `KafkaTail.wait` while
    /// there is nothing new; at most `KafkaTail.perPartition` records a
    /// partition, decoded as PEEK decodes them (the registry's JSON).
    package func tailRound(_ topic: KafkaWire.Topic, from positions: [Int32: Int64], sizes: [Int32: Int32]) async throws -> KafkaTail.Round {
        var round = KafkaTail.Round(next: positions, sizes: sizes)
        var byLeader: [Int32: [(partition: Int32, offset: Int64)]] = [:]
        for p in topic.partitions {
            guard let at = positions[p.index] else { continue }
            guard p.leader >= 0 else {
                round.moved = true
                continue
            }
            byLeader[p.leader, default: []].append((p.index, at))
        }
        let answers = try await withThrowingTaskGroup(of: [KafkaWire.FetchedPartition].self) { group in
            for (leader, asks) in byLeader {
                let bytes = asks.map { sizes[$0.partition] ?? KafkaTail.fetchBytes }.max() ?? KafkaTail.fetchBytes
                group.addTask { try await self.tailFetch(topic, leader: leader, asks: asks, bytes: bytes) }
            }
            var all: [KafkaWire.FetchedPartition] = []
            for try await some in group { all += some }
            return all
        }
        var messages: [KafkaWire.Message] = []
        for answer in answers {
            guard let at = positions[answer.partition] else { continue }
            switch answer.error {
            case 0: break
            case 1:
                round.outOfRange.append(answer.partition)
                continue
            // The leader moved, or isn't there yet: Metadata asked again.
            case 3, 5, 6, 100:
                round.moved = true
                continue
            default: throw DatabaseError.failed("partition \(answer.partition): \(KafkaWire.error(answer.error))")
            }
            let read = try decode {
                try KafkaWire.messages(answer.records, from: at, wanted: KafkaTail.perPartition, inflate: KafkaCompression.inflate)
            }
            guard let next = read.next else {
                // Nothing whole: a batch bigger than asked for — a bigger fetch next time.
                if !answer.records.isEmpty {
                    let size = sizes[answer.partition] ?? KafkaTail.fetchBytes
                    guard size < KafkaTail.largestFetch else {
                        throw DatabaseError.failed("partition \(answer.partition): a batch at offset \(at) is bigger than 16 MB — not read here.")
                    }
                    round.sizes[answer.partition] = size * 4
                }
                continue
            }
            for var message in read.messages where message.offset >= at {
                message.partition = answer.partition
                messages.append(message)
            }
            round.next[answer.partition] = max(at, next)
        }
        let decoded = await schemaValues(messages)
        round.records = messages.enumerated().map { i, m in
            let headers = m.headers.map { "\($0.key)=\(KafkaText.text($0.value, cut: 200) ?? "null")" }.joined(separator: ", ")
            return KafkaTail.Record(
                partition: m.partition, offset: m.offset, timestamp: m.timestamp, key: decoded[i].key ?? KafkaText.text(m.key, cut: 2000),
                value: decoded[i].value ?? KafkaText.text(m.value, size: m.valueSize, cut: 20_000), headers: headers.isEmpty ? nil : headers,
                schema: decoded[i].said)
        }
        return round
    }

    private func tailFetch(_ topic: KafkaWire.Topic, leader: Int32, asks: [(partition: Int32, offset: Int64)], bytes: Int32) async throws
        -> [KafkaWire.FetchedPartition]
    {
        let connection = try await connection(to: leader)
        let (body, version) = try await call(
            .fetch, upTo: topic.id == nil ? KafkaWire.lastFetchByName : nil,
            {
                KafkaWire.fetchRequest(
                    version: $0, topic: topic.name, topicID: topic.id, partitions: asks, maxBytes: max(bytes, min(bytes * Int32(max(asks.count, 1)), 8 << 20)),
                    maxWait: KafkaTail.wait)
            }, on: connection)
        return try decode { try KafkaWire.fetch(body, version: version) }
    }
}
