import Foundation

/// What a production API environment is asked (P10, API-G1): the person's
/// questions, and which methods only read. Production is an environment
/// the person marked so (`APIEnvironmentMarks`), never one whose name
/// says it. Pure.
package enum APIEnvironmentClass {
    /// The methods that read, sent without a question: an agent's to any
    /// environment but production, a person's to production too.
    package static let readMethods: Set<String> = ["GET", "HEAD", "OPTIONS"]

    package static func reads(_ method: String?) -> Bool {
        readMethods.contains((method ?? "GET").uppercased())
    }

    /// How a production environment is named wherever it is asked.
    package static func scope(environment: String, collection: String) -> String {
        "\(WriteConfirmation.productionMark)environment “\(environment)” · collection “\(collection)”"
    }

    /// A person's request to production that changes something: asked,
    /// the environment's name typed (D-3 (b)).
    @MainActor package static func sendQuestion(method: String, request: String, environment: String, collection: String) -> WriteConfirmation {
        WriteConfirmation(
            title: "Send \(method.uppercased()) “\(request)” to production?",
            scope: scope(environment: environment, collection: collection), production: true,
            detail: "“\(environment)” is a production environment. Type “\(environment)” to send it.",
            button: "Send", typedName: environment, critical: true, destroys: true)
    }

    /// A person's gRPC call to production: asked, the environment's name
    /// typed — always, its method says nothing of whether it writes.
    @MainActor package static func grpcQuestion(method: String, request: String, environment: String, collection: String) -> WriteConfirmation {
        let called = method.isEmpty ? "a gRPC method" : method
        return WriteConfirmation(
            title: "Call \(called) of “\(request)” on production?",
            scope: scope(environment: environment, collection: collection), production: true,
            detail: "“\(environment)” is a production environment, and a gRPC call may change anything: it is asked as a write. Type “\(environment)” to send it.",
            button: "Send", typedName: environment, critical: true, destroys: true)
    }

    /// A person's Connect of a WebSocket request on production: asked
    /// once, as a write — what is sent over it says nothing of what it does.
    @MainActor package static func webSocketQuestion(url: String, request: String, environment: String, collection: String) -> WriteConfirmation {
        WriteConfirmation(
            title: "Connect “\(request)” to production?",
            scope: scope(environment: environment, collection: collection), production: true,
            detail:
                "“\(environment)” is a production environment, and a message sent over a WebSocket may change anything: connecting is asked as a write. Type “\(environment)” to connect to \(url).",
            button: "Connect", typedName: environment, critical: true, destroys: true)
    }

    /// A person's Repeat… on production (API-N6): asked whatever the
    /// method, the environment's name typed — N requests at once is a load.
    @MainActor package static func repeatQuestion(method: String, request: String, count: Int, environment: String, collection: String) -> WriteConfirmation {
        WriteConfirmation(
            title: "Send \(method.uppercased()) “\(request)” \(count) times to production?",
            scope: scope(environment: environment, collection: collection), production: true,
            detail: "“\(environment)” is a production environment, and a repeat is a load on it. Type “\(environment)” to send them.",
            button: "Send", typedName: environment, critical: true, destroys: !reads(method))
    }

    /// A repeat of a request that may change something, off production:
    /// asked, nothing typed.
    @MainActor package static func repeatWriteQuestion(method: String, request: String, count: Int, url: URL) -> WriteConfirmation {
        WriteConfirmation(
            title: "Send \(method.uppercased()) “\(request)” \(count) times?", scope: url.host.map { "API · \($0)" },
            detail: "A \(method.uppercased()) may change something each time it is sent: \(count) of them change \(count) things.",
            button: "Send", destroys: true)
    }

    /// A person's run of a folder (or of requests that change something)
    /// on production: asked, the environment's name typed.
    @MainActor package static func runQuestion(title: String, requests: [APIItem], environment: String, collection: String) -> WriteConfirmation {
        let writes = requests.filter { !reads($0.method) }.count
        let count = requests.count == 1 ? "1 request" : "\(requests.count) requests"
        let changing = writes == 0 ? "" : writes == requests.count ? ", each of which may change something" : ", \(writes) of which may change something"
        return WriteConfirmation(
            title: "Run “\(title)” on production?",
            scope: scope(environment: environment, collection: collection), production: true,
            detail: "\(count)\(changing). Type “\(environment)” to run them.",
            button: "Run", typedName: environment, critical: true, destroys: true)
    }

    /// Whether a person's run is asked on production: a folder always,
    /// requests only when one may change something.
    package static func runAsks(_ items: [APIItem]) -> Bool {
        items.contains { $0.isFolder } || items.flatMap(\.allRequests).contains { !reads($0.method) }
    }
}

/// What an agent's call may do (API-G1): reads go, the rest is asked,
/// production is closed unless the person allowed asking — then asked
/// every time. Pure.
package enum APIAgentGate {
    package enum Decision: Equatable {
        /// Sent without a question.
        case go
        /// Asked first (`MCPApprovals`): the tab and the agent named.
        case ask
        /// Not sent; the agent reads why.
        case refuse
    }

    /// `method`: the request's (nil for `api_run`, which is always asked);
    /// `production`: the environment it would go to is.
    package static func decide(tool: String, method: String?, production: Bool, productionAllowed: Bool) -> Decision {
        if production { return productionAllowed ? .ask : .refuse }
        if tool == "api_run" { return .ask }
        return APIEnvironmentClass.reads(method) ? .go : .ask
    }

    /// What the agent reads when production is closed to it.
    package static func refusal(environment: String) -> String {
        "“\(environment)” is a production environment, and agents can't send requests to it: nothing was sent. "
            + "Use another environment, or ask the user — Settings ▸ API Client can let agents ask, each request then confirmed by the user."
    }

    /// What the agent reads when the user said no.
    package static let declined = "The user declined: nothing was sent."
}

/// The environments marked production by hand, in Overterm's own folder
/// (`AppEnvironment.apiEnvironmentsFile`) — never in the collection: its
/// files are Bruno's, written back byte for byte. By the collection's
/// name and the environment's, so a mark holds in every worktree of the
/// checkout; two collections of one name share their marks, which only
/// ever asks more. One for the app.
@MainActor
package final class APIEnvironmentMarks {
    package static let shared = APIEnvironmentMarks(url: AppEnvironment.apiEnvironmentsFile)

    private struct File: Codable {
        var production: [String] = []
    }

    package let url: URL
    private var marked: Set<String>?

    package init(url: URL) {
        self.url = url
    }

    package nonisolated static func key(collection: String, environment: String) -> String { collection + "\u{0}" + environment }

    private func load() -> Set<String> {
        if let marked { return marked }
        let read = (try? Data(contentsOf: url)).flatMap { try? JSONDecoder().decode(File.self, from: $0) }.map { Set($0.production) } ?? []
        marked = read
        return read
    }

    package func isMarked(_ environment: String, collection: String) -> Bool {
        load().contains(Self.key(collection: collection, environment: environment))
    }

    package func setMarked(_ on: Bool, environment: String, collection: String) {
        var all = load()
        let key = Self.key(collection: collection, environment: environment)
        guard all.contains(key) != on else { return }
        if on { all.insert(key) } else { all.remove(key) }
        marked = all
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(File(production: all.sorted())) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: url, options: .atomic)
    }
}
