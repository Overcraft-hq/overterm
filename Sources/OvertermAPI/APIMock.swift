import Foundation

/// A mock server's routes and answers, pure: what a collection's saved
/// examples (Bruno's `example` blocks) and, when asked, an OpenAPI
/// document's examples or schemas say each request is answered with.
/// The server (`APIMockServer`) only carries bytes to and from here.
package enum APIMock {
    /// Where an example came from.
    package enum Source: String, Equatable, Sendable {
        /// A request's `.bru`, Bruno's own block.
        case bru
        /// An OpenAPI document's `example`/`examples`.
        case openAPI
        /// Made from an OpenAPI document's schema: no example was given.
        case schema
    }

    /// One example a route can answer with.
    package struct Example: Equatable, Sendable {
        package var name: String
        package var status: Int
        package var headers: [(name: String, value: String)]
        package var body: Data
        package var source: Source
        package var hints: Hints
        /// What the request must carry for this example, when its hints say
        /// to match on it: query params, headers, a body.
        package var query: [BruPair]
        package var requestHeaders: [BruPair]
        package var requestBody: String?

        package init(
            name: String, status: Int, headers: [(name: String, value: String)] = [], body: Data = Data(), source: Source = .bru, hints: Hints = Hints(),
            query: [BruPair] = [], requestHeaders: [BruPair] = [], requestBody: String? = nil
        ) {
            self.name = name
            self.status = status
            self.headers = headers
            self.body = body
            self.source = source
            self.hints = hints
            self.query = query
            self.requestHeaders = requestHeaders
            self.requestBody = requestBody
        }

        package static func == (a: Example, b: Example) -> Bool {
            a.name == b.name && a.status == b.status && a.headers.map(\.name) == b.headers.map(\.name)
                && a.headers.map(\.value) == b.headers.map(\.value) && a.body == b.body && a.source == b.source && a.hints == b.hints
                && a.query == b.query && a.requestHeaders == b.requestHeaders && a.requestBody == b.requestBody
        }

        /// A saved Bruno example, as the mock serves it.
        package init(_ example: BruExample) {
            var headers = example.responseHeaders.filter(\.enabled).map { (name: $0.key, value: $0.value) }
            let body: Data
            if example.bodyType == "binary" {
                body = Data(base64Encoded: example.body ?? "", options: .ignoreUnknownCharacters) ?? Data()
            } else {
                body = Data((example.body ?? "").utf8)
            }
            if !headers.contains(where: { $0.name.lowercased() == "content-type" }), let type = APIMock.contentType(bodyType: example.bodyType) {
                headers.append((name: "Content-Type", value: type))
            }
            self.init(
                name: example.name.isEmpty ? "Example" : example.name, status: example.status ?? 200, headers: headers, body: body, source: .bru,
                hints: Hints(description: example.description), query: example.queryParams.filter(\.enabled),
                requestHeaders: example.requestHeaders.filter(\.enabled), requestBody: example.requestBody?.text)
        }
    }

    /// What an example's description tells the mock — lines of their own,
    /// since Bruno refuses an example with a key it doesn't know:
    /// `mock-match: query, headers, body` and `mock-delay: 300` (ms).
    package struct Hints: Equatable, Sendable {
        package var matchQuery = false
        package var matchHeaders = false
        package var matchBody = false
        /// Milliseconds before the answer; 0 for none, at most 30 s.
        package var delay = 0

        package init(matchQuery: Bool = false, matchHeaders: Bool = false, matchBody: Bool = false, delay: Int = 0) {
            self.matchQuery = matchQuery
            self.matchHeaders = matchHeaders
            self.matchBody = matchBody
            self.delay = delay
        }

        package init(description: String) {
            self.init()
            for line in description.components(separatedBy: "\n") {
                let trimmed = line.trimmingCharacters(in: .whitespaces)
                let lower = trimmed.lowercased()
                if lower.hasPrefix("mock-match:") {
                    let words = lower.dropFirst("mock-match:".count).split(whereSeparator: { $0 == "," || $0 == " " }).map(String.init)
                    matchQuery = matchQuery || words.contains("query")
                    matchHeaders = matchHeaders || words.contains("headers") || words.contains("header")
                    matchBody = matchBody || words.contains("body")
                } else if lower.hasPrefix("mock-delay:") {
                    let value = lower.dropFirst("mock-delay:".count).trimmingCharacters(in: .whitespaces)
                    let digits = value.hasSuffix("ms") ? String(value.dropLast(2)) : value
                    if let ms = Int(digits.trimmingCharacters(in: .whitespaces)) { delay = max(0, min(ms, 30_000)) }
                }
            }
        }

        /// How many request parts it asks to match: the more, the more specific.
        var conditions: Int { [matchQuery, matchHeaders, matchBody].filter { $0 }.count }
    }

    /// A request the collection has, as the mock routes it.
    package struct Route: Equatable, Sendable {
        /// Upper case.
        package var method: String
        /// The path as written, `{{baseUrl}}` and the query gone: `/users/:id`.
        package var path: String
        package var segments: [Segment]
        /// The request's name (its `meta`), for the log and the 404.
        package var name: String
        /// Its `.bru`, relative to the collection; nil for an OpenAPI route.
        package var file: String?
        package var examples: [Example]

        package init(method: String, path: String, name: String, file: String? = nil, examples: [Example]) {
            self.method = method.uppercased()
            self.path = path
            self.segments = APIMock.segments(path)
            self.name = name
            self.file = file
            self.examples = examples
        }

        /// What the 404 and the panel call it.
        package var title: String { "\(method) \(path)" }
    }

    package enum Segment: Equatable, Sendable {
        case literal(String)
        /// `:id`, `{id}`, or a segment with a `{{variable}}` in it.
        case wildcard
    }

    // MARK: Routes

    /// A request's URL as the mock routes it: whatever is before the path —
    /// a scheme and host, a leading `{{baseUrl}}` — gone, and the query.
    package static func path(of url: String) -> String {
        var rest = Substring(url.trimmingCharacters(in: .whitespaces))
        if let mark = rest.firstIndex(where: { $0 == "?" || $0 == "#" }) { rest = rest[..<mark] }
        if let scheme = rest.range(of: "://") {
            rest = rest[scheme.upperBound...]
            guard let slash = rest.firstIndex(of: "/") else { return "/" }
            rest = rest[slash...]
        } else {
            // `{{baseUrl}}/users`, `{{host}}:{{port}}/v1/users`: the variables
            // before the first slash outside one are the server.
            var index = rest.startIndex
            var depth = 0
            while index < rest.endIndex {
                if rest[index...].hasPrefix("{{") {
                    depth += 1
                    index = rest.index(index, offsetBy: 2)
                    continue
                }
                if rest[index...].hasPrefix("}}") {
                    depth = max(0, depth - 1)
                    index = rest.index(index, offsetBy: 2)
                    continue
                }
                if rest[index] == "/" && depth == 0 { break }
                index = rest.index(after: index)
            }
            rest = index < rest.endIndex ? rest[index...] : "/"
        }
        var path = String(rest)
        if !path.hasPrefix("/") { path = "/" + path }
        while path.count > 1 && path.hasSuffix("/") { path.removeLast() }
        return path
    }

    package static func segments(_ path: String) -> [Segment] {
        path.split(separator: "/", omittingEmptySubsequences: true).map { part in
            if part.hasPrefix(":") || (part.hasPrefix("{") && part.hasSuffix("}")) || part.contains("{{") { return .wildcard }
            return .literal(part.removingPercentEncoding ?? String(part))
        }
    }

    /// A collection's requests with what they answer: each request file's
    /// method and URL, its saved examples. Read from disk; off the main thread.
    package static func routes(in collection: BrunoCollection) -> [Route] {
        var found: [Route] = []
        func walk(_ item: APIItem) {
            if let children = item.children {
                children.forEach(walk)
                return
            }
            guard let text = try? String(contentsOf: item.url, encoding: .utf8) else { return }
            let file = BruFile(parsing: text)
            guard file.isRequest, !file.isGRPC, !file.isWebSocket else { return }
            let relative = item.url.standardizedFileURL.path.replacingOccurrences(of: collection.root.standardizedFileURL.path + "/", with: "")
            found.append(
                Route(
                    method: file.method, path: path(of: file.url), name: file.name.isEmpty ? item.name : file.name, file: relative,
                    examples: file.examples.map(Example.init)))
        }
        walk(collection.tree)
        return found
    }

    /// An OpenAPI document's operations, answered with each response's
    /// `example`/`examples`, else a value made from its schema.
    package static func routes(openAPI document: [String: Any]) -> [Route] {
        let resolver = OpenAPIImporter.Resolver(document: document)
        let base = OpenAPIImporter.serverURL(document).map { path(of: $0) } ?? "/"
        let prefix = base == "/" ? "" : base
        var found: [Route] = []
        let paths = document["paths"] as? [String: Any] ?? [:]
        for rawPath in paths.keys.sorted() {
            guard let item = resolver.resolve(paths[rawPath]) as? [String: Any] else { continue }
            for method in OpenAPIImporter.methods {
                guard let operation = item[method] as? [String: Any] else { continue }
                let name =
                    (operation["summary"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? (operation["operationId"] as? String)
                    ?? "\(method.uppercased()) \(rawPath)"
                var examples: [Example] = []
                let responses = operation["responses"] as? [String: Any] ?? [:]
                for code in responses.keys.sorted() {
                    let status = Int(code) ?? (code == "default" ? 500 : Int(code.prefix(1)).map { $0 * 100 } ?? 200)
                    guard let response = resolver.resolve(responses[code]) as? [String: Any] else { continue }
                    let content = response["content"] as? [String: Any] ?? [:]
                    // Swagger 2: `examples` by media type, else the schema.
                    if content.isEmpty {
                        if let byType = response["examples"] as? [String: Any], let type = byType.keys.sorted().first {
                            examples.append(example("\(code) \(type)", status, type, byType[type], .openAPI))
                        } else if let schema = response["schema"] {
                            examples.append(example(code, status, "application/json", OpenAPIImporter.sample(resolver.resolve(schema), resolver: resolver), .schema))
                        } else {
                            examples.append(Example(name: code, status: status, source: .openAPI))
                        }
                        continue
                    }
                    let type = content.keys.sorted().first { $0.contains("json") } ?? content.keys.sorted().first ?? "application/json"
                    let media = content[type] as? [String: Any] ?? [:]
                    if let named = media["examples"] as? [String: Any], !named.isEmpty {
                        for key in named.keys.sorted() {
                            let value = (resolver.resolve(named[key]) as? [String: Any])?["value"]
                            examples.append(example(key, status, type, value, .openAPI))
                        }
                    } else if let value = media["example"] {
                        examples.append(example(code, status, type, value, .openAPI))
                    } else {
                        examples.append(example(code, status, type, OpenAPIImporter.sample(resolver.resolve(media["schema"]), resolver: resolver), .schema))
                    }
                }
                let brunoPath = rawPath.replacingOccurrences(of: #"\{([^}/]+)\}"#, with: ":$1", options: .regularExpression)
                found.append(Route(method: method, path: prefix + brunoPath, name: name, examples: examples))
            }
        }
        return found
    }

    private static func example(_ name: String, _ status: Int, _ type: String, _ value: Any?, _ source: Source) -> Example {
        let body: Data
        if let text = value as? String, !type.contains("json") {
            body = Data(text.utf8)
        } else if let value {
            body = Data(APIImport.prettyJSON(value).utf8)
        } else {
            body = Data()
        }
        return Example(name: name, status: status, headers: body.isEmpty ? [] : [(name: "Content-Type", value: type)], body: body, source: source)
    }

    /// The Content-Type a Bruno example's body type means.
    package static func contentType(bodyType: String?) -> String? {
        switch bodyType?.lowercased() {
        case "json": "application/json"
        case "xml": "application/xml"
        case "html": "text/html; charset=utf-8"
        case "text": "text/plain; charset=utf-8"
        case "binary": "application/octet-stream"
        default: nil
        }
    }

    // MARK: Answering

    /// A request the mock was sent.
    package struct Request: Equatable, Sendable {
        package var method: String
        /// The path and query as sent: `/users/7?full=1`.
        package var target: String
        package var headers: [(name: String, value: String)]
        package var body: Data

        package init(method: String, target: String, headers: [(name: String, value: String)] = [], body: Data = Data()) {
            self.method = method.uppercased()
            self.target = target
            self.headers = headers
            self.body = body
        }

        package static func == (a: Request, b: Request) -> Bool {
            a.method == b.method && a.target == b.target && a.headers.map(\.name) == b.headers.map(\.name)
                && a.headers.map(\.value) == b.headers.map(\.value) && a.body == b.body
        }

        package var path: String {
            let path = String(target.prefix { $0 != "?" && $0 != "#" })
            return path.isEmpty ? "/" : path
        }

        package var query: [(name: String, value: String)] {
            guard let mark = target.firstIndex(of: "?") else { return [] }
            return URLComponents(string: "http://mock/?" + target[target.index(after: mark)...])?.queryItems?.map { ($0.name, $0.value ?? "") } ?? []
        }

        package func header(_ name: String) -> String? {
            headers.first { $0.name.lowercased() == name.lowercased() }?.value
        }
    }

    /// What the mock answers, and why — the log says it.
    package struct Answer: Equatable, Sendable {
        package var status: Int
        package var headers: [(name: String, value: String)]
        package var body: Data
        /// Milliseconds to wait before answering.
        package var delay: Int
        /// The route it matched, nil for none.
        package var route: String?
        /// The example served, nil for none.
        package var example: String?
        /// Why that example — "the only one", "asked by X-Mock-Example"…
        package var reason: String

        package static func == (a: Answer, b: Answer) -> Bool {
            a.status == b.status && a.headers.map(\.name) == b.headers.map(\.name) && a.headers.map(\.value) == b.headers.map(\.value)
                && a.body == b.body && a.delay == b.delay && a.route == b.route && a.example == b.example && a.reason == b.reason
        }
    }

    /// The routes a path matches, most specific first (literal segments
    /// before wildcards, from the left).
    package static func matching(_ routes: [Route], method: String, path: String) -> [Route] {
        let parts = path.split(separator: "/", omittingEmptySubsequences: true).map { $0.removingPercentEncoding ?? String($0) }
        let candidates = routes.filter { route in
            guard route.method == method.uppercased(), route.segments.count == parts.count else { return false }
            return zip(route.segments, parts).allSatisfy { segment, part in
                switch segment {
                case .literal(let literal): literal == part
                case .wildcard: !part.isEmpty
                }
            }
        }
        // Specific first: compare segment by segment, a literal beating a wildcard.
        return candidates.enumerated().sorted { left, right in
            for (a, b) in zip(left.element.segments, right.element.segments) where a != b {
                if case .literal = a, case .wildcard = b { return true }
                if case .wildcard = a, case .literal = b { return false }
            }
            return left.offset < right.offset
        }.map(\.element)
    }

    /// The answer to `request`.
    package static func answer(_ request: Request, routes: [Route]) -> Answer {
        // HEAD answers as GET does, without a body.
        var matched = matching(routes, method: request.method, path: request.path)
        if matched.isEmpty, request.method == "HEAD" { matched = matching(routes, method: "GET", path: request.path) }
        guard let route = matched.first(where: { !$0.examples.isEmpty }) ?? matched.first else {
            return notFound(request, routes: routes)
        }
        guard !route.examples.isEmpty else {
            return json(
                501,
                [
                    "error": "“\(route.name)” has no saved example to answer with.",
                    "hint": "Send the request in Overterm's API client, then Save as Example on its response.",
                    "route": route.title,
                ], route: route.title, reason: "no example saved")
        }
        let (example, reason) = choose(route.examples, for: request)
        guard let example else {
            return json(
                404,
                ["error": "No example of “\(route.name)” matches this request.", "route": route.title, "examples": route.examples.map(\.name)],
                route: route.title, reason: reason)
        }
        var headers = example.headers
        headers.append((name: "X-Mock-Example", value: example.name))
        return Answer(
            status: example.status, headers: headers, body: request.method == "HEAD" ? Data() : example.body, delay: example.hints.delay,
            route: route.title, example: example.name, reason: reason)
    }

    /// Which example answers: the one the request names (`X-Mock-Example:
    /// <name>`, `Prefer: example=<name>`), else one with the status it asks
    /// for (`X-Mock-Status: 404`, `Prefer: code=404`), among those whose
    /// conditions (`Hints`) the request meets; else the most specific of
    /// those, a success before others, then the file's order.
    package static func choose(_ examples: [Example], for request: Request) -> (Example?, String) {
        let eligible = examples.filter { meets($0, request) }
        let prefer = preferences(request)
        if let name = request.header("X-Mock-Example") ?? prefer["example"] {
            if let named = examples.first(where: { $0.name.caseInsensitiveCompare(name) == .orderedSame }) {
                return (named, "named by the request (\(request.header("X-Mock-Example") != nil ? "X-Mock-Example" : "Prefer: example"))")
            }
            return (nil, "the request named “\(name)”, which isn't one of its examples")
        }
        if let wanted = (request.header("X-Mock-Status") ?? prefer["code"]).flatMap({ Int($0.trimmingCharacters(in: .whitespaces)) }) {
            if let found = eligible.first(where: { $0.status == wanted }) ?? examples.first(where: { $0.status == wanted }) {
                return (found, "the status the request asked for (\(wanted))")
            }
            return (nil, "the request asked for status \(wanted), which no example has")
        }
        guard !eligible.isEmpty else { return (nil, "no example's conditions (mock-match) are met") }
        if eligible.count == 1 {
            return (eligible[0], eligible[0].hints.conditions > 0 ? "the one whose conditions the request meets" : "the only one that applies")
        }
        let best = eligible.enumerated().max { left, right in
            let a = (left.element.hints.conditions, (200..<300).contains(left.element.status) ? 1 : 0, -left.offset)
            let b = (right.element.hints.conditions, (200..<300).contains(right.element.status) ? 1 : 0, -right.offset)
            return a < b
        }!.element
        let why = best.hints.conditions > 0 ? "its conditions met, the most specific" : "the first success of \(eligible.count) — name one with X-Mock-Example"
        return (best, why)
    }

    /// `Prefer: example=ok, code=200` as a dictionary.
    private static func preferences(_ request: Request) -> [String: String] {
        var found: [String: String] = [:]
        for header in request.headers where header.name.lowercased() == "prefer" {
            for part in header.value.split(separator: ",") + header.value.split(separator: ";") {
                let pair = part.split(separator: "=", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
                guard pair.count == 2 else { continue }
                found[pair[0].lowercased()] = pair[1].trimmingCharacters(in: CharacterSet(charactersIn: "\""))
            }
        }
        return found
    }

    /// Whether the request meets what the example's hints say to match on.
    /// A `{{variable}}` in an expected value matches anything.
    package static func meets(_ example: Example, _ request: Request) -> Bool {
        func same(_ expected: String, _ actual: String?) -> Bool {
            guard let actual else { return false }
            return expected.contains("{{") || expected == actual
        }
        if example.hints.matchQuery {
            let query = request.query
            for pair in example.query where !query.contains(where: { $0.name == pair.key && same(pair.value, $0.value) }) { return false }
        }
        if example.hints.matchHeaders {
            for pair in example.requestHeaders where !same(pair.value, request.header(pair.key)) { return false }
        }
        if example.hints.matchBody, let expected = example.requestBody {
            let actual = String(decoding: request.body, as: UTF8.self)
            if let a = try? JSONSerialization.jsonObject(with: Data(expected.utf8), options: [.fragmentsAllowed]) as? NSObject,
                let b = try? JSONSerialization.jsonObject(with: request.body, options: [.fragmentsAllowed]) as? NSObject
            {
                if a != b { return false }
            } else if expected.trimmingCharacters(in: .whitespacesAndNewlines) != actual.trimmingCharacters(in: .whitespacesAndNewlines) {
                return false
            }
        }
        return true
    }

    /// 404, with the routes nearest the request in its body.
    package static func notFound(_ request: Request, routes: [Route]) -> Answer {
        let near = nearest(request, routes: routes)
        return json(
            404,
            [
                "error": "No mock route for \(request.method) \(request.path).",
                "nearest": near.map { ["method": $0.method, "path": $0.path, "request": $0.name] },
            ], route: nil, reason: "no route matches")
    }

    /// The `limit` routes nearest a request: by edit distance between the
    /// paths, a route of the same method a little nearer.
    package static func nearest(_ request: Request, routes: [Route], limit: Int = 3) -> [Route] {
        let wanted = Array(request.path)
        let scored = routes.enumerated().map { offset, route -> (Int, Int, Route) in
            let distance = editDistance(wanted, Array(route.path)) + (route.method == request.method ? 0 : 3)
            return (distance, offset, route)
        }
        return scored.sorted { ($0.0, $0.1) < ($1.0, $1.1) }.prefix(limit).map(\.2)
    }

    package static func editDistance(_ a: [Character], _ b: [Character]) -> Int {
        guard !a.isEmpty else { return b.count }
        guard !b.isEmpty else { return a.count }
        var previous = Array(0...b.count)
        for (i, x) in a.enumerated() {
            var current = [i + 1] + Array(repeating: 0, count: b.count)
            for (j, y) in b.enumerated() {
                current[j + 1] = min(previous[j + 1] + 1, current[j] + 1, previous[j] + (x == y ? 0 : 1))
            }
            previous = current
        }
        return previous[b.count]
    }

    private static func json(_ status: Int, _ object: [String: Any], route: String?, reason: String) -> Answer {
        let data = (try? JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])) ?? Data()
        return Answer(
            status: status, headers: [(name: "Content-Type", value: "application/json")], body: data, delay: 0, route: route, example: nil, reason: reason)
    }
}
