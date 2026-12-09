import CryptoKit
import Foundation
import Security

/// What a server said when it refused a request: RFC 6750's `Bearer`
/// challenge, with RFC 9728's `resource_metadata` (MCP authorization,
/// 2025-06-18 and 2025-11-25).
package struct MCPAuthChallenge: Equatable, Sendable {
    package var resourceMetadata: URL?
    package var scope: String?
    package var error: String?

    package init(resourceMetadata: URL? = nil, scope: String? = nil, error: String? = nil) {
        self.resourceMetadata = resourceMetadata
        self.scope = scope
        self.error = error
    }

    /// A `WWW-Authenticate` header's Bearer parameters; nil when it names
    /// no Bearer challenge.
    package static func parse(_ header: String?) -> MCPAuthChallenge? {
        guard let header, let bearer = header.range(of: "bearer", options: .caseInsensitive) else { return nil }
        var parameters: [String: String] = [:]
        var rest = Substring(header[bearer.upperBound...])
        while !rest.isEmpty {
            rest = rest.drop { $0 == " " || $0 == "," || $0 == "\t" }
            guard let equals = rest.firstIndex(of: "=") else { break }
            let name = rest[..<equals].trimmingCharacters(in: .whitespaces).lowercased()
            rest = rest[rest.index(after: equals)...].drop { $0 == " " }
            var value = ""
            if rest.first == "\"" {
                rest = rest.dropFirst()
                var escaped = false
                while let character = rest.first {
                    rest = rest.dropFirst()
                    if escaped {
                        value.append(character)
                        escaped = false
                    } else if character == "\\" {
                        escaped = true
                    } else if character == "\"" {
                        break
                    } else {
                        value.append(character)
                    }
                }
            } else {
                let end = rest.firstIndex(of: ",") ?? rest.endIndex
                value = rest[..<end].trimmingCharacters(in: .whitespaces)
                rest = rest[end...]
            }
            // A name with a space in it is the next scheme's: its token, then a parameter.
            let key = name.split(separator: " ").last.map(String.init) ?? name
            if parameters[key] == nil { parameters[key] = value }
        }
        return MCPAuthChallenge(
            resourceMetadata: parameters["resource_metadata"].flatMap(URL.init(string:)), scope: parameters["scope"], error: parameters["error"])
    }
}

/// An authorization server's metadata (RFC 8414, or OpenID Connect
/// Discovery), as far as the client reads it.
package struct MCPOAuthServerMetadata: Equatable, Sendable {
    package var issuer: String
    package var authorizationEndpoint: URL
    package var tokenEndpoint: URL
    package var registrationEndpoint: URL?
    package var codeChallengeMethods: [String]
    package var issParameterSupported: Bool
    package var scopesSupported: [String]

    package static func read(_ value: JSONValue) -> MCPOAuthServerMetadata? {
        guard let issuer = value["issuer"].string, let authorize = value["authorization_endpoint"].string.flatMap(URL.init(string:)),
            let token = value["token_endpoint"].string.flatMap(URL.init(string:))
        else { return nil }
        return MCPOAuthServerMetadata(
            issuer: issuer, authorizationEndpoint: authorize, tokenEndpoint: token,
            registrationEndpoint: value["registration_endpoint"].string.flatMap(URL.init(string:)),
            codeChallengeMethods: (value["code_challenge_methods_supported"].array ?? []).compactMap(\.string),
            issParameterSupported: value["authorization_response_iss_parameter_supported"].bool == true,
            scopesSupported: (value["scopes_supported"].array ?? []).compactMap(\.string))
    }
}

/// A client registered with an authorization server — by dynamic
/// registration (RFC 7591) or typed by the person. Bound to the issuer that
/// issued it (2026-07-28: kept by issuer, never reused with another).
package struct MCPOAuthClient: Codable, Equatable, Sendable {
    package var issuer: String
    package var clientID: String
    package var clientSecret: String?
    /// The loopback redirect it was registered with; nil for one typed.
    package var redirectURI: String?
}

/// What a sign-in got: kept in the keychain only.
package struct MCPOAuthTokens: Codable, Equatable, Sendable {
    package var accessToken: String
    package var refreshToken: String?
    package var expiresAt: Date?
    package var scope: String?
    package var issuer: String
    package var tokenEndpoint: URL
    package var clientID: String
    package var clientSecret: String?
    package var resource: String

    /// Expired, or about to be: refreshed before it is sent.
    package func expiring(at now: Date = Date(), margin: TimeInterval = 60) -> Bool {
        guard let expiresAt else { return false }
        return expiresAt.timeIntervalSince(now) < margin
    }
}

