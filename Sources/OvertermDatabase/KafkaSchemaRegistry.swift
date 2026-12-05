import Foundation

/// A Confluent Schema Registry (or one that speaks its REST API: Redpanda's,
/// Karapace, Apicurio's compatibility API): the schemas Confluent's
/// serializers name in the five bytes before a value — magic 0 and the
/// schema's id. Schemas are fetched by id and kept for the connection;
/// a fetch that failed is tried again after a minute. Its password is the
/// keychain's (`DatabaseSecretKind.registry`). docs/architecture.md, Kafka.
package actor KafkaSchemaRegistry {
    /// A schema as the registry has it, its references' texts fetched too.
    package struct Fetched: Sendable {
        package let id: Int32
        /// AVRO, PROTOBUF or JSON — the registry leaves AVRO out.
        package let type: String
        package let text: String
        package let references: [String]
    }

    /// A schema ready to read values with.
    package enum Schema: Sendable {
        case avro(KafkaAvro.Parsed)
        case protobuf(KafkaProtobuf.Pool)
        case json
        /// Fetched, but not read: protobuf by field numbers, anything else shown as it is.
        case unread(type: String, why: String)
    }

    package let base: URL
    private let user: String
    private let password: String?
    private let session: URLSession
    private var known: [Int32: Schema] = [:]
    private var failed: [Int32: (message: String, at: Date)] = [:]
    private var fetching: [Int32: Task<Schema, Error>] = [:]

    /// A schema's answer is at most this; a value of the registry's API never comes near.
    static let answerLimit = 4 << 20

    package init?(_ connection: DatabaseConnection, password: String?) {
        guard let base = Self.url(connection.schemaRegistry) else { return nil }
        self.base = base
        user = connection.registryUser.trimmingCharacters(in: .whitespaces)
        self.password = password
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 10
        configuration.timeoutIntervalForResource = 30
        configuration.httpCookieStorage = nil
        configuration.urlCache = nil
        session = URLSession(configuration: configuration)
    }

    /// The registry's address: http or https, no user or password in it
    /// (they have their own fields), no query. nil when there is none.
    package static func url(_ text: String) -> URL? {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty, let url = URL(string: trimmed.hasSuffix("/") ? String(trimmed.dropLast()) : trimmed),
            ["http", "https"].contains(url.scheme?.lowercased() ?? ""), url.host?.isEmpty == false, url.user == nil, url.password == nil,
            url.query == nil
        else { return nil }
        return url
    }

    /// What's wrong with a registry address as typed; nil when it is fine or empty.
    package static func problem(_ text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty, url(trimmed) == nil else { return nil }
        if let url = URL(string: trimmed), url.user != nil || url.password != nil {
            return "The Schema Registry's user and password go in their own fields, not in its address."
        }
        return "The Schema Registry is an http:// or https:// address, like https://registry.example.com:8081."
    }

    /// The request for a path under the registry, signed with Basic auth when a user is given.
    package nonisolated func request(_ path: String) -> URLRequest {
        var request = URLRequest(url: base.appendingPathComponent(path))
        request.setValue("application/vnd.schemaregistry.v1+json, application/json", forHTTPHeaderField: "Accept")
        if !user.isEmpty {
            let token = Data("\(user):\(password ?? "")".utf8).base64EncodedString()
            request.setValue("Basic \(token)", forHTTPHeaderField: "Authorization")
        }
        return request
    }

    private func get(_ path: String) async throws -> [String: Any] {
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: request(path))
        } catch {
            throw KafkaDecodeFailure("the Schema Registry at \(base.absoluteString) couldn't be reached — \(error.localizedDescription)")
        }
        guard data.count <= Self.answerLimit else { throw KafkaDecodeFailure("the Schema Registry's answer is over 4 MB") }
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        switch status {
        case 200..<300:
            guard let object else { throw KafkaDecodeFailure("the Schema Registry's answer isn't JSON") }
            return object
        case 401, 403: throw KafkaDecodeFailure("the Schema Registry refused the user or password (\(status))")
        case 404: throw KafkaDecodeFailure("the Schema Registry has no such schema (\(object?["message"] as? String ?? "404"))")
        default: throw KafkaDecodeFailure("the Schema Registry answered \(status): \(object?["message"] as? String ?? "")")
        }
    }

    /// The registry's subjects: Test Connection's check that it answers.
    package func subjects() async throws -> Int {
        let (data, response): (Data, URLResponse)
        do {
            (data, response) = try await session.data(for: request("subjects"))
        } catch {
            throw KafkaDecodeFailure("the Schema Registry at \(base.absoluteString) couldn't be reached — \(error.localizedDescription)")
        }
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        if status == 401 || status == 403 { throw KafkaDecodeFailure("the Schema Registry refused the user or password (\(status))") }
        guard status == 200, let list = (try? JSONSerialization.jsonObject(with: data)) as? [Any] else {
            throw KafkaDecodeFailure("\(base.absoluteString) didn't answer as a Schema Registry (\(status))")
        }
        return list.count
    }

    /// The schema with that id, its references fetched too (8 deep, 32 in all).
    package func fetch(_ id: Int32) async throws -> Fetched {
        let answer = try await get("schemas/ids/\(id)")
        guard let text = answer["schema"] as? String else { throw KafkaDecodeFailure("schema \(id) came without its text") }
        var references: [String] = []
        var seen: Set<String> = []
        try await gather(answer["references"], into: &references, seen: &seen, depth: 0)
        return Fetched(id: id, type: (answer["schemaType"] as? String ?? "AVRO").uppercased(), text: text, references: references)
    }

    /// References depth first: a referenced schema's own references before it.
    private func gather(_ list: Any?, into out: inout [String], seen: inout Set<String>, depth: Int) async throws {
        guard let list = list as? [[String: Any]], !list.isEmpty else { return }
        guard depth < 8 else { throw KafkaDecodeFailure("the schema's references nest over 8 deep") }
        for reference in list {
            guard let subject = reference["subject"] as? String else { continue }
            let version = (reference["version"] as? Int).map(String.init) ?? "latest"
            let key = "\(subject)@\(version)"
            guard !seen.contains(key) else { continue }
            seen.insert(key)
            guard seen.count <= 32 else { throw KafkaDecodeFailure("the schema has over 32 references") }
            let encoded = subject.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~"))) ?? subject
            let answer = try await get("subjects/\(encoded)/versions/\(version)")
            try await gather(answer["references"], into: &out, seen: &seen, depth: depth + 1)
            if let text = answer["schema"] as? String { out.append(text) }
        }
    }

    /// The schema for an id, read: kept for the connection once fetched.
    package func schema(_ id: Int32) async throws -> Schema {
        if let schema = known[id] { return schema }
        if let failure = failed[id], Date().timeIntervalSince(failure.at) < 60 { throw KafkaDecodeFailure(failure.message) }
        if let pending = fetching[id] { return try await pending.value }
        let task = Task { () throws -> Schema in Self.read(try await self.fetch(id)) }
        fetching[id] = task
        defer { fetching[id] = nil }
        do {
            let schema = try await task.value
            known[id] = schema
            failed[id] = nil
            return schema
        } catch {
            let message = (error as? KafkaDecodeFailure)?.message ?? error.localizedDescription
            failed[id] = (message, Date())
            throw KafkaDecodeFailure(message)
        }
    }

    /// A fetched schema parsed for its type.
    package static func read(_ fetched: Fetched) -> Schema {
        do {
            switch fetched.type {
            case "AVRO": return .avro(try KafkaAvro.parse(fetched.text, references: fetched.references))
            case "PROTOBUF": return .protobuf(try KafkaProtobuf.parse(fetched.text, references: fetched.references))
            case "JSON": return .json
            default: return .unread(type: fetched.type, why: "Overterm doesn't read \(fetched.type) schemas")
            }
        } catch {
            return .unread(type: fetched.type, why: (error as? KafkaDecodeFailure)?.message ?? error.localizedDescription)
        }
    }
}

