import Foundation

// MARK: Reachability from standard NetworkPolicies (K8S-N9)

/// A label selector as the API has it — `matchLabels` and
/// `matchExpressions` (In, NotIn, Exists, DoesNotExist) — that matches a
/// set of labels. An empty one matches everything; one with an operator
/// it can't read matches nothing, and says so (`unreadable`). Pure.
package struct KubePolicySelector: Equatable, Sendable {
    package struct Requirement: Equatable, Sendable {
        package enum Operator: String, Sendable { case `in` = "In", notIn = "NotIn", exists = "Exists", doesNotExist = "DoesNotExist" }
        package var key: String
        package var op: Operator
        package var values: [String]

        package func matches(_ labels: [String: String]) -> Bool {
            switch op {
            case .in: labels[key].map(values.contains) ?? false
            case .notIn: labels[key].map { !values.contains($0) } ?? true
            case .exists: labels[key] != nil
            case .doesNotExist: labels[key] == nil
            }
        }
    }

    package var labels: [String: String] = [:]
    package var requirements: [Requirement] = []
    /// An operator or shape this can't read: the selector matches nothing.
    package var unreadable = false

    package init(labels: [String: String] = [:], requirements: [Requirement] = [], unreadable: Bool = false) {
        self.labels = labels
        self.requirements = requirements
        self.unreadable = unreadable
    }

    /// From the API's JSON (`{matchLabels, matchExpressions}`); nil JSON is nil.
    package init?(json: Any?) {
        guard let object = json as? [String: Any] else { return nil }
        for (key, value) in object["matchLabels"] as? [String: Any] ?? [:] {
            guard let value = value as? String else {
                unreadable = true
                continue
            }
            labels[key] = value
        }
        for expression in object["matchExpressions"] as? [[String: Any]] ?? [] {
            guard let key = expression["key"] as? String, let op = (expression["operator"] as? String).flatMap(Requirement.Operator.init(rawValue:)) else {
                unreadable = true
                continue
            }
            requirements.append(Requirement(key: key, op: op, values: expression["values"] as? [String] ?? []))
        }
    }

    package var isEmpty: Bool { labels.isEmpty && requirements.isEmpty && !unreadable }

    package func matches(_ labels: [String: String]) -> Bool {
        guard !unreadable else { return false }
        return self.labels.allSatisfy { labels[$0.key] == $0.value } && requirements.allSatisfy { $0.matches(labels) }
    }

    /// `app=web,tier in (a,b),!legacy`; `everything` when empty.
    package var said: String {
        if unreadable { return "a selector Overterm can't read" }
        var parts = labels.keys.sorted().map { "\($0)=\(labels[$0] ?? "")" }
        for requirement in requirements {
            let values = requirement.values.sorted().joined(separator: ",")
            switch requirement.op {
            case .in: parts.append("\(requirement.key) in (\(values))")
            case .notIn: parts.append("\(requirement.key) notin (\(values))")
            case .exists: parts.append(requirement.key)
            case .doesNotExist: parts.append("!\(requirement.key)")
            }
        }
        return parts.isEmpty ? "everything" : parts.joined(separator: ",")
    }
}