/// MCP authorization's pure parts: where metadata is looked for, PKCE, the
/// authorization request, the checks on its answer.
package enum MCPOAuth {
    package struct Failure: LocalizedError, Equatable {
        package let message: String
        package var errorDescription: String? { message }
        package init(_ message: String) { self.message = message }
    }

    /// The server's canonical URI (RFC 8707 §2): scheme and host lowercased,
    /// no fragment, no query, no trailing slash.
    package static func canonicalResource(_ url: URL) -> String {
        guard var parts = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return url.absoluteString }
        parts.scheme = parts.scheme?.lowercased()
        parts.host = parts.host?.lowercased()
        parts.fragment = nil
        parts.query = nil
        if parts.path.hasSuffix("/") { parts.path = String(parts.path.dropLast()) }
        return parts.string ?? url.absoluteString
    }

    /// Where the protected resource metadata is looked for, in order: the
    /// challenge's `resource_metadata`, then the well-known URI with the
    /// server's path, then at the root (RFC 9728 §3).
    package static func resourceMetadataURLs(server: URL, challenge: MCPAuthChallenge?) -> [URL] {
        var urls: [URL] = []
        if let named = challenge?.resourceMetadata { urls.append(named) }
        guard var root = URLComponents(url: server, resolvingAgainstBaseURL: false) else { return urls }
        let path = root.path.hasSuffix("/") ? String(root.path.dropLast()) : root.path
        root.query = nil
        root.fragment = nil
        if !path.isEmpty {
            root.path = "/.well-known/oauth-protected-resource" + path
            if let url = root.url { urls.append(url) }
        }
        root.path = "/.well-known/oauth-protected-resource"
        if let url = root.url { urls.append(url) }
        return urls
    }

    /// Where an issuer's metadata is looked for, in the order MCP
    /// authorization gives: OAuth's with the path inserted, OpenID's with it
    /// inserted, OpenID's appended — or, without a path, OAuth's then OpenID's.
    package static func serverMetadataURLs(issuer: URL) -> [URL] {
        guard var parts = URLComponents(url: issuer, resolvingAgainstBaseURL: false) else { return [] }
        let path = parts.path.hasSuffix("/") ? String(parts.path.dropLast()) : parts.path
        parts.query = nil
        parts.fragment = nil
        func at(_ newPath: String) -> URL? {
            parts.path = newPath
            return parts.url
        }
        if path.isEmpty {
            return [at("/.well-known/oauth-authorization-server"), at("/.well-known/openid-configuration")].compactMap { $0 }
        }
        return [
            at("/.well-known/oauth-authorization-server" + path), at("/.well-known/openid-configuration" + path),
            at(path + "/.well-known/openid-configuration"),
        ].compactMap { $0 }
    }

    /// An endpoint the client may use: HTTPS, or HTTP to this Mac's
    /// loopback (MCP authorization's "MUST be served over HTTPS"; the
    /// loopback a redirect may use, and the tests' fake).
    package static func isAllowed(_ url: URL) -> Bool {
        switch url.scheme?.lowercased() {
        case "https": return true
        case "http": return isLoopback(url)
        default: return false
        }
    }

    package static func isLoopback(_ url: URL) -> Bool {
        ["127.0.0.1", "localhost", "::1", "[::1]"].contains(url.host?.lowercased() ?? "")
    }

    /// A PKCE code verifier: 32 random bytes, base64url — 43 characters
    /// of the unreserved set (RFC 7636 §4.1).
    package static func makeVerifier() -> String {
        var bytes = [UInt8](repeating: 0, count: 32)
        if SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) != errSecSuccess {
            var generator = SystemRandomNumberGenerator()
            bytes = bytes.map { _ in UInt8.random(in: 0...255, using: &generator) }
        }
        return base64URL(Data(bytes))
    }

    /// Its S256 challenge: base64url(SHA-256(verifier)).
    package static func challenge(for verifier: String) -> String {
        base64URL(Data(SHA256.hash(data: Data(verifier.utf8))))
    }

    package static func base64URL(_ data: Data) -> String {
        data.base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }

    /// The scopes asked: the challenge's, else every one the resource
    /// metadata lists, else none (MCP authorization, Scope Selection Strategy).
    package static func scope(challenge: MCPAuthChallenge?, supported: [String]) -> String? {
        if let scope = challenge?.scope, !scope.isEmpty { return scope }
        return supported.isEmpty ? nil : supported.joined(separator: " ")
    }

    package static func authorizationURL(
        endpoint: URL, clientID: String, redirectURI: String, challenge: String, state: String, scope: String?, resource: String
    ) -> URL? {
        guard var parts = URLComponents(url: endpoint, resolvingAgainstBaseURL: false) else { return nil }
        var items = parts.queryItems ?? []
        items += [
            URLQueryItem(name: "response_type", value: "code"), URLQueryItem(name: "client_id", value: clientID),
            URLQueryItem(name: "redirect_uri", value: redirectURI), URLQueryItem(name: "code_challenge", value: challenge),
            URLQueryItem(name: "code_challenge_method", value: "S256"), URLQueryItem(name: "state", value: state),
            URLQueryItem(name: "resource", value: resource),
        ]
        if let scope { items.append(URLQueryItem(name: "scope", value: scope)) }
        parts.queryItems = items
        // `+` is a space to a form decoder: spelled out.
        parts.percentEncodedQuery = parts.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        return parts.url
    }

    /// RFC 9207 §2.4, as MCP's 2026-07-28 revision tables it: a present
    /// `iss` must be the issuer recorded, compared as a plain string; absent,
    /// it is refused only where the server says it sends one.
    package static func issuerAccepted(_ iss: String?, recorded: String, advertised: Bool) -> Bool {
        if let iss { return iss == recorded }
        return !advertised
    }

    /// The answer the redirect carried, checked before the code goes
    /// anywhere: the state, the issuer, the error — in that order.
    package static func code(from callback: [String: String], state: String, metadata: MCPOAuthServerMetadata) throws -> String {
        guard callback["state"] == state else { throw Failure("The sign-in came back with another state — it was not this one, and is ignored.") }
        guard issuerAccepted(callback["iss"], recorded: metadata.issuer, advertised: metadata.issParameterSupported) else {
            throw Failure("The sign-in came back from another issuer than \(metadata.issuer) — it is ignored.")
        }
        if let error = callback["error"] {
            throw Failure("The authorization server refused: \(error)" + (callback["error_description"].map { " — \($0)" } ?? ""))
        }
        guard let code = callback["code"], !code.isEmpty else { throw Failure("The sign-in came back without a code.") }
        return code
    }

    /// A token endpoint's answer (RFC 6749 §5.1); the refresh token kept
    /// when a refresh doesn't send a new one.
    package static func tokens(
        _ answer: JSONValue, now: Date = Date(), keeping previous: MCPOAuthTokens?, issuer: String, tokenEndpoint: URL, clientID: String,
        clientSecret: String?, resource: String
    ) throws -> MCPOAuthTokens {
        guard let access = answer["access_token"].string, !access.isEmpty else {
            let error = answer["error"].string.map { "\($0)" + (answer["error_description"].string.map { " — \($0)" } ?? "") }
            throw Failure("The token endpoint gave no access token" + (error.map { ": \($0)" } ?? "."))
        }
        if let type = answer["token_type"].string, type.lowercased() != "bearer" {
            throw Failure("The token endpoint gave a \(type) token; MCP takes Bearer tokens only.")
        }
        let life: Double? =
            switch answer["expires_in"] {
            case .int(let value): Double(value)
            case .double(let value): value
            case .string(let value): Double(value)
            default: nil
            }
        return MCPOAuthTokens(
            accessToken: access, refreshToken: answer["refresh_token"].string ?? previous?.refreshToken, expiresAt: life.map { now.addingTimeInterval($0) },
            scope: answer["scope"].string ?? previous?.scope, issuer: issuer, tokenEndpoint: tokenEndpoint, clientID: clientID, clientSecret: clientSecret,
            resource: resource)
    }

    /// A form body, every value percent-encoded as `application/x-www-form-urlencoded` wants.
    package static func form(_ fields: [(String, String)]) -> Data {
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-._~")
        let body = fields.map { name, value in
            "\(name.addingPercentEncoding(withAllowedCharacters: allowed) ?? name)=\(value.addingPercentEncoding(withAllowedCharacters: allowed) ?? value)"
        }
        return Data(body.joined(separator: "&").utf8)
    }
}

