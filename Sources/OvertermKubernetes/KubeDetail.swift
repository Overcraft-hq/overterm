import Foundation

/// One object a detail shows: which context, which kind, where, which.
package struct KubeObjectRef: Hashable, Sendable, CustomStringConvertible {
    package var context: String
    package var kind: KubeResourceKind
    package var namespace: String?
    package var name: String

    package init(context: String, kind: KubeResourceKind, namespace: String?, name: String) {
        self.context = context
        self.kind = kind
        self.namespace = kind.namespaced ? namespace : nil
        self.name = name
    }

    /// `pods shop/web-7d9`, `nodes fake-node-1`.
    package var description: String { "\(kind.fullName) \(namespace.map { "\($0)/" } ?? "")\(name)" }

    /// A Secret: its object is every value at once, so a detail never GETs
    /// it — Show does, on purpose (docs/design/kubernetes/analysis.md, rule 9).
    package var isSecret: Bool { kind.group.isEmpty && kind.resource == "secrets" }

    /// A pod: its detail has a Logs tab.
    package var isPod: Bool { kind.group.isEmpty && kind.resource == "pods" && namespace != nil }

    /// A workload, a Job or a Service: it picks pods by a label selector,
    /// so its detail has a Logs tab too — theirs, merged (stage 2e).
    package var selectsPods: Bool {
        guard namespace != nil else { return false }
        switch kind.group {
        case "apps": return ["deployments", "statefulsets", "daemonsets", "replicasets"].contains(kind.resource)
        case "batch": return kind.resource == "jobs"
        case "": return kind.resource == "services"
        default: return false
        }
    }

    /// Its detail has a Logs tab: a pod's own, or the pods it picks, merged.
    package var hasLogs: Bool { isPod || selectsPods }

    /// Its detail has a History tab: a Deployment's, an Argo Rollout's,
    /// a StatefulSet's or a DaemonSet's change timeline (3.6), a
    /// namespace's feed, any other kind's managers' writes (K8S-G6) — but
    /// a Secret's, an Event's, a CronJob's or a charted kind's.
    package var hasHistory: Bool { KubeTimeline.Source.of(self) != nil || isNamespace }
    /// A CronJob: its detail has a Runs tab — its Jobs as runs (K8S-N12).
    package var isCronJob: Bool { kind.group == "batch" && kind.resource == "cronjobs" && namespace != nil }
    /// A Service in a namespace.
    package var isService: Bool { kind.group.isEmpty && kind.resource == "services" && namespace != nil }
    /// A pod or a Service: its detail has a Network tab — reachability by
    /// the namespace's standard NetworkPolicies (K8S-N9).
    package var hasNetwork: Bool { isPod || isService }
    /// A namespace: its History is its changes' feed (K8S-N5).
    package var isNamespace: Bool { kind.group.isEmpty && kind.resource == "namespaces" && namespace == nil }

    /// What its Metrics tab charts (docs/design/kubernetes/metrics.md,
    /// 2.1): a pod (M3a), a workload, an HPA, a node, a namespace (M3b);
    /// nil, it has no such tab.
    package var metricsSubject: KubeMetricsSubject? { KubeMetricsSubject.of(self) }

    /// Its detail has a Metrics tab.
    package var hasMetrics: Bool { metricsSubject != nil }

    package static func == (lhs: KubeObjectRef, rhs: KubeObjectRef) -> Bool {
        lhs.context == rhs.context && lhs.kind.fullName == rhs.kind.fullName && lhs.namespace == rhs.namespace && lhs.name == rhs.name
    }

    package func hash(into hasher: inout Hasher) {
        hasher.combine(context)
        hasher.combine(kind.fullName)
        hasher.combine(namespace)
        hasher.combine(name)
    }
}

