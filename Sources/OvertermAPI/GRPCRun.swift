import Foundation

/// A gRPC request as it is sent: its address, the method, the metadata
/// (the collection's and folders' headers, the request's own, its auth)
/// and its messages as JSON — variables filled as an HTTP request's are.
package struct GRPCPlan: Equatable, Sendable {
    package var address: String
    package var method: String
    package var metadata: [(String, String)]
    package var messages: [JSONValue]
    package var protoFiles: [URL]
    package var importPaths: [URL]
    /// mTLS: the identity bruno.json's `clientCertificates` names for the
    /// address's host, if any (`GRPCClientIdentity`).
    package var clientCertificate: GRPCClientIdentity.Source?
    /// Whether the server's certificate is checked: as Settings ▸ API
    /// Client and the collection's TLS exceptions say for its host.
    package var verifyTLS = true

    package init(
        address: String, method: String, metadata: [(String, String)], messages: [JSONValue], protoFiles: [URL] = [], importPaths: [URL] = [],
        clientCertificate: GRPCClientIdentity.Source? = nil, verifyTLS: Bool = true
    ) {
        self.address = address
        self.method = method
        self.metadata = metadata
        self.messages = messages
        self.protoFiles = protoFiles
        self.importPaths = importPaths
        self.clientCertificate = clientCertificate
        self.verifyTLS = verifyTLS
    }

    package static func == (a: GRPCPlan, b: GRPCPlan) -> Bool {
        a.address == b.address && a.method == b.method && a.metadata.map { "\($0.0)=\($0.1)" } == b.metadata.map { "\($0.0)=\($0.1)" }
            && a.messages == b.messages && a.protoFiles == b.protoFiles && a.clientCertificate == b.clientCertificate && a.verifyTLS == b.verifyTLS
    }

    package struct Problem: LocalizedError, Equatable {
        package let message: String
        package var errorDescription: String? { message }
    }

    package static func make(_ file: BruFile, context: APIRequestPlan.Context, collection: BrunoCollection?) throws -> GRPCPlan {
        var vars = context.variables
        vars.collection = APIVariables.map(context.collectionFile?.preRequestVars ?? [])
        vars.folders = context.folderFiles.map { APIVariables.map($0.preRequestVars) }
        vars.request = APIVariables.map(file.preRequestVars)
        let fill = { vars.interpolate($0) }

        var metadata: [(String, String)] = []
        func add(_ pairs: [BruPair]) {
            for pair in pairs where pair.enabled {
                metadata.removeAll { $0.0.caseInsensitiveCompare(pair.key) == .orderedSame }
                metadata.append((pair.key, fill(pair.value)))
            }
        }
        add(context.collectionFile?.headers ?? [])
        context.folderFiles.forEach { add($0.headers) }
        add(file.metadata)

        // Auth: the request's (in its grpc block), or the nearest folder's.
        var authFile = file
        var mode = file.grpcAuthMode
        if mode == .inherit {
            mode = .none
            if let folder = context.folderFiles.reversed().first(where: { $0.has("auth") && $0.defaultAuthMode != .inherit }) {
                (authFile, mode) = (folder, folder.defaultAuthMode)
            } else if let collection = context.collectionFile, collection.has("auth") {
                (authFile, mode) = (collection, collection.defaultAuthMode)
            }
        }
        switch mode {
        case .none, .inherit: break
        case .bearer:
            let token = fill(authFile.value("token", in: "auth:bearer") ?? "")
            if !token.isEmpty { add([BruPair(key: "authorization", value: "Bearer \(token)")]) }
        case .basic:
            let user = fill(authFile.value("username", in: "auth:basic") ?? "")
            let password = fill(authFile.value("password", in: "auth:basic") ?? "")
            add([BruPair(key: "authorization", value: "Basic " + Data("\(user):\(password)".utf8).base64EncodedString())])
        case .apikey:
            let key = fill(authFile.value("key", in: "auth:apikey") ?? "")
            if !key.isEmpty { add([BruPair(key: key, value: fill(authFile.value("value", in: "auth:apikey") ?? ""))]) }
        default:
            throw Problem(message: "\(mode.title) isn't sent with gRPC here — Bearer, Basic or an API key are.")
        }

        let messages = try file.grpcMessages.map { message -> JSONValue in
            let text = fill(message.content).trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else { return .object([:]) }
            do {
                return try JSONDecoder().decode(JSONValue.self, from: Data(text.utf8))
            } catch {
                throw Problem(message: "“\(message.name)” isn't JSON: \(error.localizedDescription)")
            }
        }
        // The request's .proto, else the collection's; none: reflection.
        var protoFiles: [URL] = []
        var importPaths: [URL] = []
        if let root = collection?.root ?? context.collectionRoot {
            let named = file.protoPath.isEmpty ? (collection?.protoFiles ?? []) : [file.protoPath]
            protoFiles = named.map { root.appendingPathComponent($0).standardizedFileURL }
            importPaths = (collection?.protoImportPaths ?? []).map { root.appendingPathComponent($0).standardizedFileURL }
        }
        let address = fill(file.grpcURL).trimmingCharacters(in: .whitespaces)
        // A client certificate only over TLS, as Bruno presents one.
        var identity: GRPCClientIdentity.Source?
        if let endpoint = GRPCConnection.endpoint(address), endpoint.tls, let collection, !collection.clientCertificates.isEmpty {
            identity = GRPCClientIdentity.source(
                for: endpoint.host, port: endpoint.port, in: collection.clientCertificates, root: collection.root, fill: fill)
        }
        return GRPCPlan(
            address: address, method: file.grpcMethod, metadata: metadata, messages: messages, protoFiles: protoFiles, importPaths: importPaths,
            clientCertificate: identity)
    }
}

