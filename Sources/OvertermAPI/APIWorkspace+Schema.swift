import Foundation

extension GRPCResult {
    /// The call as an HTTP request's result, for what reads those — the
    /// Runner, its report, an agent's run summary (API-N8): a reply is
    /// HTTP's 200 (gRPC answers every call over HTTP/2 with it), its
    /// messages the body, its headers and trailers the headers; a status
    /// other than OK, or no reply, is the error.
    package var executionResult: APIExecution.Result {
        var result = APIExecution.Result()
        guard let status else {
            result.error = error ?? "No reply."
            return result
        }
        let body: JSONValue = received.count == 1 ? received[0] : .array(received)
        let headers = (self.headers + trailers).map { line -> APIResponse.Header in
            guard let colon = line.range(of: ": ") else { return APIResponse.Header(name: line, value: "") }
            return APIResponse.Header(name: String(line[..<colon.lowerBound]), value: String(line[colon.upperBound...]))
        }
        result.response = APIResponse(status: 200, headers: headers, body: Data(body.pretty.utf8), duration: duration * 1000)
        if status != 0 { result.error = "gRPC \(statusName) (\(status))" + (statusMessage.isEmpty ? "" : ": \(statusMessage)") }
        return result
    }
}

extension APIWorkspace {
    package enum SchemaProblem: LocalizedError {
        case notASchemaRequest(String)
        case server(String)
        package var errorDescription: String? {
            switch self {
            case .notASchemaRequest(let name): "“\(name)” is neither a GraphQL nor a gRPC request: api_schema reads those; api_send sends this one."
            case .server(let message): message
            }
        }
    }

    /// The schema of the GraphQL or gRPC request at `url`, as an agent
    /// reads it (`api_schema`, API-N8): GraphQL's by introspection — the
    /// request as Send makes it —, gRPC's from its .proto files or the
    /// server's reflection. Kept as the editor's is, for the session.
    package func schemaText(for url: URL, environment: EnvironmentChoice) async throws -> String {
        let file = BruFile(parsing: try String(contentsOf: url, encoding: .utf8))
        if file.isGRPC {
            let plan = try grpcPlan(file, at: url, environment: environment)
            let key = Self.grpcSchemaKey(plan)
            let registry: Protobuf.Registry
            if case .loaded(let known)? = grpcSchemas[key] {
                registry = known
            } else {
                registry = try await Self.registry(for: plan)
                grpcSchemas[key] = .loaded(registry)
            }
            return APISchemaText.grpc(registry, method: plan.method)
        }
        guard file.requestType == "graphql" || file.bodyMode == .graphql else { throw SchemaProblem.notASchemaRequest(file.name) }
        let plan = try graphQLPlan(file, at: url, environment: environment)
        let key = plan.url.absoluteString
        if case .loaded(let schema)? = graphQLSchemas[key] { return APISchemaText.graphQL(schema) }
        let response = try await client(for: collection(containing: url)?.root).send(plan, options: options)
        guard response.status < 400 else {
            throw SchemaProblem.server("The server answered \(response.status): \(String(decoding: response.body.prefix(300), as: UTF8.self))")
        }
        let schema = try GraphQLSchema.parse(response.body)
        graphQLSchemas[key] = .loaded(schema)
        return APISchemaText.graphQL(schema)
    }
}
