import Foundation

/// What an agent can do with the API client of its tab's checkout — the
/// window answers with an APIWorkspace on that checkout; tests hand in one
/// of their own.
@MainActor
package protocol AgentAPI: AnyObject {
    /// The checkout's collections — never the user's own My Requests.
    var checkoutCollections: [BrunoCollection] { get }
    /// The environment picked for a collection (the panel's, or its last).
    func pickedEnvironment(for collection: BrunoCollection) -> String?
    func collection(containing url: URL) -> BrunoCollection?
    /// Each takes the environment fixed: an agent's choice is never "the
    /// panel's, whatever that is by the time it runs".
    func runFile(_ url: URL, environment: APIWorkspace.EnvironmentChoice) async -> APIExecution.Result?
    func runAdHoc(_ file: BruFile, in collection: BrunoCollection?, environment: APIWorkspace.EnvironmentChoice) async -> APIExecution.Result
    func runAll(_ items: [APIItem], title: String, in collection: BrunoCollection, environment: String?) async -> [APIRunner.Entry]
    /// Every secret value a run could fill in, to keep out of what agents are told.
    func allSecretValues() -> [String]
    /// Its collections, read if they haven't been.
    func loadIfNeeded() async
    /// Marked production by the person (API-G1).
    func isProduction(_ environment: String, in collection: BrunoCollection) -> Bool
    /// The title of the run going on in the Runner, nil when none is.
    var runningTitle: String? { get }
    /// A gRPC request called as gRPC (API-N8); nil when its file can't be read.
    func runGRPCFile(_ url: URL, environment: APIWorkspace.EnvironmentChoice) async -> GRPCResult?
    /// A GraphQL or gRPC request's schema, as text (`api_schema`).
    func schemaText(for url: URL, environment: APIWorkspace.EnvironmentChoice) async throws -> String
    /// A request's responses this session, newest first (API-G3).
    func history(for url: URL) -> [APIHistoryEntry]
    /// A request's baseline, and keeping one (API-N1).
    func baseline(for url: URL) -> APIBaseline?
    func keepBaseline(_ entry: APIHistoryEntry, for url: URL, ignored: [String]?, headers: [String]?)
}