/// One standard `networking.k8s.io/v1` NetworkPolicy, read by allow-list:
/// its name, namespace, pod selector, policy types and rules. Pure.
package struct KubeNetworkPolicy: Equatable, Sendable {
    package enum Direction: String, Sendable {
        case ingress = "Ingress"
        case egress = "Egress"
    }

    /// One port of a rule: a number or a name, its protocol, a range's end.
    package struct Port: Equatable, Sendable {
        package var proto = "TCP"
        /// A number, a named port (`http`), or nil for every port of the protocol.
        package var port: String?
        package var endPort: Int?

        package var said: String {
            guard let port else { return "any \(proto) port" }
            if let endPort { return "\(proto) \(port)-\(endPort)" }
            return "\(proto) \(port)"
        }
    }

    /// Who a rule names: pods (by labels, in namespaces by labels), or addresses.
    package enum Peer: Equatable, Sendable {
        /// `podSelector` alone: pods of the policy's own namespace.
        case pods(KubePolicySelector)
        /// `namespaceSelector`, and its `podSelector` when both are given (nil: every pod there).
        case namespaces(KubePolicySelector, pods: KubePolicySelector?)
        case ipBlock(cidr: String, except: [String])
        /// A peer of no shape this reads: it allows nothing here, and is said.
        case unreadable
    }

    package struct Rule: Equatable, Sendable {
        /// Nil: every source (or destination) — `from`/`to` absent or empty.
        package var peers: [Peer]?
        /// Nil: every port — `ports` absent or empty.
        package var ports: [Port]?
    }

    package var name: String
    package var namespace: String
    package var podSelector: KubePolicySelector
    package var types: Set<Direction>
    package var ingress: [Rule]
    package var egress: [Rule]

    package init(name: String, namespace: String, podSelector: KubePolicySelector = KubePolicySelector(), types: Set<Direction>, ingress: [Rule] = [], egress: [Rule] = []) {
        self.name = name
        self.namespace = namespace
        self.podSelector = podSelector
        self.types = types
        self.ingress = ingress
        self.egress = egress
    }

    /// From the API's JSON. `policyTypes` absent: Ingress, and Egress too
    /// when the policy has egress rules — as the API defaults it.
    package init?(json: [String: Any]) {
        let metadata = json["metadata"] as? [String: Any] ?? [:]
        guard let name = metadata["name"] as? String, let namespace = metadata["namespace"] as? String else { return nil }
        let spec = json["spec"] as? [String: Any] ?? [:]
        self.name = name
        self.namespace = namespace
        podSelector = KubePolicySelector(json: spec["podSelector"]) ?? KubePolicySelector()
        let ingressRules = spec["ingress"] as? [[String: Any]]
        let egressRules = spec["egress"] as? [[String: Any]]
        if let listed = spec["policyTypes"] as? [String] {
            types = Set(listed.compactMap(Direction.init(rawValue:)))
        } else {
            types = egressRules == nil ? [.ingress] : [.ingress, .egress]
        }
        ingress = (ingressRules ?? []).map { Self.rule($0, peers: "from") }
        egress = (egressRules ?? []).map { Self.rule($0, peers: "to") }
    }

    private static func rule(_ json: [String: Any], peers key: String) -> Rule {
        let listed = json[key] as? [[String: Any]] ?? []
        let ports = json["ports"] as? [[String: Any]] ?? []
        return Rule(peers: listed.isEmpty ? nil : listed.map(peer), ports: ports.isEmpty ? nil : ports.map(port))
    }

    private static func peer(_ json: [String: Any]) -> Peer {
        if let block = json["ipBlock"] as? [String: Any] {
            guard let cidr = block["cidr"] as? String else { return .unreadable }
            return .ipBlock(cidr: cidr, except: block["except"] as? [String] ?? [])
        }
        let pods = KubePolicySelector(json: json["podSelector"])
        if let namespaces = KubePolicySelector(json: json["namespaceSelector"]) { return .namespaces(namespaces, pods: pods) }
        if let pods { return .pods(pods) }
        return .unreadable
    }

    private static func port(_ json: [String: Any]) -> Port {
        let value: String? =
            switch json["port"] {
            case let number as Int: "\(number)"
            case let number as NSNumber: "\(number.intValue)"
            case let name as String: name
            default: nil
            }
        return Port(proto: json["protocol"] as? String ?? "TCP", port: value, endPort: (json["endPort"] as? NSNumber)?.intValue)
    }

    /// Whether it selects `pod` for `direction`: same namespace, its pod
    /// selector, and the direction among its types.
    package func selects(_ pod: KubeReachPod, for direction: Direction) -> Bool {
        pod.namespace == namespace && types.contains(direction) && podSelector.matches(pod.labels)
    }
}

