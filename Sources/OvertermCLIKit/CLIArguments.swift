import Foundation

/// What `overterm` was asked to do, read from its words (pure). The
/// generic `call` is the core; `note …` and `browser …` are a few
/// friendlier spellings of the same calls.
package enum CLICommand: Equatable, Sendable {
    /// `overterm`, `--help`, `help`: what the command does.
    case usage
    /// `help <tool>`, `call <tool> --help`: a tool's own schema, from the bridge.
    case toolHelp(String)
    /// `tools`: the pane's tool list, with each one's hints.
    case tools(json: Bool)
    case call(CLICall)
}

/// One tool's call as typed.
package struct CLICall: Equatable, Sendable {
    package var tool: String
    /// `--json '{…}'`: the arguments as one JSON object.
    package var object: String?
    /// `--json -`: that object read from standard input — out of the
    /// command line, where every process can read it.
    package var objectFromStandardInput = false
    /// `key=value` (a string, or the schema's type) and `key:=<json>`.
    package var pairs: [CLIPair] = []
    /// A bare `--json`: the answer as the bridge gave it.
    package var json = false

    package init(tool: String, object: String? = nil, objectFromStandardInput: Bool = false, pairs: [CLIPair] = [], json: Bool = false) {
        self.tool = tool
        self.object = object
        self.objectFromStandardInput = objectFromStandardInput
        self.pairs = pairs
        self.json = json
    }
}

/// `key=value`, or `key:=<json>` when `raw`.
package struct CLIPair: Equatable, Sendable {
    package var key: String
    package var value: String
    package var raw: Bool

    package init(key: String, value: String, raw: Bool = false) {
        self.key = key
        self.value = value
        self.raw = raw
    }
}

/// Words `overterm` can't read: said, and exit 2.
package struct CLIUsageError: Error, Equatable, Sendable {
    package let message: String
    package init(_ message: String) { self.message = message }
}

