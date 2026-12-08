import AppKit
import AuthenticationServices
import Foundation
import Network

/// Where the person signs in: the authorization URL opened, and closed
/// once the loopback redirect has its answer.
package protocol MCPOAuthBrowser: Sendable {
    func open(_ url: URL) async throws
    func close() async
}

/// The app's: `ASWebAuthenticationSession`, the system's sign-in sheet in
/// the person's default browser where it supports one, Safari's engine
/// otherwise. The redirect is the loopback listener's, not a scheme of
/// ours, so the session never completes by itself: it is cancelled once
/// the listener has the answer.
@MainActor
package final class MCPWebAuthenticationBrowser: NSObject, MCPOAuthBrowser, ASWebAuthenticationPresentationContextProviding {
    private var session: ASWebAuthenticationSession?

    override package init() { super.init() }

    package func open(_ url: URL) async throws {
        session?.cancel()
        let session = ASWebAuthenticationSession(url: url, callbackURLScheme: "overterm-mcp-oauth", completionHandler: Self.completion())
        session.presentationContextProvider = self
        // The browser's own cookies: a person signed in already is not asked again.
        session.prefersEphemeralWebBrowserSession = false
        self.session = session
        guard session.start() else {
            // No session could start: the default browser instead.
            self.session = nil
            NSWorkspace.shared.open(url)
            return
        }
    }

    package func close() async {
        session?.cancel()
        session = nil
    }

    /// Built outside the main actor: the system calls it on its own queue.
    private nonisolated static func completion() -> ASWebAuthenticationSession.CompletionHandler {
        { _, _ in }
    }

    package nonisolated func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated { NSApp.keyWindow ?? NSApp.mainWindow ?? NSApp.windows.first ?? NSWindow() }
    }
}

/// The isolated runs' and tests': the authorization URL fetched, its
/// redirects followed to the loopback listener — an authorization server
/// of the tests' own approves without a page, so no browser opens and
/// nothing is typed.
package struct MCPFetchBrowser: MCPOAuthBrowser {
    package init() {}

    package func open(_ url: URL) async throws {
        let session = URLSession(configuration: .ephemeral)
        Task { _ = try? await session.data(from: url) }
    }

    package func close() async {}
}