/// A pod as reachability reads it: name, namespace, labels, its IP, its
/// containers' named ports. Pure.
package struct KubeReachPod: Equatable, Hashable, Sendable {
    package var name: String
    package var namespace: String
    package var labels: [String: String]
    package var ip: String?
    /// A container port's name → its number, for a rule's named port.
    package var namedPorts: [String: Int]

    package init(name: String, namespace: String, labels: [String: String] = [:], ip: String? = nil, namedPorts: [String: Int] = [:]) {
        self.name = name
        self.namespace = namespace
        self.labels = labels
        self.ip = ip
        self.namedPorts = namedPorts
    }

    /// From a pod's JSON (allow-listed: metadata's name, namespace, labels; its IP; its containers' ports).
    package init?(json: [String: Any]) {
        let metadata = json["metadata"] as? [String: Any] ?? [:]
        guard let name = metadata["name"] as? String, let namespace = metadata["namespace"] as? String else { return nil }
        self.name = name
        self.namespace = namespace
        labels = (metadata["labels"] as? [String: Any] ?? [:]).compactMapValues { $0 as? String }
        ip = (json["status"] as? [String: Any])?["podIP"] as? String
        var named: [String: Int] = [:]
        for container in ((json["spec"] as? [String: Any])?["containers"] as? [[String: Any]]) ?? [] {
            for port in container["ports"] as? [[String: Any]] ?? [] {
                if let portName = port["name"] as? String, let number = (port["containerPort"] as? NSNumber)?.intValue { named[portName] = number }
            }
        }
        namedPorts = named
    }

    /// `shop/web-1`.
    package var said: String { "\(namespace)/\(name)" }
}

/// What reachability is worked out from: the policies read, the pods and
/// namespaces it could list, and what it couldn't read. Pure.
package struct KubeReachWorld: Equatable, Sendable {
    package var policies: [KubeNetworkPolicy]
    package var pods: [KubeReachPod]
    /// A namespace's labels; nil when the namespaces couldn't be listed —
    /// a namespace selector is then said, not decided.
    package var namespaces: [String: [String: String]]?

    package init(policies: [KubeNetworkPolicy], pods: [KubeReachPod], namespaces: [String: [String: String]]?) {
        self.policies = policies
        self.pods = pods
        self.namespaces = namespaces
    }
}

