import Foundation

/// A tool's arguments as a form, when its input schema is flat (API-U13):
/// an object whose properties are each a string, a number, a whole number,
/// a boolean or one of a list of strings. Anything deeper — an object in
/// an object, an array, `anyOf`, a `type` of several — keeps the JSON
/// editor. Pure: the form
/// reads and writes the arguments' JSON text, which stays what Call sends,
/// so the form and the text are one thing seen two ways.
package struct MCPArgumentForm: Equatable, Sendable {
    package struct Field: Equatable, Sendable, Identifiable {
        package enum Kind: Equatable, Sendable {
            case string, integer, number, boolean
            case choice([String])
        }

        package var name: String
        package var kind: Kind
        package var required: Bool
        package var description: String
        package var id: String { name }
    }

    package var fields: [Field]

    /// The form for `schema`; nil when it isn't flat. Required fields first,
    /// each list by name.
    package static func make(_ schema: JSONValue) -> MCPArgumentForm? {
        guard case .object = schema else { return nil }
        let type = schema["type"].string ?? (schema["properties"] != .null ? "object" : nil)
        guard type == "object", schema["anyOf"] == .null, schema["oneOf"] == .null, schema["allOf"] == .null else { return nil }
        let required = Set((schema["required"].array ?? []).compactMap(\.string))
        var fields: [Field] = []
        for (name, property) in schema["properties"].object ?? [:] {
            guard let kind = kind(of: property) else { return nil }
            fields.append(Field(name: name, kind: kind, required: required.contains(name), description: property["description"].string ?? ""))
        }
        fields.sort { ($0.required ? 0 : 1, $0.name) < ($1.required ? 0 : 1, $1.name) }
        return MCPArgumentForm(fields: fields)
    }

    private static func kind(of property: JSONValue) -> Field.Kind? {
        guard case .object = property, property["anyOf"] == .null, property["oneOf"] == .null, property["allOf"] == .null else { return nil }
        if let options = property["enum"].array {
            let strings = options.compactMap(\.string)
            return strings.count == options.count && !strings.isEmpty ? .choice(strings) : nil
        }
        // ["string", "null"]: the one that isn't null. Two or more besides
        // null — ["string", "integer"] — is no one field: the JSON editor;
        // the check takes a value any of them takes (`unionTypes`).
        let type: String?
        if let types = property["type"].array {
            let named = types.compactMap(\.string).filter { $0 != "null" }
            type = named.count == 1 && types.count == named.count + (types.contains(.string("null")) ? 1 : 0) ? named[0] : nil
        } else {
            type = property["type"].string
        }
        switch type {
        case "string": return .string
        case "integer": return .integer
        case "number": return .number
        case "boolean": return .boolean
        default: return nil
        }
    }

    // MARK: The arguments' text, read and written

    /// The arguments' object, or empty when the text isn't one.
    package static func object(of text: String) -> [String: JSONValue] {
        (try? JSONDecoder().decode(JSONValue.self, from: Data(text.utf8)))?.object ?? [:]
    }

    /// What a field shows: a string as it is, a number as written, a
    /// boolean as true or false, nothing for a value that isn't there.
    package static func display(_ value: JSONValue?) -> String {
        guard let value else { return "" }
        switch value {
        case .string(let text): return text
        case .int(let number): return String(number)
        case .double(let number): return number == number.rounded() && abs(number) < 1e15 ? String(Int(number)) : String(number)
        case .bool(let flag): return flag ? "true" : "false"
        case .null: return ""
        case .array, .object: return value.pretty
        }
    }

    /// The text with `field` set from what was typed: a number when it reads
    /// as one (else kept as typed, for the check to name), an optional field
    /// left empty taken out rather than sent as "".
    package static func setting(_ field: Field, to typed: String, in text: String) -> String {
        var object = object(of: text)
        let trimmed = typed.trimmingCharacters(in: .whitespaces)
        if typed.isEmpty && !field.required && field.kind != .boolean {
            object[field.name] = nil
        } else {
            switch field.kind {
            case .string, .choice: object[field.name] = .string(typed)
            case .boolean: object[field.name] = .bool(typed == "true")
            case .integer: object[field.name] = Int(trimmed).map(JSONValue.int) ?? .string(typed)
            case .number:
                if let whole = Int(trimmed) {
                    object[field.name] = .int(whole)
                } else if let number = Double(trimmed), number.isFinite {
                    object[field.name] = .double(number)
                } else {
                    object[field.name] = .string(typed)
                }
            }
        }
        return JSONValue.object(object).pretty
    }

    /// Whether `typed` already says `stored` — "1." and "1.50" say 1 and
    /// 1.5 — so a field being typed into keeps what was typed instead of
    /// showing the stored value over it (which made "1.5" typed "15").
    package static func says(_ typed: String, _ stored: JSONValue?, as field: Field) -> Bool {
        let parsed = object(of: setting(field, to: typed, in: "{}"))[field.name]
        switch (parsed, stored) {
        case (.int(let a)?, .int(let b)?): return a == b
        case (.int(let a)?, .double(let b)?), (.double(let b)?, .int(let a)?): return Double(a) == b
        case (.double(let a)?, .double(let b)?): return a == b
        default: return parsed == stored
        }
    }

    // MARK: Checked before Call

    /// What is wrong with the arguments for `schema`, in a person's words:
    /// not JSON, not an object, a required one missing, a value of the
    /// wrong type (null too, unless its type lets it be). Only the top level's properties are checked, deeper
    /// schemas being the server's to judge.
    package static func problems(in text: String, schema: JSONValue) -> [String] {
        guard let value = try? JSONDecoder().decode(JSONValue.self, from: Data(text.utf8)) else {
            return ["The arguments aren't JSON."]
        }
        guard let object = value.object else { return ["The arguments must be a JSON object."] }
        var problems: [String] = []
        let properties = schema["properties"].object ?? [:]
        // Required is there, whatever it holds — "" and null are values, as
        // JSON Schema has it; whether they are allowed is the type's to say.
        for name in (schema["required"].array ?? []).compactMap(\.string) where object[name] == nil {
            problems.append("“\(name)” is required.")
        }
        for name in properties.keys.sorted() {
            let property = properties[name] ?? .null
            guard let given = object[name] else { continue }
            if given == .null, allowsNull(property) { continue }
            if let kind = kind(of: property) {
                if let problem = problem(given, name: name, kind: kind) { problems.append(problem) }
            } else if let types = unionTypes(of: property), !types.contains(where: { accepts(given, type: $0) }) {
                // A value any listed type takes is fine; one none takes is said.
                problems.append("“\(name)” must be \(types.map(said).joined(separator: " or ")).")
            }
        }
        return problems
    }

    /// `type: ["string", "integer"]` — null aside, which `allowsNull`
    /// takes: each, when two or more are listed and every one is a JSON
    /// type; nil otherwise.
    private static func unionTypes(of property: JSONValue) -> [String]? {
        guard let types = property["type"].array, property["enum"] == .null else { return nil }
        let named = types.compactMap(\.string)
        guard named.count == types.count else { return nil }
        let listed = named.filter { $0 != "null" }
        let known: Set<String> = ["string", "integer", "number", "boolean", "object", "array"]
        return listed.count >= 2 && listed.allSatisfy(known.contains) ? listed : nil
    }

    /// Whether `value` is of JSON Schema's `type`, as written.
    private static func accepts(_ value: JSONValue, type: String) -> Bool {
        switch (type, value) {
        case ("string", .string), ("boolean", .bool), ("integer", .int), ("number", .int), ("number", .double), ("object", .object),
            ("array", .array):
            return true
        case ("integer", .double(let number)): return number == number.rounded()
        default: return false
        }
    }

    private static func said(_ type: String) -> String {
        switch type {
        case "string": "text"
        case "integer": "a whole number"
        case "number": "a number"
        case "boolean": "true or false"
        case "object": "an object"
        default: "a list"
        }
    }


    /// `type: [..., "null"]`, or null among an `enum`'s values.
    private static func allowsNull(_ property: JSONValue) -> Bool {
        property["type"].array?.contains(.string("null")) == true || property["enum"].array?.contains(.null) == true
    }

    private static func problem(_ value: JSONValue, name: String, kind: Field.Kind) -> String? {
        switch (kind, value) {
        case (.string, .string), (.boolean, .bool), (.integer, .int), (.number, .int), (.number, .double): return nil
        case (.integer, .double(let number)) where number == number.rounded(): return nil
        case (.choice(let options), .string(let text)):
            return options.contains(text) ? nil : "“\(name)” must be one of \(options.joined(separator: ", "))."
        case (.string, _): return "“\(name)” must be text."
        case (.boolean, _): return "“\(name)” must be true or false."
        case (.integer, _): return "“\(name)” must be a whole number."
        case (.number, _): return "“\(name)” must be a number."
        case (.choice(let options), _): return "“\(name)” must be one of \(options.joined(separator: ", "))."
        }
    }
}
