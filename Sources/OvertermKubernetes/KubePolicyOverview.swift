import Foundation

// MARK: The Overview of a namespace's policies (K8S-G8)

/// One line of a ResourceQuota: a resource, what is used of it and its
/// hard limit as the quota's own status says them, and how much of the
/// limit is used when both read as quantities. Pure.
package struct KubeQuotaLine: Equatable, Sendable {
    package var resource: String
    /// As the API writes it: `1500m`, `4Gi`, `10`. Nil: not counted yet.
    package var used: String?
    package var hard: String
    /// Used over hard; nil when either isn't a quantity, or hard is 0.
    package var fraction: Double?

    /// At or past its limit: what needs more of it is refused.
    package var exhausted: Bool { (fraction ?? 0) >= 1 }
    /// At 90% or more.
    package var near: Bool { (fraction ?? 0) >= 0.9 }

    /// `1500m of 2 · 75%`.
    package var said: String {
        let percent = fraction.map { " · \(Int(($0 * 100).rounded()))%" } ?? ""
        return "\(used ?? "not counted") of \(hard)\(percent)"
    }

    /// A quota's lines, by resource: `status.hard` (what the API enforces,
    /// `spec.hard` before it has counted) against `status.used`.
    package static func lines(_ object: [String: Any]) -> [KubeQuotaLine] {
        let status = object["status"] as? [String: Any] ?? [:]
        let hard = status["hard"] as? [String: Any] ?? (object["spec"] as? [String: Any])?["hard"] as? [String: Any] ?? [:]
        let used = status["used"] as? [String: Any] ?? [:]
        return hard.keys.sorted().map { resource in
            let limit = KubeOverview.string(hard[resource])
            let current = used[resource].map(KubeOverview.string)
            var fraction: Double?
            if let current, let usedValue = KubeQuantity.value(current), let hardValue = KubeQuantity.value(limit), hardValue > 0 {
                fraction = usedValue / hardValue
            }
            return KubeQuotaLine(resource: resource, used: current, hard: limit, fraction: fraction)
        }
    }
}

extension KubeOverview {
    // MARK: NetworkPolicy

    /// Which pods it applies to (listed beside it, one list of rows), which
    /// directions it isolates, and each rule in words — the Network tab's
    /// own (`KubeReachability`), so the two never say it differently.
    static func networkPolicy(_ object: [String: Any], into overview: inout KubeOverview) {
        guard let policy = KubeNetworkPolicy(json: object) else { return }
        let spec = object["spec"] as? [String: Any] ?? [:]
        if policy.podSelector.unreadable {
            overview.facts.append(Item(label: "Applies to", value: "pods by a selector Overterm can't read", tone: .bad))
        } else if policy.podSelector.isEmpty {
            overview.facts.append(Item(label: "Applies to", value: "every pod in \(policy.namespace)"))
            overview.pods = (policy.namespace, "")
        } else {
            overview.facts.append(Item(label: "Applies to", value: "pods \(policy.podSelector.said) in \(policy.namespace)", mono: true))
            if let selector = KubeSelector.text(spec["podSelector"]) { overview.pods = (policy.namespace, selector) }
        }
        let directions = [KubeNetworkPolicy.Direction.ingress, .egress].filter(policy.types.contains)
        overview.facts.append(
            Item(
                label: "Isolates",
                value: directions.isEmpty ? "nothing: it lists no policy type" : directions.map { $0.rawValue.lowercased() }.joined(separator: " and "),
                tone: directions.isEmpty ? .dim : .plain, detail: KubeReachability.scope))
        for direction in directions {
            let rules = direction == .ingress ? policy.ingress : policy.egress
            let from = direction == .ingress ? "from" : "to"
            let items: [Item] =
                rules.isEmpty
                ? [
                    Item(
                        label: "No rule",
                        value: direction == .ingress ? "nothing may reach these pods" : "these pods may reach nothing (DNS included)",
                        tone: .waiting)
                ]
                : rules.enumerated().map { index, rule in
                    Item(
                        label: "Rule \(index + 1)", value: "\(from) \(KubeReachability.peers(rule.peers, policy: policy))",
                        detail: "on \(KubeReachability.ports(rule.ports))")
                }
            overview.sections.append(
                Section(title: direction == .ingress ? "Ingress: who may reach them" : "Egress: where they may reach", items: items))
        }
    }

    // MARK: ResourceQuota

