import Foundation

/// An `elicitation/create` request's `requestedSchema` as a form (form
/// mode, MCP 2025-06-18 and 2025-11-25): a flat object of primitive
/// properties — strings (with `format` email, uri, date, date-time, lengths,
/// a pattern), numbers and integers (minimum, maximum), booleans, single
/// choices (`enum`, or `oneOf` of `const`/`title`, the older `enumNames`
/// too) and several (an array of such `items`) — each with its default.
/// Pure: values in, the answer's `content` and what is wrong out.
package struct MCPElicitationForm: Equatable, Sendable {
    package struct Choice: Equatable, Sendable, Hashable {
        package var value: String
        package var title: String
    }

    package enum Kind: Equatable, Sendable {
        case string(format: String?, minLength: Int?, maxLength: Int?, pattern: String?)
        case number(integer: Bool, minimum: Double?, maximum: Double?)
        case boolean
        case choice([Choice])
        case choices([Choice], minItems: Int?, maxItems: Int?)
    }

    package struct Field: Equatable, Sendable, Identifiable {
        package var name: String
        package var title: String
        package var description: String
        package var required: Bool
        package var kind: Kind
        package var defaultValue: JSONValue
        package var id: String { name }
    }

    package var message: String
    package var fields: [Field]
    /// Properties the form can't show (nested, unknown types): said, and
    /// the request can still be declined.
    package var unsupported: [String]

    package static func make(_ params: JSONValue) -> MCPElicitationForm {
        let schema = params["requestedSchema"]
        let required = Set((schema["required"].array ?? []).compactMap(\.string))
        var fields: [Field] = []
        var unsupported: [String] = []
        let properties = schema["properties"].object ?? [:]
        // The schema's own order isn't kept by a dictionary: required first, then by name.
        for name in properties.keys.sorted(by: { (required.contains($0) ? 0 : 1, $0) < (required.contains($1) ? 0 : 1, $1) }) {
            guard let property = properties[name], let kind = kind(property) else {
                unsupported.append(name)
                continue
            }
            fields.append(
                Field(
                    name: name, title: property["title"].string ?? name, description: property["description"].string ?? "",
                    required: required.contains(name), kind: kind, defaultValue: property["default"]))
        }
        return MCPElicitationForm(message: params["message"].string ?? "", fields: fields, unsupported: unsupported)
    }

    private static func choices(_ schema: JSONValue) -> [Choice]? {
        if let options = (schema["oneOf"].array ?? schema["anyOf"].array), !options.isEmpty {
            let list = options.compactMap { option -> Choice? in
                guard let value = option["const"].string else { return nil }
                return Choice(value: value, title: option["title"].string ?? value)
            }
            return list.count == options.count ? list : nil
        }
        guard let values = schema["enum"].array?.compactMap(\.string), !values.isEmpty else { return nil }
        let names = schema["enumNames"].array?.compactMap(\.string) ?? []
        return values.enumerated().map { Choice(value: $1, title: names.count == values.count ? names[$0] : $1) }
    }

    private static func number(_ value: JSONValue) -> Double? {
        switch value {
        case .int(let number): Double(number)
        case .double(let number): number
        default: nil
        }
    }

    private static func kind(_ property: JSONValue) -> Kind? {
        switch property["type"].string {
        case "string":
            if let list = choices(property) { return .choice(list) }
            return .string(
                format: property["format"].string, minLength: property["minLength"].int, maxLength: property["maxLength"].int,
                pattern: property["pattern"].string)
        case "number", "integer":
            return .number(integer: property["type"].string == "integer", minimum: number(property["minimum"]), maximum: number(property["maximum"]))
        case "boolean":
            return .boolean
        case "array":
            guard let list = choices(property["items"]) else { return nil }
            return .choices(list, minItems: property["minItems"].int, maxItems: property["maxItems"].int)
        default:
            return nil
        }
    }

    /// Each field's value to start from: its default, else nothing (a
    /// boolean's `false`).
    package var initialValues: [String: JSONValue] {
        var out: [String: JSONValue] = [:]
        for field in fields {
            if field.defaultValue != .null {
                out[field.name] = field.defaultValue
            } else if case .boolean = field.kind {
                out[field.name] = false
            }
        }
        return out
    }

    /// Text typed into a field, as the value it stands for (a number field's
    /// text a number, when it is one; else kept as text for `problems`).
    package static func value(_ typed: String, for field: Field) -> JSONValue {
        let trimmed = typed.trimmingCharacters(in: .whitespaces)
        if trimmed.isEmpty { return .null }
        if case .number(let integer, _, _) = field.kind {
            if integer, let whole = Int(trimmed) { return .int(whole) }
            if !integer, let number = Double(trimmed) { return number.rounded() == number && abs(number) < 1e15 ? .int(Int(number)) : .double(number) }
        }
        return .string(typed)
    }

    /// What a field shows for its value.
    package static func display(_ value: JSONValue?) -> String {
        switch value ?? .null {
        case .string(let text): text
        case .int(let number): String(number)
        case .double(let number): String(number)
        case .bool(let flag): flag ? "true" : "false"
        default: ""
        }
    }

    /// What is wrong with `values` against the schema; empty when Accept may send.
    package func problems(_ values: [String: JSONValue]) -> [String] {
        var out: [String] = []
        for field in fields {
            let value = values[field.name] ?? .null
            let empty = value == .null || value == .string("") || value == .array([])
            if empty {
                if field.required { out.append("“\(field.title)” is required.") }
                continue
            }
            switch field.kind {
            case .string(let format, let minLength, let maxLength, let pattern):
                guard let text = value.string else {
                    out.append("“\(field.title)” must be text.")
                    continue
                }
                if let minLength, text.count < minLength { out.append("“\(field.title)” needs at least \(minLength) characters.") }
                if let maxLength, text.count > maxLength { out.append("“\(field.title)” takes at most \(maxLength) characters.") }
                if let pattern, text.range(of: pattern, options: .regularExpression) == nil { out.append("“\(field.title)” must match \(pattern).") }
                if let format, let problem = Self.formatProblem(text, format) { out.append("“\(field.title)” \(problem)") }
            case .number(let integer, let minimum, let maximum):
                let number: Double? =
                    switch value {
                    case .int(let whole): Double(whole)
                    case .double(let real): integer ? nil : real
                    default: nil
                    }
                guard let number else {
                    out.append("“\(field.title)” must be \(integer ? "a whole number" : "a number").")
                    continue
                }
                if let minimum, number < minimum { out.append("“\(field.title)” must be at least \(Self.say(minimum)).") }
                if let maximum, number > maximum { out.append("“\(field.title)” must be at most \(Self.say(maximum)).") }
            case .boolean:
                if value.bool == nil { out.append("“\(field.title)” must be true or false.") }
            case .choice(let choices):
                if !choices.contains(where: { $0.value == value.string }) { out.append("“\(field.title)” must be one of the choices.") }
            case .choices(let choices, let minItems, let maxItems):
                let picked = value.array?.compactMap(\.string) ?? []
                if picked.contains(where: { item in !choices.contains { $0.value == item } }) { out.append("“\(field.title)” has a value not offered.") }
                if let minItems, picked.count < minItems { out.append("“\(field.title)” needs at least \(minItems) picked.") }
                if let maxItems, picked.count > maxItems { out.append("“\(field.title)” takes at most \(maxItems).") }
            }
        }
        return out
    }

    private static func say(_ number: Double) -> String {
        number.rounded() == number ? String(Int(number)) : String(number)
    }

    private static func formatProblem(_ text: String, _ format: String) -> String? {
        switch format {
        case "email":
            return text.range(of: #"^[^@\s]+@[^@\s]+\.[^@\s]+$"#, options: .regularExpression) == nil ? "must be an email address." : nil
        case "uri":
            return URL(string: text)?.scheme == nil ? "must be a URI with a scheme." : nil
        case "date":
            return text.range(of: #"^\d{4}-\d{2}-\d{2}$"#, options: .regularExpression) == nil ? "must be a date (YYYY-MM-DD)." : nil
        case "date-time":
            return ISO8601DateFormatter().date(from: text) == nil ? "must be a date and time (ISO 8601)." : nil
        default:
            return nil
        }
    }

    /// Accept's `content`: only the fields with a value.
    package func content(_ values: [String: JSONValue]) -> JSONValue {
        var out: [String: JSONValue] = [:]
        for field in fields {
            guard let value = values[field.name], value != .null, value != .string("") else { continue }
            out[field.name] = value
        }
        return .object(out)
    }

    /// The three answers (Accept with content, Decline, Cancel).
    package static func result(_ action: String, content: JSONValue? = nil) -> JSONValue {
        var out: [String: JSONValue] = ["action": .string(action)]
        if action == "accept", let content { out["content"] = content }
        return .object(out)
    }
}

/// A `sampling/createMessage` request, read for the person, and the reply
/// they write by hand: no model is ever called.
package struct MCPSamplingRequest: Equatable, Sendable {
    package struct Message: Equatable, Sendable {
        package var role: String
        package var text: String
    }

    package var messages: [Message]
    package var systemPrompt: String?
    package var maxTokens: Int?
    package var modelHints: [String]

    package static func make(_ params: JSONValue) -> MCPSamplingRequest {
        let messages = (params["messages"].array ?? []).map { message -> Message in
            let content = message["content"]
            let parts = content.array ?? [content]
            let text = parts.map { part -> String in
                switch part["type"].string {
                case "text": part["text"].string ?? ""
                case "image", "audio": "[\(part["type"].string ?? "") \(part["mimeType"].string ?? "")]"
                default: part.pretty
                }
            }
            .joined(separator: "\n")
            return Message(role: message["role"].string ?? "", text: text)
        }
        return MCPSamplingRequest(
            messages: messages, systemPrompt: params["systemPrompt"].string, maxTokens: params["maxTokens"].int,
            modelHints: (params["modelPreferences"]["hints"].array ?? []).compactMap { $0["name"].string })
    }

    /// The model the reply says, to start from: the server's first hint.
    package var suggestedModel: String { modelHints.first ?? "written-by-hand" }

    /// The reply (CreateMessageResult): its role, a text content, the model
    /// named, `endTurn`.
    package static func result(model: String, role: String, text: String) -> JSONValue {
        [
            "role": .string(role), "content": ["type": "text", "text": .string(text)],
            "model": .string(model.trimmingCharacters(in: .whitespaces).isEmpty ? "written-by-hand" : model), "stopReason": "endTurn",
        ]
    }

    /// What the sampling spec says a client returns when the person refuses.
    package static let rejectedCode = -1
}
