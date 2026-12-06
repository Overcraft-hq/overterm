import Foundation

/// The egress of an agent's container whose network is internet only or
/// allowed hosts only (docs/architecture.md, Agent containers, "The
/// network"; spike 6): a second container from the same image running
/// `egress.py`, on Docker's default bridge to go out and on the agent's
/// internal network as `egress`. It is the agent's HTTP(S) proxy — the name
/// checked against the mode, the address dialled checked public —, its one
/// forward to Overterm's bridge, and the task's ports published on the Mac
/// and forwarded to the agent's container. Pure: the network's and the
/// container's create bodies, and the config the script reads.
///
/// Why not tinyproxy (spike 6's): it checks the name only, and a public
/// name that resolves to 192.168.65.254 would reach this Mac's loopback
/// through the egress's own `host.docker.internal`; `egress.py` checks the
/// address it connects to, with Python's standard library, already in the
/// image.
package struct AgentEgressSpec: Equatable, Sendable {
    /// The agent's container's name; the egress's is `<name>-egress`.
    package var agent: String
    package var image: String
    package var mode: AgentContainerNetwork
    /// The task's port block: published here, forwarded to the agent.
    package var ports: [Int]
    /// `<agent-containers>/<name>/egress` on the host, mounted read-only:
    /// its `config.json` only.
    package var configFolder: String
    package var owner: String?

    package init(agent: String, image: String, mode: AgentContainerNetwork, ports: [Int] = [], configFolder: String, owner: String? = nil) {
        self.agent = agent
        self.image = image
        self.mode = mode
        self.ports = ports
        self.configFolder = configFolder
        self.owner = owner
    }

    package init(for spec: AgentContainerSpec, configFolder: String) {
        self.init(agent: spec.name, image: spec.image, mode: spec.network, ports: spec.ports, configFolder: configFolder, owner: spec.owner)
    }

    /// The label every part of an egress carries: the agent's container's name.
    package static let label = "overterm.agent-egress"
    /// Where the config folder is inside.
    package static let configMount = "/etc/overterm-egress"
    package static let script = "/usr/local/lib/overterm/egress.py"

    package var name: String { agent + "-egress" }
    package var network: String { AgentContainerSpec.internalNetwork(of: agent) }

    package var labels: [String: String] {
        var labels = [Self.label: agent]
        if let owner { labels[AgentContainerSpec.ownerLabel] = owner }
        return labels
    }

    /// Why it mustn't be made, or nil.
    package var refusal: String? {
        if !AgentContainerSpec.isName(name) { return "“\(name)” isn't a container name Docker takes." }
        if !mode.isPolicy { return "An open network has no egress." }
        if let bad = ports.first(where: { !(1...65535).contains($0) }) { return "\(bad) isn't a port." }
        if ports.contains(AgentContainerEgress.proxyPort) || ports.contains(AgentContainerEgress.bridgePort) {
            return "The port block holds the egress's own \(AgentContainerEgress.proxyPort) or \(AgentContainerEgress.bridgePort)."
        }
        guard configFolder.hasPrefix("/"), !configFolder.split(separator: "/").contains(where: { $0 == ".." }) else {
            return "“\(configFolder)” isn't a plain absolute path."
        }
        return nil
    }

    /// `POST /networks/create`: internal — no route out, Docker's DNS
    /// answering only its containers (spike 6).
    package func networkBody() throws -> Data {
        try JSONSerialization.data(
            withJSONObject: ["Name": network, "Driver": "bridge", "Internal": true, "CheckDuplicate": true, "Labels": labels] as [String: Any],
            options: [.sortedKeys])
    }

    /// `POST /containers/create`: on Docker's default bridge, the ports
    /// published on 127.0.0.1 at their own numbers, its config read-only,
    /// as the agent's user with every capability dropped, a root file
    /// system it can't write, small limits.
    package func createBody() throws -> Data {
        if let refusal { throw AgentContainerError(refusal) }
        var exposed: [String: [String: String]] = [:]
        var bindings: [String: [[String: String]]] = [:]
        for port in ports {
            exposed["\(port)/tcp"] = [:]
            bindings["\(port)/tcp"] = [["HostIp": "127.0.0.1", "HostPort": String(port)]]
        }
        let host: [String: Any] = [
            "Init": true, "NetworkMode": "bridge", "ReadonlyRootfs": true,
            "Mounts": [["Type": "bind", "Source": configFolder, "Target": Self.configMount, "ReadOnly": true]],
            "Memory": 128 << 20, "MemorySwap": 128 << 20, "NanoCpus": 500_000_000, "PidsLimit": 64,
            "CapDrop": ["ALL"], "SecurityOpt": ["no-new-privileges"], "PortBindings": bindings, "RestartPolicy": ["Name": "no"],
        ]
        let body: [String: Any] = [
            "Image": image, "Cmd": command, "User": AgentContainerSpec.user, "Env": ["PYTHONDONTWRITEBYTECODE=1"], "Labels": labels,
            "ExposedPorts": exposed, "Tty": false, "HostConfig": host,
        ]
        return try JSONSerialization.data(withJSONObject: body, options: [.sortedKeys])
    }

    package var command: [String] { ["python3", "-I", Self.script, Self.configMount + "/config.json"] }

    /// `POST /networks/<network>/connect`'s body: the egress on the agent's
    /// network by its alias.
    package func connectBody(container id: String) throws -> Data {
        try JSONSerialization.data(
            withJSONObject: ["Container": id, "EndpointConfig": ["Aliases": [AgentContainerEgress.alias]]] as [String: Any], options: [.sortedKeys])
    }

    /// What `egress.py` reads: the mode, the allow list (normalized), the
    /// bridge's port on this Mac now (nil: no bridge), the agent to forward
    /// the ports to. Written again whenever one of them changes.
    package func config(allow: [String], bridgePort: Int?) -> Data {
        var object: [String: Any] = [
            "mode": mode.rawValue, "allow": mode == .allowed ? AgentContainerEgress.normalized(allow) : [String](),
            "proxyPort": AgentContainerEgress.proxyPort, "bridgeListen": AgentContainerEgress.bridgePort, "bridgeHost": "host.docker.internal",
            "target": agent, "ports": ports.sorted(),
        ]
        if let bridgePort { object["bridgePort"] = bridgePort }
        return (try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys, .prettyPrinted])) ?? Data()
    }

    /// Writes `config.json` in `configFolder` (0700, the file 0644 so the
    /// egress's user reads it), unless it says that already.
    @discardableResult
    package func writeConfig(allow: [String], bridgePort: Int?) throws -> URL {
        let folder = URL(fileURLWithPath: configFolder, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o755])
        let file = folder.appendingPathComponent("config.json")
        let data = config(allow: allow, bridgePort: bridgePort)
        if (try? Data(contentsOf: file)) == data { return file }
        try data.write(to: file, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: file.path)
        return file
    }
}

extension DockerEngine {
    /// The egress's internal network made; its id.
    package func create(egressNetwork spec: AgentEgressSpec) async throws -> String {
        struct Created: Decodable { var Id: String }
        let response = try await send(.POST, "/networks/create", body: try spec.networkBody(), headers: [("Content-Type", "application/json")])
        return try JSONDecoder().decode(Created.self, from: response.body).Id
    }

    /// The egress made on Docker's default bridge, then joined to the
    /// agent's network as `egress`; its id. Never started here.
    package func create(egress spec: AgentEgressSpec) async throws -> String {
        struct Created: Decodable { var Id: String }
        let response = try await send(.POST, "/containers/create", ["name": spec.name], body: try spec.createBody(), headers: [("Content-Type", "application/json")])
        let id = try JSONDecoder().decode(Created.self, from: response.body).Id
        try await send(.POST, "/networks/\(spec.network)/connect", body: try spec.connectBody(container: id), headers: [("Content-Type", "application/json")])
        return id
    }
}