/// What a gRPC call gave back.
package struct GRPCResult: Equatable, Sendable {
    package var method = ""
    package var kind = ""
    package var sent: [JSONValue] = []
    package var received: [JSONValue] = []
    package var status: Int?
    package var statusMessage = ""
    package var headers: [String] = []
    package var trailers: [String] = []
    package var duration: TimeInterval = 0
    package var error: String?
    package var running = false

    package var statusName: String { status.map(GRPCConnection.statusName) ?? "" }
    package var succeeded: Bool { error == nil && status == 0 }
}

package enum GRPCSchemaState: Equatable, Sendable {
    case loading
    case loaded(Protobuf.Registry)
    case failed(String)
}

extension APIWorkspace {
    private func grpcContext(_ file: BruFile, at url: URL, environment: EnvironmentChoice) -> (APIRequestPlan.Context, BrunoCollection?) {
        let setup = setup(for: url, file: file, environment: environment)
        var context = APIRequestPlan.Context()
        context.collectionRoot = setup.collectionRoot
        context.collectionFile = setup.collectionFile
        context.folderFiles = setup.folderFiles
        context.variables.environment = setup.environment
        context.variables.runtime = setup.runtime
        context.variables.processEnv = setup.processEnv
        return (context, collection(containing: url))
    }

    package func grpcPlan(_ file: BruFile, at url: URL, environment: EnvironmentChoice = .panel) throws -> GRPCPlan {
        let (context, collection) = grpcContext(file, at: url, environment: environment)
        var plan = try GRPCPlan.make(file, context: context, collection: collection)
        if let host = GRPCConnection.endpoint(plan.address)?.host {
            plan.verifyTLS = !requestOptions(for: file, collection: collection?.root).trusts(host)
        }
        return plan
    }

    /// Where a request's methods come from: its .proto files, else its server.
    package static func grpcSchemaKey(_ plan: GRPCPlan) -> String {
        plan.protoFiles.isEmpty ? "reflection:" + plan.address : "proto:" + plan.protoFiles.map(\.path).joined(separator: ",")
    }

    package func grpcSchema(_ file: BruFile, at url: URL) -> GRPCSchemaState? {
        (try? grpcPlan(file, at: url)).flatMap { grpcSchemas[Self.grpcSchemaKey($0)] }
    }