package enum CLIArguments {
    /// The commands `help <word>` explains with the usage, not as a tool.
    static let commands: Set<String> = ["tools", "call", "help", "note", "notes", "browser"]

    package static func parse(_ words: [String]) throws(CLIUsageError) -> CLICommand {
        guard let first = words.first else { return .usage }
        let rest = Array(words.dropFirst())
        switch first {
        case "-h", "--help":
            return .usage
        case "help":
            guard let topic = rest.first, !commands.contains(topic), !topic.hasPrefix("-") else { return .usage }
            return .toolHelp(topic)
        case "tools":
            if rest.contains("-h") || rest.contains("--help") { return .usage }
            guard rest.allSatisfy({ $0 == "--json" }) else { throw CLIUsageError("tools takes only --json.") }
            return .tools(json: !rest.isEmpty)
        case "call":
            guard let tool = rest.first, !tool.hasPrefix("-") else { throw CLIUsageError("call needs a tool's name: overterm call <tool> [key=value …]. overterm tools lists them.") }
            let options = Array(rest.dropFirst())
            if options.contains("-h") || options.contains("--help") { return .toolHelp(tool) }
            return .call(try call(tool, options))
        case "note", "notes":
            return .call(try alias(first, rest, [("search", "notes_search", "query", true), ("read", "notes_read", "note", false)]))
        case "browser":
            return .call(try alias(first, rest, [("open", "browser_navigate", "url", false), ("snapshot", "browser_snapshot", nil, false)]))
        default:
            throw CLIUsageError("Unknown command “\(first)”. overterm --help lists them.")
        }
    }

    /// `call <tool>`'s options: `--json '{…}'`, `--json -`, a bare
    /// `--json`, `key=value`, `key:=<json>`, and `--` before pairs that
    /// begin with a dash.
    static func call(_ tool: String, _ words: [String]) throws(CLIUsageError) -> CLICall {
        var call = CLICall(tool: tool)
        var index = 0
        var pairsOnly = false
        func setObject(_ text: String) throws(CLIUsageError) {
            guard call.object == nil, !call.objectFromStandardInput else { throw CLIUsageError("--json '{…}' is given once.") }
            if text == "-" { call.objectFromStandardInput = true } else { call.object = text }
        }
        while index < words.count {
            let word = words[index]
            index += 1
            if !pairsOnly {
                if word == "--" {
                    pairsOnly = true
                    continue
                }
                if word == "--json" {
                    // Followed by an object (or `-`), it is the arguments;
                    // alone, the answer is printed as JSON.
                    if index < words.count, words[index] == "-" || words[index].trimmingCharacters(in: .whitespaces).hasPrefix("{") {
                        try setObject(words[index])
                        index += 1
                    } else {
                        call.json = true
                    }
                    continue
                }
                if word.hasPrefix("--json=") {
                    try setObject(String(word.dropFirst("--json=".count)))
                    continue
                }
                if word.hasPrefix("-") { throw CLIUsageError("Unknown option “\(word)”. Arguments are key=value; -- before one that begins with a dash.") }
            }
            call.pairs.append(try pair(word))
        }
        return call
    }

    /// `key=value`, or `key:=<json>`: the first `=` splits, a `:` just
    /// before it makes the value JSON.
    static func pair(_ word: String) throws(CLIUsageError) -> CLIPair {
        guard let equals = word.firstIndex(of: "=") else {
            throw CLIUsageError("“\(word)” is not key=value. overterm help <tool> lists its arguments.")
        }
        var key = String(word[..<equals])
        let value = String(word[word.index(after: equals)...])
        var raw = false
        if key.hasSuffix(":") {
            key.removeLast()
            raw = true
        }
        guard !key.isEmpty else { throw CLIUsageError("“\(word)” has no key before its =.") }
        return CLIPair(key: key, value: value, raw: raw)
    }

    /// A friendly spelling: `<group> <verb> [words…] [--json]` as one tool
    /// and one argument — the words joined (`search`'s) or the one word.
    private static func alias(
        _ group: String, _ words: [String], _ verbs: [(verb: String, tool: String, key: String?, joins: Bool)]
    ) throws(CLIUsageError) -> CLICall {
        let names = verbs.map(\.verb).joined(separator: ", ")
        guard let verb = words.first, let found = verbs.first(where: { $0.verb == verb }) else {
            throw CLIUsageError("overterm \(group) takes: \(names).")
        }
        var call = CLICall(tool: found.tool)
        var given: [String] = []
        for word in words.dropFirst() {
            if word == "--json" { call.json = true } else { given.append(word) }
        }
        guard let key = found.key else {
            guard given.isEmpty else { throw CLIUsageError("overterm \(group) \(verb) takes nothing more.") }
            return call
        }
        guard !given.isEmpty else { throw CLIUsageError("overterm \(group) \(verb) needs its \(key).") }
        guard found.joins || given.count == 1 else { throw CLIUsageError("overterm \(group) \(verb) takes one \(key); quote it if it has spaces.") }
        call.pairs = [CLIPair(key: key, value: given.joined(separator: " "))]
        return call
    }

    /// The arguments a call sends: the object, then each pair over it,
    /// each value as the tool's schema types it (`properties`, nil when
    /// not known). Pure.
    package static func arguments(object: String?, pairs: [CLIPair], properties: [String: Any]?) throws(CLIUsageError) -> [String: Any] {
        var arguments: [String: Any] = [:]
        if let object {
            guard let data = object.data(using: .utf8), let parsed = try? JSONSerialization.jsonObject(with: data), let dictionary = parsed as? [String: Any] else {
                throw CLIUsageError("--json takes one JSON object, like '{\"key\": \"value\"}'.")
            }
            arguments = dictionary
        }
        for pair in pairs {
            arguments[pair.key] = try value(pair, schema: properties?[pair.key] as? [String: Any])
        }
        return arguments
    }

    /// One pair's value: JSON for `:=`, else as its property's type says —
    /// a string when the schema says nothing.
    static func value(_ pair: CLIPair, schema: [String: Any]?) throws(CLIUsageError) -> Any {
        func json(_ text: String) -> Any? { text.data(using: .utf8).flatMap { try? JSONSerialization.jsonObject(with: $0, options: [.fragmentsAllowed]) } }
        if pair.raw {
            guard let parsed = json(pair.value) else { throw CLIUsageError("\(pair.key):= takes JSON, not “\(pair.value)”.") }
            return parsed
        }
        let types: [String] = {
            if let one = schema?["type"] as? String { return [one] }
            return schema?["type"] as? [String] ?? []
        }()
        if types.isEmpty || types.contains("string") { return pair.value }
        let text = pair.value.trimmingCharacters(in: .whitespaces)
        if types.contains("integer"), let number = Int(text) { return number }
        if types.contains("number"), let number = Double(text) { return number }
        if types.contains("boolean") {
            switch text.lowercased() {
            case "true", "yes", "1", "on": return true
            case "false", "no", "0", "off": return false
            default: break
            }
        }
        if types.contains("array") {
            if text.hasPrefix("["), let parsed = json(text) as? [Any] { return parsed }
            // a,b,c: a list of words, each typed as the items are.
            let items = schema?["items"] as? [String: Any]
            var list: [Any] = []
            for item in text.split(separator: ",", omittingEmptySubsequences: true) {
                list.append(try value(CLIPair(key: pair.key, value: item.trimmingCharacters(in: .whitespaces)), schema: items))
            }
            return list
        }
        if types.contains("object"), text.hasPrefix("{"), let parsed = json(text) as? [String: Any] { return parsed }
        let wanted = types.map { ["integer": "a whole number", "number": "a number", "boolean": "true or false", "object": "a JSON object"][$0] ?? $0 }
        throw CLIUsageError("“\(pair.key)” takes \(wanted.joined(separator: " or ")), not “\(pair.value)”.")
    }
}