/// A server's OAuth state in the keychain (`MCPSecrets`): its tokens, and
/// the clients registered for it by issuer. Never a file, never a log.
package struct MCPOAuthStore: Sendable {
    package let secrets: MCPSecrets
    package static let tokensName = "oauth.tokens"

    package init(secrets: MCPSecrets) { self.secrets = secrets }

    package func tokens(server: String) -> MCPOAuthTokens? {
        secrets.value(server: server, name: Self.tokensName).flatMap { try? JSONDecoder().decode(MCPOAuthTokens.self, from: Data($0.utf8)) }
    }

    package func setTokens(_ tokens: MCPOAuthTokens?, server: String) {
        let text = tokens.flatMap { try? JSONEncoder().encode($0) }.map { String(decoding: $0, as: UTF8.self) }
        secrets.set(text, server: server, name: Self.tokensName)
    }

    package func client(server: String, issuer: String) -> MCPOAuthClient? {
        secrets.value(server: server, name: "oauth.client|" + issuer).flatMap { try? JSONDecoder().decode(MCPOAuthClient.self, from: Data($0.utf8)) }
    }

    package func setClient(_ client: MCPOAuthClient?, server: String, issuer: String) {
        let text = client.flatMap { try? JSONEncoder().encode($0) }.map { String(decoding: $0, as: UTF8.self) }
        secrets.set(text, server: server, name: "oauth.client|" + issuer)
    }
}

