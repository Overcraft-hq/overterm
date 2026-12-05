import Foundation

/// SASL OAUTHBEARER's token, as Kafka's own client gets one: the client
/// credentials grant at the connection's token URL — the client ID is its
/// user, the secret its password, in the keychain — kept until 80 % of its
/// life has passed (Kafka's refresh window), then fetched again before it
/// is sent. One fetch at a time; a refusal said in the token URL's words.
package actor KafkaOAuth {
    package struct Token: Sendable, Equatable {
        package var value: String
        package var issued: Date
        package var expires: Date

        /// When to fetch the next: 80 % of its life, and never later
        /// than a minute before it ends.
        package var refresh: Date {
            let life = expires.timeIntervalSince(issued)
            return min(issued.addingTimeInterval(life * 0.8), expires.addingTimeInterval(-60))
        }
    }

    package let url: URL
    private let clientID: String
    private let secret: String
    private let scope: String
    private let session: URLSession
    private var token: Token?
    private var pending: Task<Token, Error>?
    /// How many tokens were fetched — the tests' count.
    package private(set) var fetches = 0

    package init?(_ connection: DatabaseConnection, secret: String?) {
        guard let url = Self.url(connection.tokenURL) else { return nil }
        self.url = url
        clientID = connection.user
        self.secret = secret ?? ""
        scope = connection.oauthScope.trimmingCharacters(in: .whitespaces)
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 10
        configuration.timeoutIntervalForResource = 30
        configuration.httpCookieStorage = nil
        configuration.urlCache = nil
        session = URLSession(configuration: configuration)
    }

    /// The token URL as written: https, or http to this Mac only; no
    /// credentials or fragment in it. nil when it isn't one.
    package static func url(_ text: String) -> URL? {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty, problem(trimmed) == nil else { return nil }
        return URL(string: trimmed)
    }

    /// What's wrong with a token URL, in the form's words; nil: nothing.
    package static func problem(_ text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return "OAUTHBEARER needs the token URL Kafka's clients get their tokens from." }
        guard let parts = URLComponents(string: trimmed), let scheme = parts.scheme?.lowercased(), let host = parts.host, !host.isEmpty else {
            return "The token URL isn't an address — https://login.example.com/oauth2/token."
        }
        if parts.user != nil || parts.password != nil {
            return "The token URL carries a user or password; the client ID and secret go in their own fields (the secret in the keychain)."
        }
        if parts.fragment != nil { return "The token URL has a fragment (#…) — leave it out." }
        let local = ["localhost", "127.0.0.1", "::1", "[::1]"].contains(host.lowercased())
        guard scheme == "https" || (scheme == "http" && local) else {
            return "The token URL must be https (http only to this Mac): the client secret goes to it."
        }
        return nil
    }

    /// The token, fetched when there is none or it is due.
    package func current(now: Date = Date()) async throws -> Token {
        if let token, now < token.refresh { return token }
        if let pending { return try await pending.value }
        let request = Self.request(url, clientID: clientID, secret: secret, scope: scope)
        let session = session
        let task = Task { () throws -> Token in
            let (data, response): (Data, URLResponse)
            do {
                (data, response) = try await session.data(for: request)
            } catch {
                throw DatabaseError.failed("The token URL \(Self.shown(request.url)) couldn't be reached — \(error.localizedDescription)")
            }
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            return try Self.read(data, status: status, now: Date())
        }
        pending = task
        defer { pending = nil }
        let fresh = try await task.value
        token = fresh
        fetches += 1
        return fresh
    }

    /// Forgets the token: the broker refused it, so the next is fetched.
    package func forget() { token = nil }

    /// The client credentials grant: the ID and secret by Basic auth,
    /// form-encoded first (RFC 6749, 2.3.1), as Kafka's client sends them.
    package static func request(_ url: URL, clientID: String, secret: String, scope: String) -> URLRequest {
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        let pair = "\(form(clientID)):\(form(secret))"
        request.setValue("Basic \(Data(pair.utf8).base64EncodedString())", forHTTPHeaderField: "Authorization")
        var body = "grant_type=client_credentials"
        if !scope.isEmpty { body += "&scope=\(form(scope))" }
        request.httpBody = Data(body.utf8)
        return request
    }

    /// The token endpoint's answer: `access_token`, its life from
    /// `expires_in`, else the token's own `exp` (a JWT), else five minutes.
    package static func read(_ data: Data, status: Int, now: Date) throws -> Token {
        guard data.count <= 1 << 20 else { throw DatabaseError.failed("The token URL answered more than 1 MB — that isn't a token.") }
        let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        guard (200..<300).contains(status) else {
            let code = object?["error"] as? String
            let said = (object?["error_description"] as? String).map { String($0.prefix(300)) }
            let words = [code, said].compactMap { $0 }.joined(separator: ": ")
            let hint = status == 401 || code == "invalid_client" ? " — the client ID or secret is wrong." : "."
            throw DatabaseError.failed("Authentication failed: the token URL answered \(status)\(words.isEmpty ? "" : " (\(words))")\(hint)")
        }
        guard let object, let value = object["access_token"] as? String, !value.isEmpty else {
            throw DatabaseError.failed("The token URL's answer has no access_token.")
        }
        guard value.allSatisfy({ $0.isASCII && !$0.isWhitespace && $0 != "\u{1}" }) else {
            throw DatabaseError.failed("The token URL's access_token isn't one Kafka can carry.")
        }
        let life: TimeInterval
        if let seconds = (object["expires_in"] as? NSNumber)?.doubleValue ?? (object["expires_in"] as? String).flatMap(Double.init), seconds > 0 {
            life = seconds
        } else if let exp = expiry(value) {
            life = exp.timeIntervalSince(now)
        } else {
            life = 300
        }
        guard life > 0 else { throw DatabaseError.failed("The token URL gave a token that has already expired.") }
        return Token(value: value, issued: now, expires: now.addingTimeInterval(min(life, 86_400 * 7)))
    }

    /// A JWT's `exp`, read without checking it: only to know when to refresh.
    package static func expiry(_ token: String) -> Date? {
        let parts = token.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[1].count <= 64 * 1024 else { return nil }
        var base64 = parts[1].replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        while base64.count % 4 != 0 { base64 += "=" }
        guard let data = Data(base64Encoded: base64),
            let claims = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
            let exp = (claims["exp"] as? NSNumber)?.doubleValue
        else { return nil }
        return Date(timeIntervalSince1970: exp)
    }

    /// SASL OAUTHBEARER's client message (RFC 7628): the GS2 header, then
    /// the bearer token, each key-value pair ended by ^A.
    package static func initialResponse(_ token: String) -> [UInt8] {
        Array("n,,\u{1}auth=Bearer \(token)\u{1}\u{1}".utf8)
    }

    /// The broker's error challenge (`{"status":"invalid_token",…}`), said.
    package static func refusal(_ challenge: [UInt8]) -> String {
        let object = (try? JSONSerialization.jsonObject(with: Data(challenge.prefix(4096)))) as? [String: Any]
        let status = (object?["status"] as? String).map { String($0.prefix(80)) }
        return status.map { "the broker refused the token (\($0))" } ?? "the broker refused the token"
    }

    private static func form(_ text: String) -> String {
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-._~")
        return (text.addingPercentEncoding(withAllowedCharacters: allowed) ?? text).replacingOccurrences(of: "%20", with: "+")
    }

    private static func shown(_ url: URL?) -> String {
        guard let url, var parts = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return "" }
        parts.query = nil
        return parts.string ?? ""
    }
}
