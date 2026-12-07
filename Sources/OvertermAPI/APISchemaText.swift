import Foundation

/// A schema as an agent reads it (`api_schema`, API-N8): a GraphQL
/// endpoint's types and their fields, a gRPC server's services, methods
/// and the shapes of their messages. Text, bounded. Pure.
package enum APISchemaText {
    /// The most characters an answer holds.
    package static let limit = 60_000

    /// The roots first, then every other type a person reads; a type's
    /// fields with their arguments and types, an input's fields, an enum's
    /// values.
    package static func graphQL(_ schema: GraphQLSchema, limit: Int = limit) -> String {
        var lines: [String] = []
        let roots = [("Query", schema.queryType), ("Mutation", schema.mutationType), ("Subscription", schema.subscriptionType)]
        let named = roots.compactMap { root, type in type.map { "\(root): \($0)" } }
        lines.append("GraphQL schema — " + (named.isEmpty ? "no root types" : named.joined(separator: ", ")))
        for type in schema.browsable {
            lines.append("")
            let kind = type.kind.lowercased().replacingOccurrences(of: "_", with: " ")
            var head = "\(kind) \(type.name)"
            if !type.interfaces.isEmpty { head += " implements " + type.interfaces.joined(separator: " & ") }
            if !type.possibleTypes.isEmpty, type.kind == "UNION" { head += " = " + type.possibleTypes.joined(separator: " | ") }
            lines.append(head)
            if let description = type.description?.trimmingCharacters(in: .whitespacesAndNewlines), !description.isEmpty {
                lines.append("  # " + oneLine(description))
            }
            for field in type.fields {
                let arguments = field.arguments.map { "\($0.name): \($0.type.display)" + ($0.defaultValue.map { " = \($0)" } ?? "") }
                var line = "  \(field.name)" + (arguments.isEmpty ? "" : "(\(arguments.joined(separator: ", ")))") + ": \(field.type.display)"
                if let deprecation = field.deprecation { line += " (deprecated: \(oneLine(deprecation)))" }
                lines.append(line)
            }
            for input in type.inputFields {
                lines.append("  \(input.name): \(input.type.display)" + (input.defaultValue.map { " = \($0)" } ?? ""))
            }
            if !type.enumValues.isEmpty { lines.append("  " + type.enumValues.joined(separator: " | ")) }
        }
        return cut(lines.joined(separator: "\n"), limit: limit)
    }

    /// Each service's methods — `/package.Service/Method`, its kind, its
    /// input and output — then every message they reach, field by field,
    /// and the enums those name. `method`: the request's own method, said
    /// first.
    package static func grpc(_ registry: Protobuf.Registry, method: String? = nil, limit: Int = limit) -> String {
        var lines: [String] = []
        if let method, !method.isEmpty {
            lines.append(registry.method(path: method) == nil ? "The request's method \(method) isn't one of the server's." : "The request calls \(method).")
            lines.append("")
        }
        var reached: [String] = []
        func reach(_ name: String) {
            guard !reached.contains(name), let message = registry.messages[name] else { return }
            reached.append(name)
            for field in message.fields where field.isMessage { reach(field.typeName) }
        }
        for service in registry.services {
            lines.append("service \(service.fullName)")
            for item in service.methods {
                let input = (item.clientStreaming ? "stream " : "") + bare(item.input)
                let output = (item.serverStreaming ? "stream " : "") + bare(item.output)
                lines.append("  /\(service.fullName)/\(item.name)(\(input)) returns (\(output)) — \(item.kind)")
                reach(item.input)
                reach(item.output)
            }
            lines.append("")
        }
        if registry.services.isEmpty { lines.append("No services.") }
        var enums: [String] = []
        for name in reached {
            guard let message = registry.messages[name], !message.isMapEntry else { continue }
            lines.append("message \(bare(name)) {")
            for field in message.fields {
                lines.append("  \(field.jsonName): \(fieldType(field, registry: registry)) = \(field.number)")
                if field.isEnum, !enums.contains(field.typeName) { enums.append(field.typeName) }
            }
            lines.append("}")
        }
        for name in enums {
            guard let item = registry.enums[name] else { continue }
            lines.append("enum \(bare(name)) { " + item.values.map { $0.name }.joined(separator: " | ") + " }")
        }
        return cut(lines.joined(separator: "\n"), limit: limit)
    }

    /// A field's type as JSON writes it: `string`, `int64`, `repeated
    /// Item`, `map<string, int32>`.
    package static func fieldType(_ field: Protobuf.Field, registry: Protobuf.Registry) -> String {
        if let entry = registry.messages[field.typeName], entry.isMapEntry,
            let key = entry.fields.first(where: { $0.number == 1 }), let value = entry.fields.first(where: { $0.number == 2 })
        {
            return "map<\(fieldType(key, registry: registry)), \(fieldType(value, registry: registry))>"
        }
        let names: [Int: String] = [
            1: "double", 2: "float", 3: "int64", 4: "uint64", 5: "int32", 6: "fixed64", 7: "fixed32", 8: "bool", 9: "string", 12: "bytes",
            13: "uint32", 15: "sfixed32", 16: "sfixed64", 17: "sint32", 18: "sint64",
        ]
        let base = field.isMessage || field.isEnum ? bare(field.typeName) : names[field.type] ?? "type \(field.type)"
        return (field.repeated ? "repeated " : "") + base
    }

    /// `.pkg.Item` → `pkg.Item`.
    private static func bare(_ name: String) -> String { name.hasPrefix(".") ? String(name.dropFirst()) : name }

    private static func oneLine(_ text: String) -> String {
        text.components(separatedBy: .newlines).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }.joined(separator: " ")
    }

    private static func cut(_ text: String, limit: Int) -> String {
        guard text.count > limit else { return text }
        return String(text.prefix(limit)) + "\n… cut at \(limit) characters"
    }
}
