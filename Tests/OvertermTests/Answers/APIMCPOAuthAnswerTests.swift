import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// MCP authorization's pure parts (`MCPAuthChallenge`,
/// `MCPOAuthServerMetadata`, `MCPOAuth`, `MCPOAuthStore`'s JSON), for the
/// Rust side (`SharedAnswers`, docs/rust-answers.md).
final class APIMCPOAuthAnswerTests: XCTestCase {
    static let challenges: [String?] = [
        #"Bearer resource_metadata="https://mcp.test/.well-known/oauth-protected-resource", scope="read write""#,
        #"bearer error="invalid_token", error_description="The \"token\" expired""#, #"Basic realm="x", Bearer scope=files"#,
        #"Bearer  ,  scope = "a" , scope="b""#, "Basic realm=\"x\"", nil, "", #"Bearer resource_metadata="not a url with spaces""#,
        #"DPoP algs="ES256", Bearer error=insufficient_scope, scope="admin""#, #"Bearer realm="unterminated"#, "Bearer token68only",
    ]

    static let metadata: [String] = [
        #"{"issuer": "https://auth.test", "authorization_endpoint": "https://auth.test/authorize", "token_endpoint": "https://auth.test/token", "registration_endpoint": "https://auth.test/register", "code_challenge_methods_supported": ["S256", 1], "authorization_response_iss_parameter_supported": true, "scopes_supported": ["a", "b"]}"#,
        #"{"issuer": "x", "authorization_endpoint": "/relative", "token_endpoint": "t"}"#,
        #"{"issuer": "x", "authorization_endpoint": "https://a"}"#, #"{"issuer": 1, "authorization_endpoint": "a", "token_endpoint": "t"}"#,
        #"{"issuer": "x", "authorization_endpoint": "https://a b", "token_endpoint": "t", "authorization_response_iss_parameter_supported": "yes"}"#,
    ]

    static let urls = [
        "https://MCP.Test/mcp/", "https://mcp.test", "https://mcp.test/", "https://mcp.test/a/b?x=1#f", "HTTP://LocalHost:8080/MCP",
        "https://mcp.test:443/x//", "http://127.0.0.1/x", "http://[::1]:9/x", "http://localhost.evil/x", "ftp://x/y", "mcp.test/x",
    ]

    func testChallengesAndMetadata() throws {
        var cases: [SharedAnswers.Case] = Self.challenges.map { header in
            let challenge = MCPAuthChallenge.parse(header)
            return SharedAnswers.Case(
                ["challenge": header.map { $0 as Any } ?? NSNull()],
                challenge.map {
                    ["resourceMetadata": $0.resourceMetadata?.absoluteString ?? NSNull(), "scope": $0.scope ?? NSNull(), "error": $0.error ?? NSNull()]
                        as [String: Any]
                } ?? NSNull())
        }
        for text in Self.metadata {
            let value = try JSONDecoder().decode(JSONValue.self, from: Data(text.utf8))
            let read = MCPOAuthServerMetadata.read(value)
            cases.append(
                SharedAnswers.Case(
                    ["metadata": text],
                    read.map {
                        [
                            "issuer": $0.issuer, "authorizationEndpoint": $0.authorizationEndpoint.absoluteString,
                            "tokenEndpoint": $0.tokenEndpoint.absoluteString, "registrationEndpoint": $0.registrationEndpoint?.absoluteString ?? NSNull(),
                            "codeChallengeMethods": $0.codeChallengeMethods, "issParameterSupported": $0.issParameterSupported,
                            "scopesSupported": $0.scopesSupported,
                        ] as [String: Any]
                    } ?? NSNull()))
        }
        for text in Self.urls {
            let url = URL(string: text)!
            cases.append(
                SharedAnswers.Case(
                    ["url": text],
                    [
                        "canonical": MCPOAuth.canonicalResource(url),
                        "resourceMetadata": MCPOAuth.resourceMetadataURLs(server: url, challenge: nil).map(\.absoluteString),
                        "resourceMetadataNamed": MCPOAuth.resourceMetadataURLs(
                            server: url, challenge: MCPAuthChallenge(resourceMetadata: URL(string: "https://named.test/rm"))
                        ).map(\.absoluteString),
                        "serverMetadata": MCPOAuth.serverMetadataURLs(issuer: url).map(\.absoluteString), "allowed": MCPOAuth.isAllowed(url),
                        "loopback": MCPOAuth.isLoopback(url),
                    ]))
        }
        SharedAnswers.check("api", "mcp-oauth-discovery", cases)
    }