/// A key's or value's bytes as Confluent's serializers frame them, and what
/// they read as against their schema. Pure.
package enum KafkaSchemaValue {
    /// Magic byte 0, then the schema id, big-endian; nil when the bytes aren't framed so.
    package static func frame(_ bytes: [UInt8]?) -> (id: Int32, payload: ArraySlice<UInt8>)? {
        guard let bytes, bytes.count >= 5, bytes[0] == 0 else { return nil }
        let id = Int32(bitPattern: UInt32(bytes[1]) << 24 | UInt32(bytes[2]) << 16 | UInt32(bytes[3]) << 8 | UInt32(bytes[4]))
        guard id > 0 else { return nil }
        return (id, bytes[5...])
    }

    /// What a framed value shows: its JSON, or why not.
    package struct Decoded: Equatable, Sendable {
        /// The value as JSON, nil when it couldn't be read.
        package var json: String?
        /// The schema column's words: "Avro #3", "Protobuf #4 .shop.Order", or why not decoded.
        package var said: String
        /// A problem worth a line under the grid, once.
        package var problem: String?
    }

    /// The JSON a value is shown as is cut here, as text values are.
    package static let shownLimit = 50_000

    package static func decode(_ payload: ArraySlice<UInt8>, id: Int32, schema: KafkaSchemaRegistry.Schema) -> Decoded {
        func shown(_ json: KafkaJSON) -> String {
            let text = json.text
            return text.count > shownLimit ? String(text.prefix(shownLimit)) + "… (\(text.utf8.count) bytes)" : text
        }
        switch schema {
        case .avro(let parsed):
            do {
                return Decoded(json: shown(try KafkaAvro.decode(payload, parsed)), said: "Avro #\(id)")
            } catch {
                let why = (error as? KafkaDecodeFailure)?.message ?? "\(error)"
                return Decoded(json: nil, said: "Avro #\(id) — not decoded: \(why)", problem: "Avro schema \(id): \(why) — those values are shown as bytes.")
            }
        case .protobuf(let pool):
            do {
                let (name, start) = try KafkaProtobuf.messageName(payload, in: pool)
                let json = try KafkaProtobuf.decode(payload[start...], message: name, pool: pool)
                return Decoded(json: shown(json), said: "Protobuf #\(id) \(name.hasPrefix(".") ? String(name.dropFirst()) : name)")
            } catch {
                let why = (error as? KafkaDecodeFailure)?.message ?? "\(error)"
                return byNumbers(payload, id: id, why: why)
            }
        case .json:
            guard let text = String(bytes: payload, encoding: .utf8) else {
                return Decoded(json: nil, said: "JSON Schema #\(id) — not UTF-8", problem: "JSON Schema \(id): a value isn't UTF-8 — shown as bytes.")
            }
            return Decoded(json: text.count > shownLimit ? String(text.prefix(shownLimit)) + "…" : text, said: "JSON Schema #\(id)")
        case .unread(let type, let why):
            if type == "PROTOBUF" { return byNumbers(payload, id: id, why: why) }
            return Decoded(json: nil, said: "\(type.capitalized) #\(id) — not decoded: \(why)", problem: "Schema \(id): \(why) — those values are shown as bytes.")
        }
    }

    /// Protobuf whose schema couldn't be read: by field numbers, said so.
    private static func byNumbers(_ payload: ArraySlice<UInt8>, id: Int32, why: String) -> Decoded {
        let note = "Protobuf schema \(id) couldn't be read (\(why)) — its values are shown by field number."
        guard let start = try? KafkaProtobuf.skipIndexes(payload), let json = try? KafkaProtobuf.decodeByNumbers(payload[start...]) else {
            return Decoded(json: nil, said: "Protobuf #\(id) — not decoded: \(why)", problem: "Protobuf schema \(id): \(why) — those values are shown as bytes.")
        }
        let text = json.text
        return Decoded(json: text.count > shownLimit ? String(text.prefix(shownLimit)) + "…" : text, said: "Protobuf #\(id) by field number", problem: note)
    }
}
