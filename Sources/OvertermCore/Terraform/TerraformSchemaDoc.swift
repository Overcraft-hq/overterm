import Foundation

/// A resource or data source type's argument reference (TF-N7), from its
/// provider's own schema — `terraform providers schema -json`, the one the
/// installed provider answers with, so the version the lock file pins.
/// Pure: decoded by allow-list (names, types, flags, descriptions), every
/// description cut, nested blocks to a depth; nothing else of the schema
/// is kept.
package struct TerraformSchemaDoc: Equatable, Sendable {
    package enum Kind: String, Sendable, CaseIterable {
        case resource
        case dataSource = "data"

        /// The schema's key for it.
        var schemaKey: String { self == .resource ? "resource_schemas" : "data_source_schemas" }
        /// The registry's folder for it.
        var registryFolder: String { self == .resource ? "resources" : "data-sources" }
        package var title: String { self == .resource ? "resource" : "data source" }
    }

    package struct Argument: Equatable, Sendable {
        package var name: String
        /// HCL's spelling: `string`, `list(string)`, `map(object({…}))`.
        package var type: String
        package var required = false
        package var optional = false
        package var computed = false
        package var sensitive = false
        package var deprecated = false
        package var description = ""

        /// Only read back: computed, never set.
        package var isAttributeOnly: Bool { computed && !required && !optional }
    }

    package struct Block: Equatable, Sendable {
        package var name: String
        /// `single`, `list`, `set`, `map`, `group`.
        package var nesting: String
        package var minItems = 0
        package var maxItems = 0
        package var description = ""
        package var arguments: [Argument] = []
        package var blocks: [Block] = []
    }

    package var kind: Kind
    package var type: String
    /// The provider's source address: `registry.terraform.io/hashicorp/aws`.
    package var provider: String
    package var description = ""
    package var deprecated = false
    package var arguments: [Argument] = []
    package var blocks: [Block] = []

    /// A description is kept up to this many characters.
    package static let maxDescription = 600
    /// Nested blocks are read this deep; deeper ones are named, empty.
    package static let maxDepth = 5

    /// The registry's page for the type at `version` (the lock file's), a
    /// link the person opens in the browser column: only for a provider
    /// from registry.terraform.io, whose pages' paths are known. None for
    /// another registry, a built-in provider, or a name that isn't one.
    package func registryURL(version: String?) -> URL? {
        let parts = provider.split(separator: "/").map(String.init)
        guard parts.count == 3, parts[0] == "registry.terraform.io" else { return nil }
        let namespace = parts[1]
        let name = parts[2]
        let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.")
        func plain(_ word: String) -> Bool { !word.isEmpty && word.unicodeScalars.allSatisfy(allowed.contains) }
        let page = type.hasPrefix(name + "_") ? String(type.dropFirst(name.count + 1)) : type
        let release = version.flatMap { plain($0) ? $0 : nil } ?? "latest"
        guard plain(namespace), plain(name), plain(page) else { return nil }
        return URL(string: "https://registry.terraform.io/providers/\(namespace)/\(name)/\(release)/docs/\(kind.registryFolder)/\(page)")
    }

    /// What the doc holds, roughly, in bytes: what the cache counts.
    package var approximateBytes: Int {
        func size(_ argument: Argument) -> Int { 64 + argument.name.utf8.count + argument.type.utf8.count + argument.description.utf8.count }
        func size(_ block: Block) -> Int {
            96 + block.name.utf8.count + block.description.utf8.count + block.arguments.reduce(0) { $0 + size($1) } + block.blocks.reduce(0) { $0 + size($1) }
        }
        return 128 + type.utf8.count + provider.utf8.count + description.utf8.count + arguments.reduce(0) { $0 + size($1) }
            + blocks.reduce(0) { $0 + size($1) }
    }
}