    static let issuerMetadata = MCPOAuthServerMetadata(
        issuer: "https://auth.test", authorizationEndpoint: URL(string: "https://auth.test/authorize")!, tokenEndpoint: URL(string: "https://auth.test/token")!,
        registrationEndpoint: nil, codeChallengeMethods: ["S256"], issParameterSupported: true, scopesSupported: [])

    func testTheSignIn() throws {
        var cases: [SharedAnswers.Case] = []
        for verifier in ["dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk", "", "a b+c/d=é"] {
            cases.append(SharedAnswers.Case(["challengeFor": verifier], MCPOAuth.challenge(for: verifier)))
        }
        for bytes in [[], [0], [0xfb, 0xff], [1, 2, 3, 4, 5]] as [[UInt8]] {
            cases.append(SharedAnswers.Case(["base64URL": bytes], MCPOAuth.base64URL(Data(bytes))))
        }
        for (scope, supported) in [("files:read", ["x"]), ("", ["a", "b"]), (nil, []), (nil, ["only"])] as [(String?, [String])] {
            cases.append(
                SharedAnswers.Case(
                    ["scope": scope.map { $0 as Any } ?? NSNull(), "supported": supported],
                    MCPOAuth.scope(challenge: scope.map { MCPAuthChallenge(scope: $0) }, supported: supported) ?? NSNull()))
        }
        for (endpoint, scope) in [
            ("https://auth.test/authorize", "read write"), ("https://auth.test/authorize?prompt=consent&x=a%20b", nil),
            ("https://auth.test/a?", "a+b&c=d/é"),
        ] as [(String, String?)] {
            let url = MCPOAuth.authorizationURL(
                endpoint: URL(string: endpoint)!, clientID: "client id+1", redirectURI: "http://127.0.0.1:5000/callback?x=1", challenge: "ch_al-lenge",
                state: "st=ate&1", scope: scope, resource: "https://mcp.test/mcp")
            cases.append(SharedAnswers.Case(["authorize": endpoint, "scope": scope.map { $0 as Any } ?? NSNull()], url?.absoluteString ?? NSNull()))
        }
        for (iss, advertised) in [("https://auth.test", true), ("https://auth.test/", true), (nil, true), (nil, false)] as [(String?, Bool)] {
            cases.append(
                SharedAnswers.Case(
                    ["iss": iss.map { $0 as Any } ?? NSNull(), "advertised": advertised], MCPOAuth.issuerAccepted(iss, recorded: "https://auth.test", advertised: advertised)))
        }
        for callback in [
            ["state": "s", "code": "c", "iss": "https://auth.test"], ["state": "other", "code": "c"], ["state": "s", "code": "c"],
            ["state": "s", "iss": "https://auth.test", "error": "access_denied", "error_description": "No."], ["state": "s", "iss": "https://auth.test", "error": "x"],
            ["state": "s", "iss": "https://auth.test"], ["state": "s", "iss": "https://auth.test", "code": ""], ["state": "s", "iss": "https://evil", "code": "c"],
        ] {
            let answer: Any
            do { answer = ["code": try MCPOAuth.code(from: callback, state: "s", metadata: Self.issuerMetadata)] } catch { answer = ["error": error.localizedDescription] }
            cases.append(SharedAnswers.Case(["callback": callback], answer))
        }
        let previous = MCPOAuthTokens(
            accessToken: "old", refreshToken: "r0", expiresAt: nil, scope: "old scope", issuer: "https://auth.test", tokenEndpoint: URL(string: "https://auth.test/token")!,
            clientID: "c", clientSecret: nil, resource: "https://mcp.test/mcp")
        let now = Date(timeIntervalSinceReferenceDate: 800_000_000)
        for text in [
            #"{"access_token": "a1", "token_type": "Bearer", "expires_in": 3600, "refresh_token": "r1", "scope": "s"}"#, #"{"access_token": "a2", "token_type": "bearer"}"#,
            #"{"access_token": "a3", "expires_in": "120.5"}"#, #"{"access_token": "a4", "expires_in": 1.5}"#, #"{"access_token": "a5", "token_type": "DPoP"}"#,
            #"{"error": "invalid_grant", "error_description": "Expired."}"#, #"{"error": "x"}"#, #"{}"#, #"{"access_token": ""}"#,
            #"{"access_token": "a6", "expires_in": true}"#,
        ] {
            let value = try JSONDecoder().decode(JSONValue.self, from: Data(text.utf8))
            let answer: Any
            do {
                let tokens = try MCPOAuth.tokens(
                    value, now: now, keeping: previous, issuer: "https://auth.test", tokenEndpoint: URL(string: "https://auth.test/token")!, clientID: "c",
                    clientSecret: "secret", resource: "https://mcp.test/mcp")
                answer = [
                    "accessToken": tokens.accessToken, "refreshToken": tokens.refreshToken ?? NSNull(),
                    "expiresAt": tokens.expiresAt.map { $0.timeIntervalSinceReferenceDate } ?? NSNull(), "scope": tokens.scope ?? NSNull(),
                    "expiringNow": tokens.expiring(at: now), "expiringLater": tokens.expiring(at: now.addingTimeInterval(3_590)),
                ]
            } catch {
                answer = ["error": error.localizedDescription]
            }
            cases.append(SharedAnswers.Case(["tokens": text], answer))
        }
        for fields in [[("grant_type", "authorization_code"), ("code", "a b+c/=&é"), ("redirect_uri", "http://127.0.0.1/cb")], [("x~y", "-._~")], []] {
            cases.append(SharedAnswers.Case(["form": fields.map { [$0.0, $0.1] }], String(decoding: MCPOAuth.form(fields), as: UTF8.self)))
        }
        SharedAnswers.check("api", "mcp-oauth-sign-in", cases)
    }