    /// Its scopes, then each resource's use against its limit, as a bar.
    static func resourceQuota(_ object: [String: Any], into overview: inout KubeOverview) {
        let spec = object["spec"] as? [String: Any] ?? [:]
        let lines = KubeQuotaLine.lines(object)
        let exhausted = lines.filter(\.exhausted)
        if (object["status"] as? [String: Any])?["used"] == nil {
            overview.facts.append(Item(label: "Usage", value: "not counted yet", tone: .waiting))
        } else if !exhausted.isEmpty {
            overview.facts.append(
                Item(label: "Exhausted", value: exhausted.map(\.resource).joined(separator: ", "), tone: .bad, detail: "what needs more of it is refused"))
        } else {
            overview.facts.append(Item(label: "Usage", value: "within every limit", tone: .good))
        }
        if let scopes = spec["scopes"] as? [String], !scopes.isEmpty {
            overview.facts.append(Item(label: "Scopes", value: scopes.joined(separator: ", ")))
        }
        if let selector = (spec["scopeSelector"] as? [String: Any])?["matchExpressions"] as? [[String: Any]], !selector.isEmpty {
            let said = selector.compactMap { expression -> String? in
                guard let scope = expression["scopeName"] as? String else { return nil }
                let values = (expression["values"] as? [String] ?? []).joined(separator: ",")
                return "\(scope) \(expression["operator"] as? String ?? "")\(values.isEmpty ? "" : " (\(values))")"
            }
            overview.facts.append(Item(label: "Scope selector", value: said.joined(separator: "; "), mono: true))
        }
        let items = lines.map { line in
            Item(
                label: line.resource, value: line.said, tone: line.exhausted ? .bad : line.near ? .waiting : .plain, mono: true,
                fraction: line.fraction)
        }
        if !items.isEmpty { overview.sections.append(Section(title: "Used of its limits", items: items)) }
    }

    // MARK: LimitRange

    /// Each limit's kind (Container, Pod, PersistentVolumeClaim) a section,
    /// a resource a line: its default, default request, min, max and ratio.
    static func limitRange(_ object: [String: Any], into overview: inout KubeOverview) {
        let limits = (object["spec"] as? [String: Any])?["limits"] as? [[String: Any]] ?? []
        overview.facts.append(Item(label: "Limits", value: "\(limits.count)"))
        for (index, limit) in limits.enumerated() {
            let type = limit["type"] as? String ?? "Limit \(index + 1)"
            let fields: [(String, String)] = [
                ("default", "default limit"), ("defaultRequest", "default request"), ("min", "min"), ("max", "max"),
                ("maxLimitRequestRatio", "limit/request at most"),
            ]
            var byResource: [String: [String]] = [:]
            for (key, word) in fields {
                for (resource, value) in limit[key] as? [String: Any] ?? [:] {
                    byResource[resource, default: []].append("\(word) \(KubeOverview.string(value))")
                }
            }
            let items = byResource.keys.sorted().map { resource in Item(label: resource, value: byResource[resource, default: []].joined(separator: " · "), mono: true) }
            overview.sections.append(Section(title: "\(type) limits", items: items.isEmpty ? [Item(label: "None", value: "", tone: .dim)] : items))
        }
    }

    // MARK: PodDisruptionBudget

    /// What it allows now, what it keeps, and the pods it covers.
    static func disruptionBudget(_ object: [String: Any], into overview: inout KubeOverview) {
        let metadata = object["metadata"] as? [String: Any] ?? [:]
        let spec = object["spec"] as? [String: Any] ?? [:]
        let status = object["status"] as? [String: Any] ?? [:]
        let expected = KubeRollout.int(status["expectedPods"])
        if let allowed = KubeRollout.int(status["disruptionsAllowed"]) {
            let none = allowed == 0 && (expected ?? 0) > 0
            overview.facts.append(
                Item(
                    label: "Disruptions allowed", value: "\(allowed)", tone: none ? .bad : .good,
                    detail: none ? "a node with one of its pods can't be drained now" : nil))
        }
        if let healthy = KubeRollout.int(status["currentHealthy"]) {
            let desired = KubeRollout.int(status["desiredHealthy"]).map { ", \($0) needed" } ?? ""
            overview.facts.append(Item(label: "Healthy", value: "\(healthy) of \(expected.map(String.init) ?? "?")\(desired)"))
        }
        if let min = spec["minAvailable"] { overview.facts.append(Item(label: "Min available", value: KubeOverview.string(min))) }
        if let max = spec["maxUnavailable"] { overview.facts.append(Item(label: "Max unavailable", value: KubeOverview.string(max))) }
        if let policy = spec["unhealthyPodEvictionPolicy"] as? String { overview.facts.append(Item(label: "Unhealthy pods", value: policy)) }
        if let selector = KubeSelector.text(spec["selector"]), let namespace = metadata["namespace"] as? String { overview.pods = (namespace, selector) }
    }
}
