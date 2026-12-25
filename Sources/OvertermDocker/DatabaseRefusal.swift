import Foundation

/// Where a server listens inside its container, as it was started.
package enum DatabasePort {
    /// The flags each kind's server takes its port by.
    private static func flags(_ kind: DatabaseKind) -> [String] {
        switch kind {
        case .postgres: ["-p", "--port"]
        case .mysql, .mariadb: ["-P", "--port"]
        case .redis, .mongodb: ["--port"]
        case .prometheus: ["--web.listen-address"]
        case .s3: ["--address"]
        default: []
        }
    }

    /// The port its command names — `-p 5433`, `--port=5433`,
    /// `-c port=5433`, `--address :9100`, within `sh -c "…"` too — or nil.
    package static func started(_ kind: DatabaseKind, _ command: [String]) -> Int? {
        let words = command.flatMap { $0.split(whereSeparator: \.isWhitespace).map(String.init) }
        var found: Int?
        for (index, word) in words.enumerated() {
            for flag in flags(kind) {
                if word == flag, index + 1 < words.count {
                    found = number(words[index + 1]) ?? found
                } else if word.hasPrefix(flag + "=") {
                    found = number(String(word.dropFirst(flag.count + 1))) ?? found
                }
            }
            if kind == .postgres, word.hasPrefix("port=") || word.hasPrefix("-cport=") {
                found = word.split(separator: "=").last.flatMap { number(String($0)) } ?? found
            }
        }
        return found
    }

    /// `5433`, `:9100`, `0.0.0.0:9090` → its port.
    private static func number(_ text: String) -> Int? {
        text.split(separator: ":").last.flatMap { Int($0) }.flatMap { (1...65_535).contains($0) ? $0 : nil }
    }

    /// What a port a database's image serves besides the client's speaks,
    /// and what the client speaks instead.
    package static func other(_ kind: DatabaseKind, _ port: Int) -> String? {
        switch (kind, port) {
        case (.clickhouse, 9000), (.clickhouse, 9440): "\(port) is its native protocol's, and Overterm speaks its HTTP."
        case (.neo4j, 7687): "7687 is Bolt's, and Overterm speaks its HTTP API."
        case (.rabbitmq, 5672), (.rabbitmq, 5671): "\(port) is AMQP's, and Overterm speaks its management API."
        case (.mysql, 33060): "33060 is its X Protocol's."
        case (.s3, 9001): "9001 is its console's, a web page."
        default: nil
        }
    }
}

extension DockerDatabaseGuess {
    /// Why a container gives no connection. Each is one sentence that
    /// names the container and what to do (`said`), with the steps the
    /// page can take itself (`steps`).
    package enum Refusal: Error, Equatable {
        /// No kind the panel speaks — `client`, one it has a client for all
        /// the same (Cassandra, SQL Server).
        case notADatabase(DockerClient.Kind?)
        case notRunning(ContainerState)
        /// Its port inside isn't published; `instead`: those that are.
        case notPublished(DatabaseKind, port: Int, instead: [Int])
        /// On a network that publishes no port: the host's, another
        /// container's, none.
        case network(String, DatabaseKind, port: Int)
        /// Published on a remote host's own loopback only.
        case hostLoopback(DatabaseKind, port: Int, host: String)
    }

    /// What can be done about it from where it is said.
    package enum Step: Equatable {
        case start, unpause
        /// Its own client, in the container.
        case client(DockerClient.Kind)
        /// A line for its service in the compose file, to the clipboard:
        /// that file is the repository's, and never written here.
        case copyPorts(String)

        package var title: String {
            switch self {
            case .start: "Start"
            case .unpause: "Unpause"
            case .client(let kind): "Open \(kind.program)"
            case .copyPorts: "Copy ports: Line"
            }
        }
    }
}