    func testWhatTheStoreKeeps() {
        let secrets = MemoryMCPSecrets()
        let store = MCPOAuthStore(secrets: secrets)
        let tokens = MCPOAuthTokens(
            accessToken: "acc/ess", refreshToken: "ref", expiresAt: Date(timeIntervalSinceReferenceDate: 800_003_600.25), scope: "a b", issuer: "https://auth.test",
            tokenEndpoint: URL(string: "https://auth.test/token")!, clientID: "client", clientSecret: nil, resource: "https://mcp.test/mcp")
        store.setTokens(tokens, server: "overterm:remote")
        let bare = MCPOAuthTokens(
            accessToken: "a", refreshToken: nil, expiresAt: nil, scope: nil, issuer: "i", tokenEndpoint: URL(string: "https://t")!, clientID: "c",
            clientSecret: "s", resource: "r")
        store.setTokens(bare, server: "overterm:bare")
        let client = MCPOAuthClient(issuer: "https://auth.test", clientID: "dyn-1", clientSecret: "sec", redirectURI: "http://127.0.0.1:5000/callback")
        store.setClient(client, server: "overterm:remote", issuer: "https://auth.test")
        store.setClient(MCPOAuthClient(issuer: "i", clientID: "typed"), server: "overterm:remote", issuer: "i")
        // JSONEncoder writes a struct's keys in a dictionary's order here:
        // what is kept is compared as JSON, and its text read back.
        func kept(_ text: String?) -> Any {
            guard let text, let object = try? JSONSerialization.jsonObject(with: Data(text.utf8)) else { return NSNull() }
            return object
        }
        SharedAnswers.check(
            "api", "mcp-oauth-store",
            [
                SharedAnswers.Case(["kept": "tokens"], kept(secrets.value(server: "overterm:remote", name: MCPOAuthStore.tokensName))),
                SharedAnswers.Case(["kept": "bare tokens"], kept(secrets.value(server: "overterm:bare", name: MCPOAuthStore.tokensName))),
                SharedAnswers.Case(["kept": "client"], kept(secrets.value(server: "overterm:remote", name: "oauth.client|https://auth.test"))),
                SharedAnswers.Case(["kept": "typed client"], kept(secrets.value(server: "overterm:remote", name: "oauth.client|i"))),
            ])
    }
}
