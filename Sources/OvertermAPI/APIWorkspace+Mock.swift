import AppKit
import Foundation

/// A collection's mock while it runs: its server, its routes, what it was
/// sent, and whether a variable points at it (Use Mock). The window's API
/// client holds it (`APIWorkspace.mocks`); it is stopped when the window
/// closes, and at quit.
@MainActor
package final class APIMockSession: ObservableObject {
    package let root: URL
    package let name: String
    /// The collection as it was when the mock started; its routes are read
    /// again from the workspace's newer copy when there is one.
    let collection: BrunoCollection
    package let server: APIMockServer
    /// The OpenAPI document served too, if one was picked.
    package let openAPI: URL?
    @Published package private(set) var routes: [APIMock.Route]
    @Published package private(set) var log: [APIMockServer.LogEntry] = []
    /// What Use Mock set; nil while nothing points here.
    @Published package fileprivate(set) var use: Use?
    /// The variable the collection's requests put their server in — what
    /// Use Mock offers to point here (`APIWorkspace.mockVariable`).
    package let variable: String

    package struct Use: Equatable {
        package var variable: String
        /// The environment whose value was overridden; nil: a runtime variable.
        package var environment: String?
        /// What was there before — given back by Stop Using.
        package var previous: String?
    }

    package nonisolated var id: String { root.standardizedFileURL.path }
    package var url: String { server.baseURL }
    package var port: Int { server.port }
    package var exampleCount: Int { routes.reduce(0) { $0 + $1.examples.count } }
    package var servedRoutes: Int { routes.filter { !$0.examples.isEmpty }.count }

    init(collection: BrunoCollection, routes: [APIMock.Route], openAPI: URL?, variable: String = "baseUrl") {
        self.collection = collection
        self.variable = variable
        root = collection.root
        name = collection.name
        self.routes = routes
        self.openAPI = openAPI
        server = APIMockServer(routes: routes)
        server.onRequest = Self.logListener(self)
    }

    /// Built outside the main actor: the server calls it on its event loop
    /// (CLAUDE.md: a closure written in a @MainActor type traps there).
    private nonisolated static func logListener(_ session: APIMockSession) -> @Sendable (APIMockServer.LogEntry) -> Void {
        { [weak session] _ in
            Task { @MainActor in session?.logChanged() }
        }
    }

    private func logChanged() {
        log = server.log
    }

    func setRoutes(_ routes: [APIMock.Route]) {
        self.routes = routes
        server.setRoutes(routes)
    }

    package func clearLog() {
        server.clearLog()
        log = []
    }
}

extension APIWorkspace {
    package nonisolated static func mockKey(_ root: URL) -> String { root.standardizedFileURL.path }

    /// The mock running for a collection, if one is.
    package func mock(for collection: BrunoCollection) -> APIMockSession? { mocks[Self.mockKey(collection.root)] }

    /// The routes a mock serves: the collection's requests with their saved
    /// examples first, then the OpenAPI document's — its examples, or values
    /// made from its schemas — where the collection has none for that route.
    package nonisolated static func mockRoutes(_ collection: BrunoCollection, openAPI: URL?) throws -> [APIMock.Route] {
        var routes = APIMock.routes(in: collection)
        guard let openAPI else { return routes }
        let data = try Data(contentsOf: openAPI)
        guard let document = APIImport.parseDocument(data), OpenAPIImporter.isOpenAPI(document) else {
            throw APIImport.Problem.unknown(openAPI.lastPathComponent)
        }
        for route in APIMock.routes(openAPI: document) {
            if let at = routes.firstIndex(where: { $0.method == route.method && $0.segments == route.segments }) {
                if routes[at].examples.isEmpty { routes[at].examples = route.examples }
            } else {
                routes.append(route)
            }
        }
        return routes
    }