/// Reachability from standard NetworkPolicies (K8S-N9): for one pod, what
/// may reach it and where it may reach, each answer naming the policy that
/// allows it — or saying no policy does. Only `networking.k8s.io/v1`
/// NetworkPolicy is read, and every answer says so (`scope`): Cilium's,
/// Calico's and other plugins' policies, a mesh's, and whether this
/// cluster's network plugin enforces NetworkPolicy at all are not seen —
/// left unsaid, the answer would be confidently wrong. Pure.
package enum KubeReachability {
    /// The sentence every answer carries.
    package static let scope =
        "Only standard NetworkPolicies (networking.k8s.io/v1) are read. Cilium, Calico and other plugins' policies, a service mesh's, "
        + "and whether this cluster's network plugin enforces NetworkPolicy at all are not — the cluster may allow or block more than this says."

    /// One direction's isolation for a pod: open (no policy selects it
    /// for the direction), or isolated by these policies.
    package enum Isolation: Equatable, Sendable {
        case open
        case isolated(by: [String])
    }

    /// An allowance: which policy, whom (in words), on which ports.
    package struct Allowance: Equatable, Sendable {
        package var policy: String
        package var peers: String
        package var ports: String
    }

    /// The answer for a peer pod or address: allowed (by which policies,
    /// on which ports), denied, or undecided (a namespace selector whose
    /// namespaces couldn't be read).
    package enum Verdict: Equatable, Sendable {
        /// No policy isolates it in this direction: everything is allowed.
        case open
        case allowed(policies: [String], ports: String)
        case denied(isolatedBy: [String])
        case unknown(String)

        package var isAllowed: Bool {
            switch self {
            case .open, .allowed: true
            case .denied, .unknown: false
            }
        }
    }

    /// One side of a pod: whether it is isolated, and each rule that allows something.
    package struct Side: Equatable, Sendable {
        package var direction: KubeNetworkPolicy.Direction
        package var isolation: Isolation
        package var allowances: [Allowance]

        /// The side in words: open, isolated with nothing allowed, or its allowances.
        package var lines: [String] {
            let from = direction == .ingress ? "from" : "to"
            switch isolation {
            case .open:
                return [
                    direction == .ingress
                        ? "No NetworkPolicy selects it for ingress: any pod or address may reach it."
                        : "No NetworkPolicy selects it for egress: it may reach any pod or address."
                ]
            case .isolated(let by):
                let named = by.sorted().joined(separator: ", ")
                guard !allowances.isEmpty else {
                    return [
                        direction == .ingress
                            ? "Isolated for ingress by \(named), and no policy allows any: nothing may reach it."
                            : "Isolated for egress by \(named), and no policy allows any: it may reach nothing (DNS included)."
                    ]
                }
                return ["Isolated for \(direction == .ingress ? "ingress" : "egress") by \(named); allowed only:"]
                    + allowances.map { "\($0.policy) allows \(from) \($0.peers) on \($0.ports)" }
            }
        }
    }

    // MARK: A pod's sides

    package static func isolation(of pod: KubeReachPod, _ direction: KubeNetworkPolicy.Direction, in world: KubeReachWorld) -> Isolation {
        let selecting = world.policies.filter { $0.selects(pod, for: direction) }.map(\.name)
        return selecting.isEmpty ? .open : .isolated(by: selecting)
    }

    /// What may reach `pod` (ingress) or where it may reach (egress), as rules.
    package static func side(of pod: KubeReachPod, _ direction: KubeNetworkPolicy.Direction, in world: KubeReachWorld) -> Side {
        let isolation = isolation(of: pod, direction, in: world)
        guard case .isolated = isolation else { return Side(direction: direction, isolation: .open, allowances: []) }
        var allowances: [Allowance] = []
        for policy in world.policies where policy.selects(pod, for: direction) {
            for rule in direction == .ingress ? policy.ingress : policy.egress {
                allowances.append(Allowance(policy: policy.name, peers: peers(rule.peers, policy: policy), ports: ports(rule.ports)))
            }
        }
        return Side(direction: direction, isolation: isolation, allowances: allowances)
    }

    package static func peers(_ peers: [KubeNetworkPolicy.Peer]?, policy: KubeNetworkPolicy) -> String {
        guard let peers else { return "every pod and address" }
        return peers.map { peer in
            switch peer {
            case .pods(let selector):
                selector.isEmpty ? "every pod in \(policy.namespace)" : "pods \(selector.said) in \(policy.namespace)"
            case .namespaces(let namespaces, let pods):
                (pods.map { $0.isEmpty ? "every pod" : "pods \($0.said)" } ?? "every pod")
                    + (namespaces.isEmpty ? " in every namespace" : " in namespaces \(namespaces.said)")
            case .ipBlock(let cidr, let except):
                "addresses \(cidr)" + (except.isEmpty ? "" : " except \(except.joined(separator: ", "))")
            case .unreadable:
                "a peer Overterm can't read (allows nothing here)"
            }
        }.joined(separator: "; ")
    }

    package static func ports(_ ports: [KubeNetworkPolicy.Port]?) -> String {
        guard let ports else { return "every port" }
        return ports.map(\.said).joined(separator: ", ")
    }

    // MARK: Pod to pod

    /// Whether `source` may connect to `destination` (on `port`, TCP by
    /// default; nil: any port): the source's egress and the destination's
    /// ingress, each answered on its own — a connection needs both.
    package static func reach(
        from source: KubeReachPod, to destination: KubeReachPod, port: Int? = nil, proto: String = "TCP", in world: KubeReachWorld
    ) -> (egress: Verdict, ingress: Verdict) {
        (
            verdict(for: source, .egress, peer: destination, port: port, proto: proto, portsOf: destination, in: world),
            verdict(for: destination, .ingress, peer: source, port: port, proto: proto, portsOf: destination, in: world)
        )
    }

    /// One side's verdict: `pod`'s policies for `direction`, about `peer`.
    /// A named port is the destination's (`portsOf`).
    package static func verdict(
        for pod: KubeReachPod, _ direction: KubeNetworkPolicy.Direction, peer: KubeReachPod, port: Int?, proto: String = "TCP",
        portsOf destination: KubeReachPod, in world: KubeReachWorld
    ) -> Verdict {
        let selecting = world.policies.filter { $0.selects(pod, for: direction) }
        guard !selecting.isEmpty else { return .open }
        var allowing: [String] = []
        var portsSaid: [String] = []
        var unknown: String?
        for policy in selecting {
            for rule in direction == .ingress ? policy.ingress : policy.egress {
                switch matches(rule.peers, peer: peer, policy: policy, world: world) {
                case .no: continue
                case .unknown(let why):
                    unknown = unknown ?? why
                    continue
                case .yes: break
                }
                guard portMatches(rule.ports, port: port, proto: proto, destination: destination) else { continue }
                if !allowing.contains(policy.name) { allowing.append(policy.name) }
                let said = ports(rule.ports)
                if !portsSaid.contains(said) { portsSaid.append(said) }
            }
        }
        if !allowing.isEmpty { return .allowed(policies: allowing, ports: portsSaid.joined(separator: "; ")) }
        if let unknown { return .unknown(unknown) }
        return .denied(isolatedBy: selecting.map(\.name))
    }

    private enum Match {
        case yes, no
        case unknown(String)
    }

    private static func matches(_ peers: [KubeNetworkPolicy.Peer]?, peer: KubeReachPod, policy: KubeNetworkPolicy, world: KubeReachWorld) -> Match {
        guard let peers else { return .yes }
        var unknown: String?
        for candidate in peers {
            switch candidate {
            case .pods(let selector):
                if peer.namespace == policy.namespace, selector.matches(peer.labels) { return .yes }
            case .namespaces(let namespaces, let pods):
                if let pods, !pods.matches(peer.labels) { continue }
                if namespaces.isEmpty { return .yes }
                guard let labels = world.namespaces?[peer.namespace] else {
                    unknown = unknown ?? "namespace \(peer.namespace)'s labels couldn't be read, so \(policy.name)'s namespaces \(namespaces.said) is undecided"
                    continue
                }
                if namespaces.matches(labels) { return .yes }
            case .ipBlock(let cidr, let except):
                guard let ip = peer.ip, KubeCIDR.contains(cidr, ip) else { continue }
                if except.contains(where: { KubeCIDR.contains($0, ip) }) { continue }
                return .yes
            case .unreadable:
                continue
            }
        }
        return unknown.map(Match.unknown) ?? .no
    }

    private static func portMatches(_ ports: [KubeNetworkPolicy.Port]?, port: Int?, proto: String, destination: KubeReachPod) -> Bool {
        guard let ports else { return true }
        return ports.contains { rule in
            guard rule.proto == proto else { return false }
            guard let port else { return true }  // any port asked: one allowed is enough
            guard let value = rule.port else { return true }
            let number = Int(value) ?? destination.namedPorts[value]
            guard let number else { return false }
            if let end = rule.endPort { return (number...max(number, end)).contains(port) }
            return number == port
        }
    }

    // MARK: The answer for a pod

    /// The answer the detail shows and an agent reads: the scope sentence
    /// first, then ingress and egress by their rules, then the pods it
    /// listed that may and may not reach it (and it them) by name, at most
    /// `limit` each.
    package static func report(for pod: KubeReachPod, in world: KubeReachWorld, limit: Int = 20) -> [String] {
        var lines = [scope, ""]
        lines.append("Ingress to \(pod.said):")
        lines += side(of: pod, .ingress, in: world).lines.map { "  " + $0 }
        lines += peerLines(pod, .ingress, world: world, limit: limit)
        lines.append("")
        lines.append("Egress from \(pod.said):")
        lines += side(of: pod, .egress, in: world).lines.map { "  " + $0 }
        lines += peerLines(pod, .egress, world: world, limit: limit)
        if world.namespaces == nil, world.policies.contains(where: { $0.usesNamespaceSelector }) {
            lines.append("")
            lines.append("Namespaces couldn't be listed: a rule naming namespaces by label is undecided for pods outside \(pod.namespace).")
        }
        return lines
    }

    private static func peerLines(_ pod: KubeReachPod, _ direction: KubeNetworkPolicy.Direction, world: KubeReachWorld, limit: Int) -> [String] {
        guard case .isolated = isolation(of: pod, direction, in: world) else { return [] }
        let others = world.pods.filter { $0 != pod }
        guard !others.isEmpty else { return [] }
        var allowed: [String] = []
        var denied: [String] = []
        var unknown: [String] = []
        for other in others {
            let verdict =
                direction == .ingress
                ? verdict(for: pod, .ingress, peer: other, port: nil, portsOf: pod, in: world)
                : verdict(for: pod, .egress, peer: other, port: nil, portsOf: other, in: world)
            switch verdict {
            case .open: allowed.append(other.said)
            case .allowed(let policies, let ports): allowed.append("\(other.said) (\(policies.joined(separator: ", ")); \(ports))")
            case .denied: denied.append(other.said)
            case .unknown: unknown.append(other.said)
            }
        }
        func list(_ title: String, _ names: [String]) -> [String] {
            guard !names.isEmpty else { return [] }
            let shown = names.prefix(limit).joined(separator: ", ")
            return ["  \(title): \(shown)" + (names.count > limit ? " and \(names.count - limit) more" : "")]
        }
        let verb = direction == .ingress ? "may reach it" : "it may reach"
        return list("Listed pods that \(verb)", allowed) + list("Listed pods that no policy allows", denied)
            + list("Undecided (namespaces unread)", unknown)
    }
}