    /// The services and methods, read once until Refresh: protoc on the
    /// collection's .proto files, or the server's reflection.
    package func loadGRPCSchema(_ file: BruFile, at url: URL, force: Bool = false) {
        guard let plan = try? grpcPlan(file, at: url), !plan.address.isEmpty || !plan.protoFiles.isEmpty else { return }
        let key = Self.grpcSchemaKey(plan)
        if !force, let state = grpcSchemas[key] {
            if case .failed = state {} else { return }
        }
        grpcSchemas[key] = .loading
        Task { [weak self] in
            let state: GRPCSchemaState
            do {
                state = .loaded(try await Self.registry(for: plan))
            } catch {
                state = .failed(error.localizedDescription)
            }
            self?.grpcSchemas[key] = state
        }
    }

    package nonisolated static func registry(for plan: GRPCPlan) async throws -> Protobuf.Registry {
        if !plan.protoFiles.isEmpty {
            let files = plan.protoFiles
            let imports = plan.importPaths
            return try await Task.detached { try GRPCProtoc.registry(files: files, importPaths: imports) }.value
        }
        let (connection, prefix) = try await connect(plan)
        defer { connection.close() }
        return try await GRPCReflection.registry(connection, metadata: plan.metadata, prefix: prefix)
    }

    /// A connection to `plan`'s server, its client certificate presented
    /// if it has one; and the path prefix its address gives the methods.
    package nonisolated static func connect(_ plan: GRPCPlan) async throws -> (GRPCConnection, prefix: String) {
        guard let endpoint = GRPCConnection.endpoint(plan.address) else { throw GRPCPlan.Problem(message: "The URL isn't an address: “\(plan.address)”.") }
        let identity = try plan.clientCertificate.map(GRPCClientIdentity.load)
        let connection = try await GRPCConnection.connect(
            host: endpoint.host, port: endpoint.port, tls: endpoint.tls, verify: plan.verifyTLS, identity: identity)
        return (connection, endpoint.prefix)
    }

    package func grpcResult(for url: URL) -> GRPCResult? { grpcResults[Self.key(url)] }

    /// One call of `plan`, start to end: its schema (`known`, else read),
    /// its messages encoded by the method's input type, the replies
    /// decoded by its output type. `began` is told the method's kind and
    /// what is sent once it is known; `received`, each reply as it comes.
    /// What the editor's Send, an agent's `api_send` and the Runner share.
    package nonisolated static func callGRPC(
        _ plan: GRPCPlan, registry known: Protobuf.Registry?, timeout: TimeInterval,
        began: @escaping @Sendable (_ kind: String, _ sent: [JSONValue]) -> Void = { _, _ in },
        received: @escaping @Sendable (JSONValue) -> Void = { _ in }
    ) async throws -> (result: GRPCResult, registry: Protobuf.Registry) {
        let started = Date()
        let registry: Protobuf.Registry
        if let known { registry = known } else { registry = try await Self.registry(for: plan) }
        guard !plan.method.isEmpty else { throw GRPCPlan.Problem(message: "Pick a method.") }
        guard let (_, method) = registry.method(path: plan.method) else {
            throw GRPCPlan.Problem(message: "The server has no method \(plan.method) — it has \(registry.paths.joined(separator: ", ")).")
        }
        // One message for a unary call or a server stream; every one for the rest.
        let messages = method.clientStreaming ? plan.messages : Array(plan.messages.prefix(1))
        let encoded = try (messages.isEmpty ? [JSONValue.object([:])] : messages).map {
            try Protobuf.encode($0, as: method.input, registry: registry)
        }
        let (connection, prefix) = try await connect(plan)
        defer { connection.close() }
        began(method.kind, messages)
        let output = method.output
        let reply = try await connection.call(prefix + plan.method, metadata: plan.metadata, messages: encoded, timeout: timeout) { data in
            received((try? Protobuf.decode(data, as: output, registry: registry)) ?? .string(data.base64EncodedString()))
        }
        let replies = try reply.messages.map { try Protobuf.decode($0, as: output, registry: registry) }
        let result = GRPCResult(
            method: plan.method, kind: method.kind, sent: messages, received: replies, status: reply.status, statusMessage: reply.statusMessage,
            headers: reply.headers.map { "\($0.name): \($0.value)" }, trailers: reply.trailers.map { "\($0.name): \($0.value)" },
            duration: Date().timeIntervalSince(started))
        return (result, registry)
    }

