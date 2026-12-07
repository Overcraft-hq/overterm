import Foundation

/// A row of the browser's network log as a request of the API client
/// (Stage 8 (b) of docs/design/browser/analysis.md): through the path a
/// pasted cURL command takes (`BrowserNetworkText.curl`, masked, then
/// `CurlParser`), into a Bruno request no secret value is written in.
///
/// - A credential header (`BrowserNetworkText.isCredentialHeader`:
///   `Authorization`, `Cookie`, any name `Secrets.isSecret` says) is left
///   out and said, or — "with credentials", asked first — named as an
///   environment's secret (`{{authorization}}`), its value in the keychain
///   (`APIWorkspace.openBrowserRequest`), never the file.
/// - Every other value: the address's secret parameters and the body's
///   credential pairs and token shapes masked, as Copy as cURL masks them,
///   and the tab's environment's secret values taken out.
/// - What was left out or masked is said in the request's docs and the
///   panel's notice.
///
/// Pure.
package enum BrowserRequestBru {
    /// A credential header the request carried, and the variable it would
    /// be kept as.
    package struct Credential: Equatable, Sendable {
        package let header: String
        package let variable: String
        package let value: String
    }

    package struct Made: Equatable {
        package var file: BruFile
        package var notes: [String]
    }

    /// The request's credential headers with a value, each once.
    package static func credentials(of request: BrowserNetworkLog.Request) -> [Credential] {
        var seen: Set<String> = []
        return request.requestHeaders.compactMap { header in
            guard BrowserNetworkText.isCredentialHeader(header.name), !header.value.isEmpty, seen.insert(header.name.lowercased()).inserted else { return nil }
            return Credential(header: header.name, variable: variableName(header.name), value: header.value)
        }
    }

    /// `X-Api-Key` → `x_api_key`: a header's name as a variable's.
    package static func variableName(_ header: String) -> String {
        let words = header.lowercased().split { !($0.isLetter || $0.isNumber) }
        let name = words.joined(separator: "_")
        return name.isEmpty ? "credential" : name
    }

    /// The request as a Bruno request. `kept`: a credential header's name
    /// (lowercased) → the variable its value was kept as; every other
    /// credential header is left out. `secretValues`: the tab's
    /// environment's, taken out wherever they show.
    /// `url` with its start written as the environment's variable that
    /// holds it (API-N2): `http://localhost:3000/users` → `{{baseUrl}}/users`
    /// when `baseUrl` is `http://localhost:3000`. Only a variable whose
    /// value is an address, matched up to a `/`, `?` or `#` or the end;
    /// `baseUrl` first, then the longest. Nil when none matches.
    package static func templated(_ url: String, variables: [String: String]) -> String? {
        let candidates = variables.compactMap { name, value -> (name: String, value: String)? in
            let base = value.hasSuffix("/") ? String(value.dropLast()) : value
            guard base.lowercased().hasPrefix("http://") || base.lowercased().hasPrefix("https://"), base.count > "https://".count else { return nil }
            guard url.hasPrefix(base) else { return nil }
            let rest = url.dropFirst(base.count)
            guard rest.isEmpty || ["/", "?", "#"].contains(rest.first!) else { return nil }
            return (name, base)
        }
        let picked = candidates.first { $0.name == "baseUrl" } ?? candidates.max { ($0.value.count, $1.name) < ($1.value.count, $0.name) }
        guard let picked else { return nil }
        return "{{\(picked.name)}}" + url.dropFirst(picked.value.count)
    }

    package static func make(
        _ request: BrowserNetworkLog.Request, kept: [String: String] = [:], secretValues: [String] = [], variables: [String: String] = [:]
    ) throws -> Made {
        let command = BrowserNetworkText.curl(request, withCredentials: false)
        var notes: [String] = []
        var lines: [String] = []
        for line in command.components(separatedBy: "\n") {
            if line.hasPrefix("# ") { notes.append(String(line.dropFirst(2))) } else { lines.append(line) }
        }
        let cleaned = Secrets.redact(lines.joined(separator: "\n"), values: secretValues.filter { $0.count >= 4 })
        var file = try CurlParser.parse(cleaned)
        if let templated = templated(file.url, variables: variables) {
            file.url = templated
            notes.append("Its address starts with \(templated.prefix { $0 != "}" })}}, the environment's.")
        }
        var left: [String] = []
        file.headers = file.headers.compactMap { pair in
            guard BrowserNetworkText.isCredentialHeader(pair.key) else { return pair }
            if let variable = kept[pair.key.lowercased()] { return BruPair(key: pair.key, value: "{{\(variable)}}") }
            left.append(pair.key)
            return nil
        }
        if !left.isEmpty {
            notes.append("\(list(left)) left out: \(left.count == 1 ? "it holds" : "they hold") a credential. Open with Credentials keeps them as the environment's secrets.")
        }
        if !kept.isEmpty {
            notes.append("\(list(kept.values.sorted().map { "{{\($0)}}" })) — the environment's secrets, kept in the keychain.")
        }
        // What is left masked: the address's or the body's secret-looking values.
        if file.text.contains(Secrets.mask("x")) {
            notes.append("Values that looked secret in the address or the body are masked (\(Secrets.mask("x"))): fill them in, or use a {{variable}}.")
        }
        if secretValues.contains(where: { $0.count >= 4 && lines.joined().contains($0) }) {
            notes.append("Values of the tab's environment's secrets are masked.")
        }
        file.docs = (["From \(BrowserNetworkText.maskedURL(request.url)) in Overterm's browser."] + notes.map { "- " + $0 }).joined(separator: "\n")
        return Made(file: file, notes: notes)
    }

    private static func list(_ names: [String]) -> String {
        switch names.count {
        case 0: ""
        case 1: names[0]
        default: names.dropLast().joined(separator: ", ") + " and " + names[names.count - 1]
        }
    }
}

