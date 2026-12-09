import Foundation

/// One name the domains' proxy answers (`DockerDomainProxy`): a host under
/// `.localhost` and where its requests go — a container's published port on
/// this Mac.
package struct DockerDomainRoute: Equatable, Hashable, Sendable {
    /// `web.feature-x.localhost`: lower case, no port, no trailing dot.
    package var host: String
    /// Where the published port is reached: `127.0.0.1` unless it is bound
    /// to another address of this Mac.
    package var address: String
    package var port: Int
    /// The container it goes to.
    package var container: String
    package var containerName: String
    /// The port inside the container, for what an agent is told.
    package var containerPort: Int

    package init(host: String, address: String = "127.0.0.1", port: Int, container: String, containerName: String, containerPort: Int) {
        self.host = host
        self.address = address
        self.port = port
        self.container = container
        self.containerName = containerName
        self.containerPort = containerPort
    }
}

/// The names Overterm gives containers (Settings ▸ Docker ▸ Domains):
/// `<service>.<checkout>.localhost` for a compose service, the checkout
/// being the folder its project runs from; `<container>.localhost` for one
/// in no project. `*.localhost` is loopback by RFC 6761: macOS resolves it
/// to ::1 and 127.0.0.1 without /etc/hosts, and Chrome and Firefox
/// resolve it themselves. Pure.
package enum DockerDomainNames {
    /// The suffix every name ends with.
    package static let suffix = "localhost"

    /// A DNS label from any text: lower case ASCII letters, digits and
    /// single hyphens, none at either end, at most 63 characters (RFC 1035).
    /// Nil when nothing is left.
    package static func label(_ text: String) -> String? {
        var result = ""
        for scalar in text.lowercased().unicodeScalars {
            let plain = scalar.isASCII && (("a"..."z").contains(scalar) || ("0"..."9").contains(scalar))
            if plain {
                result.unicodeScalars.append(scalar)
            } else if !result.isEmpty, !result.hasSuffix("-") {
                result.append("-")
            }
        }
        if result.count > 63 { result = String(result.prefix(63)) }
        while result.hasSuffix("-") { result.removeLast() }
        return result.isEmpty ? nil : result
    }

    /// A label with a number after it — `web-2` — still at most 63.
    package static func numbered(_ label: String, _ number: Int) -> String {
        let tail = "-\(number)"
        var head = String(label.prefix(63 - tail.count))
        while head.hasSuffix("-") { head.removeLast() }
        return head + tail
    }

    /// What a checkout is called before claims: its folder's name, else
    /// the project's.
    package static func checkoutLabel(folder: String?, project: String) -> String {
        if let folder, let label = label((folder as NSString).lastPathComponent) { return label }
        return label(project) ?? "project"
    }

    /// Each checkout folder's label, stable across launches: a folder keeps
    /// the label it was given (`claims`, by folder), a new one takes its
    /// own name while no other folder holds it, else the name and the first
    /// free number from 2. Returns the labels of `folders` and the claims to
    /// keep: the old ones and the new — pruning folders that are gone is
    /// the store's.
    package static func assign(_ folders: [(folder: String, label: String)], claims: [String: String]) -> (labels: [String: String], claims: [String: String]) {
        var claims = claims
        var held = Set(claims.values)
        var labels: [String: String] = [:]
        // In a fixed order, so two new folders of one name get the same
        // numbers whichever is listed first.
        for (folder, wanted) in folders.sorted(by: { $0.folder < $1.folder }) {
            if let kept = claims[folder] {
                labels[folder] = kept
                continue
            }
            var label = wanted
            var number = 2
            while held.contains(label) {
                label = numbered(wanted, number)
                number += 1
            }
            claims[folder] = label
            held.insert(label)
            labels[folder] = label
        }
        return (labels, claims)
    }

    /// The published port a container's name goes to, nil when none looks
    /// like HTTP: TCP only, a database's or a broker's port never, nor one
    /// serving TLS itself (443, 8443 inside) — the proxy speaks plain HTTP
    /// to it. A common web port inside first, else the lowest.
    package static func webPort(_ ports: [PublishedPort]) -> PublishedPort? {
        let candidates = ports.filter { $0.proto == "tcp" && !notHTTP.contains($0.containerPort) }
        for port in preferred {
            if let found = candidates.first(where: { $0.containerPort == port }) { return found }
        }
        return candidates.min { ($0.containerPort, $0.hostPort) < ($1.containerPort, $1.hostPort) }
    }

    /// Ports inside a container that speak something other than HTTP.
    package static let notHTTP: Set<Int> = [
        21, 22, 25, 53, 110, 143, 443, 465, 587, 993, 995, 1433, 1521, 2181, 3306, 4222, 5432, 5672, 6379, 6380, 7000, 7001, 7687, 8443, 9042, 9092,
        9093, 11211, 26257, 27017, 27018, 28015,
    ]
    /// Web servers' usual ports, in the order one is picked.
    package static let preferred = [80, 8080, 3000, 8000, 5173, 4200, 5000, 8081, 8888, 9000, 4000, 3001, 1313, 4321]

    /// Where the proxy reaches a published port: its own address when it
    /// is bound to one of this Mac's, else IPv4's loopback.
    package static func upstreamAddress(_ port: PublishedPort) -> String {
        guard let ip = port.hostIP else { return "127.0.0.1" }
        return ip
    }

    /// Every running container's name, from the model's projects and its
    /// loose containers. `checkouts`: each project folder's label
    /// (`assign`). A service with replicas goes to its first; a one-off
    /// gets none; two projects run from one folder with a service of the
    /// same name: the first by project name keeps it, the other's is
    /// `<service>-<project>`.
    package static func routes(projects: [ComposeProject], loose: [ContainerSummary], checkouts: [String: String]) -> [DockerDomainRoute] {
        var routes: [DockerDomainRoute] = []
        var taken = Set<String>()
        func add(_ host: String, _ container: ContainerSummary, _ port: PublishedPort) {
            guard taken.insert(host).inserted else { return }
            routes.append(
                DockerDomainRoute(
                    host: host, address: upstreamAddress(port), port: port.hostPort, container: container.Id, containerName: container.name,
                    containerPort: port.containerPort))
        }
        for project in projects.sorted(by: { $0.name < $1.name }) where !project.planned {
            let checkout = checkouts[project.workingDir ?? ""] ?? checkoutLabel(folder: project.workingDir, project: project.name)
            for service in project.services {
                guard let serviceLabel = label(service.name),
                    let container = service.containers.first(where: { !$0.isOneOff && $0.state == .running }),
                    let port = webPort(PublishedPort.of(container.Ports ?? []))
                else { continue }
                var host = "\(serviceLabel).\(checkout).\(suffix)"
                if taken.contains(host), let projectLabel = label(project.name) {
                    host = "\(label("\(serviceLabel)-\(projectLabel)") ?? serviceLabel).\(checkout).\(suffix)"
                }
                add(host, container, port)
            }
        }
        for container in loose.sorted(by: { $0.name < $1.name }) where container.state == .running && !container.isHelper {
            guard let name = label(container.name), let port = webPort(PublishedPort.of(container.Ports ?? [])) else { continue }
            var host = "\(name).\(suffix)"
            var number = 2
            while taken.contains(host) {
                host = "\(numbered(name, number)).\(suffix)"
                number += 1
            }
            add(host, container, port)
        }
        return routes
    }

    /// A Host header's or SNI's name as the routes key it: lower case, its
    /// port and a trailing dot gone. Nil for an IP literal or nothing.
    package static func hostKey(_ header: String) -> String? {
        var host = header.trimmingCharacters(in: .whitespaces).lowercased()
        if host.hasPrefix("[") { return nil }
        if let colon = host.lastIndex(of: ":") { host = String(host[..<colon]) }
        while host.hasSuffix(".") { host.removeLast() }
        return host.isEmpty ? nil : host
    }

    /// Whether a name is one the proxy may mint a certificate for: under
    /// `.localhost`, made of DNS labels.
    package static func isLocalName(_ host: String) -> Bool {
        let labels = host.split(separator: ".", omittingEmptySubsequences: false)
        guard labels.count >= 2, labels.last == Substring(suffix), host.count <= 253 else { return false }
        return labels.allSatisfy { part in
            !part.isEmpty && part.count <= 63 && !part.hasPrefix("-") && !part.hasSuffix("-")
                && part.unicodeScalars.allSatisfy { ("a"..."z").contains($0) || ("0"..."9").contains($0) || $0 == "-" }
        }
    }
}

