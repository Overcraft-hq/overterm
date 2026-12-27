import Foundation

/// A saved response example: Bruno's `example { … }` block, one a block,
/// after `docs` in a request's `.bru` (bruno-lang's `example/` grammar).
/// Its body has a grammar of its own — `request: {`, `response: {`, keys
/// with a colon before their brace — so `BruFile` keeps it as text and it
/// is read here:
///
/// ```
/// example {
///   name: Not found
///   description: No such user
///
///   request: {
///     url: {{baseUrl}}/users/:id
///     method: get
///   }
///
///   response: {
///     headers: {
///       Content-Type: application/json
///     }
///
///     status: {
///       code: 404
///       text: Not Found
///     }
///
///     body: {
///       type: json
///       content: '''
///         {"error": "not found"}
///       '''
///     }
///   }
/// }
/// ```
///
/// Bruno refuses an example with a key it doesn't know (its grammar has no
/// catch-all), so nothing of Overterm's is ever added as a key: what a mock
/// is told about an example lives in its description (`APIMockHints`).
package struct BruExample: Equatable, Sendable {
    package var name: String
    package var description: String
    package var url: String
    package var method: String
    /// The request's body mode as Bruno says it (`json`, `formUrlEncoded`…); nil for none.
    package var mode: String?
    package var queryParams: [BruPair]
    package var pathParams: [BruPair]
    package var requestHeaders: [BruPair]
    /// The request's body: its block (`body:json`) and text; nil for none.
    package var requestBody: RequestBody?
    package var status: Int?
    package var statusText: String?
    package var responseHeaders: [BruPair]
    /// `json`, `text`, `xml`, `html`, `binary` (base64) — as Bruno writes it.
    package var bodyType: String?
    package var body: String?

    package struct RequestBody: Equatable, Sendable {
        /// `body:json`, `body:text`, `body:xml`…
        package var block: String
        package var text: String

        package init(block: String, text: String) {
            self.block = block
            self.text = text
        }
    }

    package init(
        name: String, description: String = "", url: String = "", method: String = "get", mode: String? = nil, queryParams: [BruPair] = [],
        pathParams: [BruPair] = [], requestHeaders: [BruPair] = [], requestBody: RequestBody? = nil, status: Int? = nil, statusText: String? = nil,
        responseHeaders: [BruPair] = [], bodyType: String? = nil, body: String? = nil
    ) {
        self.name = name
        self.description = description
        self.url = url
        self.method = method
        self.mode = mode
        self.queryParams = queryParams
        self.pathParams = pathParams
        self.requestHeaders = requestHeaders
        self.requestBody = requestBody
        self.status = status
        self.statusText = statusText
        self.responseHeaders = responseHeaders
        self.bodyType = bodyType
        self.body = body
    }

    // MARK: Reading

    /// What a block's text says: a key and a value, a dictionary, or text
    /// (a `'''` value, a request body).
    private indirect enum Node {
        case value(String)
        case dictionary([Entry])
        case text(String)
    }

    private struct Entry {
        var key: String
        var enabled: Bool
        var node: Node
    }

    /// The block's text, its two spaces already taken off (`BruFile`).
    package init(parsing text: String) {
        let lines = text.components(separatedBy: "\n").map { $0.hasSuffix("\r") ? String($0.dropLast()) : $0 }
        var index = 0
        let top = Self.entries(lines, &index)
        func dictionary(_ entries: [Entry], _ key: String) -> [Entry] {
            for entry in entries where entry.key == key { if case .dictionary(let inner) = entry.node { return inner } }
            return []
        }
        func string(_ entries: [Entry], _ key: String) -> String? {
            for entry in entries where entry.key == key {
                switch entry.node {
                case .value(let value), .text(let value): return value
                case .dictionary: return nil
                }
            }
            return nil
        }
        func pairs(_ entries: [Entry]) -> [BruPair] {
            entries.compactMap { entry in
                switch entry.node {
                case .value(let value), .text(let value): BruPair(key: entry.key, value: value, enabled: entry.enabled)
                case .dictionary: nil
                }
            }
        }
        name = string(top, "name") ?? ""
        description = string(top, "description") ?? ""
        let request = dictionary(top, "request")
        url = string(request, "url") ?? ""
        method = string(request, "method") ?? "get"
        mode = string(request, "mode")
        queryParams = pairs(dictionary(request, "params:query"))
        pathParams = pairs(dictionary(request, "params:path"))
        requestHeaders = pairs(dictionary(request, "headers"))
        requestBody = request.first { $0.key.hasPrefix("body:") }.flatMap { entry in
            if case .text(let text) = entry.node { return RequestBody(block: entry.key, text: text) }
            return nil
        }
        let response = dictionary(top, "response")
        let status = dictionary(response, "status")
        self.status = string(status, "code").flatMap { Int($0.trimmingCharacters(in: .whitespaces)) }
        statusText = string(status, "text")
        responseHeaders = pairs(dictionary(response, "headers"))
        let body = dictionary(response, "body")
        bodyType = string(body, "type")
        self.body = string(body, "content")
    }

    private static func indent(_ line: String) -> Int { line.prefix { $0 == " " }.count }

    /// Drops up to `count` spaces from the start of each line.
    private static func outdent(_ lines: [String], by count: Int) -> String {
        lines.map { line in String(line.dropFirst(min(count, indent(line)))) }.joined(separator: "\n")
    }

    /// A dictionary's entries, to its closing `}` (or the end).
    private static func entries(_ lines: [String], _ index: inout Int) -> [Entry] {
        var found: [Entry] = []
        while index < lines.count {
            let line = lines[index]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            index += 1
            if trimmed.isEmpty { continue }
            if trimmed == "}" { return found }
            // `params:query: {`, `body:json: {`: the key's own colons kept.
            var opened: BruPair?
            if trimmed.hasSuffix("{"), trimmed.dropLast().trimmingCharacters(in: .whitespaces).hasSuffix(":") {
                var key = trimmed.dropLast().trimmingCharacters(in: .whitespaces)
                key.removeLast()
                let enabled = !key.hasPrefix("~")
                if !enabled { key.removeFirst() }
                if key.hasPrefix("\""), key.hasSuffix("\""), key.count >= 2 { key = String(key.dropFirst().dropLast()) }
                opened = BruPair(key: key.trimmingCharacters(in: .whitespaces), value: "{", enabled: enabled)
            }
            guard let pair = opened ?? BruPair(line: trimmed) else { continue }
            let at = indent(line)
            if pair.value == "{" {
                if pair.key.hasPrefix("body:") {
                    // A request body: its text, to the brace at the key's place.
                    var body: [String] = []
                    while index < lines.count, !(lines[index].trimmingCharacters(in: .whitespaces) == "}" && indent(lines[index]) <= at) {
                        body.append(lines[index])
                        index += 1
                    }
                    index += 1
                    found.append(Entry(key: pair.key, enabled: pair.enabled, node: .text(outdent(body, by: at + 2))))
                } else {
                    found.append(Entry(key: pair.key, enabled: pair.enabled, node: .dictionary(entries(lines, &index))))
                }
            } else if pair.value == "'''" {
                var value: [String] = []
                while index < lines.count, lines[index].trimmingCharacters(in: .whitespaces) != "'''" {
                    value.append(lines[index])
                    index += 1
                }
                index += 1
                found.append(Entry(key: pair.key, enabled: pair.enabled, node: .text(outdent(value, by: at + 2))))
            } else {
                found.append(Entry(key: pair.key, enabled: pair.enabled, node: .value(pair.value)))
            }
        }
        return found
    }

    // MARK: Writing

    /// A key as Bruno's `quoteKey` writes it: quoted when it holds a colon,
    /// a quote, a brace or a space.
    package static func quoteKey(_ key: String) -> String {
        guard key.contains(where: { ":\"{} ".contains($0) }) else { return key }
        return "\"" + key.replacingOccurrences(of: "\"", with: "\\\"", options: .literal) + "\""
    }

    private static func indented(_ text: String, _ count: Int) -> String {
        let pad = String(repeating: " ", count: count)
        return text.components(separatedBy: "\n").map { pad + $0 }.joined(separator: "\n")
    }

    private static func pairLines(_ pairs: [BruPair], _ count: Int) -> String {
        // A value is one line in this grammar: a newline in one is a space.
        indented(
            pairs.map { ($0.enabled ? "" : "~") + quoteKey($0.key) + ": " + $0.value.replacingOccurrences(of: "\n", with: " ") }.joined(separator: "\n"),
            count)
    }

    /// The block's text as Bruno's writer (`example/jsonToBru.js`) lays it
    /// out, before `BruFile` indents it into `example { … }`.
    package var text: String {
        var out = "name: \(name.replacingOccurrences(of: "\n", with: " "))\n"
        if !description.isEmpty {
            out += description.contains("\n") ? "description: '''\n\(Self.indented(description, 2))\n'''\n" : "description: \(description)\n"
        }
        out += "\nrequest: {\n"
        out += "  url: \(url)\n"
        out += "  method: \(method)\n"
        if let mode { out += "  mode: \(mode)\n" }
        for (block, pairs) in [("params:query", queryParams), ("params:path", pathParams), ("headers", requestHeaders)] where !pairs.isEmpty {
            out += "\n  \(block): {\n\(Self.pairLines(pairs, 4))\n  }\n"
        }
        if let requestBody, !requestBody.text.isEmpty {
            out += "\n  \(requestBody.block): {\n\(Self.indented(requestBody.text, 4))\n  }\n"
        }
        out += "}\n\nresponse: {\n"
        out += "  headers: {\n"
        if !responseHeaders.isEmpty { out += Self.pairLines(responseHeaders, 4) + "\n" }
        out += "  }\n"
        if status != nil || statusText != nil {
            out += "\n  status: {\n"
            if let status { out += "    code: \(status)\n" }
            if let statusText { out += "    text: \(statusText)\n" }
            out += "  }\n"
        }
        if bodyType != nil || body != nil {
            out += "\n  body: {\n"
            if let bodyType { out += "    type: \(bodyType)\n" }
            if let body { out += "    content: '''\n\(Self.indented(body, 6))\n    '''\n" }
            out += "  }\n"
        }
        out += "}"
        return out
    }

    /// The block as the file holds it.
    package var block: BruBlock { BruBlock(name: "example", content: .text(text)) }
}

extension BruFile {
    /// The request's saved examples, in the file's order.
    package var examples: [BruExample] {
        blocks(named: "example").compactMap { block in
            if case .text(let text) = block.content { return BruExample(parsing: text) }
            return nil
        }
    }

    /// Adds an example after the last one (after `docs` for the first),
    /// every other byte of the file kept.
    package mutating func addExample(_ example: BruExample) {
        append(example.block)
    }
}