    /// Start Mock Server: the collection's requests served on 127.0.0.1 at
    /// a free port (or `port`), from its saved examples — and an OpenAPI
    /// document's, when one is named.
    @discardableResult
    package func startMock(_ collection: BrunoCollection, openAPI: URL? = nil, port: Int = 0) async throws -> APIMockSession {
        if let running = mock(for: collection) { return running }
        let (routes, variable) = try await Task.detached(priority: .userInitiated) {
            (try Self.mockRoutes(collection, openAPI: openAPI), Self.mockVariable(for: collection))
        }.value
        let session = APIMockSession(collection: collection, routes: routes, openAPI: openAPI, variable: variable)
        try await Task.detached(priority: .userInitiated) { try session.server.start(port: port) }.value
        mocks[Self.mockKey(collection.root)] = session
        return session
    }

    /// Reads the running mocks' routes again — after the collection's files
    /// changed, an example saved.
    package func refreshMocks() {
        for session in mocks.values {
            let collection = collections.first { Self.mockKey($0.root) == session.id } ?? session.collection
            let openAPI = session.openAPI
            Task { [weak session] in
                guard let routes = try? await Task.detached(priority: .utility, operation: { try Self.mockRoutes(collection, openAPI: openAPI) }).value
                else { return }
                session?.setRoutes(routes)
            }
        }
    }

    /// Stops a collection's mock; what Use Mock set is given back first.
    package func stopMock(_ root: URL) {
        guard let session = mocks[Self.mockKey(root)] else { return }
        stopUsingMock(session)
        session.server.stop()
        mocks[Self.mockKey(root)] = nil
    }

    /// Every mock of this API client — its window is closing.
    package func stopAllMocks() {
        for key in Array(mocks.keys) {
            guard let session = mocks[key] else { continue }
            stopMock(session.root)
        }
    }

    // MARK: Use Mock

    /// The variable a collection's requests put their server in: the one
    /// most of their URLs start with (`{{baseUrl}}/…`), else `baseUrl`.
    /// Reads the request files: off the main thread (`startMock`).
    package nonisolated static func mockVariable(for collection: BrunoCollection) -> String {
        var counts: [String: Int] = [:]
        for item in collection.tree.allRequests {
            guard let text = try? String(contentsOf: item.url, encoding: .utf8) else { continue }
            let url = BruFile(parsing: text).url.trimmingCharacters(in: .whitespaces)
            guard url.hasPrefix("{{"), let end = url.range(of: "}}") else { continue }
            let name = String(url[url.index(url.startIndex, offsetBy: 2)..<end.lowerBound]).trimmingCharacters(in: .whitespaces)
            if !name.isEmpty, !name.hasPrefix("process.env"), !name.hasPrefix("$") { counts[name, default: 0] += 1 }
        }
        return counts.max { ($0.value, $1.key) < ($1.value, $0.key) }?.key ?? "baseUrl"
    }

    /// Use Mock: `variable` points at the mock in `environment` for this
    /// session only — a runtime value over the environment's, never written
    /// to its file — or as a runtime variable with no environment. Given back
    /// by Stop Using, and when the mock stops.
    package func useMock(_ session: APIMockSession, variable: String, environment: String?) {
        stopUsingMock(session)
        let key = session.root.path + "|" + (environment ?? "")
        let previous: String?
        if environment != nil {
            previous = self.session.environmentOverrides[key]?[variable]
            self.session.environmentOverrides[key, default: [:]][variable] = session.url
        } else {
            previous = self.session.runtime[session.root]?[variable]
            self.session.runtime[session.root, default: [:]][variable] = session.url
        }
        session.use = APIMockSession.Use(variable: variable, environment: environment, previous: previous)
        objectWillChange.send()
        environmentPicked.send()
    }

    /// Puts back what Use Mock replaced.
    package func stopUsingMock(_ session: APIMockSession) {
        guard let use = session.use else { return }
        if let environment = use.environment {
            let key = session.root.path + "|" + environment
            // Only while it is still the mock's: a script may have set it since.
            if self.session.environmentOverrides[key]?[use.variable] == session.url {
                self.session.environmentOverrides[key]?[use.variable] = use.previous
            }
        } else if self.session.runtime[session.root]?[use.variable] == session.url {
            self.session.runtime[session.root]?[use.variable] = use.previous
        }
        session.use = nil
        objectWillChange.send()
        environmentPicked.send()
    }
}