extension DockerDatabaseGuess.Refusal {
    /// The sentence. `place`: where a published port would be — this Mac,
    /// or a remote engine's host. `keys`: said on Docker's own page or
    /// panel, whose keys it may name.
    package func said(of container: ContainerSummary, client: DockerClient.Kind? = nil, place: String = "this Mac", keys: Bool = true) -> String {
        let name = container.name
        let inside = client.map { " Or press q: \($0.program) runs in the container itself." } ?? ""
        switch self {
        case .notADatabase(let other):
            let spoken = DockerDatabaseGuess.spoken.formatted(.list(type: .and).locale(Locale(identifier: "en_US")))
            let own = (container.state == .running ? other : nil).map { " \($0.program) opens in its container with q." } ?? ""
            return "\(name) isn't a database the Database client speaks.\(own) It knows a container of these by its image: \(spoken)."
        case .notRunning(.paused) where !keys: return "\(name) is paused, so its database doesn't answer."
        case .notRunning(.restarting) where !keys: return "\(name) keeps restarting, so its database can't be reached: its log says why."
        case .notRunning(.removing) where !keys: return "Docker is removing \(name)."
        case .notRunning where !keys: return "\(name) isn't running, so its database can't be reached."
        case .notRunning(.paused): return "\(name) is paused, so its database doesn't answer: unpause it (p), then open it again."
        case .notRunning(.restarting): return "\(name) keeps restarting, so its database can't be reached: its log says why (l)."
        case .notRunning(.removing): return "Docker is removing \(name)."
        case .notRunning: return "\(name) isn't running, so its database can't be reached: start it (s), then open it again."
        case .notPublished(let kind, let port, let instead):
            let title = DockerDatabaseGuess.title(kind)
            var said = "\(title) listens on \(port) in \(name), and that port isn't published on \(place)"
            if !instead.isEmpty { said += " — only \(instead.map(String.init).formatted(.list(type: .and).locale(Locale(identifier: "en_US")))) \(instead.count == 1 ? "is" : "are")" }
            said += "."
            if let other = instead.lazy.compactMap({ DatabasePort.other(kind, $0) }).first { said += " " + other.prefix(1).uppercased() + other.dropFirst() }
            // Only the images that have the plugin turned on answer there.
            if kind == .rabbitmq { said += " The official image has that API only with a -management tag." }
            if let line = Self.line(container, port: port, instead: instead) {
                let place = instead.isEmpty ? line : "\(line) under its ports:"
                said += " In its compose file, give the service \(container.composeService ?? "") \(place), then up again."
            } else {
                said += " Run it again with -p \(port):\(port)."
            }
            return said + inside
        case .network(let mode, let kind, let port):
            let title = DockerDatabaseGuess.title(kind)
            switch mode {
            case "host":
                return "\(name) is on the host's own network, where Docker publishes no port: connect to \(title) on the host's port \(port) with New Connection… in the Database panel.\(inside)"
            case "none": return "\(name) has no network, so its \(title) can't be reached from outside it.\(inside)"
            default: return "\(name) shares another container's network: \(title)'s port, \(port), is published by that container, not by this one.\(inside)"
            }
        case .hostLoopback(let kind, let port, let host):
            let how = kind.usesServer ? "publish it on every address, or reach the engine over ssh" : "publish it on every address"
            return "\(name) publishes \(DockerDatabaseGuess.title(kind)) only to \(host) itself (127.0.0.1:\(port) there), out of this Mac's reach: \(how).\(inside)"
        }
    }

    package func steps(for container: ContainerSummary, client: DockerClient.Kind? = nil) -> [DockerDatabaseGuess.Step] {
        let inside = client.map { [DockerDatabaseGuess.Step.client($0)] } ?? []
        switch self {
        case .notRunning(.paused): return [.unpause]
        case .notRunning(.exited), .notRunning(.created): return [.start]
        case .notRunning: return []
        case .notADatabase(let other): return other.map { container.state == .running ? [.client($0)] : [] } ?? []
        case .notPublished(_, let port, let instead):
            return inside + (Self.line(container, port: port, instead: instead).map { [.copyPorts($0)] } ?? [])
        case .network, .hostLoopback: return inside
        }
    }

    /// The compose file's line that publishes `port` — one more entry for
    /// a service with ports already; nil for a container that is no
    /// compose service.
    private static func line(_ container: ContainerSummary, port: Int, instead: [Int]) -> String? {
        guard container.composeProject != nil, container.composeService != nil, !container.isOneOff else { return nil }
        return instead.isEmpty ? "ports: [\"\(port):\(port)\"]" : "- \"\(port):\(port)\""
    }
}