/// The redirect's end: a listener on 127.0.0.1 taking one `GET /callback`
/// and its query — RFC 8252's loopback redirect.
package final class MCPLoopbackRedirect: @unchecked Sendable {
    private let queue = DispatchQueue(label: "overterm.mcp-oauth-redirect")
    private var listener: NWListener?
    private let lock = NSLock()
    private var answer: [String: String]?
    private var waiter: CheckedContinuation<[String: String], Error>?
    package private(set) var port: UInt16 = 0

    package var redirectURI: String { "http://127.0.0.1:\(port)/callback" }

    package init() {}

    /// Listening on `preferred` if it is free (a client registered with it
    /// keeps working), else on any port.
    package func start(preferred: UInt16? = nil) throws {
        if let preferred, preferred > 0, (try? listen(on: NWEndpoint.Port(rawValue: preferred) ?? .any)) != nil { return }
        try listen(on: .any)
    }

    private func listen(on port: NWEndpoint.Port) throws {
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: port)
        let listener = try NWListener(using: parameters)
        let ready = DispatchSemaphore(value: 0)
        let failed = LockedFlag()
        listener.stateUpdateHandler = { state in
            if case .ready = state { ready.signal() }
            if case .failed = state {
                failed.set()
                ready.signal()
            }
        }
        listener.newConnectionHandler = { [weak self] connection in self?.accept(connection) }
        listener.start(queue: queue)
        _ = ready.wait(timeout: .now() + 5)
        guard !failed.value, let bound = listener.port?.rawValue else {
            listener.cancel()
            throw MCPOAuth.Failure("Couldn't listen on 127.0.0.1 for the sign-in's redirect.")
        }
        self.listener = listener
        self.port = bound
    }

    package func stop() {
        listener?.cancel()
        listener = nil
        lock.withLock {
            waiter?.resume(throwing: MCPOAuth.Failure("The sign-in was stopped."))
            waiter = nil
        }
    }

    /// The redirect's query, or a failure after `timeout`.
    package func wait(timeout: TimeInterval) async throws -> [String: String] {
        let timer = Task { [weak self] in
            try? await Task.sleep(for: .seconds(timeout))
            guard !Task.isCancelled else { return }
            self?.finish(.failure(MCPOAuth.Failure("Nobody finished the sign-in in \(Int(timeout)) s.")))
        }
        defer { timer.cancel() }
        return try await withCheckedThrowingContinuation { continuation in
            lock.withLock {
                if let answer {
                    continuation.resume(returning: answer)
                } else {
                    waiter = continuation
                }
            }
        }
    }

    private func finish(_ result: Result<[String: String], Error>) {
        lock.withLock {
            if case .success(let query) = result, answer == nil { answer = query }
            guard let waiter else { return }
            self.waiter = nil
            waiter.resume(with: result)
        }
    }

    private func accept(_ connection: NWConnection) {
        connection.start(queue: queue)
        receive(connection, buffer: Data())
    }

    private func receive(_ connection: NWConnection, buffer: Data) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 64 * 1024) { [weak self] data, _, complete, error in
            guard let self else { return connection.cancel() }
            var buffer = buffer
            if let data { buffer.append(data) }
            switch HTTPRequest.parse(buffer) {
            case .incomplete:
                if complete || error != nil { return connection.cancel() }
                self.receive(connection, buffer: buffer)
            case .invalid:
                self.respond(connection, 400, "Not a request.")
            case .complete(let request):
                guard request.method == "GET", let parts = URLComponents(string: "http://127.0.0.1" + request.path), parts.path == "/callback" else {
                    return self.respond(connection, 404, "Not here.")
                }
                var query: [String: String] = [:]
                for item in parts.queryItems ?? [] where query[item.name] == nil { query[item.name] = item.value ?? "" }
                self.respond(connection, 200, "Overterm has the answer — you can close this window.")
                self.finish(.success(query))
            }
        }
    }

    private func respond(_ connection: NWConnection, _ status: Int, _ text: String) {
        let body = Data("<!doctype html><meta charset=utf-8><title>Overterm</title><p style=\"font:15px -apple-system\">\(text)</p>".utf8)
        let head =
            "HTTP/1.1 \(status) \(HTTPURLResponse.localizedString(forStatusCode: status))\r\nContent-Type: text/html; charset=utf-8\r\n"
            + "Content-Length: \(body.count)\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
        connection.send(content: Data(head.utf8) + body, completion: .contentProcessed { _ in connection.cancel() })
    }
}

private final class LockedFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var flag = false
    func set() { lock.withLock { flag = true } }
    var value: Bool { lock.withLock { flag } }
}