/// Every type `providers schema -json` describes, by kind and name. Pure.
package struct TerraformProviderSchemas: Equatable, Sendable {
    package var docs: [String: TerraformSchemaDoc] = [:]

    package init(docs: [String: TerraformSchemaDoc] = [:]) {
        self.docs = docs
    }

    package static func key(_ kind: TerraformSchemaDoc.Kind, _ type: String) -> String { kind.rawValue + "." + type }

    package func doc(_ kind: TerraformSchemaDoc.Kind, _ type: String) -> TerraformSchemaDoc? { docs[Self.key(kind, type)] }

    /// How many types of each kind it has.
    package var count: Int { docs.count }

    package var approximateBytes: Int { docs.values.reduce(0) { $0 + $1.approximateBytes } }

    package struct DecodeError: Error, Equatable, CustomStringConvertible {
        package let description: String
    }

    /// `providers schema -json`'s output. A provider or type that isn't
    /// the shape expected is left out, never guessed.
    package static func decode(_ data: Data) throws -> TerraformProviderSchemas {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw DecodeError(description: "terraform's answer isn't JSON")
        }
        guard let providers = object["provider_schemas"] as? [String: Any] else {
            throw DecodeError(description: "terraform's answer has no provider schemas")
        }
        var result = TerraformProviderSchemas()
        for (address, value) in providers {
            guard let provider = value as? [String: Any] else { continue }
            for kind in TerraformSchemaDoc.Kind.allCases {
                guard let types = provider[kind.schemaKey] as? [String: Any] else { continue }
                for (type, schema) in types {
                    guard let schema = schema as? [String: Any], let block = schema["block"] as? [String: Any] else { continue }
                    var doc = TerraformSchemaDoc(kind: kind, type: type, provider: address)
                    doc.description = cut(block["description"] as? String)
                    doc.deprecated = block["deprecated"] as? Bool ?? false
                    doc.arguments = arguments(block["attributes"])
                    doc.blocks = blocks(block["block_types"], depth: 1)
                    result.docs[key(kind, type)] = doc
                }
            }
        }
        return result
    }

    private static func cut(_ text: String?) -> String {
        guard let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return "" }
        guard text.count > TerraformSchemaDoc.maxDescription else { return text }
        return String(text.prefix(TerraformSchemaDoc.maxDescription)) + "…"
    }

    private static func arguments(_ value: Any?) -> [TerraformSchemaDoc.Argument] {
        guard let attributes = value as? [String: Any] else { return [] }
        return attributes.keys.sorted().compactMap { name in
            guard let attribute = attributes[name] as? [String: Any] else { return nil }
            var type = "dynamic"
            if let cty = attribute["type"] {
                type = typeName(cty)
            } else if let nested = attribute["nested_type"] as? [String: Any] {
                type = nestedTypeName(nested)
            }
            return TerraformSchemaDoc.Argument(
                name: name, type: type, required: attribute["required"] as? Bool ?? false, optional: attribute["optional"] as? Bool ?? false,
                computed: attribute["computed"] as? Bool ?? false, sensitive: attribute["sensitive"] as? Bool ?? false,
                deprecated: attribute["deprecated"] as? Bool ?? false, description: cut(attribute["description"] as? String))
        }
    }

    private static func blocks(_ value: Any?, depth: Int) -> [TerraformSchemaDoc.Block] {
        guard let types = value as? [String: Any] else { return [] }
        return types.keys.sorted().compactMap { name in
            guard let type = types[name] as? [String: Any] else { return nil }
            var block = TerraformSchemaDoc.Block(
                name: name, nesting: type["nesting_mode"] as? String ?? "single", minItems: type["min_items"] as? Int ?? 0, maxItems: type["max_items"] as? Int ?? 0)
            if let inner = type["block"] as? [String: Any] {
                block.description = cut(inner["description"] as? String)
                if depth < TerraformSchemaDoc.maxDepth {
                    block.arguments = arguments(inner["attributes"])
                    block.blocks = blocks(inner["block_types"], depth: depth + 1)
                }
            }
            return block
        }
    }

    /// A cty type's JSON as HCL writes the type: `"string"`, `["list","string"]`
    /// → `list(string)`, `["object",{"a":"string"}]` → `object({ a = string })`.
    /// Bounded: past a depth or a length, `…`.
    package static func typeName(_ value: Any, depth: Int = 0) -> String {
        guard depth < 8 else { return "…" }
        if let name = value as? String { return name }
        guard let array = value as? [Any], let head = array.first as? String, array.count == 2 else { return "dynamic" }
        let name: String
        switch head {
        case "list", "set", "map": name = "\(head)(\(typeName(array[1], depth: depth + 1)))"
        case "object":
            let fields = (array[1] as? [String: Any]) ?? [:]
            name = "object({ " + fields.keys.sorted().map { "\($0) = \(typeName(fields[$0] ?? "dynamic", depth: depth + 1))" }.joined(separator: ", ") + " })"
        case "tuple":
            let items = (array[1] as? [Any]) ?? []
            name = "tuple([" + items.map { typeName($0, depth: depth + 1) }.joined(separator: ", ") + "])"
        default: name = "dynamic"
        }
        return name.count > 200 ? String(name.prefix(200)) + "…" : name
    }

    /// A protocol 6 attribute's nested type: its attributes as an object, in
    /// its nesting (`list(object({ … }))`).
    private static func nestedTypeName(_ nested: [String: Any]) -> String {
        let attributes = (nested["attributes"] as? [String: Any]) ?? [:]
        let object =
            "object({ "
            + attributes.keys.sorted().map { name in
                let attribute = attributes[name] as? [String: Any]
                return "\(name) = \(attribute?["type"].map { typeName($0) } ?? "…")"
            }.joined(separator: ", ") + " })"
        let shaped: String
        switch nested["nesting_mode"] as? String {
        case "list": shaped = "list(\(object))"
        case "set": shaped = "set(\(object))"
        case "map": shaped = "map(\(object))"
        default: shaped = object
        }
        return shaped.count > 200 ? String(shaped.prefix(200)) + "…" : shaped
    }
}
