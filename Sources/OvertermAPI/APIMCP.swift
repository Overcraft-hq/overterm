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
    /// `file` as read when it was asked about: an agent's edit after the
    /// question never rides on its answer.
    func runFile(_ file: BruFile, at url: URL, environment: APIWorkspace.EnvironmentChoice) async -> APIExecution.Result
    func runAdHoc(_ file: BruFile, in collection: BrunoCollection?, environment: APIWorkspace.EnvironmentChoice) async -> APIExecution.Result
    func runAll(_ items: [APIItem], title: String, in collection: BrunoCollection, environment: String?) async -> [APIRunner.Entry]
    /// Every secret value a run could fill in, to keep out of what agents are told.
    func allSecretValues() -> [String]
    /// Its collections, read if they haven't been.
    func loadIfNeeded() async
    /// Whether an environment is production (D-3 (b), API-G1).
    func isProduction(_ environment: String?, in collection: BrunoCollection) -> Bool
    /// The method, the URL as said to a person and its host, a request
    /// would go out with — for the question, secrets left out.
    func target(of file: BruFile, at url: URL?, environment: APIWorkspace.EnvironmentChoice) -> (method: String, url: String, host: String)
    /// The title of the run going on in the Runner, nil when none is.
    var runningTitle: String? { get }
}

