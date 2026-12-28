import Foundation

/// One kubeconfig file, as far as Overterm reads it: the contexts, the
/// clusters' servers, and how each user signs in — never with what.
///
/// kubectl does the signing in (the proxy, `exec` plugins, certificates);
/// Overterm only has to say which context is which. So the credential
/// fields — `client-key-data`, `token`, `password`, an auth provider's
/// tokens and secret — are blanked in the text before it is parsed
/// (`redacted`), and only the fields below ever leave the parser. A user's
/// auth is its kind; an `exec` plugin's arguments are kept to be shown
/// (an `aws sso login --profile` to offer), never to be logged
/// (`KubeExec.description` names the command alone).
package struct Kubeconfig: Equatable, Sendable {
    package struct Cluster: Equatable, Sendable {
        package let name: String
        /// `server`, as written: `https://…`, `http://127.0.0.1:…`.
        package let server: String?
        package let file: URL?
    }

    package struct User: Equatable, Sendable {
        package let name: String
        package let auth: KubeAuth
        package let file: URL?
    }

    package struct Context: Equatable, Sendable {
        package let name: String
        package let cluster: String
        package let user: String
        /// The context's own namespace; nil when it names none ("default").
        package let namespace: String?
        package let file: URL?
    }

    package var clusters: [Cluster] = []
    package var users: [User] = []
    package var contexts: [Context] = []
    package var currentContext: String?

    /// The file's text read; nil when it isn't YAML (or JSON) holding a
    /// mapping, or says it is of another kind (`kind: Deployment`): kubectl
    /// refuses one of those too, and with it every other file it was given.
    /// Sections it lacks are empty, as kubectl reads them.
    package static func parse(_ text: String, file: URL? = nil) -> Kubeconfig? {
        guard let root = YAMLReader.parse(redacted(text)) as? [String: Any] else {
            // An empty file is an empty kubeconfig, as kubectl has it.
            return text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? Kubeconfig() : nil
        }
        if let kind = root["kind"] as? String, !kind.isEmpty, kind != "Config" { return nil }
        var config = Kubeconfig()
        config.currentContext = (root["current-context"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        for item in root["clusters"] as? [Any] ?? [] {
            guard let item = item as? [String: Any], let name = item["name"] as? String else { continue }
            let cluster = item["cluster"] as? [String: Any] ?? [:]
            config.clusters.append(Cluster(name: name, server: cluster["server"] as? String, file: file))
        }
        for item in root["users"] as? [Any] ?? [] {
            guard let item = item as? [String: Any], let name = item["name"] as? String else { continue }
            config.users.append(User(name: name, auth: KubeAuth(user: item["user"] as? [String: Any] ?? [:], folder: file?.deletingLastPathComponent()), file: file))
        }
        for item in root["contexts"] as? [Any] ?? [] {
            guard let item = item as? [String: Any], let name = item["name"] as? String else { continue }
            let context = item["context"] as? [String: Any] ?? [:]
            let namespace = (context["namespace"] as? String).flatMap { $0.isEmpty ? nil : $0 }
            config.contexts.append(
                Context(
                    name: name, cluster: context["cluster"] as? String ?? "", user: context["user"] as? String ?? "",
                    namespace: namespace, file: file))
        }
        return config
    }

    /// kubectl's merge of the KUBECONFIG list: a context, cluster or user
    /// the first file to name it wins — later files never change it — and
    /// the current context is the first file's that sets one.
    package static func merged(_ files: [Kubeconfig]) -> Kubeconfig {
        var out = Kubeconfig()
        var clusters = Set<String>()
        var users = Set<String>()
        var contexts = Set<String>()
        for file in files {
            if out.currentContext == nil { out.currentContext = file.currentContext }
            for cluster in file.clusters where clusters.insert(cluster.name).inserted { out.clusters.append(cluster) }
            for user in file.users where users.insert(user.name).inserted { out.users.append(user) }
            for context in file.contexts where contexts.insert(context.name).inserted { out.contexts.append(context) }
        }
        return out
    }

    /// The keys whose values sign a user in. Blanked before parsing, so no
    /// credential is ever in a value Overterm holds.
    package static let credentialKeys = [
        "client-key-data", "token", "password", "id-token", "refresh-token", "access-token", "client-secret",
    ]

    /// `text` with every credential key's value replaced by `""` — the key
    /// is kept, so the kind of auth still reads. The whole value: one in
    /// quotes to its end, over several lines too; another with the lines
    /// that go on with it, under its key or as a block (`token: |`); in a
    /// `{…}`, over several lines too, up to the next comma or brace. Words in
    /// quotes or a comment that look like a key are none (`Flow`): replaced
    /// there, the file would be no YAML any more.
    package static func redacted(_ text: String) -> String {
        let keys = credentialKeys.map(NSRegularExpression.escapedPattern(for:)).joined(separator: "|")
        // The key at a line's start, after a sequence's "- " too, or in a {…}; a quoted one too.
        let pattern = #"(?:(?m:^)([ \t]*(?:-[ \t]+)*)|[{,][ \t]*)(["']?)(?:"# + keys + #")\2[ \t]*:[ \t]*"#
        guard let regex = try? NSRegularExpression(pattern: pattern) else { return text }
        let units = Array(text.utf16)
        var out: [UInt16] = []
        var from = 0
        var flow = Flow()
        for key in regex.matches(in: text, range: NSRange(location: 0, length: units.count)) {
            // In the value before it, or part of something else.
            guard key.range.location >= from else { continue }
            let value = key.range.upperBound
            let isLine = key.range(at: 1).location != NSNotFound
            // A `{` or `,` is itself read; a line's own words aren't yet.
            flow.read(units, to: isLine ? key.range(at: 1).upperBound : key.range.location + 1)
            guard !flow.isInWords, isLine || flow.depth > 0 else { continue }
            // Nil in a {…}, whose lines have no indentation that says anything.
            let column = flow.depth > 0 ? nil : key.range(at: 1).length
            let end = credentialEnd(units, from: value, column: column)
            out += units[from..<value]
            if end > value { out += Array(#" """#.utf16) }
            from = max(end, value)
            flow.skip(to: from)
        }
        return String(decoding: out + units[from...], as: UTF16.self)
    }

    /// Where a place in the text is: in how many `{` and `[`, and whether in
    /// words — quotes or a comment. Read on from place to place.
    private struct Flow {
        private(set) var depth = 0
        private var quote: UInt16?
        private var isComment = false
        private var at = 0
        /// A value may begin here: a quote or a bracket further on in plain words is one of them.
        private var begins = true
        /// The lines of a block (`|`, `>`) are those further in than this.
        private var block: Int?
        /// A plain value goes on: its line's indentation. A line further in
        /// is more of it, where a quote is a word (`hint: Run\n  'login`).
        private var plain: Int?

        var isInWords: Bool { quote != nil || isComment }

        /// Past a value that was read otherwise.
        mutating func skip(to place: Int) {
            at = max(at, place)
            begins = false
        }

        mutating func read(_ units: [UInt16], to place: Int) {
            func unit(_ character: Unicode.Scalar) -> UInt16 { UInt16(character.value) }
            while at < min(place, units.count) {
                let now = units[at]
                let next = at + 1 < units.count ? units[at + 1] : unit("\n")
                let isBeforeSpace = [unit(" "), unit("\t"), unit("\n"), unit("\r")].contains(next)
                if let quote {
                    if quote == unit("\""), now == unit("\\") {
                        at += 1
                    } else if now == quote {
                        if quote == unit("'"), next == quote { at += 1 } else { self.quote = nil }
                    }
                } else if now == unit("\r") {
                    isComment = false
                } else if now == unit("\n") {
                    isComment = false
                    passBlock(units)
                    if let plain, depth == 0, at + 1 < units.count, continuesPlain(units, from: at + 1, beyond: plain) {
                        begins = false
                    } else {
                        (plain, begins) = (nil, true)
                    }
                } else if isComment || now == unit(" ") || now == unit("\t") {
                    // Nothing begins or ends by them.
                } else if now == unit("#"), at == 0 || [unit(" "), unit("\t"), unit("\n"), unit("\r")].contains(units[at - 1]) {
                    isComment = true
                } else if begins, now == unit("&") || now == unit("!") {
                    // An anchor or a tag (`&auth`, `!!map`): the value comes after it.
                    let ends = [unit(" "), unit("\t"), unit("\n"), unit("\r"), unit(","), unit("{"), unit("}"), unit("["), unit("]")]
                    while at + 1 < min(place, units.count), !ends.contains(units[at + 1]) { at += 1 }
                } else if begins, now == unit("\"") || now == unit("'") {
                    (quote, begins) = (now, false)
                } else if now == unit("{") || now == unit("["), begins || depth > 0 {
                    (depth, begins) = (depth + 1, true)
                } else if now == unit("}") || now == unit("]"), depth > 0 {
                    (depth, begins) = (depth - 1, false)
                } else if now == unit(","), depth > 0 {
                    begins = true
                } else if now == unit(":"), isBeforeSpace || depth > 0 {
                    // What came before was a key, not a value.
                    (begins, plain) = (true, nil)
                } else if now == unit("-") || now == unit("?"), begins, isBeforeSpace {
                    // A sequence's, or a key's: what it is of comes after.
                } else if begins, depth == 0, now == unit("|") || now == unit(">") {
                    (block, begins) = (indentation(units, of: at, dashes: true), false)
                } else {
                    if begins, depth == 0, block == nil { plain = indentation(units, of: at, dashes: true) }
                    begins = false
                }
                at += 1
            }
        }

        /// Whether the line at `start` is more of a plain value whose line
        /// is indented `indent`: further in, or blank.
        private func continuesPlain(_ units: [UInt16], from start: Int, beyond indent: Int) -> Bool {
            var at = start
            while at < units.count, units[at] == 32 || units[at] == 9 { at += 1 }
            if at >= units.count || units[at] == 10 || units[at] == 13 { return true }
            return at - start > indent && units[at] != 35  // not a comment
        }

        /// At a line's end: past a block's lines, whose quotes and brackets are words.
        private mutating func passBlock(_ units: [UInt16]) {
            guard let block else { return }
            while at < units.count {
                let line = at + 1
                let end = units[min(line, units.count)...].firstIndex(of: 10) ?? units.count
                let isBlank = units[min(line, end)..<end].allSatisfy { $0 == 32 || $0 == 13 || $0 == 9 }
                guard line < units.count, isBlank || indentation(units, of: line) > block else { break }
                at = end
            }
            self.block = nil
            // The line's end itself is read by the caller.
            at -= at < units.count ? 0 : 1
        }

        /// How far in the line of `place` begins; `dashes`: its key, after a sequence's.
        private func indentation(_ units: [UInt16], of place: Int, dashes: Bool = false) -> Int {
            var start = place
            while start > 0, units[start - 1] != 10 { start -= 1 }
            var key = start
            while key < units.count, units[key] == 32 || (dashes && units[key] == 45 && key + 1 < units.count && units[key + 1] == 32) { key += 1 }
            return key - start
        }
    }

    /// Where the value that begins at `start` ends; `start` when there is none.
    private static func credentialEnd(_ units: [UInt16], from start: Int, column: Int?) -> Int {
        func unit(_ character: Unicode.Scalar) -> UInt16 { UInt16(character.value) }
        let (lineFeed, carriageReturn, space) = (unit("\n"), unit("\r"), unit(" "))
        func lineEnd(_ at: Int) -> Int { units[at...].firstIndex { $0 == lineFeed || $0 == carriageReturn } ?? units.count }
        let line = lineEnd(start)
        /// The end of the quoted value that opens at `open`; nil when it never closes.
        func quoted(_ open: Int) -> Int? {
            let quote = units[open]
            var at = open + 1
            while at < units.count {
                if quote == unit("\""), units[at] == unit("\\") {
                    at += 2
                } else if units[at] != quote {
                    at += 1
                } else if quote == unit("'"), at + 1 < units.count, units[at + 1] == quote {
                    at += 2
                } else {
                    return at + 1
                }
            }
            return nil
        }
        if start < line, units[start] == unit("\"") || units[start] == unit("'") { return quoted(start) ?? line }
        guard let column else {
            // In a {…} the value may begin on the next line: a quoted one is
            // taken whole, a comma or brace inside it its own.
            var first = start
            while first < units.count, [space, unit("\t"), lineFeed, carriageReturn].contains(units[first]) { first += 1 }
            if first < units.count, units[first] == unit("\"") || units[first] == unit("'") { return quoted(first) ?? units.count }
            let end = units[start...].firstIndex { [unit(","), unit("}"), unit("]")].contains($0) } ?? line
            // A JSON file's `null` is no secret.
            return String(decoding: units[start..<end], as: UTF16.self).trimmingCharacters(in: .whitespacesAndNewlines) == "null" ? start : end
        }
        // A JSON file's `null,` keeps its comma, and is no secret.
        if ["null", "null,"].contains(String(decoding: units[start..<line], as: UTF16.self).trimmingCharacters(in: .whitespaces)) { return start }
        // The lines under it that are further in than the key go on with it.
        var end = line
        var next = line
        while next < units.count {
            if units[next] == carriageReturn, next + 1 < units.count, units[next + 1] == lineFeed { next += 1 }
            let begin = next + 1
            next = begin < units.count ? lineEnd(begin) : units.count
            guard begin < next else { continue }
            let text = units[begin..<next].firstIndex { $0 != space } ?? next
            if text == next { continue }
            guard text - begin > column else { break }
            end = next
        }
        return end
    }
}

/// How a kubeconfig user signs in — the kind, never the secret.
package enum KubeAuth: Equatable, Sendable, CustomStringConvertible, CustomDebugStringConvertible {
    /// A credential plugin: `aws eks get-token`, `kubectl oidc-login`.
    case exec(KubeExec)
    /// A legacy auth provider (`oidc`; gcp and azure left kubectl in 1.26).
    case authProvider(String)
    /// A bearer token, in the file or in a `tokenFile`.
    case token
    /// A client certificate and key, in the file or beside it.
    case clientCertificate
    /// A user name and password.
    case basic
    /// Nothing the file says: an anonymous user, or one kubectl can't sign in.
    case none

    /// `folder`: the kubeconfig's, which a plugin's relative path is from.
    package init(user: [String: Any], folder: URL? = nil) {
        if let exec = user["exec"] as? [String: Any], let command = exec["command"] as? String, !command.isEmpty {
            // As kubectl has it: `./bin/login` is beside the file, `login` on the PATH.
            let isRelative = command.contains("/") && !command.hasPrefix("/")
            let path = isRelative ? folder?.appendingPathComponent(command).standardizedFileURL.path : nil
            self = .exec(KubeExec(exec: exec, command: path ?? command))
        } else if let provider = user["auth-provider"] as? [String: Any] {
            self = .authProvider(provider["name"] as? String ?? "")
        } else if user["token"] != nil || user["tokenFile"] != nil {
            self = .token
        } else if user["client-certificate-data"] != nil || user["client-certificate"] != nil || user["client-key-data"] != nil
            || user["client-key"] != nil
        {
            self = .clientCertificate
        } else if user["username"] != nil || user["password"] != nil {
            self = .basic
        } else {
            self = .none
        }
    }

    /// For the context card: "exec: aws", "client certificate".
    package var description: String {
        switch self {
        case .exec(let exec): exec.description
        case .authProvider(let name): name.isEmpty ? "auth provider" : "auth provider: \(name)"
        case .token: "token"
        case .clientCertificate: "client certificate"
        case .basic: "user name and password"
        case .none: "none"
        }
    }

    package var debugDescription: String { description }
}

/// A user's credential plugin, as the kubeconfig names it.
package struct KubeExec: Equatable, Sendable, CustomStringConvertible, CustomDebugStringConvertible {
    /// `aws`, `/opt/homebrew/bin/aws`, `kubectl`; a path written relative
    /// to the kubeconfig is whole here.
    package let command: String
    /// Shown where the user asks to see them, never logged: an argument
    /// can name an account, a role, a profile.
    package let arguments: [String]
    /// The names of the variables the plugin is given; their values are not
    /// kept (an `AWS_SECRET_ACCESS_KEY` could be one).
    package let environmentNames: [String]
    /// `client.authentication.k8s.io/v1beta1`, `…/v1`.
    package let apiVersion: String?
    /// `Never`, `IfAvailable` or `Always`; nil when the file says none.
    /// `Always` needs a terminal, which a proxy started by Overterm lacks.
    package let interactiveMode: String?
    /// What the plugin says to do when it isn't installed.
    package let installHint: String?

    package init(
        command: String, arguments: [String] = [], environmentNames: [String] = [], apiVersion: String? = nil,
        interactiveMode: String? = nil, installHint: String? = nil
    ) {
        self.command = command
        self.arguments = arguments
        self.environmentNames = environmentNames
        self.apiVersion = apiVersion
        self.interactiveMode = interactiveMode
        self.installHint = installHint
    }

    fileprivate init(exec: [String: Any], command: String) {
        let arguments = (exec["args"] as? [Any] ?? []).map { "\($0)" }
        let names = (exec["env"] as? [Any] ?? []).compactMap { ($0 as? [String: Any])?["name"] as? String }
        self.init(
            command: command, arguments: arguments, environmentNames: names, apiVersion: exec["apiVersion"] as? String,
            interactiveMode: exec["interactiveMode"] as? String, installHint: exec["installHint"] as? String)
    }

    /// The plugin's own name: `aws`, `kubectl oidc-login`, `gke-gcloud-auth-plugin`
    /// — kubectl's first word when kubectl is the command (it is a
    /// subcommand, not an argument of the user's).
    package var name: String {
        let tool = (command as NSString).lastPathComponent
        if tool == "kubectl", let first = arguments.first, !first.hasPrefix("-") { return "kubectl \(first)" }
        return tool
    }

    /// kubelogin, which opens a browser and listens on 127.0.0.1:8000: its
    /// proxies start one at a time.
    package var isOIDCLogin: Bool { name == "kubectl oidc-login" || name == "kubectl-oidc_login" }

    package var description: String { "exec: \(name)" }
    package var debugDescription: String { description }
}