extension APIWorkspace {
    /// A listener's base address for a new request (API-N4): its scheme,
    /// host and port, with `/` — http and https only; nil for anything
    /// else (a database's port, UDP, a link-local address).
    package nonisolated static func requestBase(_ url: URL) -> String? {
        guard let scheme = url.scheme?.lowercased(), ["http", "https"].contains(scheme), let host = url.host, !host.isEmpty else { return nil }
        let bracketed = host.contains(":") && !host.hasPrefix("[") ? "[\(host)]" : host
        return "\(scheme)://\(bracketed)" + (url.port.map { ":\($0)" } ?? "") + "/"
    }

    /// A new, unsaved request to what listens at `url` (API-N4) — "New
    /// Request to :8080" on a pane's port, a forward, a container's
    /// published port, Activity's Listening: a draft of the collection
    /// picked, else My Requests, its address the base — as the picked
    /// environment's `{{variable}}` when that is where it points.
    package func newDraft(toListener url: URL) async throws -> URL {
        guard let base = Self.requestBase(url) else { throw BrowserRequestProblem.notHTTP(url.absoluteString) }
        await loadIfNeeded()
        guard let target = collection ?? personalRoot.flatMap(Self.personalCollection(at:)) else { throw BrowserRequestProblem.noCollection }
        let variables = environmentValues(target, name: pickedEnvironment(for: target), includeSecrets: false)
        return try newDraft(in: target.root, url: BrowserRequestBru.templated(base, variables: variables) ?? base)
    }

    package enum BrowserRequestProblem: LocalizedError {
        case noCollection
        case notHTTP(String)
        package var errorDescription: String? {
            switch self {
            case .noCollection: "No collection to open it in: this tab has no checkout, and there is no My Requests."
            case .notHTTP(let address): "\(address) isn't an HTTP address: the API client sends HTTP requests to it."
            }
        }
    }

    /// A browser request as a new, unsaved request — a draft of the
    /// collection picked in the panel, else My Requests, so nothing lands
    /// in the repository until it is saved. With `withCredentials`, each
    /// credential header's value is kept as a secret of the environment
    /// picked for that collection (the keychain, the name in its file's
    /// `vars:secret`); with none picked, they are left out and said. The
    /// panel's notice says what was left out. Returns the draft.
    package func openBrowserRequest(_ request: BrowserNetworkLog.Request, withCredentials: Bool, secretValues: [String] = []) throws -> URL {
        guard let target = collection ?? personalRoot.flatMap(Self.personalCollection(at:)) else { throw BrowserRequestProblem.noCollection }
        var kept: [String: String] = [:]
        var notes: [String] = []
        if withCredentials {
            let found = BrowserRequestBru.credentials(of: request)
            if let environment = pickedEnvironment(for: target) {
                for credential in found {
                    let name = try addSecret(credential.variable, value: credential.value, environment: environment, in: target)
                    kept[credential.header.lowercased()] = name
                }
            } else if !found.isEmpty {
                notes.append("No environment is picked for \(target.name), so the credentials had nowhere safe to go.")
            }
        }
        // The environment's own address, as its {{variable}} (API-N2).
        let variables = environmentValues(target, name: pickedEnvironment(for: target), includeSecrets: false)
        var made = try BrowserRequestBru.make(request, kept: kept, secretValues: secretValues, variables: variables)
        made.notes = notes + made.notes
        let draft = try newDraft(in: target.root)
        try made.file.text.write(to: draft, atomically: true, encoding: .utf8)
        importNotice = made.notes.isEmpty ? nil : ImportNotice(name: made.file.name, summary: made.notes.map { "• " + $0 }.joined(separator: "\n"))
        return draft
    }
}