/// The API client's MCP tools, beside the browser's on the same server
/// (BrowserBridge): an agent in Overterm lists the checkout's collection,
/// sends its requests or one of its own, and runs the collection's tests
/// — the user watching the same results in the panel.
@MainActor
package enum APIMCP {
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
            guard let text = try? String(contentsOf: url, encoding: .utf8) else {
                throw BrowserMCP.ToolError.result(message: "\(url.lastPathComponent) can't be read.")
            }
            let file = BruFile(parsing: text)
            let collection = api.collection(containing: url)
            let picked = try choice(for: collection)
            let aim = api.target(of: file, at: url, environment: picked)
            try await clear(
                methods: [aim.method], run: false, environment: picked.name, collection: collection,
                title: "An agent wants to send \(aim.method) to \(aim.host)",
                detail: "\(file.name.isEmpty ? url.lastPathComponent : file.name)\n\(aim.method) \(aim.url)", api: api)
            return redacted(report(await api.runFile(file, at: url, environment: picked), limit: limit(arguments)))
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
            let picked = try choice(for: target)
            let aim = api.target(of: file, at: target?.root.appendingPathComponent(".agent-request.bru"), environment: picked)
            try await clear(
                methods: [aim.method], run: false, environment: picked.name, collection: target,
                title: "An agent wants to send \(aim.method) to \(aim.host)", detail: "A one-off request\n\(aim.method) \(aim.url)", api: api)
            return redacted(report(await api.runAdHoc(file, in: target, environment: picked), limit: limit(arguments)))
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
            let pinned = try choice(for: collection).name
            // Every run is asked, with how many requests it sends and which write.
            let requests = items.flatMap(\.allRequests)
            let methods = requests.map { ($0.method ?? "GET").uppercased() }
            let writes = requests.filter { !APIEnvironmentClass.isSafe($0.method ?? "GET") }
            let listed = writes.prefix(8).map { "\(($0.method ?? "GET").uppercased()) \($0.name)" }
            try await clear(
                methods: methods, run: true, environment: pinned, collection: collection,
                title: "An agent wants to run “\(title)”",
                detail: "\(requests.count) request\(requests.count == 1 ? "" : "s"), \(writes.count) of them not GET."
                    + (listed.isEmpty ? "" : "\n" + listed.joined(separator: "\n")) + (writes.count > listed.count ? "\n…" : ""),
                api: api)
            // Read again after the question: a run started while it waited.
            if let running = api.runningTitle { throw BrowserMCP.ToolError.result(message: runBusy(running)) }
            let entries = await api.runAll(items, title: title, in: collection, environment: pinned)
            if entries.isEmpty, !items.flatMap(\.allRequests).isEmpty {
                return BrowserMCP.textResult("The user started another run in the Runner, or stopped this one, before it finished.")
            }
            return redacted(summary(entries, title: title))
        default:
            throw BrowserMCP.ToolError(message: "Unknown tool: \(name)")
        }
    }

    /// What an agent reads when the Runner is busy.
    package static func runBusy(_ title: String) -> String {
        "A run of “\(title)” is going on in Overterm's Runner; api_run waits for nobody and cancels nothing. Call it again once that run has finished, or use api_send for one request."
    }

    // MARK: Asking (API-G1)

    /// Set by tests and scenarios: answers in the person's place — what
    /// was typed, nil for no.
    package static var askOverride: ((WriteConfirmation) -> String?)?
    /// `api.agentProduction`; a test's own.
    package static var productionAllowed: () -> Bool = { Settings.shared.apiAgentProduction }

    /// Lets an agent's call through, or throws what the agent reads: a
    /// read outside production goes as it is; anything else, and every
    /// run, is asked — the tab and agent (`MCPAsker`), the method, the host
    /// and the environment —; production is refused unless
    /// `api.agentProduction`, then asked every time, its name typed.
    private static func clear(
        methods: [String], run: Bool, environment: String?, collection: BrunoCollection?, title: String, detail: String, api: AgentAPI
    ) async throws {
        let production = collection.map { api.isProduction(environment, in: $0) } ?? false
        switch APIAgentGate.decide(methods: methods, production: production, run: run, productionAllowed: productionAllowed()) {
        case .free:
            return
        case .refuse:
            throw BrowserMCP.ToolError.result(message: APIAgentGate.refusal(environment: environment ?? ""))
        case .ask:
            let typedName = production ? environment : nil
            let confirmation = WriteConfirmation(
                title: title, scope: APIAgentGate.scope(environment: environment, collection: collection?.name, production: production),
                production: production, detail: detail + (typedName.map { "\n\nType “\($0)” to \(run ? "run" : "send") it." } ?? ""),
                button: run ? "Run It" : "Send It", cancel: run ? "Don't Run" : "Don't Send", typedName: typedName, critical: production,
                asker: await MCPAsker.current(), destroys: methods.contains("DELETE"))
            let typed: String?
            if let askOverride {
                typed = askOverride(confirmation)
            } else {
                typed = try await MCPApprovals.shared.ask(confirmation)
            }
            guard let typed, MCPApprovals.accepts(typed, name: typedName) else {
                throw BrowserMCP.ToolError.result(message: APIAgentGate.declined)
            }
        }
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
        // As written, and as it reads once a URL has percent-encoded it.
        let forms = secrets.filter { $0.count >= 4 }.flatMap { secret in
            [secret, secret.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed), APIRequestPlan.formEncode(secret)].compactMap { $0 }
        }
        return Set(forms).sorted { $0.count > $1.count }.reduce(text) { $0.replacingOccurrences(of: $1, with: "‹secret›") }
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
            let environments = collection.environments.map(\.name)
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
            "Send one of the collection's requests — its scripts, assertions and tests run as in Bruno — and get the response and the test results.",
            [
                "request": ["type": "string", "description": "Its path in the collection (Users/List.bru) or its name."],
                "environment": ["type": "string", "description": "An environment's name; the one the user picked if omitted."],
                "max_body_chars": ["type": "integer", "description": "How much of the body to return (default 20000)."],
            ], required: ["request"]),
        tool(
            "api_request",
            "Send a one-off HTTP request (not saved): {{variables}} of the collection's environment are filled in.",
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
            "Run the whole collection, or one folder, in order — as Bruno's runner does — and get each request's status and failing tests. The user sees the run in Overterm.",
            [
                "folder": ["type": "string", "description": "A folder's path or name; the whole collection if omitted."],
                "environment": ["type": "string", "description": "An environment's name; the one the user picked if omitted."],
            ]),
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

    package func runFile(_ file: BruFile, at url: URL, environment: EnvironmentChoice) async -> APIExecution.Result {
        await run(file, at: url, environment: environment)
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