    /// The schema read for `plan` already, if it was.
    private func knownRegistry(_ plan: GRPCPlan) -> Protobuf.Registry? {
        if case .loaded(let registry)? = grpcSchemas[Self.grpcSchemaKey(plan)] { registry } else { nil }
    }

    /// Sends it, unasked — `sendGRPC` asks first on production: its schema
    /// read (or reused), its messages encoded by the method's input type,
    /// the replies shown as they arrive. `environment`: the one a
    /// production question was asked about, else the panel's pick.
    func dispatchGRPC(_ file: BruFile, at url: URL, environment: EnvironmentChoice = .panel) {
        let key = Self.key(url)
        grpcTasks[key]?.cancel()
        // Another call of the request ends the stream it had open.
        grpcStreams[key]?.close()
        var result = GRPCResult(method: file.grpcMethod, running: true)
        let plan: GRPCPlan
        do {
            plan = try grpcPlan(file, at: url, environment: environment)
        } catch {
            result.running = false
            result.error = error.localizedDescription
            if Self.isStreaming(file.grpcMethodType) {
                grpcStream(for: url).fail(error.localizedDescription)
            } else {
                grpcResults[key] = result
            }
            return
        }
        // A stream — server, client or both — is held open (API-G13):
        // replies listed as they come, messages sent one at a time.
        let known = knownRegistry(plan)
        if Self.isStreaming(known?.method(path: plan.method)?.1.kind ?? file.grpcMethodType) {
            let schemaKey = Self.grpcSchemaKey(plan)
            grpcStream(for: url).start(plan, registry: known) { [weak self] registry in self?.grpcSchemas[schemaKey] = .loaded(registry) }
            return
        }
        grpcResults[key] = result
        let schemaKey = Self.grpcSchemaKey(plan)
        let timeout = options.timeout
        grpcTasks[key] = Task { [weak self] in
            let started = Date()
            do {
                let (done, registry) = try await Self.callGRPC(
                    plan, registry: known, timeout: timeout,
                    began: { kind, sent in
                        Task { @MainActor in
                            self?.grpcResults[key]?.kind = kind
                            self?.grpcResults[key]?.sent = sent
                        }
                    },
                    received: { json in Task { @MainActor in self?.grpcResults[key]?.received.append(json) } })
                guard !Task.isCancelled else { return }
                self?.grpcSchemas[schemaKey] = .loaded(registry)
                self?.grpcResults[key] = done
            } catch {
                guard !Task.isCancelled else { return }
                self?.grpcResults[key]?.running = false
                self?.grpcResults[key]?.error = error.localizedDescription
                self?.grpcResults[key]?.duration = Date().timeIntervalSince(started)
            }
        }
    }

    /// Calls the gRPC request in `file` and waits for it — an agent's
    /// `api_send` and the Runner's way in (API-N8). Its result is the
    /// request's, as the editor shows it.
    package func runGRPC(_ file: BruFile, at url: URL, environment: EnvironmentChoice = .panel) async -> GRPCResult {
        let key = Self.key(url)
        var result = GRPCResult(method: file.grpcMethod)
        let started = Date()
        do {
            let plan = try grpcPlan(file, at: url, environment: environment)
            let (done, registry) = try await Self.callGRPC(plan, registry: knownRegistry(plan), timeout: options.timeout)
            grpcSchemas[Self.grpcSchemaKey(plan)] = .loaded(registry)
            result = done
        } catch {
            result.error = error.localizedDescription
            result.duration = Date().timeIntervalSince(started)
        }
        // A call of the editor's going on keeps its own.
        if grpcResults[key]?.running != true { grpcResults[key] = result }
        return result
    }

    package func cancelGRPC(_ url: URL) {
        let key = Self.key(url)
        if let stream = grpcStreams[key], stream.isActive { return stream.cancel() }
        grpcTasks[key]?.cancel()
        grpcTasks[key] = nil
        grpcResults[key]?.running = false
        grpcResults[key]?.error = "Cancelled."
    }
}