/// What a detail's Metrics tab charts, by its object's kind.
package enum KubeMetricsSubject: Equatable, Sendable {
    case pod
    /// A Deployment, StatefulSet, DaemonSet, ReplicaSet or Job: its Kind.
    case workload(String)
    case hpa
    case node
    case namespace

    package static let workloadKinds: [String: String] = [
        "apps/deployments": "Deployment", "apps/statefulsets": "StatefulSet", "apps/daemonsets": "DaemonSet", "apps/replicasets": "ReplicaSet",
        "batch/jobs": "Job",
    ]

    package static func of(_ ref: KubeObjectRef) -> KubeMetricsSubject? {
        if ref.isPod { return .pod }
        if ref.namespace != nil, let kind = workloadKinds["\(ref.kind.group)/\(ref.kind.resource)"] { return .workload(kind) }
        if ref.namespace != nil, ref.kind.group == "autoscaling", ref.kind.resource == "horizontalpodautoscalers" { return .hpa }
        if ref.kind.group.isEmpty, ref.kind.resource == "nodes" { return .node }
        if ref.kind.group.isEmpty, ref.kind.resource == "namespaces" { return .namespace }
        return nil
    }
}

/// Another object an object names — an owner, its node, the pods its
/// selector picks, a Service a rule sends to — by `apiVersion` and Kind,
/// as references are written; discovery says where it is (`resolve`).
package struct KubeLink: Hashable, Sendable {
    package var apiVersion: String
    package var kind: String
    package var namespace: String?
    package var name: String

    /// The kind as the context serves it — at the reference's version, else
    /// the group's preferred one — and the object's ref; nil when it serves
    /// no such kind.
    package func resolve(in discovery: KubeDiscovery, context: String) -> KubeObjectRef? {
        guard let served = discovery.kind(apiVersion: apiVersion, kind: kind) else { return nil }
        return KubeObjectRef(context: context, kind: served, namespace: namespace, name: name)
    }
}

extension KubeDiscovery {
    /// The kind a reference means (`apps/v1` and `ReplicaSet`): its group's
    /// kind of that Kind, at the reference's version when served.
    package func kind(apiVersion: String, kind: String) -> KubeResourceKind? {
        let parts = apiVersion.split(separator: "/", maxSplits: 1).map(String.init)
        let group = parts.count == 2 ? parts[0] : ""
        let version = parts.last ?? ""
        let same = kinds.filter { $0.group == group && $0.kind == kind }
        return same.first { $0.version == version } ?? same.first
    }
}

/// Where a page's detail has been: back and forward across resources and
/// kinds, as a browser keeps it. A visit from the list (a row picked, the
/// arrows moving down it) replaces one that came from the same kind's list
/// in the same context, so walking a list isn't a history of every row
/// passed; another kind's row, or a link followed, is a visit of its own.
/// Pure.
package struct KubeHistory: Equatable, Sendable {
    package enum Origin: Equatable, Sendable {
        /// A row of the list.
        case list
        /// A link in a detail, or a search's answer.
        case link
        /// The Overview: a node's row, a chart's series (metrics.md 3.7) —
        /// back from it returns to the Overview.
        case overview
    }

    package private(set) var back: [KubeObjectRef] = []
    package private(set) var current: KubeObjectRef?
    package private(set) var forward: [KubeObjectRef] = []
    private var currentOrigin: Origin = .link
    /// The current one was opened from the Overview: back returns there
    /// first (`backToOverview`), then to what was shown before it.
    package private(set) var overviewBehind = false
    /// The most kept behind.
    package var limit: Int

    package init(limit: Int = 50) { self.limit = limit }

    package var canGoBack: Bool { !back.isEmpty || overviewBehind }
    package var canGoForward: Bool { !forward.isEmpty }

    /// `ref` shown. The one shown again is no visit; a new one drops what
    /// was ahead.
    package mutating func visit(_ ref: KubeObjectRef, from origin: Origin) {
        guard ref != current else {
            currentOrigin = origin
            if origin == .overview { overviewBehind = true }
            return
        }
        if let current {
            // Only walking one list collapses: a row of another kind's list,
            // or another context's, is a visit of its own.
            let walking =
                origin == .list && currentOrigin == .list && current.kind.fullName == ref.kind.fullName
                && current.context == ref.context
            if !walking {
                back.append(current)
                if back.count > limit { back.removeFirst(back.count - limit) }
            }
        } else if back.last == ref {
            // The one just closed, opened again: back goes past it.
            back.removeLast()
        }
        current = ref
        currentOrigin = origin
        overviewBehind = origin == .overview
        forward = []
    }

    /// Back from an object opened from the Overview: nothing current, the
    /// object ahead (`]` opens it again); false where it wasn't.
    package mutating func backToOverview() -> Bool {
        guard overviewBehind, let current else { return false }
        forward.append(current)
        self.current = nil
        currentOrigin = .link
        overviewBehind = false
        return true
    }

    /// The one before, now current; nil when there is none.
    package mutating func goBack() -> KubeObjectRef? {
        guard let previous = back.popLast() else { return nil }
        if let current { forward.append(current) }
        current = previous
        currentOrigin = .link
        overviewBehind = false
        return previous
    }

    package mutating func goForward() -> KubeObjectRef? {
        guard let next = forward.popLast() else { return nil }
        if let current { back.append(current) }
        current = next
        currentOrigin = .link
        overviewBehind = false
        return next
    }

    /// The detail closed: what shows is nothing, the way back kept.
    package mutating func leave() {
        // Already left (back to the Overview): the way forward kept.
        guard let current else { return }
        back.append(current)
        self.current = nil
        forward = []
        currentOrigin = .link
        overviewBehind = false
    }

    /// Everything forgotten: another context.
    package mutating func clear() { self = KubeHistory(limit: limit) }
}

