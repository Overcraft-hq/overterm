import Foundation

/// The API client's MCP servers and the one being inspected: connected on
/// asking, its tools, resources and prompts listed, a tool called with JSON
/// arguments, every message logged — MCP Inspector's work, in Overterm.
@MainActor
package final class MCPInspector: ObservableObject {
    package enum State: Equatable {
        case idle, connecting, connected
        case failed(String)
        /// Refused with a 401: a sign-in (MCP authorization) is wanted;
        /// `issuer` when its authorization server needs a client ID typed.
        case signIn(String, issuer: String?)
    }

    package enum Tab: String, CaseIterable, Identifiable {
        case tools = "Tools", resources = "Resources", prompts = "Prompts", server = "From Server", log = "Log"
        package var id: String { rawValue }
    }

    /// A request the server sent the client (API-G14): sampling,
    /// elicitation, roots, a ping — its params, and how it ended.
    package struct ServerRequest: Identifiable, Equatable {
        package enum Status: Equatable {
            /// Waiting for the person.
            case waiting
            /// Answered: the result or the error sent.
            case answered(JSONValue)
            /// Cancelled by the server, or timed out.
            case ended(String)
        }

        package let id = UUID()
        package let requestID: JSONValue
        package let method: String
        package let params: JSONValue
        package var date = Date()
        package var status: Status
    }

    /// A notification the server sent: a log message
    /// (`notifications/message`) or progress (`notifications/progress`).
    package struct ServerNotice: Identifiable, Equatable {
        package let id = UUID()
        package var date = Date()
        package let method: String
        package let params: JSONValue

        /// What the timeline says of it.
        package var summary: String {
            switch method {
            case "notifications/message":
                let data = params["data"].string ?? params["data"].pretty
                return "[\(params["level"].string ?? "info")]" + (params["logger"].string.map { " \($0):" } ?? "") + " " + data
            case "notifications/progress":
                let progress = MCPElicitationForm.display(params["progress"])
                let total = params["total"] == .null ? "" : " of " + MCPElicitationForm.display(params["total"])
                return "progress \(progress)\(total)" + (params["message"].string.map { " — \($0)" } ?? "")
            default:
                return method
            }
        }
    }

    package struct Tool: Equatable, Identifiable {
        package var name: String
        package var title: String?
        package var description: String
        package var inputSchema: JSONValue
        package var readOnly: Bool?
        package var destructive: Bool?
        package var id: String { name }
    }

    package struct Resource: Equatable, Identifiable {
        package var uri: String
        package var name: String
        package var description: String
        package var mimeType: String?
        /// A template's `uriTemplate`: its `{placeholders}` filled before reading.
        package var isTemplate = false
        package var id: String { uri }
    }

    package struct Prompt: Equatable, Identifiable {
        package struct Argument: Equatable {
            package var name: String
            package var description: String
            package var required: Bool
        }

        package var name: String
        package var description: String
        package var arguments: [Argument]
        package var id: String { name }
    }

    package struct LogLine: Identifiable, Equatable {
        package let id = UUID()
        package var date = Date()
        package var direction: MCPClient.Direction
        package var text: String
    }

    /// What came back from a call, a read or a prompt.
    package struct Outcome: Equatable {
        package var value: JSONValue
        package var duration: TimeInterval
        package var isError: Bool
    }

    @Published package private(set) var servers: [MCPServerConfig] = []
    @Published package private(set) var selected: MCPServerConfig?
    @Published package private(set) var states: [String: State] = [:]
    @Published package var tab = Tab.tools
    @Published package private(set) var serverInfo: JSONValue = .null
    @Published package private(set) var instructions: String?
    @Published package private(set) var tools: [Tool] = []
    @Published package private(set) var resources: [Resource] = []
    @Published package private(set) var prompts: [Prompt] = []
    @Published package private(set) var log: [LogLine] = []
    @Published package var pickedTool: String?
    @Published package var pickedResource: String?
    @Published package var pickedPrompt: String?
    /// The arguments as typed: JSON for a tool, a value a name for a prompt,
    /// a resource template's URI.
    @Published package var toolArguments = "{}"
    /// The JSON text rather than the form, for a flat schema (API-U13).
    @Published package var argumentsAsJSON = false
    /// What the check before Call found: said under the arguments, nothing sent.
    @Published package private(set) var argumentProblems: [String] = []
    @Published package var promptArguments: [String: String] = [:]
    @Published package var resourceURI = ""
    @Published package private(set) var outcome: Outcome?
    @Published package private(set) var running = false
    @Published package private(set) var error: String?

    /// The server's requests and notifications, by server: memory only.
    @Published package private(set) var requestsByServer: [String: [ServerRequest]] = [:]
    @Published package private(set) var noticesByServer: [String: [ServerNotice]] = [:]
    @Published package var pickedRequest: UUID?
    /// The hand-written sampling reply.
    @Published package var samplingModel = ""
    @Published package var samplingRole = "assistant"
    @Published package var samplingText = ""
    /// The elicitation form's values, and what Accept found wrong.
    @Published package var elicitationValues: [String: JSONValue] = [:]
    @Published package private(set) var elicitationProblems: [String] = []
    /// The roots each server is offered: the person's list, empty to start
    /// with, memory only (Overterm keeps nothing of a collection on disk).
    @Published package private(set) var rootsByServer: [String: [MCPClient.Root]] = [:]
    /// The selected server says it takes `logging/setLevel`.
    @Published package private(set) var logsOffered = false
    /// A sign-in's typed client ID (an issuer that registers no clients).
    @Published package var typedClientID = ""
    @Published package private(set) var signingIn = false
    /// "Signed in …" for a server holding OAuth tokens.
    @Published package private(set) var authSummary: [String: String] = [:]

    /// The selected server's saved calls (API-N10), and the last smoke
    /// check's results.
    @Published package private(set) var savedCalls: [MCPSavedCall] = []
    @Published package private(set) var smoke: [MCPSmokeResult] = []
    @Published package private(set) var smokeRunning = false

    private var clients: [String: MCPClient] = [:]
    private let added: MCPAddedServers
    private let calls: MCPSavedCalls
    private let home: URL
    private var checkout: URL?
    /// OAuth tokens and clients: the keychain (a store that forgets in an
    /// isolated run).
    package let oauth: MCPOAuthStore
    private let browser: MCPOAuthBrowser
    /// The 401 a server answered, kept for its sign-in.
    private var challenges: [String: MCPAuthChallenge] = [:]
    /// How long a request of the server's waits for the person.
    package var incomingTimeout: TimeInterval = 300
    /// The log's lines kept at most.
    package static let logLimit = 1000
    /// The server's requests and notifications kept at most, a server.
    package static let timelineLimit = 500

    package init(
        added: MCPAddedServers, home: URL, calls: MCPSavedCalls? = nil, secrets: MCPSecrets = MemoryMCPSecrets(), browser: MCPOAuthBrowser = MCPFetchBrowser()
    ) {
        self.added = added
        self.home = home
        self.calls = calls ?? MCPSavedCalls(file: nil, secrets: MemoryMCPSecrets())
        oauth = MCPOAuthStore(secrets: secrets)
        self.browser = browser
    }

    package static func make() -> MCPInspector {
        let secrets: MCPSecrets = AppEnvironment.isIsolated ? MemoryMCPSecrets() : KeychainMCPSecrets()
        let file = AppEnvironment.supportDirectory.appendingPathComponent("API/MCPServers.json")
        // An isolated run reads no agent of the user's: its home is its own.
        let home = AppEnvironment.isIsolated ? AppEnvironment.supportDirectory : FileManager.default.homeDirectoryForCurrentUser
        // The sign-in's browser: the system's sheet; an isolated run's fetches
        // the address, its authorization server being the scenario's own.
        let browser: MCPOAuthBrowser = AppEnvironment.isIsolated ? MCPFetchBrowser() : MCPWebAuthenticationBrowser()
        return MCPInspector(
            added: MCPAddedServers(file: file, secrets: secrets), home: home, calls: MCPSavedCalls(file: AppEnvironment.mcpCallsFile, secrets: secrets),
            secrets: secrets, browser: browser)
    }

    // MARK: Saved calls (API-N10)

    /// The tool picked and its arguments as typed, kept as `name`.
    package func saveCall(named name: String) {
        guard let server = selected, let tool = pickedTool else { return }
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        guard let arguments = try? JSONDecoder().decode(JSONValue.self, from: Data(toolArguments.utf8)) else {
            error = "The arguments aren't JSON: nothing was saved."
            return
        }
        calls.save(name: trimmed, tool: tool, arguments: arguments, server: server.id)
        savedCalls = calls.calls(server: server.id)
    }

    /// A saved call back in the form: its tool picked, its arguments — its
    /// secrets from the keychain.
    package func load(_ call: MCPSavedCall) {
        guard let server = selected else { return }
        tab = .tools
        pickedTool = call.tool
        toolArguments = calls.arguments(of: call, server: server.id).pretty
        argumentProblems = []
    }

    package func removeCall(_ call: MCPSavedCall) {
        guard let server = selected else { return }
        calls.remove(call, server: server.id)
        savedCalls = calls.calls(server: server.id)
        smoke.removeAll { $0.id == call.id }
    }

    /// Calls `only`, or every saved call of the server, one after another:
    /// a smoke check — each passed when its answer isn't an error.
    package func runCalls(_ only: [MCPSavedCall]? = nil) {
        guard let server = selected, let client = clients[server.id], !smokeRunning else { return }
        let list = only ?? savedCalls
        guard !list.isEmpty else { return }
        let prepared = list.map { ($0, calls.arguments(of: $0, server: server.id)) }
        smoke = list.map { MCPSmokeResult(id: $0.id, name: $0.name, tool: $0.tool) }
        smokeRunning = true
        Task {
            for (call, arguments) in prepared {
                let started = Date()
                var result = MCPSmokeResult(id: call.id, name: call.name, tool: call.tool)
                do {
                    let value = try await client.callTool(call.tool, arguments: arguments)
                    let judged = MCPSmokeResult.judged(value)
                    result.passed = judged.passed
                    result.detail = judged.detail
                } catch {
                    result.passed = false
                    result.detail = error.localizedDescription
                }
                result.duration = Date().timeIntervalSince(started)
                if let index = smoke.firstIndex(where: { $0.id == call.id }) { smoke[index] = result }
            }
            smokeRunning = false
        }
    }

    package var state: State { selected.map { states[$0.id] ?? .idle } ?? .idle }

    /// The checkout, offered as a root with one press (never added by itself).
    package var checkoutFolder: URL? { checkout }

    // MARK: The servers

    /// Reads them again: the checkout's, the agents', the ones added here.
    package func reload(checkout: URL?) {
        self.checkout = checkout
        let environment = ShellEnvironment.known() ?? ProcessInfo.processInfo.environment
        servers = MCPServerConfig.discover(checkout: checkout, home: home, environment: environment) + added.load()
        if let selected, !servers.contains(where: { $0.id == selected.id }) { self.selected = nil }
    }

    package func add(_ server: MCPServerConfig) throws {
        var mine = added.load().filter { $0.name != server.name }
        mine.append(server)
        try added.save(mine)
        reload(checkout: checkout)
    }

    package func remove(_ server: MCPServerConfig) throws {
        disconnect(server)
        try added.remove(server)
        reload(checkout: checkout)
    }

    /// Shown, and connected unless it is.
    package func open(_ server: MCPServerConfig) {
        if selected?.id != server.id {
            selected = server
            clearShown()
        }
        if case .connected = states[server.id] ?? .idle {
            Task { await refresh() }
            return
        }
        connect(server)
    }

    private func clearShown() {
        tools = []
        resources = []
        prompts = []
        serverInfo = .null
        instructions = nil
        outcome = nil
        error = nil
        pickedTool = nil
        pickedResource = nil
        pickedPrompt = nil
        pickedRequest = nil
        logsOffered = false
        savedCalls = selected.map { calls.calls(server: $0.id) } ?? []
        smoke = []
    }

    package func connect(_ server: MCPServerConfig) {
        disconnect(server)
        states[server.id] = .connecting
        let id = server.id
        let environment = ShellEnvironment.environment()
        let note: @Sendable (String) -> Void = { [weak self] text in
            Task { @MainActor in self?.logged(.note, text, server: id) }
        }
        // An HTTP server signs in with OAuth when it asks to (a 401), unless
        // its headers carry an Authorization of their own.
        let auth = server.transport.kind == "stdio" ? nil : MCPOAuthSession(server: id, store: oauth, note: note)
        // The person's roots, its lists read again when it says they
        // changed, and what it asks of the client shown (API-G14).
        let client = MCPClient(
            server, environment: environment, answers: [.roots, .sampling, .elicitation], roots: rootsByServer[id] ?? [], auth: auth,
            incomingTimeout: incomingTimeout,
            onTraffic: { [weak self] direction, text in
                Task { @MainActor in self?.logged(direction, text, server: id) }
            },
            onListChanged: { [weak self] _ in
                Task { @MainActor in
                    guard let self, self.selected?.id == id, self.states[id] == .connected else { return }
                    await self.refresh()
                }
            },
            onEvent: { [weak self] event in
                Task { @MainActor in self?.received(event, server: id) }
            })
        clients[id] = client
        Task {
            do {
                try await client.connect()
                guard clients[id] === client else { return }
                states[id] = .connected
                summarizeAuth(id)
                if selected?.id == id { await refresh() }
            } catch {
                guard clients[id] === client else { return }
                if let challenge = (error as? MCPClient.Failure)?.challenge, auth != nil, error.localizedDescription.contains("401") {
                    challenges[id] = challenge
                    states[id] = .signIn(error.localizedDescription, issuer: nil)
                } else {
                    states[id] = .failed(error.localizedDescription)
                }
                await client.close()
            }
        }
    }

    // MARK: Signing in (MCP authorization)

    private func summarizeAuth(_ id: String) {
        guard let tokens = oauth.tokens(server: id) else {
            authSummary[id] = nil
            return
        }
        var said = "Signed in with OAuth at \(tokens.issuer)"
        if let expiry = tokens.expiresAt { said += " · the token expires " + expiry.formatted(date: .omitted, time: .shortened) }
        if tokens.refreshToken != nil { said += " · refreshed when it does" }
        authSummary[id] = said
    }

    /// The server's address, for a sign-in.
    private static func url(of server: MCPServerConfig) -> URL? {
        switch server.transport {
        case .http(let url, _), .sse(let url, _): URL(string: url)
        case .stdio: nil
        }
    }

    /// The sign-in: the browser, then connected again with the token.
    package func signIn(_ server: MCPServerConfig) {
        guard !signingIn, let url = Self.url(of: server) else { return }
        let id = server.id
        signingIn = true
        let flow = MCPOAuthFlow(
            server: id, store: oauth, browser: browser,
            note: { [weak self] text in
                Task { @MainActor in self?.logged(.note, text, server: id) }
            })
        let typed = typedClientID
        let challenge = challenges[id]
        Task {
            defer { signingIn = false }
            do {
                _ = try await flow.signIn(serverURL: url, challenge: challenge, typedClientID: typed.isEmpty ? nil : typed)
                typedClientID = ""
                connect(server)
            } catch let needs as MCPOAuthFlow.NeedsClientID {
                states[id] = .signIn(needs.localizedDescription, issuer: needs.issuer)
            } catch {
                states[id] = .signIn(error.localizedDescription, issuer: nil)
            }
        }
    }

    /// The tokens forgotten (the keychain's item removed), and disconnected.
    package func signOut(_ server: MCPServerConfig) {
        oauth.setTokens(nil, server: server.id)
        authSummary[server.id] = nil
        disconnect(server)
    }

    // MARK: What the server asks (API-G14)

    package var serverRequests: [ServerRequest] { selected.map { requestsByServer[$0.id] ?? [] } ?? [] }
    package var serverNotices: [ServerNotice] { selected.map { noticesByServer[$0.id] ?? [] } ?? [] }
    package var waitingCount: Int { serverRequests.filter { $0.status == .waiting }.count }
    package var roots: [MCPClient.Root] { selected.map { rootsByServer[$0.id] ?? [] } ?? [] }
    package var request: ServerRequest? { serverRequests.first { $0.id == pickedRequest } }

    private func received(_ event: MCPClient.Event, server id: String) {
        var requests = requestsByServer[id] ?? []
        switch event {
        case .request(let requestID, let method, let params, let answered):
            let request = ServerRequest(requestID: requestID, method: method, params: params, status: answered.map { .answered($0) } ?? .waiting)
            requests.append(request)
            // The first one waiting is shown, ready to answer.
            if answered == nil, selected?.id == id, request.method != "ping" {
                if pickedRequest == nil || self.request?.status != .waiting { pick(request: request) }
                tab = .server
            }
        case .ended(let requestID, let reason):
            if let index = requests.lastIndex(where: { $0.requestID == requestID && $0.status == .waiting }) { requests[index].status = .ended(reason) }
        case .notification(let method, let params):
            guard method == "notifications/message" || method == "notifications/progress" else { return }
            var notices = noticesByServer[id] ?? []
            notices.append(ServerNotice(method: method, params: params))
            if notices.count > Self.timelineLimit { notices.removeFirst(notices.count - Self.timelineLimit) }
            noticesByServer[id] = notices
            return
        }
        if requests.count > Self.timelineLimit {
            let drop = requests.prefix(requests.count - Self.timelineLimit).filter { $0.status != .waiting }.map(\.id)
            requests.removeAll { drop.contains($0.id) }
        }
        requestsByServer[id] = requests
    }

    /// A request shown: its answer's draft started.
    package func pick(request: ServerRequest) {
        pickedRequest = request.id
        elicitationProblems = []
        switch request.method {
        case "sampling/createMessage":
            samplingModel = MCPSamplingRequest.make(request.params).suggestedModel
            samplingRole = "assistant"
            samplingText = ""
        case "elicitation/create":
            elicitationValues = MCPElicitationForm.make(request.params).initialValues
        default: break
        }
    }

    private func settle(_ request: ServerRequest, _ result: JSONValue, error: (Int, String)? = nil) {
        guard let server = selected, let client = clients[server.id] else { return }
        let id = server.id
        Task {
            let sent: Bool
            let said: JSONValue
            if let error {
                sent = await client.refuse(request.requestID, code: error.0, message: error.1)
                said = ["error": ["code": .int(error.0), "message": .string(error.1)]]
            } else {
                sent = await client.answer(request.requestID, result: result)
                said = result
            }
            guard var requests = requestsByServer[id], let index = requests.firstIndex(where: { $0.id == request.id }) else { return }
            if sent {
                requests[index].status = .answered(said)
            } else if requests[index].status == .waiting {
                requests[index].status = .ended("It no longer waits for an answer.")
            }
            requestsByServer[id] = requests
        }
    }

    /// Sampling: the reply written by hand — no model is called.
    package func sendSampling() {
        guard let request, request.method == "sampling/createMessage", request.status == .waiting else { return }
        settle(request, MCPSamplingRequest.result(model: samplingModel, role: samplingRole, text: samplingText))
    }

    package func declineSampling() {
        guard let request, request.method == "sampling/createMessage", request.status == .waiting else { return }
        settle(request, .null, error: (MCPSamplingRequest.rejectedCode, "The person declined the sampling request."))
    }

    package var elicitationForm: MCPElicitationForm? {
        guard let request, request.method == "elicitation/create" else { return nil }
        return MCPElicitationForm.make(request.params)
    }

    /// Elicitation's three answers; Accept checks the schema first.
    package func answerElicitation(_ action: String) {
        guard let request, let form = elicitationForm, request.status == .waiting else { return }
        if action == "accept" {
            elicitationProblems = form.problems(elicitationValues)
            guard elicitationProblems.isEmpty else { return }
            settle(request, MCPElicitationForm.result("accept", content: form.content(elicitationValues)))
        } else {
            elicitationProblems = []
            settle(request, MCPElicitationForm.result(action))
        }
    }

    /// A root added or removed: the server told the list changed.
    package func addRoot(folder: URL) { setRoots(roots + [MCPClient.Root(folder: folder)]) }

    package func addRoot(uri: String) {
        let trimmed = uri.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return }
        let url = trimmed.contains("://") ? URL(string: trimmed) : URL(fileURLWithPath: (trimmed as NSString).expandingTildeInPath)
        guard let url else { return }
        setRoots(roots + [url.isFileURL ? MCPClient.Root(folder: url) : MCPClient.Root(uri: url.absoluteString)])
    }

    package func removeRoot(_ root: MCPClient.Root) { setRoots(roots.filter { $0 != root }) }

    private func setRoots(_ list: [MCPClient.Root]) {
        guard let server = selected else { return }
        var unique: [MCPClient.Root] = []
        for root in list where !unique.contains(where: { $0.uri == root.uri }) { unique.append(root) }
        rootsByServer[server.id] = unique
        guard let client = clients[server.id] else { return }
        Task { await client.setRoots(unique) }
    }

    /// `logging/setLevel`, where the server offers logging.
    package func setLogLevel(_ level: String) {
        guard let server = selected, let client = clients[server.id], logsOffered else { return }
        Task { _ = try? await client.request("logging/setLevel", ["level": .string(level)]) }
    }

    package func clearTimeline() {
        guard let server = selected else { return }
        requestsByServer[server.id] = requestsByServer[server.id]?.filter { $0.status == .waiting }
        noticesByServer[server.id] = []
    }

    package func disconnect(_ server: MCPServerConfig) {
        guard let client = clients.removeValue(forKey: server.id) else { return }
        states[server.id] = .idle
        Task { await client.close() }
    }

    package func disconnectAll() {
        for server in servers { disconnect(server) }
    }

    private func logged(_ direction: MCPClient.Direction, _ text: String, server: String) {
        guard selected?.id == server else { return }
        log.append(LogLine(direction: direction, text: text))
        if log.count > Self.logLimit { log.removeFirst(log.count - Self.logLimit) }
    }

    package func clearLog() { log = [] }

    /// What the server has: its tools, resources and prompts, as far as it
    /// says it has them (`capabilities`).
    package func refresh() async {
        guard let server = selected, let client = clients[server.id] else { return }
        serverInfo = await client.serverInfo
        instructions = await client.instructions
        let capabilities = await client.capabilities
        logsOffered = capabilities["logging"] != .null
        do {
            // Read whole, then shown at once: a list half there read as "none".
            let tools = capabilities["tools"] == .null ? [] : try await client.list("tools/list", key: "tools").map(Self.tool)
            var resources: [Resource] = []
            if capabilities["resources"] != .null {
                resources = try await client.list("resources/list", key: "resources").map { Self.resource($0, template: false) }
                resources += (try? await client.list("resources/templates/list", key: "resourceTemplates"))?.map { Self.resource($0, template: true) } ?? []
            }
            let prompts = capabilities["prompts"] == .null ? [] : try await client.list("prompts/list", key: "prompts").map(Self.prompt)
            (self.tools, self.resources, self.prompts) = (tools, resources, prompts)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    package static func tool(_ value: JSONValue) -> Tool {
        Tool(
            name: value["name"].string ?? "", title: value["title"].string ?? value["annotations"]["title"].string,
            description: value["description"].string ?? "", inputSchema: value["inputSchema"],
            readOnly: value["annotations"]["readOnlyHint"].bool, destructive: value["annotations"]["destructiveHint"].bool)
    }

    package static func resource(_ value: JSONValue, template: Bool) -> Resource {
        Resource(
            uri: (template ? value["uriTemplate"] : value["uri"]).string ?? "", name: value["name"].string ?? "",
            description: value["description"].string ?? "", mimeType: value["mimeType"].string, isTemplate: template)
    }

    package static func prompt(_ value: JSONValue) -> Prompt {
        Prompt(
            name: value["name"].string ?? "", description: value["description"].string ?? "",
            arguments: (value["arguments"].array ?? []).map {
                Prompt.Argument(name: $0["name"].string ?? "", description: $0["description"].string ?? "", required: $0["required"].bool ?? false)
            })
    }

    // MARK: Using it

    package func pick(tool: Tool) {
        pickedTool = tool.name
        toolArguments = Self.skeleton(tool.inputSchema).pretty
        argumentProblems = []
        outcome = nil
    }

    /// The picked tool's input schema.
    package var pickedToolSchema: JSONValue? { tools.first { $0.name == pickedTool }?.inputSchema }

    /// The picked tool's arguments as a form; nil when its schema isn't flat.
    package var argumentForm: MCPArgumentForm? { pickedToolSchema.flatMap(MCPArgumentForm.make) }

    /// What a form field shows, from the arguments' text.
    package func argument(_ field: MCPArgumentForm.Field) -> String {
        MCPArgumentForm.display(MCPArgumentForm.object(of: toolArguments)[field.name])
    }

    /// A form field typed into: the arguments' text changed to match.
    package func setArgument(_ field: MCPArgumentForm.Field, _ typed: String) {
        toolArguments = MCPArgumentForm.setting(field, to: typed, in: toolArguments)
        if !argumentProblems.isEmpty { argumentProblems = [] }
    }

    package func pick(resource: Resource) {
        pickedResource = resource.uri
        resourceURI = resource.uri
        outcome = nil
        if !resource.isTemplate { read() }
    }

    package func pick(prompt: Prompt) {
        pickedPrompt = prompt.name
        promptArguments = Dictionary(prompt.arguments.map { ($0.name, "") }, uniquingKeysWith: { $1 })
        outcome = nil
    }

    /// The arguments a schema asks for, each with an empty value of its type —
    /// the required ones and the rest, as a start to fill in.
    package static func skeleton(_ schema: JSONValue) -> JSONValue {
        if schema["default"] != .null { return schema["default"] }
        switch schema["type"].string ?? (schema["properties"] != .null ? "object" : "") {
        case "object":
            var out: [String: JSONValue] = [:]
            for (name, property) in schema["properties"].object ?? [:] { out[name] = skeleton(property) }
            return .object(out)
        case "array": return .array([])
        case "string": return .string(schema["enum"].array?.first?.string ?? "")
        case "integer", "number": return .int(0)
        case "boolean": return .bool(false)
        default: return .null
        }
    }

    package func call() {
        guard let server = selected, let client = clients[server.id], let name = pickedTool else { return }
        // Required arguments and their types checked first, said inline.
        argumentProblems = MCPArgumentForm.problems(in: toolArguments, schema: pickedToolSchema ?? .null)
        guard argumentProblems.isEmpty else { return }
        let arguments: JSONValue
        do {
            arguments = try JSONDecoder().decode(JSONValue.self, from: Data(toolArguments.utf8))
        } catch {
            self.error = "The arguments aren't JSON: \(error.localizedDescription)"
            return
        }
        perform { try await client.callTool(name, arguments: arguments) }
    }

    package func read() {
        guard let server = selected, let client = clients[server.id], !resourceURI.isEmpty else { return }
        let uri = resourceURI
        perform { try await client.readResource(uri) }
    }

    package func getPrompt() {
        guard let server = selected, let client = clients[server.id], let name = pickedPrompt else { return }
        let arguments = promptArguments.filter { !$0.value.isEmpty }
        perform { try await client.getPrompt(name, arguments: arguments) }
    }

    private func perform(_ work: @escaping @Sendable () async throws -> JSONValue) {
        running = true
        error = nil
        let started = Date()
        Task {
            defer { running = false }
            do {
                let value = try await work()
                outcome = Outcome(value: value, duration: Date().timeIntervalSince(started), isError: value["isError"].bool == true)
            } catch {
                self.error = error.localizedDescription
                outcome = nil
            }
        }
    }
}