/// The API client's MCP tools, beside the browser's on the same server
/// (BrowserBridge): an agent in Overterm lists the checkout's collection,
/// sends its requests or one of its own, and runs the collection's tests
/// — the user watching the same results in the panel.
@MainActor
package enum APIMCP {
    /// Whether agents may ask to send to production (`api.agentProduction`);
    /// tests hand in their own.
    package static var productionAllowed: () -> Bool = { Settings.shared.apiAgentProduction }
    /// Set by tests and the E2E runner: answers a question instead of the
    /// user — what was typed, nil for no.
    package static var askOverride: ((WriteConfirmation) -> String?)?

    package static func call(_ name: String, _ arguments: [String: Any], api: AgentAPI) async throws -> [String: Any] {
        await api.loadIfNeeded()
        func string(_ key: String) -> String? { (arguments[key] as? String).flatMap { $0.isEmpty ? nil : $0 } }
        let environment = string("environment")
        // Secrets fill requests in, but are never repeated back to an agent —
        // any environment's of any collection, whichever a run used.
        // Taken when the answer is written, after the run: a secret its script
        // set with bru.setEnvVar is masked in this very answer.
        func redacted(_ text: String) -> [String: Any] { BrowserMCP.textResult(redact(text, api.allSecretValues())) }
        /// The environment for `collection`: the one named — which it must
        /// have; a typo for staging must never run on what is picked — or
        /// its pick, fixed now.
        func choice(for collection: BrunoCollection?) throws -> APIWorkspace.EnvironmentChoice {
            guard let collection else { return .none }
            guard let environment else { return api.pickedEnvironment(for: collection).map(APIWorkspace.EnvironmentChoice.named) ?? .none }
            guard collection.environments.contains(where: { $0.name == environment }) else {
                let known = collection.environments.map(\.name)
                throw BrowserMCP.ToolError.result(
                    message: "“\(collection.name)” has no environment “\(environment)”"
                        + (known.isEmpty ? "." : ". It has: \(known.joined(separator: ", ")).")
                )
            }
            return .named(environment)
        }
        switch name {
        case "api_collections":
            return BrowserMCP.textResult(describe(api))
        case "api_send":
            guard let target = string("request") else { throw BrowserMCP.ToolError(message: "api_send needs “request”: a path or a name from api_collections.") }
            guard let url = find(target, in: api) else {
                throw BrowserMCP.ToolError.result(message: "No request “\(target)” — api_collections lists them.")
            }
            let collection = api.collection(containing: url)
            let chosen = try choice(for: collection)
            let file = (try? String(contentsOf: url, encoding: .utf8)).map(BruFile.init(parsing:))
            if let file, file.isWebSocket {
                // A socket is a conversation a person holds in its tab; agents get no WebSocket tool.
                throw BrowserMCP.ToolError.result(
                    message: "“\(file.name.isEmpty ? url.lastPathComponent : file.name)” is a WebSocket request: it is opened in its tab in the API client, not sent by api_send.")
            }
            if let file, file.isGRPC {
                // Called as gRPC, never sent as HTTP (API-N8). Its method
                // says nothing of whether it writes: asked, as a POST is.
                try await gate(
                    tool: name, method: "GRPC", environment: chosen, collection: collection, api: api,
                    title: "An agent wants to call gRPC “\(file.name.isEmpty ? url.lastPathComponent : file.name)”",
                    detail: "\(file.grpcMethod) at \(file.grpcURL)")
                guard let called = await api.runGRPCFile(url, environment: chosen) else {
                    throw BrowserMCP.ToolError.result(message: "\(url.lastPathComponent) can't be read.")
                }
                return redacted(grpcReport(called, address: file.grpcURL, limit: limit(arguments)))
            }
            let method = file?.method.uppercased() ?? "GET"
            try await gate(
                tool: name, method: method, environment: chosen, collection: collection, api: api,
                title: "An agent wants to send \(method) “\(file?.name ?? url.lastPathComponent)”",
                detail: "\(method) \(file?.url ?? "")")
            guard let result = await api.runFile(url, environment: chosen) else {
                throw BrowserMCP.ToolError.result(message: "\(url.lastPathComponent) can't be read.")
            }
            return redacted(report(result, limit: limit(arguments)))
        case "api_request":
            guard let address = string("url") else { throw BrowserMCP.ToolError(message: "api_request needs “url”.") }
            var file = BruFile.newRequest(name: "Agent request", method: (string("method") ?? "GET").lowercased(), url: address, seq: 1)
            file.authMode = .none
            if let headers = arguments["headers"] as? [String: Any] {
                file.headers = headers.keys.sorted().map { BruPair(key: $0, value: "\(headers[$0]!)") }
            }
            if let body = arguments["body"] {
                let text = (body as? String) ?? APIImport.prettyJSON(body)
                let isJSON = (try? JSONSerialization.jsonObject(with: Data(text.utf8), options: [.fragmentsAllowed])) != nil
                file.bodyMode = isJSON ? .json : .text
                file.setBody(file.bodyMode, text)
            }
            // The checkout's collection — the one with that environment, if one
            // is named — never the user's own My Requests.
            let target =
                api.checkoutCollections.first { collection in environment.map { name in collection.environments.contains { $0.name == name } } ?? true }
                ?? api.checkoutCollections.first
            let chosen = try choice(for: target)
            let method = file.method.uppercased()
            try await gate(
                tool: name, method: method, environment: chosen, collection: target, api: api,
                title: "An agent wants to send \(method) to \(address)", detail: "\(method) \(address)" + (file.bodyMode == .none ? "" : "\n\n" + (file.body(file.bodyMode) ?? "")))
            return redacted(report(await api.runAdHoc(file, in: target, environment: chosen), limit: limit(arguments)))
        case "api_run":
            guard let collection = api.checkoutCollections.first else { throw BrowserMCP.ToolError.result(message: "This checkout has no Bruno collection.") }
            var items = [collection.tree]
            var title = collection.name
            if let folder = string("folder") {
                guard let found = findFolder(folder, in: collection) ?? collection.tree.findFolder(named: folder) else {
                    throw BrowserMCP.ToolError.result(message: "No folder “\(folder)”.")
                }
                items = [found]
                title = found.name
            }
            // The window has one Runner: a run going on — the user's, or
            // another agent's — is never cancelled for this one (API-G9).
            if let running = api.runningTitle { throw BrowserMCP.ToolError.result(message: runBusy(running)) }
            let chosen = try choice(for: collection)
            let requests = items.flatMap(\.allRequests)
            let listed = requests.prefix(30).map { "\($0.method ?? "GET") \($0.name)" } + (requests.count > 30 ? ["… and \(requests.count - 30) more"] : [])
            try await gate(
                tool: name, method: nil, environment: chosen, collection: collection, api: api,
                title: "An agent wants to run “\(title)” (\(requests.count == 1 ? "1 request" : "\(requests.count) requests"))",
                detail: listed.joined(separator: "\n"))
            let pinned: String? = if case .named(let name) = chosen { name } else { nil }
            // Read again after the question: a run started while it waited.
            if let running = api.runningTitle { throw BrowserMCP.ToolError.result(message: runBusy(running)) }
            let entries = await api.runAll(items, title: title, in: collection, environment: pinned)
            if entries.isEmpty, !items.flatMap(\.allRequests).isEmpty {
                return BrowserMCP.textResult("The user started another run in the Runner, or stopped this one, before it finished.")
            }
            return redacted(summary(entries, title: title))
        case "api_compare":
            guard let target = string("request") else { throw BrowserMCP.ToolError(message: "api_compare needs “request”: a path or a name from api_collections.") }
            guard let url = find(target, in: api) else {
                throw BrowserMCP.ToolError.result(message: "No request “\(target)” — api_collections lists them.")
            }
            let collection = api.collection(containing: url)
            let chosen = try choice(for: collection)
            let file = (try? String(contentsOf: url, encoding: .utf8)).map(BruFile.init(parsing:))
            if file?.isGRPC == true { throw BrowserMCP.ToolError.result(message: "api_compare compares HTTP requests; api_send calls a gRPC one.") }
            let method = file?.method.uppercased() ?? "GET"
            try await gate(
                tool: name, method: method, environment: chosen, collection: collection, api: api,
                title: "An agent wants to send \(method) “\(file?.name ?? url.lastPathComponent)” to compare it",
                detail: "\(method) \(file?.url ?? "")")
            let ignored = (arguments["ignore"] as? [String]) ?? string("ignore").map(APIBaseline.fields)
            let headers = (arguments["headers"] as? [String]) ?? string("headers").map(APIBaseline.fields)
            let kept = api.baseline(for: url)
            let previous = api.history(for: url).first
            guard let result = await api.runFile(url, environment: chosen) else {
                throw BrowserMCP.ToolError.result(message: "\(url.lastPathComponent) can't be read.")
            }
            // This send's own entry: one that never got into the history (a
            // send cancelled or replaced) leaves the previous one first.
            let recorded = api.history(for: url).first
            if let recorded, recorded.id == previous?.id {
                throw BrowserMCP.ToolError.result(
                    message: "The response to this send wasn't recorded — it was cancelled or replaced by another send —, so nothing was compared. Call api_compare again.")
            }
            let latest = recorded ?? APIHistoryEntry(result)
            return redacted(
                compare(
                    latest, url: url, kept: kept, previous: previous, ignored: ignored, headers: headers, keep: arguments["keep_as_baseline"] as? Bool ?? false,
                    api: api))
        case "api_schema":
            guard let target = string("request") else { throw BrowserMCP.ToolError(message: "api_schema needs “request”: a GraphQL or gRPC request's path or name.") }
            guard let url = find(target, in: api) else {
                throw BrowserMCP.ToolError.result(message: "No request “\(target)” — api_collections lists them.")
            }
            let collection = api.collection(containing: url)
            let chosen = try choice(for: collection)
            let file = (try? String(contentsOf: url, encoding: .utf8)).map(BruFile.init(parsing:))
            // A schema is read, never written: api_send's rule for a GET —
            // production closed unless the user lets agents ask (API-G1).
            try await gate(
                tool: name, method: "GET", environment: chosen, collection: collection, api: api,
                title: "An agent wants to read the schema of “\(file?.name ?? url.lastPathComponent)”",
                detail: file.map { $0.isGRPC ? $0.grpcURL : $0.url } ?? "")
            do {
                return redacted(try await api.schemaText(for: url, environment: chosen))
            } catch {
                throw BrowserMCP.ToolError.result(message: redact(error.localizedDescription, api.allSecretValues()))
            }
        default:
            throw BrowserMCP.ToolError(message: "Unknown tool: \(name)")
        }
    }

    /// `latest` against the request's baseline — else its previous response,
    /// else it becomes the baseline — as an agent is told it (API-N1).
    /// `ignored`, `headers`: given, they replace the baseline's.
    package static func compare(
        _ latest: APIHistoryEntry, url: URL, kept: APIBaseline?, previous: APIHistoryEntry?, ignored: [String]?, headers: [String]?, keep: Bool,
        api: AgentAPI
    ) -> String {
        let status = latest.status.map { "\($0) \(latest.statusText)" } ?? (latest.error ?? "no response")
        let reference: APIBaseline
        let against: String
        if let kept {
            reference = APIBaseline(kept.entry, ignored: ignored ?? kept.ignored, headers: headers ?? kept.headers)
            against = "the baseline kept at \(APIHistory.time(kept.entry.sent))"
            if ignored != nil || headers != nil { api.keepBaseline(kept.entry, for: url, ignored: reference.ignored, headers: reference.headers) }
        } else if let previous {
            reference = APIBaseline(previous, ignored: ignored ?? [], headers: headers ?? [])
            against = "the previous response, at \(APIHistory.time(previous.sent)) (no baseline is kept)"
        } else {
            api.keepBaseline(latest, for: url, ignored: ignored ?? [], headers: headers ?? [])
            return "\(status). Nothing to compare it with yet: this response is now the request's baseline. Make the change, then call api_compare again."
        }
        let difference = reference.difference(to: latest)
        var lines = ["\(status), compared with \(against) — \(reference.note)."]
        lines.append(
            difference.text.isEmpty
                ? "The same status, headers and body." : "Different: +\(difference.added) −\(difference.removed) lines.\n\n" + difference.text)
        if keep, kept != nil {
            // The baseline may be the person's: an agent never replaces one.
            lines.append(
                "The baseline kept is left as it is: an agent keeps one only where the request has none — the person replaces it from the response's history menu.")
        } else if keep {
            api.keepBaseline(latest, for: url, ignored: reference.ignored, headers: reference.headers)
            lines.append("This response is now the baseline.")
        }
        return lines.joined(separator: "\n")
    }

    /// What an agent reads when the Runner is busy.
    package static func runBusy(_ title: String) -> String {
        "A run of “\(title)” is going on in Overterm's Runner; api_run waits for nobody and cancels nothing. Call it again once that run has finished, or use api_send for one request."
    }

    /// API-G1: a read goes; anything else, and every run, is asked —
    /// the tab and the agent named (`MCPAsker`), the environment too;
    /// production is refused unless the user let agents ask, then asked
    /// every time with its name typed. Throws what the agent reads when
    /// nothing is sent.
    private static func gate(
        tool: String, method: String?, environment: APIWorkspace.EnvironmentChoice, collection: BrunoCollection?, api: AgentAPI, title: String,
        detail: String
    ) async throws {
        let named: String? = if case .named(let name) = environment { name } else { nil }
        let production = collection.flatMap { collection in named.map { api.isProduction($0, in: collection) } } ?? false
        switch APIAgentGate.decide(tool: tool, method: method, production: production, productionAllowed: productionAllowed()) {
        case .go: return
        case .refuse: throw BrowserMCP.ToolError.result(message: APIAgentGate.refusal(environment: named ?? ""))
        case .ask: break
        }
        let scope: String? =
            if let collection, let named {
                production ? APIEnvironmentClass.scope(environment: named, collection: collection.name) : "Environment “\(named)” · collection “\(collection.name)”"
            } else if let collection { "No environment · collection “\(collection.name)”" } else { nil }
        let typed = production ? named : nil
        let confirmation = WriteConfirmation(
            title: title, scope: scope, production: production,
            detail: VisibleText.displayed(detail) + (typed.map { "\n\nType “\($0)” to send it." } ?? ""), button: "Send It", cancel: "Don't Send",
            typedName: typed, critical: production, asker: await MCPAsker.current(), destroys: production)
        let answer: String? = if let askOverride { askOverride(confirmation) } else { try await MCPApprovals.shared.ask(confirmation) }
        guard let answer, MCPApprovals.accepts(answer, name: typed) else { throw BrowserMCP.ToolError.result(message: APIAgentGate.declined) }
    }

    private static func limit(_ arguments: [String: Any]) -> Int {
        max(1000, min(arguments["max_body_chars"] as? Int ?? 20_000, 200_000))
    }

    /// A folder by its path in the collection ("Users/Admin") — inside it,
    /// with links resolved, as for requests.
    package static func findFolder(_ path: String, in collection: BrunoCollection) -> APIItem? {
        let root = collection.root.resolvingSymlinksInPath().path
        let candidate = collection.root.appendingPathComponent(path).resolvingSymlinksInPath()
        guard candidate.path.hasPrefix(root + "/") else { return nil }
        let found = collection.tree.find(candidate.standardizedFileURL) ?? collection.tree.find(collection.root.appendingPathComponent(path).standardizedFileURL)
        return found?.isFolder == true ? found : nil
    }

    /// Each secret value (four characters or more: shorter ones would
    /// mask ordinary text) replaced by a marker.
    package static func redact(_ text: String, _ secrets: [String]) -> String {
        // As written, as it reads once a URL has percent-encoded it, and in a
        // JSON string, where a server that echoes it puts it.
        let forms = secrets.filter { $0.count >= 4 }.flatMap { secret in
            let quoted = [JSONSerialization.WritingOptions.fragmentsAllowed, [.fragmentsAllowed, .withoutEscapingSlashes]].map { options in
                (try? JSONSerialization.data(withJSONObject: secret, options: options)).map { String(String(decoding: $0, as: UTF8.self).dropFirst().dropLast()) }
            }
            return ([secret, secret.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed), APIRequestPlan.formEncode(secret)] + quoted).compactMap { $0 }
        }
        // By scalar first: a combining mark after it hides its last letter from the other.
        return Set(forms).sorted { $0.count > $1.count }.reduce(text) {
            $0.replacingOccurrences(of: $1, with: "‹secret›", options: .literal).replacingOccurrences(of: $1, with: "‹secret›")
        }
    }

    /// A request by its path in the collection or its name — never a file
    /// outside the collection: an absolute path or `..` would run another
    /// checkout's scripts in this one.
    package static func find(_ target: String, in api: AgentAPI) -> URL? {
        for collection in api.checkoutCollections {
            let root = APIWorkspace.canonicalPath(collection.root) + "/"
            let relative = target.hasPrefix(root) ? String(target.dropFirst(root.count)) : target
            for candidate in [collection.root.appendingPathComponent(relative), collection.root.appendingPathComponent(relative + ".bru")]
            where candidate.pathExtension == "bru" && FileManager.default.fileExists(atPath: candidate.path)
                && APIWorkspace.canonicalPath(candidate.resolvingSymlinksInPath()).hasPrefix(
                    APIWorkspace.canonicalPath(collection.root.resolvingSymlinksInPath()) + "/")
            {
                return candidate.standardizedFileURL
            }
            if let named = collection.requests.first(where: { $0.name.caseInsensitiveCompare(target) == .orderedSame }) { return named.url }
        }
        return nil
    }

    package static func describe(_ api: AgentAPI) -> String {
        guard !api.checkoutCollections.isEmpty else {
            return "This checkout has no Bruno collection (a folder with bruno.json). api_request sends one-off requests; the user can import an OpenAPI document from the API panel."
        }
        var lines: [String] = []
        for collection in api.checkoutCollections {
            lines.append("Collection “\(collection.name)” at \(collection.root.path)")
            let environments = collection.environments.map { api.isProduction($0.name, in: collection) ? "\($0.name) (production)" : $0.name }
            lines.append(
                "Environments: \(environments.isEmpty ? "none" : environments.joined(separator: ", "))"
                    + (api.pickedEnvironment(for: collection).map { " — the user picked \($0)" } ?? " — none picked"))
            func walk(_ item: APIItem, _ depth: Int) {
                for child in item.children ?? [] {
                    let indent = String(repeating: "  ", count: depth)
                    if child.isFolder {
                        lines.append("\(indent)\(child.name)/")
                        walk(child, depth + 1)
                    } else {
                        let path = String(child.url.standardizedFileURL.path.dropFirst(collection.root.standardizedFileURL.path.count + 1))
                        lines.append("\(indent)\(child.method ?? "GET") \(child.name) — \(path)")
                    }
                }
            }
            walk(collection.tree, 0)
        }
        return lines.joined(separator: "\n")
    }

    /// Headers that carry a credential though `Secrets` doesn't name them.
    package static let credentialHeaders: Set<String> = ["cookie", "set-cookie", "proxy-authorization"]

    /// A header's value as an agent reads it: a credential's masked —
    /// `Authorization`, `X-Api-Key`, a cookie set or sent.
    package static func maskedHeader(_ name: String, _ value: String) -> String {
        Secrets.isSecret(name) || credentialHeaders.contains(name.lowercased()) ? Secrets.mask(value) : value
    }

    /// A URL as an agent reads it: its password, and every query value
    /// whose name looks secret (`api_key`, `token`, `sig`…), masked.
    package static func maskedURL(_ url: URL) -> String {
        // Text to read, not a URL to send: the pairs masked as written.
        let text = Secrets.maskURL(url.absoluteString)
        guard let question = text.firstIndex(of: "?") else { return text }
        let fragment = text[question...].firstIndex(of: "#")
        let query = text[text.index(after: question)..<(fragment ?? text.endIndex)]
        let pairs = query.split(separator: "&", omittingEmptySubsequences: false).map { pair -> String in
            guard let equals = pair.firstIndex(of: "=") else { return String(pair) }
            let name = String(pair[..<equals]).removingPercentEncoding ?? String(pair[..<equals])
            let secret = Secrets.isSecret(name) || ["sig", "signature"].contains(name.lowercased())
            return secret && pair.index(after: equals) < pair.endIndex ? "\(pair[..<equals])=••••••" : String(pair)
        }
        return String(text[...question]) + pairs.joined(separator: "&") + (fragment.map { String(text[$0...]) } ?? "")
    }

    /// A request's result as an agent is told it, from wherever it is
    /// told: the agent's own tools and ✦ Ask an Agent alike — secret
    /// headers and query values masked, then every keychain secret of the
    /// checkout's collections taken out (`redact`).
    package static func forAgent(_ result: APIExecution.Result, secrets: [String], limit: Int) -> String {
        redact(report(result, limit: limit), secrets)
    }

    package static func report(_ result: APIExecution.Result, limit: Int) -> String {
        var lines: [String] = []
        if let plan = result.plan {
            lines.append("\(plan.method) \(maskedURL(plan.url))")
            if !plan.unresolved.isEmpty { lines.append("Undefined variables: " + plan.unresolved.joined(separator: ", ")) }
        }
        if let error = result.error { lines.append("Error: \(error)") }
        if let response = result.response {
            lines.append("\(response.status) \(response.statusText) — \(APIResponse.formatDuration(response.duration)), \(APIResponse.formatSize(response.size))")
            lines.append(response.headers.map { "\($0.name): \(maskedHeader($0.name, $0.value))" }.joined(separator: "\n"))
            var body = response.display
            if body.count > limit { body = String(body.prefix(limit)) + "\n… (\(response.size) bytes in all)" }
            lines.append("")
            lines.append(body)
        }
        if !result.tests.isEmpty {
            lines.append("")
            lines.append("Tests: \(result.passed)/\(result.tests.count) passed")
            for test in result.tests {
                lines.append("\(test.passed ? "✓" : "✗") \(test.name)\(test.error.map { " — \($0)" } ?? "")")
            }
        }
        if !result.logs.isEmpty {
            lines.append("")
            lines.append("Console:")
            lines += result.logs.map { "[\($0.level.rawValue)] \($0.text)" }
        }
        return lines.joined(separator: "\n")
    }

    /// A gRPC call as an agent is told it (API-N8): the method and where,
    /// the status, the metadata that came back (credentials masked), what
    /// was sent and every reply.
    package static func grpcReport(_ result: GRPCResult, address: String, limit: Int) -> String {
        var lines = ["gRPC \(result.method.isEmpty ? "(no method)" : result.method)\(result.kind.isEmpty ? "" : " — \(result.kind)") at \(Secrets.maskURL(address))"]
        if let error = result.error { lines.append("Error: \(error)") }
        if let status = result.status {
            lines.append(
                "Status: \(result.statusName) (\(status))" + (result.statusMessage.isEmpty ? "" : " — \(result.statusMessage)") + " — "
                    + APIResponse.formatDuration(result.duration * 1000))
        }
        func masked(_ line: String) -> String {
            guard let colon = line.range(of: ": ") else { return line }
            let name = String(line[..<colon.lowerBound])
            return "\(name): \(maskedHeader(name, String(line[colon.upperBound...])))"
        }
        if !result.headers.isEmpty { lines.append("Headers:\n" + result.headers.map(masked).joined(separator: "\n")) }
        if !result.trailers.isEmpty { lines.append("Trailers:\n" + result.trailers.map(masked).joined(separator: "\n")) }
        if !result.sent.isEmpty { lines.append("Sent:\n" + result.sent.map(\.pretty).joined(separator: "\n")) }
        if result.status != nil {
            var received = result.received.map(\.pretty).joined(separator: "\n")
            if received.count > limit { received = String(received.prefix(limit)) + "\n… cut at \(limit) characters" }
            lines.append("Received (\(result.received.count) message\(result.received.count == 1 ? "" : "s")):\n" + received)
        }
        return lines.joined(separator: "\n")
    }

    package static func summary(_ entries: [APIRunner.Entry], title: String) -> String {
        let done = entries.filter { $0.state == .done }
        let failed = done.filter { !$0.passed }
        var lines = ["Ran \(title): \(done.count) of \(entries.count) requests, \(done.count - failed.count) passed, \(failed.count) failed."]
        for entry in entries {
            guard let result = entry.result else {
                lines.append("· \(entry.name) — not run")
                continue
            }
            let status = result.response.map { "\($0.status)" } ?? (result.error ?? "no response")
            let tests = result.tests.isEmpty ? "" : ", tests \(result.passed)/\(result.tests.count)"
            lines.append("\(entry.passed ? "✓" : "✗") \(entry.method) \(entry.name) — \(status)\(tests)")
            for test in result.tests where !test.passed {
                lines.append("    ✗ \(test.name)\(test.error.map { " — \($0)" } ?? "")")
            }
        }
        return lines.joined(separator: "\n")
    }

    package static func tool(_ name: String, _ description: String, _ properties: [String: Any], required: [String] = []) -> [String: Any] {
        [
            "name": name, "description": description,
            "inputSchema": ["type": "object", "properties": properties, "required": required] as [String: Any],
        ]
    }

    package static let tools: [[String: Any]] = [
        tool(
            "api_collections",
            "The Bruno collection in your checkout: its requests (method, name, path) by folder, and its environments. Requests are .bru files you can edit; api_send runs one.",
            [:]),
        tool(
            "api_send",
            "Send one of the collection's requests — its scripts, assertions and tests run as in Bruno — and get the response and the test results. GET, HEAD and OPTIONS go at once; any other method is asked of the user first. Production environments are closed to agents unless the user allows asking.",
            [
                "request": ["type": "string", "description": "Its path in the collection (Users/List.bru) or its name."],
                "environment": ["type": "string", "description": "An environment's name; the one the user picked if omitted."],
                "max_body_chars": ["type": "integer", "description": "How much of the body to return (default 20000)."],
            ], required: ["request"]),
        tool(
            "api_request",
            "Send a one-off HTTP request (not saved): {{variables}} of the collection's environment are filled in. GET, HEAD and OPTIONS go at once; any other method is asked of the user first; production environments are closed to agents unless the user allows asking.",
            [
                "method": ["type": "string", "description": "GET, POST, PUT, PATCH, DELETE… (default GET)."],
                "url": ["type": "string", "description": "The URL; {{baseUrl}}/path works."],
                "headers": ["type": "object", "description": "Header names to values."],
                "body": ["description": "A JSON value, or text."],
                "environment": ["type": "string", "description": "An environment's name; the one the user picked if omitted."],
                "max_body_chars": ["type": "integer", "description": "How much of the body to return (default 20000)."],
            ], required: ["url"]),
        tool(
            "api_run",
            "Run the whole collection, or one folder, in order — as Bruno's runner does — and get each request's status and failing tests. Every run is asked of the user first, and the user sees it in Overterm.",
            [
                "folder": ["type": "string", "description": "A folder's path or name; the whole collection if omitted."],
                "environment": ["type": "string", "description": "An environment's name; the one the user picked if omitted."],
            ]),
        tool(
            "api_compare",
            "Send one of the collection's requests and compare its response with the request's baseline — the response kept before a change — ignoring the JSON fields named (ids, timestamps). Without a baseline, with the previous response; with neither, this response becomes the baseline. Asked as api_send is.",
            [
                "request": ["type": "string", "description": "Its path in the collection (Users/List.bru) or its name."],
                "environment": ["type": "string", "description": "An environment's name; the one the user picked if omitted."],
                "ignore": [
                    "type": "array", "items": ["type": "string"],
                    "description": "JSON fields left out of the comparison: `id` anywhere, `user.id` at a path's end, `*` any one key. Replaces the baseline's.",
                ],
                "headers": ["type": "array", "items": ["type": "string"], "description": "Headers compared besides Content-Type."],
                "keep_as_baseline": [
                    "type": "boolean", "description": "Keep this response as the baseline afterwards, only where the request has none yet (default false).",
                ],
            ], required: ["request"]),
        tool(
            "api_schema",
            "The schema behind one of the collection's GraphQL or gRPC requests: a GraphQL endpoint's types and fields (by introspection, as the request is sent), or a gRPC server's services, methods and message shapes (its .proto files, else reflection). Read as a GET is: at once, but production environments are closed to agents unless the user allows asking.",
            [
                "request": ["type": "string", "description": "A GraphQL or gRPC request's path in the collection or its name."],
                "environment": ["type": "string", "description": "An environment's name; the one the user picked if omitted."],
            ], required: ["request"]),
    ]
}