/// The detail's tabs.
package enum KubeDetailTab: String, CaseIterable, Identifiable, Sendable {
    case overview, runs, logs, yaml, events, history, metrics, network, files

    package var id: String { rawValue }
    package var title: String {
        switch self {
        case .overview: "Overview"
        case .runs: "Runs"
        case .logs: "Logs"
        case .yaml: "YAML"
        case .events: "Events"
        case .history: "History"
        case .metrics: "Metrics"
        case .network: "Network"
        case .files: "Files"
        }
    }

    /// The tabs an object's detail has: Logs a pod's, and a workload's
    /// (its pods', merged); History (`hasHistory`) a workload's, a
    /// namespace's, most other kinds'; Metrics a pod's, a workload's, an HPA's, a node's, a namespace's;
    /// Runs a CronJob's; Network a pod's and a Service's; Files a pod's.
    package static func tabs(for ref: KubeObjectRef) -> [KubeDetailTab] {
        allCases.filter { tab in
            switch tab {
            case .logs: ref.hasLogs
            case .runs: ref.isCronJob
            case .history: ref.hasHistory
            case .metrics: ref.hasMetrics
            case .network: ref.hasNetwork
            case .files: ref.isPod
            default: true
            }
        }
    }
}

/// One of an object's events (core `v1` Event: what `kubectl describe`
/// lists), as the detail's Events tab shows it. Pure.
package struct KubeEvent: Equatable, Sendable, Identifiable {
    package var id: String
    /// `Normal` or `Warning`.
    package var type: String
    package var reason: String
    package var message: String
    package var count: Int
    package var first: Date?
    /// When it was last seen: `lastTimestamp`, a series' last, `eventTime`, the first.
    package var last: Date?
    /// Who said it: the reporting component, and its host.
    package var source: String
    /// What it is about: `involvedObject`'s Kind and name.
    package var objectKind = ""
    package var object = ""

    package var isWarning: Bool { type == "Warning" }

    /// The events of an object, as kubectl describe asks for them: by its
    /// name, namespace, Kind and — when known — uid (`involvedObject.*`).
    package static func fieldSelector(kind: String, name: String, namespace: String?, uid: String?) -> String {
        var parts = ["involvedObject.name=\(name)"]
        if let namespace { parts.append("involvedObject.namespace=\(namespace)") }
        if !kind.isEmpty { parts.append("involvedObject.kind=\(kind)") }
        if let uid, !uid.isEmpty { parts.append("involvedObject.uid=\(uid)") }
        return parts.joined(separator: ",")
    }

    /// An EventList's events, newest first (last seen, else first).
    package static func list(_ data: Data) throws -> [KubeEvent] {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw KubeTableReader.Malformed(detail: String(decoding: data.prefix(120), as: UTF8.self))
        }
        let events = (object["items"] as? [[String: Any]] ?? []).map(Self.init(item:))
        return newestFirst(events)
    }

    package static func newestFirst(_ events: [KubeEvent]) -> [KubeEvent] {
        events.enumerated()
            .sorted { a, b in
                switch (a.element.last ?? a.element.first, b.element.last ?? b.element.first) {
                case (let x?, let y?) where x != y: x > y
                case (.some, nil): true
                case (nil, .some): false
                default: a.offset < b.offset
                }
            }
            .map(\.element)
    }

    package init(
        id: String, type: String, reason: String, message: String, count: Int = 1, first: Date? = nil, last: Date? = nil, source: String = "",
        objectKind: String = "", object: String = ""
    ) {
        self.objectKind = objectKind
        self.object = object
        self.id = id
        self.type = type
        self.reason = reason
        self.message = message
        self.count = count
        self.first = first
        self.last = last
        self.source = source
    }

    package init(item: [String: Any]) {
        let metadata = item["metadata"] as? [String: Any] ?? [:]
        let series = item["series"] as? [String: Any]
        let source = item["source"] as? [String: Any]
        let time = { (key: String) in (item[key] as? String).flatMap(KubeTime.date) }
        let first = time("firstTimestamp") ?? time("eventTime") ?? (metadata["creationTimestamp"] as? String).flatMap(KubeTime.date)
        let last = time("lastTimestamp") ?? (series?["lastObservedTime"] as? String).flatMap(KubeTime.date) ?? time("eventTime") ?? first
        let component = (source?["component"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? item["reportingComponent"] as? String ?? ""
        let host = (source?["host"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? item["reportingInstance"] as? String
        let involved = item["involvedObject"] as? [String: Any] ?? [:]
        self.init(
            id: metadata["uid"] as? String ?? metadata["name"] as? String ?? UUID().uuidString, type: item["type"] as? String ?? "Normal",
            // Flux says in one what it couldn't apply, a Secret whole.
            reason: item["reason"] as? String ?? "",
            message: KubeHealth.cutAtManifest(item["message"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines),
            count: KubeRollout.int(item["count"]) ?? KubeRollout.int(series?["count"]) ?? 1, first: first, last: last,
            source: [component, host].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: ", "),
            objectKind: involved["kind"] as? String ?? "", object: involved["name"] as? String ?? "")
    }
}

/// Kubernetes' times: RFC 3339, with or without fractions (`eventTime`'s
/// MicroTime has them). Pure.
package enum KubeTime {
    package static func date(_ text: String) -> Date? {
        if let date = try? Date(text, strategy: .iso8601) { return date }
        return try? Date(text, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true))
    }
}

/// A label selector as the API writes one (`matchLabels`,
/// `matchExpressions`) — or a Service's plain map — in the words a list's
/// `labelSelector` takes. Pure.
package enum KubeSelector {
    /// `app=web,tier in (a,b),!legacy`; nil when there is no selector, or
    /// one of an operator the words can't say.
    package static func text(_ selector: Any?) -> String? {
        guard let selector = selector as? [String: Any] else { return nil }
        let isStructured = selector["matchLabels"] != nil || selector["matchExpressions"] != nil
        let labels = (isStructured ? selector["matchLabels"] : selector) as? [String: Any] ?? [:]
        var parts = labels.keys.sorted().compactMap { key in (labels[key] as? String).map { "\(key)=\($0)" } }
        for expression in selector["matchExpressions"] as? [[String: Any]] ?? [] {
            guard let key = expression["key"] as? String else { return nil }
            let values = (expression["values"] as? [String] ?? []).sorted().joined(separator: ",")
            switch expression["operator"] as? String {
            case "In": parts.append("\(key) in (\(values))")
            case "NotIn": parts.append("\(key) notin (\(values))")
            case "Exists": parts.append(key)
            case "DoesNotExist": parts.append("!\(key)")
            default: return nil
            }
        }
        return parts.isEmpty ? nil : parts.joined(separator: ",")
    }
}
