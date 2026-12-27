import Foundation

/// Kafka Connect's console: a small language of Overterm's over Connect's
/// REST API, a command a line (a config's JSON may go on over the lines
/// below it); a blank line or a `#` comment ends one. Names with spaces go
/// in double quotes. Pure — the language and the answers read.
///
///     INFO                                   the worker: version, commit, Kafka cluster
///     CONNECTORS                             every connector: type, state, tasks running, the first error
///     STATUS <connector>                     its state and each task's, with the error's trace
///     CONFIG <connector>                     its config, secret-looking values masked
///     PLUGINS                                the connector plugins installed
///     CREATE <connector> {config}            or CREATE {"name": …, "config": {…}}
///     UPDATE <connector> {config}            these keys laid over its config (a null removes one)
///     REPLACE <connector> {config}           its whole config replaced
///     DIFF UPDATE … · DIFF REPLACE …         what it would change, nothing written
///     PAUSE <connector> · RESUME <connector>
///     RESTART <connector> [FAILED | TASK n]  it and its tasks (only the failed ones), or one task
///     DELETE <connector>                     asked with its name typed
///
/// Every verb from CREATE down writes: refused on a read-only connection,
/// asked of an agent as a write is. UPDATE merges: the driver reads the
/// connector's config (unmasked, never shown), lays the keys given over it
/// — a key given `null` is taken out — and PUTs the result; REPLACE PUTs
/// the config given as the whole of it. Both are asked with what changes,
/// key by key (`preview`: their DIFF, old → new, secrets masked). A config
/// with a masked value in it (`••••••`, as CONFIG shows a secret) is
/// refused before it is sent — written back, it would set the secret to
/// the dots; an UPDATE's only for the keys it sends.
package enum ConnectText: KindConsoleText {
    package enum Command: Equatable, Sendable {
        case info
        case connectors
        case status(String)
        case config(String)
        case plugins
        case create(name: String, config: [String: String])
        /// `set` laid over the connector's config, `remove` taken out of it.
        case update(name: String, set: [String: String], remove: [String])
        /// The whole config replaced.
        case replace(name: String, config: [String: String])
        /// What an UPDATE or a REPLACE would change, key by key — read, never written.
        indirect case diff(Command)
        case pause(String)
        case resume(String)
        /// `task` one task; else the connector and its tasks, `onlyFailed` only those failed.
        case restart(String, task: Int?, onlyFailed: Bool)
        case delete(String)

        /// It changes the cluster: refused on a read-only connection, asked of an agent.
        package var writes: Bool {
            switch self {
            case .info, .connectors, .status, .config, .plugins, .diff: false
            default: true
            }
        }

        /// An UPDATE or a REPLACE: asked with its DIFF.
        package var isConfigWrite: Bool {
            switch self {
            case .update, .replace: true
            default: false
            }
        }

        package var connector: String? {
            switch self {
            case .info, .connectors, .plugins: nil
            case .status(let name), .config(let name), .pause(let name), .resume(let name), .delete(let name): name
            case .create(let name, _), .replace(let name, _): name
            case .update(let name, _, _): name
            case .restart(let name, _, _): name
            case .diff(let command): command.connector
            }
        }
    }

    package static let terminator = ""
    package static let completesSQL = false
    /// The tree's folders.
    package static let connectorsSchema = "connectors"
    package static let pluginsSchema = "plugins"

    package static let commands: Set<String> = [
        "INFO", "CONNECTORS", "STATUS", "CONFIG", "PLUGINS", "CREATE", "UPDATE", "REPLACE", "DIFF", "PAUSE", "RESUME", "RESTART",
        "DELETE",
    ]

    package static let help = """
        # Kafka Connect — a command a line; a config's JSON may go on below it. # starts a comment.
        #   INFO                                   the worker: version, commit, Kafka cluster
        #   CONNECTORS                             every connector: type, state, tasks running, the first error
        #   STATUS <connector>                     its state and each task's, with the error's trace
        #   CONFIG <connector>                     its config (secret-looking values masked)
        #   PLUGINS                                the connector plugins installed
        #   CREATE <connector> {"connector.class": "…", …}   or CREATE {"name": "…", "config": {…}}
        #   UPDATE <connector> {…}                 these keys laid over its config; "key": null removes one
        #   REPLACE <connector> {…}                its whole config replaced — a key left out goes back to its default
        #   DIFF UPDATE … / DIFF REPLACE …         what it would change, old → new — nothing written
        #   PAUSE <connector>   RESUME <connector>
        #   RESTART <connector> [FAILED | TASK n]  it and its tasks (only the failed ones), or one task
        #   DELETE <connector>                     asked with its name typed

        """

    /// A secret as CONFIG shows it.
    package static let masked = Secrets.mask("x")

    // MARK: Statements

    package static func statements(in text: String) -> [NSRange] {
        let ns = text as NSString
        var ranges: [NSRange] = []
        var current: NSRange?
        func end() {
            if let range = current, range.length > 0 { ranges.append(range) }
            current = nil
        }
        var at = 0
        while at < ns.length {
            let lineRange = ns.lineRange(for: NSRange(location: at, length: 0))
            at = NSMaxRange(lineRange)
            let content = trimmed(lineRange, in: ns)
            guard content.length > 0 else {
                end()
                continue
            }
            let line = ns.substring(with: content)
            if line.hasPrefix("#") {
                end()
                continue
            }
            let word = line.prefix { !$0.isWhitespace && $0 != "{" }.uppercased()
            if commands.contains(word) {
                end()
                current = content
            } else if let started = current {
                current = NSRange(location: started.location, length: NSMaxRange(content) - started.location)
            } else {
                current = content
            }
        }
        end()
        return ranges
    }

    private static func trimmed(_ range: NSRange, in ns: NSString) -> NSRange {
        var start = range.location
        var end = NSMaxRange(range)
        func isSpace(_ i: Int) -> Bool { Unicode.Scalar(ns.character(at: i)).map(CharacterSet.whitespacesAndNewlines.contains) ?? false }
        while start < end, isSpace(start) { start += 1 }
        while end > start, isSpace(end - 1) { end -= 1 }
        return NSRange(location: start, length: end - start)
    }

    // MARK: Parsing

    package struct Problem: Error, Equatable {
        package let message: String
    }

    package static func parse(_ statement: String) throws -> Command {
        let text = statement.trimmingCharacters(in: .whitespacesAndNewlines)
        var rest = Substring(text)
        rest = rest.drop { $0.isWhitespace }
        let first = rest.prefix { !$0.isWhitespace && $0 != "{" }
        guard !first.isEmpty else { throw Problem(message: "No command.") }
        rest = rest.dropFirst(first.count)
        let verb = first.uppercased()
        func nothingMore(_ usage: String) throws {
            guard rest.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { throw Problem(message: usage) }
        }
        func name(_ usage: String) throws -> String {
            guard let name = try token(&rest), !name.isEmpty else { throw Problem(message: usage) }
            return name
        }
        switch verb {
        case "INFO":
            try nothingMore("INFO takes nothing more.")
            return .info
        case "CONNECTORS":
            try nothingMore("CONNECTORS takes nothing more.")
            return .connectors
        case "PLUGINS":
            try nothingMore("PLUGINS takes nothing more.")
            return .plugins
        case "STATUS", "CONFIG", "PAUSE", "RESUME", "DELETE":
            let usage = "\(verb) takes a connector: \(verb) orders-sink"
            let connector = try name(usage)
            try nothingMore(usage)
            switch verb {
            case "STATUS": return .status(connector)
            case "CONFIG": return .config(connector)
            case "PAUSE": return .pause(connector)
            case "RESUME": return .resume(connector)
            default: return .delete(connector)
            }
        case "RESTART":
            let usage = "RESTART takes a connector, then FAILED or TASK n: RESTART orders-sink TASK 0"
            let connector = try name(usage)
            guard let next = word(&rest) else { return .restart(connector, task: nil, onlyFailed: false) }
            switch next.uppercased() {
            case "FAILED":
                try nothingMore(usage)
                return .restart(connector, task: nil, onlyFailed: true)
            case "TASK":
                guard let n = word(&rest), let task = Int(n), task >= 0 else { throw Problem(message: usage) }
                try nothingMore(usage)
                return .restart(connector, task: task, onlyFailed: false)
            default:
                throw Problem(message: usage)
            }
        case "CREATE":
            rest = rest.drop { $0.isWhitespace }
            if rest.first == "{" {
                let object = try jsonObject(rest, usage: "CREATE's JSON is {\"name\": …, \"config\": {…}}")
                guard let name = object["name"] as? String, !name.isEmpty, let config = object["config"] as? [String: Any] else {
                    throw Problem(message: "CREATE's JSON needs a \"name\" and a \"config\" object — or CREATE <connector> {config}.")
                }
                return .create(name: name, config: try strings(config))
            }
            let connector = try name("CREATE takes a connector and its config: CREATE orders-sink {\"connector.class\": \"…\"}")
            let object = try jsonObject(rest, usage: "CREATE \(connector) takes its config as a JSON object.")
            // The config may come wrapped, as GET /connectors/<name> answers.
            let config = (object["config"] as? [String: Any]).flatMap { object.count <= 2 ? $0 : nil } ?? object
            return .create(name: connector, config: try strings(config))
        case "UPDATE":
            let connector = try name("UPDATE takes a connector and the keys to change: UPDATE orders-sink {\"tasks.max\": \"2\"}")
            let object = try jsonObject(rest, usage: "UPDATE \(connector) takes the keys to change as a JSON object.")
            let remove = object.keys.filter { object[$0] is NSNull }.sorted()
            let set = try strings(object.filter { !($0.value is NSNull) })
            guard !set.isEmpty || !remove.isEmpty else { throw Problem(message: "UPDATE \(connector) {} changes nothing.") }
            return .update(name: connector, set: set, remove: remove)
        case "REPLACE":
            let connector = try name("REPLACE takes a connector and its whole config: REPLACE orders-sink {\"connector.class\": \"…\"}")
            let object = try jsonObject(rest, usage: "REPLACE \(connector) takes its whole config as a JSON object.")
            return .replace(name: connector, config: try strings(object))
        case "DIFF":
            let inner = try parse(String(rest))
            switch inner {
            case .update, .replace: return .diff(inner)
            default: throw Problem(message: "DIFF takes an UPDATE or a REPLACE: DIFF UPDATE orders-sink {\"tasks.max\": \"2\"}")
            }
        default:
            throw Problem(
                message:
                    "Kafka Connect's console takes INFO, CONNECTORS, STATUS, CONFIG, PLUGINS, CREATE, UPDATE, REPLACE, DIFF, PAUSE, RESUME, RESTART or DELETE — not \(first)."
            )
        }
    }

    private static func jsonObject(_ text: Substring, usage: String) throws -> [String: Any] {
        let body = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty else { throw Problem(message: usage) }
        guard let object = try? JSONSerialization.jsonObject(with: Data(body.utf8)) as? [String: Any] else {
            throw Problem(message: "That isn't a JSON object — \(usage)")
        }
        return object
    }

    /// A config's values as Connect keeps them: strings (a number or a
    /// boolean written bare said as text). One still masked is refused.
    private static func strings(_ object: [String: Any]) throws -> [String: String] {
        var out: [String: String] = [:]
        for (key, value) in object {
            guard let text = HTTPDriverTransport.text(value) else { continue }
            if value is [Any] || value is [String: Any] {
                throw Problem(message: "\(key)'s value is \(value is [Any] ? "a list" : "an object") — Connect's config values are text.")
            }
            out[key] = text
        }
        if let key = out.keys.sorted().first(where: { out[$0]?.contains(masked) == true }) {
            throw Problem(
                message: "\(key) is still masked (\(masked)) — CONFIG hides secrets; write the real value (or a ${provider:path:key} reference) instead.")
        }
        return out
    }

    /// The next whitespace-separated word.
    private static func word(_ rest: inout Substring) -> String? {
        rest = rest.drop { $0.isWhitespace }
        let word = rest.prefix { !$0.isWhitespace }
        guard !word.isEmpty else { return nil }
        rest = rest.dropFirst(word.count)
        return String(word)
    }

    /// The next name: a word (up to a `{`), or a `"double-quoted"` one.
    private static func token(_ rest: inout Substring) throws -> String? {
        rest = rest.drop { $0 == " " || $0 == "\t" }
        guard let first = rest.first, first != "\n", first != "{" else { return nil }
        guard first == "\"" else {
            let word = rest.prefix { !$0.isWhitespace && $0 != "{" }
            rest = rest.dropFirst(word.count)
            return String(word)
        }
        var out = ""
        var index = rest.index(after: rest.startIndex)
        var escaped = false
        while index < rest.endIndex {
            let c = rest[index]
            if escaped {
                out.append(c)
                escaped = false
            } else if c == "\\" {
                escaped = true
            } else if c == "\"" {
                rest = rest[rest.index(after: index)...]
                return out
            } else {
                out.append(c)
            }
            index = rest.index(after: index)
        }
        throw Problem(message: "A quote isn't closed.")
    }

    /// A name as the console writes it: quoted when it has to be.
    package static func quoted(_ name: String) -> String {
        guard name.isEmpty || name.unicodeScalars.contains(where: { $0.properties.isWhitespace || $0 == "\"" || $0 == "{" }) else { return name }
        return "\"" + name.replacingOccurrences(of: "\\", with: "\\\\", options: .literal).replacingOccurrences(of: "\"", with: "\\\"", options: .literal) + "\""
    }

    /// A command as the console writes it — the tree's menus' statements.
    package static func statement(_ command: Command) -> String {
        switch command {
        case .info: "INFO"
        case .connectors: "CONNECTORS"
        case .plugins: "PLUGINS"
        case .status(let name): "STATUS \(quoted(name))"
        case .config(let name): "CONFIG \(quoted(name))"
        case .pause(let name): "PAUSE \(quoted(name))"
        case .resume(let name): "RESUME \(quoted(name))"
        case .delete(let name): "DELETE \(quoted(name))"
        case .restart(let name, let task, let onlyFailed):
            "RESTART \(quoted(name))" + (task.map { " TASK \($0)" } ?? (onlyFailed ? " FAILED" : ""))
        case .create(let name, let config): "CREATE \(quoted(name)) \(json(config))"
        case .update(let name, let set, let remove):
            "UPDATE \(quoted(name)) \(json(set.mapValues { $0 as Any }.merging(remove.map { ($0, NSNull() as Any) }) { a, _ in a }))"
        case .replace(let name, let config): "REPLACE \(quoted(name)) \(json(config))"
        case .diff(let command): "DIFF " + statement(command)
        }
    }

    private static func json(_ config: [String: Any]) -> String {
        let data = try? JSONSerialization.data(withJSONObject: config, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
        return data.map { String(decoding: $0, as: UTF8.self) } ?? "{}"
    }

    // MARK: What a statement does

    package static func verb(of statement: String) -> String {
        statement.trimmingCharacters(in: .whitespacesAndNewlines).prefix { !$0.isWhitespace && $0 != "{" }.uppercased()
    }

    package static func onlyReads(_ statement: String) -> Bool {
        guard let command = try? parse(statement) else { return false }
        return !command.writes
    }

    /// The reads are what an agent may run unasked: the config it reads is masked already.
    package static func agentReads(_ statement: String) -> Bool { onlyReads(statement) }

    package static func danger(of statement: String) -> String? {
        switch try? parse(statement) {
        case .delete(let name):
            "DELETE removes the connector “\(name)” and stops its tasks — its config is gone; what it wrote and its offsets stay in the cluster."
        case .update(let name, _, _):
            "UPDATE lays these keys over “\(name)”'s config, as it is when it runs, and restarts its tasks."
        case .replace(let name, _):
            "REPLACE replaces “\(name)”'s whole config — a key left out goes back to its default — and restarts its tasks."
        default: nil
        }
    }

    /// An UPDATE or a REPLACE is asked with its DIFF: each key's old → new.
    package static func preview(of statement: String) -> String? {
        switch try? parse(statement) {
        case let command? where command.isConfigWrite: self.statement(.diff(command))
        default: nil
        }
    }

    /// A DIFF's answer as the question shows it: a line a key, the first 50.
    package static func previewText(_ result: QueryResult) -> String {
        guard result.columns == ["key", "old", "new"] else { return result.message ?? "" }
        guard !result.rows.isEmpty else { return result.message ?? "Nothing changes." }
        let lines = result.rows.prefix(50).map { row in
            "\(row[0] ?? ""): \(row[1] ?? "(not set)") → \(row[2] ?? "(removed — back to its default)")"
        }
        let more = result.rows.count > 50 ? ["… and \(result.rows.count - 50) keys more"] : []
        return ([result.message].compactMap { $0 } + lines + more).joined(separator: "\n")
    }

    package static func previewNote(of statement: String) -> String? {
        switch try? parse(statement) {
        case .update?: "Its config is read again when it runs, and these keys laid over it as it is then."
        case .replace?: "The whole config is replaced with the one given."
        default: nil
        }
    }

    // MARK: Changing a config

    /// An UPDATE's config: `set` laid over `current`, `remove` taken out. Pure.
    package static func merged(_ current: [String: String], set: [String: String], remove: [String]) -> [String: String] {
        var out = current
        for key in remove { out[key] = nil }
        out.merge(set) { _, new in new }
        return out
    }

    /// What goes from `old` to `new`, a row a key that changes — key, old,
    /// new (nil: not set, or removed), each value masked as CONFIG shows
    /// it; a secret that changes said so, since both sides show the dots.
    package static func changes(from old: [String: String], to new: [String: String], connector: String) -> QueryResult {
        let keys = Set(old.keys).union(new.keys).filter { old[$0] != new[$0] }.sorted()
        let rows = keys.map { key -> [String?] in
            let before = old[key].map { shown(key, $0) }
            var after = new[key].map { shown(key, $0) }
            if let before, let shownAfter = after, before == shownAfter { after = shownAfter + " (a secret — changed)" }
            return [key, before, after]
        }
        let message =
            keys.isEmpty
            ? "Nothing changes in \(connector)'s config."
            : "\(keys.count) key\(keys.count == 1 ? "" : "s") of \(connector)'s config change\(keys.count == 1 ? "s" : ""):"
        return QueryResult(columns: ["key", "old", "new"], types: ["string", "string", "string"], rows: rows, message: message)
    }

    /// A connector's delete is confirmed by typing its name — in the console, the tree's menu and an agent's ask alike.
    package static func typedName(of statement: String) -> String? {
        guard case .delete(let name)? = try? parse(statement) else { return nil }
        return name
    }

    package static func subject(of statement: String) -> String? {
        (try? parse(statement))?.connector
    }

    /// What the panel's "Select Top" runs: a connector's status.
    package static func browse(_ table: CatalogTable) -> String? {
        table.schema == connectorsSchema ? statement(.status(table.name)) : nil
    }

    // MARK: Answers

    /// A config value as an answer shows it: a secret-looking key's
    /// masked (unless it is a `${provider:…}` reference, which names where
    /// the secret is, not the secret), a URL's password masked.
    package static func shown(_ key: String, _ value: String) -> String {
        let secret = Secrets.isSecretColumn(key) || key.lowercased().hasSuffix("jaas.config")
        if secret { return value.hasPrefix("${") && value.hasSuffix("}") ? value : Secrets.mask(value) }
        return Secrets.maskURL(value)
    }

    /// An error's trace, its URLs' passwords taken out.
    package static func trace(_ text: String?) -> String? {
        text.map(Secrets.maskURLs)
    }

    private static func object(_ data: Data) throws -> Any {
        do {
            return try JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
        } catch {
            throw Problem(message: "Kafka Connect's answer wasn't JSON: \(String(decoding: data.prefix(200), as: UTF8.self))")
        }
    }

    /// GET /: the worker's version, commit and Kafka cluster.
    package static func info(_ data: Data) throws -> QueryResult {
        guard let info = try object(data) as? [String: Any] else { throw Problem(message: "Kafka Connect's / answered no object.") }
        let keys = ["version", "commit", "kafka_cluster_id"]
        return QueryResult(
            columns: ["key", "value"], types: ["string", "string"],
            rows: keys.compactMap { key in info[key].map { [key, HTTPDriverTransport.text($0)] } })
    }

    /// One connector's state, from `GET /connectors?expand=status&expand=info`'s entry.
    package struct Connector: Equatable, Sendable {
        package var name: String
        package var type: String?
        package var state: String?
        package var worker: String?
        package var connectorClass: String?
        package var tasks: [Task]
        package var trace: String?

        package struct Task: Equatable, Sendable {
            package var id: Int
            package var state: String
            package var worker: String?
            package var trace: String?
        }

        package var running: Int { tasks.filter { $0.state == "RUNNING" }.count }
        /// The first failure: the connector's own, else a task's — its first line.
        package var firstError: String? {
            let trace = self.trace ?? tasks.first(where: { $0.trace != nil })?.trace
            return trace?.split(separator: "\n").first.map(String.init)
        }
        /// What the tree says beside it.
        package var detail: String {
            var out = state ?? "UNKNOWN"
            if !tasks.isEmpty { out += " · \(running)/\(tasks.count) tasks" }
            if let type { out = type + " · " + out }
            return out
        }
    }

    package static func connector(name: String, status: [String: Any]?, info: [String: Any]?) -> Connector {
        let own = status?["connector"] as? [String: Any]
        let tasks = (status?["tasks"] as? [[String: Any]] ?? []).compactMap { task -> Connector.Task? in
            guard let id = (task["id"] as? NSNumber)?.intValue else { return nil }
            return Connector.Task(
                id: id, state: task["state"] as? String ?? "UNKNOWN", worker: task["worker_id"] as? String, trace: trace(task["trace"] as? String))
        }
        let config = info?["config"] as? [String: Any]
        return Connector(
            name: name, type: (status?["type"] ?? info?["type"]) as? String, state: own?["state"] as? String, worker: own?["worker_id"] as? String,
            connectorClass: config?["connector.class"] as? String, tasks: tasks.sorted { $0.id < $1.id }, trace: trace(own?["trace"] as? String))
    }

    /// `GET /connectors?expand=status[&expand=info]`: every connector, by name.
    /// A worker before 2.3 answers names alone: those come back with no state.
    package static func connectors(_ data: Data) throws -> [Connector] {
        let answer = try object(data)
        if let names = answer as? [String] { return names.sorted().map { Connector(name: $0, tasks: []) } }
        guard let byName = answer as? [String: Any] else { throw Problem(message: "Kafka Connect's /connectors answered no object.") }
        return byName.keys.sorted().map { name in
            let entry = byName[name] as? [String: Any]
            return connector(name: name, status: entry?["status"] as? [String: Any], info: entry?["info"] as? [String: Any])
        }
    }

    package static func connectorRows(_ connectors: [Connector]) -> QueryResult {
        QueryResult(
            columns: ["connector", "type", "state", "tasks running", "worker", "class", "error"],
            types: ["string", "string", "string", "string", "string", "string", "string"],
            rows: connectors.map { c in
                [c.name, c.type, c.state, c.tasks.isEmpty ? "0" : "\(c.running)/\(c.tasks.count)", c.worker, c.connectorClass, c.firstError]
            })
    }

    /// GET /connectors/<name>/status: the connector, then each task — its whole trace.
    package static func status(_ data: Data) throws -> QueryResult {
        guard let status = try object(data) as? [String: Any], let name = status["name"] as? String else {
            throw Problem(message: "Kafka Connect's status answered no connector.")
        }
        let c = connector(name: name, status: status, info: nil)
        var rows: [[String?]] = [["connector", c.state, c.worker, c.trace]]
        rows += c.tasks.map { ["task \($0.id)", $0.state, $0.worker, $0.trace] }
        let failed = ([c.trace] + c.tasks.map(\.trace)).compactMap { $0 }.count
        return QueryResult(
            columns: ["of", "state", "worker", "trace"], types: ["string", "string", "string", "string"], rows: rows,
            message: "\(name)\(c.type.map { " (\($0))" } ?? ""): \(c.state ?? "UNKNOWN"), \(c.running) of \(c.tasks.count) tasks running"
                + (failed > 0 ? " — \(failed) failed; RESTART \(quoted(name)) FAILED restarts those." : "."))
    }

    /// A connector Connect has but no status yet: it is starting.
    package static func starting(_ name: String) -> QueryResult {
        QueryResult(
            columns: ["of", "state", "worker", "trace"], types: ["string", "string", "string", "string"], rows: [["connector", "STARTING", nil, nil]],
            message: "\(name) has no status yet — it is starting; STATUS \(quoted(name)) again in a moment.")
    }

    /// GET /connectors/<name>/config: key and value, sorted, secrets masked.
    package static func config(_ data: Data) throws -> QueryResult {
        guard let config = try object(data) as? [String: Any] else { throw Problem(message: "Kafka Connect's config answered no object.") }
        let rows = config.keys.sorted().map { key -> [String?] in [key, HTTPDriverTransport.text(config[key]).map { shown(key, $0) }] }
        let hidden = rows.filter { $0[1] == masked }.count
        return QueryResult(
            columns: ["key", "value"], types: ["string", "string"], rows: rows,
            message: hidden > 0 ? "\(hidden) secret-looking value\(hidden == 1 ? "" : "s") masked." : nil)
    }

    /// GET /connector-plugins.
    package static func plugins(_ data: Data) throws -> QueryResult {
        guard let list = try object(data) as? [[String: Any]] else { throw Problem(message: "Kafka Connect's plugins answered no list.") }
        let rows = list.map { p -> [String?] in [p["class"] as? String, p["type"] as? String, HTTPDriverTransport.text(p["version"])] }
            .sorted { ($0[0] ?? "") < ($1[0] ?? "") }
        return QueryResult(columns: ["class", "type", "version"], types: ["string", "string", "string"], rows: rows)
    }

    /// The tree's plugin: its class's last part, its type and version beside it.
    package static func pluginTables(_ data: Data) throws -> [CatalogTable] {
        try plugins(data).rows.compactMap { row in
            guard let name = row[0] ?? nil else { return nil }
            return CatalogTable(schema: pluginsSchema, name: name, detail: [row[1] ?? nil, row[2] ?? nil].compactMap { $0 }.joined(separator: " · "))
        }
    }

    /// What Connect said when it refused: its `message`, else the text.
    package static func said(_ data: Data, status: Int) -> String {
        HTTPDriverTransport.said(data, status: status, kind: .kafkaConnect)
    }
}
