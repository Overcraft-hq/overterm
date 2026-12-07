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
    /// The paths (JSON Pointers; a bare name: a top-level argument) of the
    /// arguments whose values are in the keychain.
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
    /// JSON text) for the keychain by its path — a JSON Pointer, `/auth/token`,
    /// `/headers/0/api_key` —: a value under a key `Secrets` says is secret,
    /// at any depth, whole. Pure.
    package static func split(_ arguments: JSONValue) -> (kept: JSONValue, secrets: [String: String]) {
        var found: [String: String] = [:]
        func walk(_ value: JSONValue, _ path: String, depth: Int) -> JSONValue {
            guard depth < maxDepth else { return value }
            switch value {
            case .object(let object):
                var out = object
                for (key, child) in object {
                    let childPath = path + "/" + escaped(key)
                    if Secrets.isSecret(key), child != .null, child != .string("") {
                        found[childPath] = child.pretty
                        out[key] = .string(placeholder)
                    } else {
                        out[key] = walk(child, childPath, depth: depth + 1)
                    }
                }
                return .object(out)
            case .array(let items):
                return .array(items.enumerated().map { walk($0.element, path + "/" + String($0.offset), depth: depth + 1) })
            default:
                return value
            }
        }
        return (walk(arguments, "", depth: 0), found)
    }

    /// The kept arguments with each secret's value put back at its path;
    /// one the keychain no longer has stays the placeholder. A path without
    /// a leading `/` is a top-level argument's name, as calls saved before
    /// nested secrets were kept. Pure.
    package static func restore(_ kept: JSONValue, secrets: [String: String]) -> JSONValue {
        var value = kept
        for (path, text) in secrets {
            let decoded = (try? JSONDecoder().decode(JSONValue.self, from: Data(text.utf8))) ?? .string(text)
            value = setting(decoded, at: components(path)[...], in: value)
        }
        return value
    }

    private static let maxDepth = 64

    private static func escaped(_ key: String) -> String {
        key.replacingOccurrences(of: "~", with: "~0").replacingOccurrences(of: "/", with: "~1")
    }

    private static func components(_ path: String) -> [String] {
        guard path.hasPrefix("/") else { return [path] }
        return path.dropFirst().split(separator: "/", omittingEmptySubsequences: false).map {
            $0.replacingOccurrences(of: "~1", with: "/").replacingOccurrences(of: "~0", with: "~")
        }
    }

    private static func setting(_ new: JSONValue, at path: ArraySlice<String>, in value: JSONValue) -> JSONValue {
        guard let first = path.first else { return new }
        switch value {
        case .object(var object):
            if path.count == 1 {
                object[first] = new
            } else if let child = object[first] {
                object[first] = setting(new, at: path.dropFirst(), in: child)
            }
            return .object(object)
        case .array(var items):
            guard let index = Int(first), items.indices.contains(index) else { return value }
            items[index] = setting(new, at: path.dropFirst(), in: items[index])
            return .array(items)
        default:
            return value
        }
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
