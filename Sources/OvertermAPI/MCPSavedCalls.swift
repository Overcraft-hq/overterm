import Foundation

/// A tool call kept by name for a server (API-N10): its tool and its
/// arguments, so one tried while building a server is called again in
/// the next session — one at a time, or all of a server's as a smoke
/// check. A secret argument's value (an argument whose name `Secrets` says
/// is secret) is kept in the keychain, the file holding a placeholder.
package struct MCPSavedCall: Codable, Equatable, Identifiable, Sendable {
    package var id: UUID
    package var name: String
    package var tool: String
    /// The arguments as JSON text, a secret's value `placeholder`.
    package var arguments: String
    /// The top-level arguments whose values are in the keychain.
    package var secretArguments: [String]

    package init(id: UUID = UUID(), name: String, tool: String, arguments: String, secretArguments: [String] = []) {
        self.id = id
        self.name = name
        self.tool = tool
        self.arguments = arguments
        self.secretArguments = secretArguments
    }

    package static let placeholder = "‹in the keychain›"

    /// `arguments` split: what the file keeps, each secret's value (as
    /// JSON text) for the keychain. Pure.
    package static func split(_ arguments: JSONValue) -> (kept: JSONValue, secrets: [String: String]) {
        guard case .object(var object) = arguments else { return (arguments, [:]) }
        var secrets: [String: String] = [:]
        for (key, value) in object where Secrets.isSecret(key) && value != .null && value != .string("") {
            secrets[key] = value.pretty
            object[key] = .string(placeholder)
        }
        return (.object(object), secrets)
    }

    /// The kept arguments with each secret's value put back; one the
    /// keychain no longer has stays the placeholder. Pure.
    package static func restore(_ kept: JSONValue, secrets: [String: String]) -> JSONValue {
        guard case .object(var object) = kept else { return kept }
        for (key, text) in secrets {
            object[key] = (try? JSONDecoder().decode(JSONValue.self, from: Data(text.utf8))) ?? .string(text)
        }
        return .object(object)
    }
}

/// One saved call's outcome in a smoke check.
package struct MCPSmokeResult: Equatable, Identifiable, Sendable {
    package var id: UUID
    package var name: String
    package var tool: String
    /// Nil while it runs.
    package var passed: Bool?
    package var duration: TimeInterval
    /// The error, or the outcome's first line.
    package var detail: String

    package init(id: UUID, name: String, tool: String, passed: Bool? = nil, duration: TimeInterval = 0, detail: String = "") {
        self.id = id
        self.name = name
        self.tool = tool
        self.passed = passed
        self.duration = duration
        self.detail = detail
    }

    /// A tool's answer as the check reads it: an `isError` result fails,
    /// its first text said.
    package static func judged(_ value: JSONValue) -> (passed: Bool, detail: String) {
        let text = value["content"].array?.compactMap { $0["text"].string }.first ?? value.pretty
        let line = text.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
        return (value["isError"].bool != true, String(line.prefix(200)))
    }
}

/// The saved calls of every server, in Overterm's folder
/// (`AppEnvironment.mcpCallsFile`), by the server's id; secrets in
/// `MCPSecrets`. Nil file: memory only (tests).
@MainActor
package final class MCPSavedCalls {
    private let file: URL?
    private let secrets: MCPSecrets
    private var table: [String: [MCPSavedCall]]?

    package init(file: URL?, secrets: MCPSecrets) {
        self.file = file
        self.secrets = secrets
    }

    private func load() -> [String: [MCPSavedCall]] {
        if let table { return table }
        let read = file.flatMap { try? Data(contentsOf: $0) }.flatMap { try? JSONDecoder().decode([String: [MCPSavedCall]].self, from: $0) } ?? [:]
        table = read
        return read
    }

    private func write(_ all: [String: [MCPSavedCall]]) {
        table = all
        guard let file else { return }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(all) else { return }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: file, options: .atomic)
    }

    private static func secretServer(_ server: String, _ call: UUID) -> String { "calls|\(server)|\(call.uuidString)" }

    package func calls(server: String) -> [MCPSavedCall] { load()[server] ?? [] }

    /// Keeps `arguments` for `tool` as `name` — over a call of that name.
    @discardableResult
    package func save(name: String, tool: String, arguments: JSONValue, server: String) -> MCPSavedCall {
        var all = load()
        var list = all[server] ?? []
        let id = list.first { $0.name == name }?.id ?? UUID()
        if let old = list.first(where: { $0.id == id }) {
            for key in old.secretArguments { secrets.set(nil, server: Self.secretServer(server, id), name: key) }
        }
        let (kept, secretValues) = MCPSavedCall.split(arguments)
        for (key, value) in secretValues { secrets.set(value, server: Self.secretServer(server, id), name: key) }
        let call = MCPSavedCall(id: id, name: name, tool: tool, arguments: kept.pretty, secretArguments: secretValues.keys.sorted())
        list.removeAll { $0.id == id }
        list.append(call)
        all[server] = list
        write(all)
        return call
    }

    /// The call's arguments, its secrets back from the keychain.
    package func arguments(of call: MCPSavedCall, server: String) -> JSONValue {
        let kept = (try? JSONDecoder().decode(JSONValue.self, from: Data(call.arguments.utf8))) ?? .object([:])
        var values: [String: String] = [:]
        for key in call.secretArguments {
            if let value = secrets.value(server: Self.secretServer(server, call.id), name: key) { values[key] = value }
        }
        return MCPSavedCall.restore(kept, secrets: values)
    }

    package func remove(_ call: MCPSavedCall, server: String) {
        var all = load()
        all[server]?.removeAll { $0.id == call.id }
        if all[server]?.isEmpty == true { all[server] = nil }
        for key in call.secretArguments { secrets.set(nil, server: Self.secretServer(server, call.id), name: key) }
        write(all)
    }
}