/// MCP authorization's sign-in, end to end: the protected resource's
/// metadata (RFC 9728) from the 401's challenge or the well-known URIs, its
/// authorization server's (RFC 8414, OpenID Connect Discovery), a client —
/// one kept for that issuer, one the person typed, or one registered
/// (RFC 7591) —, PKCE (S256), the browser to the loopback redirect, the
/// code exchanged with `resource` (RFC 8707). The tokens go to the keychain.
package struct MCPOAuthFlow: Sendable {
    /// The issuer has no registration endpoint and no client is known for
    /// it: the person types one (a client registered by hand, with the
    /// redirect `MCPOAuthFlow.typedRedirectURI`).
    package struct NeedsClientID: LocalizedError, Equatable {
        package let issuer: String
        package var errorDescription: String? {
            "\(issuer) registers no clients by itself: type a client ID registered there, its redirect \(MCPOAuthFlow.typedRedirectURI)."
        }
    }

    /// The port a client typed by the person is registered with.
    package static let typedPort: UInt16 = 33418
    package static var typedRedirectURI: String { "http://127.0.0.1:\(typedPort)/callback" }

    package let server: String
    package let store: MCPOAuthStore
    package let browser: MCPOAuthBrowser
    package var timeout: TimeInterval = 300
    private let note: @Sendable (String) -> Void

    package init(server: String, store: MCPOAuthStore, browser: MCPOAuthBrowser, note: @escaping @Sendable (String) -> Void) {
        self.server = server
        self.store = store
        self.browser = browser
        self.note = note
    }

    private var http: URLSession { URLSession(configuration: .ephemeral) }

    private func json(_ url: URL) async -> JSONValue? {
        guard MCPOAuth.isAllowed(url) else { return nil }
        var request = URLRequest(url: url)
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        guard let (data, response) = try? await http.data(for: request), (response as? HTTPURLResponse)?.statusCode == 200 else { return nil }
        return try? JSONDecoder().decode(JSONValue.self, from: data)
    }

    /// The protected resource metadata, and where it was found.
    package func resourceMetadata(serverURL: URL, challenge: MCPAuthChallenge?) async throws -> JSONValue {
        for url in MCPOAuth.resourceMetadataURLs(server: serverURL, challenge: challenge) {
            guard let value = await json(url), let servers = value["authorization_servers"].array, !servers.isEmpty else { continue }
            // RFC 9728 §3.3: the document names the resource it was asked about.
            if let resource = value["resource"].string {
                let canonical = MCPOAuth.canonicalResource(serverURL)
                guard canonical.hasPrefix(MCPOAuth.canonicalResource(URL(string: resource) ?? serverURL)) else {
                    throw MCPOAuth.Failure("The resource metadata at \(url.absoluteString) is for \(resource), not \(canonical).")
                }
            }
            note("Protected resource metadata: \(url.absoluteString).")
            return value
        }
        throw MCPOAuth.Failure("The server published no protected resource metadata (RFC 9728): give it a bearer token as a header instead.")
    }

    /// The first authorization server's metadata, checked: its issuer is
    /// the one asked about, it does PKCE with S256, its endpoints are HTTPS.
    package func serverMetadata(issuer: String) async throws -> MCPOAuthServerMetadata {
        guard let issuerURL = URL(string: issuer), MCPOAuth.isAllowed(issuerURL) else {
            throw MCPOAuth.Failure("The authorization server \(issuer) isn't an HTTPS address.")
        }
        for url in MCPOAuth.serverMetadataURLs(issuer: issuerURL) {
            guard let value = await json(url), let metadata = MCPOAuthServerMetadata.read(value) else { continue }
            guard metadata.issuer == issuer else {
                throw MCPOAuth.Failure("The metadata at \(url.absoluteString) names the issuer \(metadata.issuer), not \(issuer).")
            }
            guard metadata.codeChallengeMethods.contains("S256") else {
                throw MCPOAuth.Failure("\(issuer) doesn't say it supports PKCE with S256 — MCP authorization refuses to go on.")
            }
            for endpoint in [metadata.authorizationEndpoint, metadata.tokenEndpoint] + [metadata.registrationEndpoint].compactMap({ $0 })
            where !MCPOAuth.isAllowed(endpoint) {
                throw MCPOAuth.Failure("\(issuer)'s endpoint \(endpoint.absoluteString) isn't HTTPS.")
            }
            note("Authorization server metadata: \(url.absoluteString).")
            return metadata
        }
        throw MCPOAuth.Failure("\(issuer) published no authorization server metadata.")
    }

    /// RFC 7591: a public client of the loopback redirect, native.
    package func register(_ metadata: MCPOAuthServerMetadata, endpoint: URL, redirectURI: String, scope: String?) async throws -> MCPOAuthClient {
        var body: [String: JSONValue] = [
            "client_name": "Overterm", "redirect_uris": [.string(redirectURI)], "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"], "token_endpoint_auth_method": "none", "application_type": "native",
        ]
        if let scope { body["scope"] = .string(scope) }
        var request = URLRequest(url: endpoint)
        request.httpMethod = "POST"
        request.httpBody = try JSONValue.object(body).encoded()
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        let (data, response) = try await http.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let answer = (try? JSONDecoder().decode(JSONValue.self, from: data)) ?? .null
        guard status < 400, let id = answer["client_id"].string, !id.isEmpty else {
            throw MCPOAuth.Failure("\(metadata.issuer) refused to register a client (\(status)\(answer["error"].string.map { ", \($0)" } ?? "")).")
        }
        note("Registered as client \(id) at \(metadata.issuer).")
        return MCPOAuthClient(issuer: metadata.issuer, clientID: id, clientSecret: answer["client_secret"].string, redirectURI: redirectURI)
    }

    /// Signs in to `serverURL`: the tokens kept for it in the keychain and returned.
    package func signIn(serverURL: URL, challenge: MCPAuthChallenge?, typedClientID: String? = nil) async throws -> MCPOAuthTokens {
        let resource = MCPOAuth.canonicalResource(serverURL)
        let protected = try await resourceMetadata(serverURL: serverURL, challenge: challenge)
        guard let issuer = protected["authorization_servers"].array?.first?.string else { throw MCPOAuth.Failure("No authorization server named.") }
        let metadata = try await serverMetadata(issuer: issuer)
        let scope = MCPOAuth.scope(challenge: challenge, supported: (protected["scopes_supported"].array ?? []).compactMap(\.string))

        // The client: typed, kept for this issuer, or registered now.
        let typed = typedClientID?.trimmingCharacters(in: .whitespacesAndNewlines)
        var client: MCPOAuthClient? = typed.flatMap { $0.isEmpty ? nil : MCPOAuthClient(issuer: issuer, clientID: $0, clientSecret: nil, redirectURI: nil) }
        if client == nil { client = store.client(server: server, issuer: issuer) }
        let redirect = MCPLoopbackRedirect()
        let preferred = client.map { $0.redirectURI.flatMap { URLComponents(string: $0)?.port }.map(UInt16.init) ?? Self.typedPort }
        try redirect.start(preferred: preferred ?? nil)
        defer { redirect.stop() }
        if let kept = client, let wanted = kept.redirectURI, wanted != redirect.redirectURI {
            // Its port is taken: registered again where offered.
            client = metadata.registrationEndpoint == nil ? kept : nil
        }
        if client == nil {
            guard let endpoint = metadata.registrationEndpoint else { throw NeedsClientID(issuer: issuer) }
            client = try await register(metadata, endpoint: endpoint, redirectURI: redirect.redirectURI, scope: scope)
        }
        guard let client else { throw NeedsClientID(issuer: issuer) }
        store.setClient(client, server: server, issuer: issuer)
        let redirectURI = redirect.redirectURI

        let verifier = MCPOAuth.makeVerifier()
        let state = MCPOAuth.makeVerifier()
        guard
            let url = MCPOAuth.authorizationURL(
                endpoint: metadata.authorizationEndpoint, clientID: client.clientID, redirectURI: redirectURI,
                challenge: MCPOAuth.challenge(for: verifier), state: state, scope: scope, resource: resource)
        else { throw MCPOAuth.Failure("Couldn't make the authorization address.") }
        note("Opening \(metadata.authorizationEndpoint.absoluteString) to sign in; the answer comes back to \(redirectURI).")
        try await browser.open(url)
        let callback: [String: String]
        do {
            callback = try await redirect.wait(timeout: timeout)
        } catch {
            await browser.close()
            throw error
        }
        await browser.close()
        let code = try MCPOAuth.code(from: callback, state: state, metadata: metadata)

        var fields = [
            ("grant_type", "authorization_code"), ("code", code), ("redirect_uri", redirectURI), ("client_id", client.clientID),
            ("code_verifier", verifier), ("resource", resource),
        ]
        if let secret = client.clientSecret { fields.append(("client_secret", secret)) }
        var request = URLRequest(url: metadata.tokenEndpoint)
        request.httpMethod = "POST"
        request.httpBody = MCPOAuth.form(fields)
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        let (data, response) = try await http.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let answer = (try? JSONDecoder().decode(JSONValue.self, from: data)) ?? .null
        guard status < 400 else {
            throw MCPOAuth.Failure("The token endpoint refused the code (\(status)\(answer["error"].string.map { ", \($0)" } ?? "")).")
        }
        let tokens = try MCPOAuth.tokens(
            answer, keeping: nil, issuer: issuer, tokenEndpoint: metadata.tokenEndpoint, clientID: client.clientID, clientSecret: client.clientSecret,
            resource: resource)
        store.setTokens(tokens, server: server)
        note(
            "Signed in" + (tokens.expiresAt.map { " — the token expires in \(Int($0.timeIntervalSinceNow.rounded())) s" } ?? "") + (tokens.refreshToken == nil ? "" : ", a refresh token kept")
                + ". Tokens are in the keychain.")
        return tokens
    }
}