/// The checkouts' labels, kept so a name doesn't change when another
/// checkout of the same folder name comes or goes: `Docker/domain-names.json`
/// in Overterm's support folder (`AppEnvironment`), by folder. Only labels
/// and folders — nothing of a container's.
@MainActor
package final class DockerDomainNameStore {
    package let file: URL
    package private(set) var claims: [String: String]

    package init(file: URL = AppEnvironment.supportDirectory.appendingPathComponent("Docker", isDirectory: true).appendingPathComponent("domain-names.json")) {
        self.file = file
        claims = (try? JSONDecoder().decode([String: String].self, from: Data(contentsOf: file))) ?? [:]
    }

    /// The folders' labels, new claims written.
    package func labels(_ folders: [(folder: String, label: String)]) -> [String: String] {
        let (labels, next) = DockerDomainNames.assign(folders, claims: claims)
        if next != claims {
            claims = next
            save()
        }
        return labels
    }

    /// The claims of folders that are gone (a worktree removed): once a
    /// launch, as `ComposePortStore.prune`.
    package func prune() {
        let kept = claims.filter { FileManager.default.fileExists(atPath: $0.key) }
        guard kept != claims else { return }
        claims = kept
        save()
    }

    private func save() {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? encoder.encode(claims).write(to: file, options: .atomic)
    }
}