/// A server's tokens as its requests use them: the header, refreshed when
/// the token expires or the server refuses it.
package actor MCPOAuthSession {
    package let server: String
    private let store: MCPOAuthStore
    private let http: URLSession
    private let note: @Sendable (String) -> Void

    package init(server: String, store: MCPOAuthStore, note: @escaping @Sendable (String) -> Void = { _ in }) {
        self.server = server
        self.store = store
        self.note = note
        http = URLSession(configuration: .ephemeral)
    }

    package var tokens: MCPOAuthTokens? { store.tokens(server: server) }

    /// `Bearer …`, refreshed first when it is about to expire; nil without a sign-in.
    package func authorization() async -> String? {
        guard var tokens = store.tokens(server: server) else { return nil }
        if tokens.expiring(), tokens.refreshToken != nil {
            guard let fresh = try? await refresh(tokens) else { return nil }
            tokens = fresh
        }
        return "Bearer " + tokens.accessToken
    }

    /// After a 401: a refresh, if there is a refresh token. True when there
    /// is a new token to try.
    package func refreshAfterRefusal() async -> Bool {
        guard let tokens = store.tokens(server: server), tokens.refreshToken != nil else { return false }
        return (try? await refresh(tokens)) != nil
    }

    package func forget() { store.setTokens(nil, server: server) }

    @discardableResult
    package func refresh(_ tokens: MCPOAuthTokens) async throws -> MCPOAuthTokens {
        guard let refreshToken = tokens.refreshToken else { throw MCPOAuth.Failure("No refresh token: sign in again.") }
        var fields = [("grant_type", "refresh_token"), ("refresh_token", refreshToken), ("client_id", tokens.clientID), ("resource", tokens.resource)]
        if let secret = tokens.clientSecret { fields.append(("client_secret", secret)) }
        var request = URLRequest(url: tokens.tokenEndpoint)
        request.httpMethod = "POST"
        request.httpBody = MCPOAuth.form(fields)
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        let (data, response) = try await http.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let answer = (try? JSONDecoder().decode(JSONValue.self, from: data)) ?? .null
        guard status < 400 else {
            // A refresh refused (invalid_grant…) leaves no token worth keeping.
            store.setTokens(nil, server: server)
            note("The token could not be refreshed (\(status)\(answer["error"].string.map { ", \($0)" } ?? "")): sign in again.")
            throw MCPOAuth.Failure("The token could not be refreshed (\(status)).")
        }
        let fresh = try MCPOAuth.tokens(
            answer, keeping: tokens, issuer: tokens.issuer, tokenEndpoint: tokens.tokenEndpoint, clientID: tokens.clientID,
            clientSecret: tokens.clientSecret, resource: tokens.resource)
        store.setTokens(fresh, server: server)
        note("The access token was refreshed" + (fresh.expiresAt.map { " — it expires in \(Int($0.timeIntervalSinceNow)) s" } ?? "") + ".")
        return fresh
    }
}