// MARK: Save as Example

extension APIRequestModel {
    /// Headers a saved example leaves out: a cookie the server set, and
    /// what describes the connection rather than the answer.
    nonisolated static let exampleDroppedHeaders: Set<String> = [
        "set-cookie", "date", "content-length", "connection", "keep-alive", "transfer-encoding", "content-encoding",
    ]

    /// The latest response as Bruno's example block: the request as the file
    /// writes it (its `{{variables}}`, never their values), the response's
    /// status, headers and body.
    package nonisolated static func example(named name: String, file: BruFile, response: APIResponse) -> BruExample {
        let type = response.headers.first { $0.name.lowercased() == "content-type" }?.value.lowercased() ?? ""
        let text = String(data: response.body, encoding: .utf8)
        let bodyType: String
        let body: String
        if let text, !response.body.contains(0) {
            bodyType = type.contains("json") ? "json" : type.contains("xml") ? "xml" : type.contains("html") ? "html" : "text"
            body = text
        } else {
            bodyType = "binary"
            body = response.body.base64EncodedString()
        }
        var requestBody: BruExample.RequestBody?
        if let block = file.bodyMode.block, BruFile.isTextBlock(block), let text = file.textBlock(block), !text.isEmpty {
            requestBody = BruExample.RequestBody(block: block, text: text)
        }
        return BruExample(
            name: name, url: file.url, method: file.method.lowercased(), mode: file.bodyMode == .none ? nil : file.bodyMode.rawValue,
            queryParams: file.queryParams, pathParams: file.pathParams, requestHeaders: file.headers, requestBody: requestBody,
            status: response.status, statusText: response.statusText,
            responseHeaders: response.headers.filter { !exampleDroppedHeaders.contains($0.name.lowercased()) }.map { BruPair(key: $0.name, value: $0.value) },
            bodyType: bodyType, body: body)
    }

    /// A name no example of the file has yet: `200 OK`, `200 OK 2`…
    package nonisolated static func exampleName(_ base: String, in file: BruFile) -> String {
        let taken = Set(file.examples.map(\.name))
        guard taken.contains(base) else { return base }
        var number = 2
        while taken.contains("\(base) \(number)") { number += 1 }
        return "\(base) \(number)"
    }

    /// Whether the latest response can be saved as an example.
    package var canSaveExample: Bool {
        kind == .request && !file.isGRPC && !file.isWebSocket && result?.response != nil
    }

    /// Save as Example…: its name asked, then what it writes shown and asked
    /// (`WriteConfirmation`); then the block added to the buffer's text —
    /// every other byte of the file kept, unsaved until ⌘S as any edit.
    package func saveResponseAsExample() {
        guard canSaveExample, let response = result?.response, let actions = workspace?.actions, let confirm = actions.confirm else { return }
        let suggested = Self.exampleName("\(response.status) \(response.statusText)", in: file)
        actions.prompt("Save the Response as an Example — Its Name", suggested) { [weak self] typed in
            guard let self else { return }
            let name = Self.exampleName(typed.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? suggested : typed, in: self.file)
            let example = Self.example(named: name, file: self.file, response: response)
            var detail =
                "Adds Bruno's example block “\(name)” — \(response.status) \(response.statusText), \(APIResponse.formatSize(response.body.count)) — "
                + "at the end of \(self.url.lastPathComponent). Nothing else in the file changes; it is saved with ⌘S, as any edit. "
                + "Mock servers answer this request with it; Bruno shows it under the request's examples."
            if self.workspace?.holdsSecret(example.text) == true {
                detail += "\n\nThe response looks like it holds a secret: the file is committed with the code."
            }
            confirm(WriteConfirmation(title: "Save the Response as an Example?", detail: detail, button: "Add Example")) { [weak self] _ in
                self?.addExample(example)
            }
        }
    }

    /// The example added to the file, through the editor's buffer.
    package func addExample(_ example: BruExample) {
        update { $0.addExample(example) }
    }
}