extension APIItem {
    package func findFolder(named name: String) -> APIItem? {
        for child in children ?? [] where child.isFolder {
            if child.name.caseInsensitiveCompare(name) == .orderedSame { return child }
            if let found = child.findFolder(named: name) { return found }
        }
        return nil
    }
}

/// The window's APIWorkspace, as an agent's: on that agent's checkout.
/// An agent's environment is for its own call: passed down to that run,
/// never set as the panel's pick, which a request sent meanwhile would use.
extension APIWorkspace: AgentAPI {
    package var runningTitle: String? { runner.isRunning ? runner.title : nil }

    package func runFile(_ url: URL, environment: EnvironmentChoice) async -> APIExecution.Result? {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        return await run(BruFile(parsing: text), at: url, environment: environment)
    }

    package func runGRPCFile(_ url: URL, environment: EnvironmentChoice) async -> GRPCResult? {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        return await runGRPC(BruFile(parsing: text), at: url, environment: environment)
    }

    package func runAdHoc(_ file: BruFile, in collection: BrunoCollection?, environment: EnvironmentChoice) async -> APIExecution.Result {
        // Inside the collection's folder, so its environment and .env apply.
        let url = collection?.root.appendingPathComponent(".agent-request.bru")
        // The agent names the host here: no secret is filled in.
        let setup = setup(for: url, file: file, environment: environment, includeSecrets: false)
        return await APIExecution.run(setup, client: client(for: setup.collectionRoot), scripts: scripts)
    }

    package func runAll(_ items: [APIItem], title: String, in collection: BrunoCollection, environment: String?) async -> [APIRunner.Entry] {
        // Once through, as asked: never the panel's iterations, delay or stop.
        let id = runner.run(items, title: title, in: collection, workspace: self, environment: environment, options: APIRunner.Options())
        while runner.isRunning(id) { try? await Task.sleep(nanoseconds: 50_000_000) }
        return runner.entries(of: id)
    }
}
