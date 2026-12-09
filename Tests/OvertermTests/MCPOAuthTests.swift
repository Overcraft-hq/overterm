import Foundation
import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermE2E

/// MCP authorization in the inspector: the 401's challenge, the protected
/// resource's and the authorization server's metadata, dynamic
/// registration, PKCE, the code exchanged, the token refreshed — end to end
/// against the tests' own authorization server on 127.0.0.1, its authorize
/// endpoint approving without a page. Tokens in the keychain's stand-in only.
final class MCPOAuthTests: XCTestCase {
    // MARK: Pure

    func testAChallengeIsRead() {
        let challenge = MCPAuthChallenge.parse(#"Bearer resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource", scope="files:read files:write", error="insufficient_scope""#)
        XCTAssertEqual(challenge?.resourceMetadata?.absoluteString, "https://mcp.example.com/.well-known/oauth-protected-resource")
        XCTAssertEqual(challenge?.scope, "files:read files:write")
        XCTAssertEqual(challenge?.error, "insufficient_scope")
        XCTAssertEqual(MCPAuthChallenge.parse("Bearer realm=x, scope=a")?.scope, "a")
        XCTAssertNil(MCPAuthChallenge.parse("Basic realm=\"x\""))
        XCTAssertNil(MCPAuthChallenge.parse(nil))
    }

    func testWhereMetadataIsLookedFor() throws {
        let server = try XCTUnwrap(URL(string: "https://Example.com/public/mcp/"))
        XCTAssertEqual(MCPOAuth.canonicalResource(server), "https://example.com/public/mcp")
        XCTAssertEqual(MCPOAuth.canonicalResource(try XCTUnwrap(URL(string: "https://example.com/mcp#x"))), "https://example.com/mcp")
        XCTAssertEqual(
            MCPOAuth.resourceMetadataURLs(server: try XCTUnwrap(URL(string: "https://example.com/public/mcp")), challenge: nil).map(\.absoluteString),
            ["https://example.com/.well-known/oauth-protected-resource/public/mcp", "https://example.com/.well-known/oauth-protected-resource"])
        let named = MCPAuthChallenge(resourceMetadata: URL(string: "https://example.com/prm"))
        XCTAssertEqual(
            MCPOAuth.resourceMetadataURLs(server: try XCTUnwrap(URL(string: "https://example.com")), challenge: named).map(\.absoluteString),
            ["https://example.com/prm", "https://example.com/.well-known/oauth-protected-resource"], "the challenge's first")
        XCTAssertEqual(
            MCPOAuth.serverMetadataURLs(issuer: try XCTUnwrap(URL(string: "https://auth.example.com/tenant1"))).map(\.absoluteString),
            [
                "https://auth.example.com/.well-known/oauth-authorization-server/tenant1", "https://auth.example.com/.well-known/openid-configuration/tenant1",
                "https://auth.example.com/tenant1/.well-known/openid-configuration",
            ])
        XCTAssertEqual(
            MCPOAuth.serverMetadataURLs(issuer: try XCTUnwrap(URL(string: "https://auth.example.com"))).map(\.absoluteString),
            ["https://auth.example.com/.well-known/oauth-authorization-server", "https://auth.example.com/.well-known/openid-configuration"])
        XCTAssertTrue(MCPOAuth.isAllowed(try XCTUnwrap(URL(string: "http://127.0.0.1:9/x"))))
        XCTAssertFalse(MCPOAuth.isAllowed(try XCTUnwrap(URL(string: "http://auth.example.com/token"))), "HTTPS, but for the loopback")
        XCTAssertEqual(MCPOAuth.scope(challenge: MCPAuthChallenge(scope: "a"), supported: ["b", "c"]), "a")
        XCTAssertEqual(MCPOAuth.scope(challenge: nil, supported: ["b", "c"]), "b c")
        XCTAssertNil(MCPOAuth.scope(challenge: nil, supported: []))
    }

    func testPKCE() {
        // SHA-256, base64url without padding — the value computed apart.
        XCTAssertEqual(MCPOAuth.challenge(for: "dBjftJeZ4CVP-mB92K1uhbHkSgOKhKZh7YgCKQ6pN7M"), "HXKldMGDChW3b-NAuZ8v8XsyVlTAm0rG-0Q3e8uqSyc")
        let verifier = MCPOAuth.makeVerifier()
        XCTAssertEqual(verifier.count, 43)
        XCTAssertNil(verifier.rangeOfCharacter(from: CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~").inverted))
        XCTAssertNotEqual(verifier, MCPOAuth.makeVerifier())
    }

    func testTheRedirectsAnswerIsChecked() throws {
        let metadata = MCPOAuthServerMetadata(
            issuer: "https://auth.example.com", authorizationEndpoint: try XCTUnwrap(URL(string: "https://auth.example.com/a")),
            tokenEndpoint: try XCTUnwrap(URL(string: "https://auth.example.com/t")), registrationEndpoint: nil, codeChallengeMethods: ["S256"],
            issParameterSupported: true, scopesSupported: [])
        XCTAssertEqual(try MCPOAuth.code(from: ["code": "c", "state": "s", "iss": "https://auth.example.com"], state: "s", metadata: metadata), "c")
        XCTAssertThrowsError(try MCPOAuth.code(from: ["code": "c", "state": "other", "iss": "https://auth.example.com"], state: "s", metadata: metadata))
        XCTAssertThrowsError(try MCPOAuth.code(from: ["code": "c", "state": "s", "iss": "https://evil.example.com"], state: "s", metadata: metadata))
        XCTAssertThrowsError(try MCPOAuth.code(from: ["code": "c", "state": "s"], state: "s", metadata: metadata), "advertised, so required")
        var quiet = metadata
        quiet.issParameterSupported = false
        XCTAssertEqual(try MCPOAuth.code(from: ["code": "c", "state": "s"], state: "s", metadata: quiet), "c")
        XCTAssertThrowsError(try MCPOAuth.code(from: ["error": "access_denied", "state": "s"], state: "s", metadata: quiet))
    }

    // MARK: End to end

    private func oauthServer() throws -> E2EMCPServer {
        let server = E2EMCPServer()
        server.oauth = true
        try server.start()
        return server
    }

    private func config(_ server: E2EMCPServer) -> MCPServerConfig {
        MCPServerConfig(name: "protected", source: .overterm, transport: .http(url: server.url, headers: [:]))
    }

    func testSignInEndToEnd() async throws {
        let server = try oauthServer()
        defer { server.stop() }
        let secrets = MemoryMCPSecrets()
        let store = MCPOAuthStore(secrets: secrets)
        let config = config(server)

        // No token: the 401 and its challenge.
        let bare = MCPClient(config, environment: [:]) { _, _ in }
        var challenge: MCPAuthChallenge?
        do {
            try await bare.connect()
            XCTFail("refused without a token")
        } catch let failure as MCPClient.Failure {
            challenge = failure.challenge
        }
        XCTAssertEqual(challenge?.resourceMetadata?.absoluteString, "http://127.0.0.1:\(server.port)/.well-known/oauth-protected-resource/mcp")
        XCTAssertEqual(challenge?.scope, "mcp:tools")

        let flow = MCPOAuthFlow(server: config.id, store: store, browser: MCPFetchBrowser(), note: { _ in })
        let tokens = try await flow.signIn(serverURL: try XCTUnwrap(URL(string: server.url)), challenge: challenge)
        let seen = server.seen
        // Registration (RFC 7591): a public native client of the loopback.
        let registration = try XCTUnwrap(seen.registrations.first)
        XCTAssertEqual(registration["application_type"], "native")
        XCTAssertEqual(registration["token_endpoint_auth_method"], "none")
        let redirect = try XCTUnwrap(registration["redirect_uris"].array?.first?.string)
        XCTAssertTrue(redirect.hasPrefix("http://127.0.0.1:") && redirect.hasSuffix("/callback"), redirect)
        // The authorization request: PKCE S256, the resource, the challenge's scope.
        let authorize = try XCTUnwrap(seen.authorizations.first)
        XCTAssertEqual(authorize["code_challenge_method"], "S256")
        XCTAssertEqual(authorize["resource"], server.url)
        XCTAssertEqual(authorize["scope"], "mcp:tools")
        XCTAssertEqual(authorize["redirect_uri"], redirect)
        XCTAssertFalse((authorize["state"] ?? "").isEmpty)
        // The exchange: the verifier whose S256 is the challenge sent.
        let exchange = try XCTUnwrap(seen.tokenRequests.first)
        XCTAssertEqual(exchange["grant_type"], "authorization_code")
        let verifier = try XCTUnwrap(exchange["code_verifier"])
        XCTAssertEqual(verifier.count, 43)
        XCTAssertEqual(MCPOAuth.challenge(for: verifier), authorize["code_challenge"])
        XCTAssertEqual(exchange["resource"], server.url)
        XCTAssertEqual(store.tokens(server: config.id), tokens, "kept in the keychain")
        XCTAssertNotNil(store.client(server: config.id, issuer: server.issuer), "the client kept by its issuer")

        // Connected with it.
        let session = MCPOAuthSession(server: config.id, store: store)
        let client = MCPClient(config, environment: [:], auth: session) { _, _ in }
        try await client.connect()
        let tools = try await client.list("tools/list", key: "tools")
        XCTAssertEqual(tools.first?["name"].string, "add")

        // A token the server no longer takes: refreshed once on the 401, sent again.
        var stale = tokens
        stale.accessToken = "revoked"
        store.setTokens(stale, server: config.id)
        let again = try await client.list("tools/list", key: "tools")
        XCTAssertEqual(again.count, 1)
        let refreshed = try XCTUnwrap(store.tokens(server: config.id))
        XCTAssertNotEqual(refreshed.accessToken, "revoked")
        XCTAssertNotEqual(refreshed.refreshToken, tokens.refreshToken, "rotated")
        XCTAssertEqual(server.seen.tokenRequests.last?["grant_type"], "refresh_token")
        XCTAssertEqual(server.seen.tokenRequests.last?["refresh_token"], tokens.refreshToken)
        await client.close()
    }

    func testAnExpiringTokenIsRefreshedBeforeItIsSent() async throws {
        let server = try oauthServer()
        defer { server.stop() }
        server.accessLife = 30
        let store = MCPOAuthStore(secrets: MemoryMCPSecrets())
        let config = config(server)
        let flow = MCPOAuthFlow(server: config.id, store: store, browser: MCPFetchBrowser(), note: { _ in })
        let first = try await flow.signIn(serverURL: try XCTUnwrap(URL(string: server.url)), challenge: nil)
        XCTAssertTrue(first.expiring(), "30 s is within the minute's margin")
        let session = MCPOAuthSession(server: config.id, store: store)
        let header = await session.authorization()
        let now = try XCTUnwrap(store.tokens(server: config.id))
        XCTAssertNotEqual(now.accessToken, first.accessToken)
        XCTAssertEqual(header, "Bearer " + now.accessToken)
        XCTAssertEqual(server.seen.tokenRequests.map { $0["grant_type"] }, ["authorization_code", "refresh_token"])
    }

    func testWithoutRegistrationAClientIDIsTyped() async throws {
        let server = try oauthServer()
        defer { server.stop() }
        server.registers = false
        let store = MCPOAuthStore(secrets: MemoryMCPSecrets())
        let config = config(server)
        let flow = MCPOAuthFlow(server: config.id, store: store, browser: MCPFetchBrowser(), note: { _ in })
        let url = try XCTUnwrap(URL(string: server.url))
        do {
            _ = try await flow.signIn(serverURL: url, challenge: nil)
            XCTFail("no client to sign in with")
        } catch let needs as MCPOAuthFlow.NeedsClientID {
            XCTAssertEqual(needs.issuer, server.issuer)
        }
        let tokens = try await flow.signIn(serverURL: url, challenge: nil, typedClientID: E2EMCPServer.preregistered)
        XCTAssertEqual(tokens.clientID, E2EMCPServer.preregistered)
        XCTAssertTrue(server.seen.registrations.isEmpty)
    }

    /// The inspector's sign-in: a 401 asks for it, the browser step taken
    /// by the fetcher, connected after — and the token nowhere but the
    /// keychain's stand-in: not the added servers' file, not the log.
    @MainActor
    func testTheInspectorSignsInAndKeepsTheTokenOffDisk() async throws {
        let server = try oauthServer()
        defer { server.stop() }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("mcp-oauth-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let secrets = MemoryMCPSecrets()
        let inspector = MCPInspector(
            added: MCPAddedServers(file: folder.appendingPathComponent("MCPServers.json"), secrets: secrets), home: folder,
            calls: MCPSavedCalls(file: folder.appendingPathComponent("calls.json"), secrets: secrets), secrets: secrets, browser: MCPFetchBrowser())
        let config = config(server)
        try inspector.add(config)
        inspector.reload(checkout: nil)
        let added = try XCTUnwrap(inspector.servers.first { $0.id == config.id })
        inspector.open(added)
        for _ in 0..<150 {
            if case .signIn = inspector.state { break }
            try await Task.sleep(for: .milliseconds(20))
        }
        guard case .signIn = inspector.state else { return XCTFail("\(inspector.state)") }
        inspector.signIn(added)
        for _ in 0..<250 where inspector.state != .connected { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertEqual(inspector.state, .connected)
        for _ in 0..<100 where inspector.tools.isEmpty { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertEqual(inspector.tools.map(\.name), ["add"])
        XCTAssertNotNil(inspector.authSummary[config.id])

        let token = try XCTUnwrap(inspector.oauth.tokens(server: config.id))
        XCTAssertNotNil(secrets.value(server: config.id, name: MCPOAuthStore.tokensName))
        var files: [String] = []
        let walk = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: nil)
        while let file = walk?.nextObject() as? URL { files.append(file.path) }
        for file in files {
            let text = (try? String(contentsOfFile: file, encoding: .utf8)) ?? ""
            XCTAssertFalse(text.contains(token.accessToken) || (token.refreshToken.map { text.contains($0) } ?? false), "a token in \(file)")
        }
        XCTAssertFalse(inspector.log.contains { $0.text.contains(token.accessToken) }, "never in the log")
        XCTAssertTrue(inspector.log.contains { $0.direction == .note && $0.text.hasPrefix("Signed in") })

        inspector.signOut(added)
        XCTAssertNil(secrets.value(server: config.id, name: MCPOAuthStore.tokensName), "Sign Out forgets it")
    }
}