extension KubeNetworkPolicy {
    /// Whether a rule names namespaces by label.
    package var usesNamespaceSelector: Bool {
        (ingress + egress).contains { rule in
            rule.peers?.contains {
                if case .namespaces(let selector, _) = $0 { return !selector.isEmpty }
                return false
            } ?? false
        }
    }
}

/// IPv4 CIDR membership, for an ipBlock (a pod's IP inside the cluster is
/// usually outside every ipBlock: they are meant for the outside). IPv6 is
/// left undecided as not inside. Pure.
package enum KubeCIDR {
    package static func contains(_ cidr: String, _ ip: String) -> Bool {
        let parts = cidr.split(separator: "/")
        guard parts.count == 2, let bits = Int(parts[1]), (0...32).contains(bits), let network = v4(String(parts[0])), let address = v4(ip) else { return false }
        let mask: UInt32 = bits == 0 ? 0 : ~UInt32(0) << UInt32(32 - bits)
        return network & mask == address & mask
    }

    package static func v4(_ text: String) -> UInt32? {
        let octets = text.split(separator: ".", omittingEmptySubsequences: false)
        guard octets.count == 4 else { return nil }
        var value: UInt32 = 0
        for octet in octets {
            guard let number = UInt32(octet), number <= 255 else { return nil }
            value = value << 8 | number
        }
        return value
    }
}
