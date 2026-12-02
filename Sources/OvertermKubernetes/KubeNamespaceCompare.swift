import CryptoKit
import Foundation

/// "Compare Namespace with…" (K8S-N6): two namespaces — in two contexts,
/// or two of one — side by side, kind by kind: the same, differs, only
/// here, only there. Pure.
///
/// What is compared of each kind, and nothing more:
/// - **Workloads, Services, HPAs**: the object as `KubeCompare` compares
///   it (stripped, what names a copy left out) without what each cluster
///   assigns (a Service's cluster IPs and node ports, a Deployment's
///   revision annotation), reduced at once to a hash; the object isn't kept.
/// - **ConfigMaps**: their keys. The list's answer carries the values, as
///   any read of a ConfigMap does; they are dropped as it is decoded —
///   never compared, shown or kept.
/// - **Secrets**: their names, from Table rows — never an object.
package enum KubeNamespaceCompare {
    /// How a kind is compared.
    package enum How: Equatable, Sendable {
        case object, keys, name
    }

    /// A kind compared, as each context's discovery serves it.
    package struct Kind: Equatable, Sendable {
        package var kind: KubeResourceKind
        package var how: How

        package var title: String { KubeKindCatalog.title(of: kind) }
    }

    package static let kinds: [Kind] = [
        Kind(kind: stable("apps", "deployments", "Deployment"), how: .object),
        Kind(kind: stable("apps", "statefulsets", "StatefulSet"), how: .object),
        Kind(kind: stable("apps", "daemonsets", "DaemonSet"), how: .object),
        Kind(kind: stable("", "services", "Service"), how: .object),
        Kind(kind: stable("autoscaling", "horizontalpodautoscalers", "HorizontalPodAutoscaler", version: "v2"), how: .object),
        Kind(kind: stable("", "configmaps", "ConfigMap"), how: .keys),
        Kind(kind: stable("", "secrets", "Secret"), how: .name),
    ]

    private static func stable(_ group: String, _ resource: String, _ name: String, version: String = "v1") -> KubeResourceKind {
        KubeResourceKind(
            group: group, version: version, resource: resource, kind: name, singular: name.lowercased(), namespaced: true, verbs: ["get", "list", "watch"])
    }

    /// Each list's bound: one page.
    package static let limit = 500

    /// What one object is reduced to as it is read.
    package enum Print: Equatable, Sendable {
        case hash(String)
        case keys([String])
        case present
    }

    /// One side's read of one kind: its objects by name, or why not.
    package struct Read: Equatable, Sendable {
        package var prints: [String: Print] = [:]
        /// The server cut the list at `limit`.
        package var cut = false
        package var refused: String?
    }

    package enum Verdict: String, Equatable, Sendable, CaseIterable {
        case differs, onlyHere = "only here", onlyThere = "only there", same
        /// Secrets: both have one of that name — their contents aren't read.
        case bothNamed = "both, by name only"
    }

    package struct Item: Equatable, Sendable, Identifiable {
        package var kind: KubeResourceKind
        package var how: How
        package var name: String
        package var verdict: Verdict
        /// A ConfigMap's keys only on one side: `+a −b`.
        package var detail: String?

        package var id: String { "\(kind.fullName)/\(name)" }
        /// Its masked diff can be opened (`KubeCompare`): an object kind on both sides.
        package var opensDiff: Bool { how == .object && (verdict == .differs || verdict == .same) }
    }

    /// One kind's answer.
    package struct Section: Equatable, Sendable, Identifiable {
        package var kind: Kind
        package var items: [Item]
        package var notes: [String]

        package var id: String { kind.kind.fullName }
        package var differences: Int { items.filter { $0.verdict != .same && $0.verdict != .bothNamed }.count }
    }

    // MARK: Reading

    /// A cluster's own words, dropped before an object is hashed: what each
    /// copy is given where it lives.
    package static func comparable(_ object: [String: Any]) -> [String: Any] {
        var object = KubeCompare.comparable(object)
        if var metadata = object["metadata"] as? [String: Any] {
            if var annotations = metadata["annotations"] as? [String: Any] {
                for key in ["deployment.kubernetes.io/revision", KubeObjectStrip.lastApplied] { annotations[key] = nil }
                metadata["annotations"] = annotations.isEmpty ? nil : annotations
            }
            metadata["name"] = nil
            object["metadata"] = metadata
        }
        if var spec = object["spec"] as? [String: Any], object["kind"] as? String == "Service" {
            for key in ["clusterIP", "clusterIPs", "healthCheckNodePort"] { spec[key] = nil }
            if let ports = spec["ports"] as? [[String: Any]] {
                spec["ports"] = ports.map { port in
                    var port = port
                    port["nodePort"] = nil
                    return port
                }
            }
            object["spec"] = spec
        }
        return object
    }

    /// An object as its hash: its comparable form, keys sorted.
    package static func hash(_ object: [String: Any]) -> String {
        let data = (try? JSONSerialization.data(withJSONObject: comparable(object), options: [.sortedKeys])) ?? Data()
        return SHA256.hash(data: data).prefix(12).map { String(format: "%02x", $0) }.joined()
    }

    /// A ConfigMap's keys, the values dropped.
    package static func keys(_ object: [String: Any]) -> [String] {
        let data = (object["data"] as? [String: Any])?.keys.map { $0 } ?? []
        let binary = (object["binaryData"] as? [String: Any])?.keys.map { $0 } ?? []
        return (data + binary).sorted()
    }

    /// A list's answer (plain JSON) reduced as it is read: each item's
    /// name and its print, nothing else kept.
    package static func prints(list data: Data, how: How) -> (prints: [String: Print], cut: Bool) {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return ([:], false) }
        var prints: [String: Print] = [:]
        for item in object["items"] as? [[String: Any]] ?? [] {
            guard let name = (item["metadata"] as? [String: Any])?["name"] as? String else { continue }
            switch how {
            case .object: prints[name] = .hash(hash(item))
            case .keys: prints[name] = .keys(keys(item))
            case .name: prints[name] = .present
            }
        }
        let token = (object["metadata"] as? [String: Any])?["continue"] as? String
        return (prints, !(token ?? "").isEmpty)
    }

    // MARK: Comparing

    /// The two sides of one kind, as items: differences first, by name.
    package static func section(_ kind: Kind, here: Read, there: Read, sides: (here: String, there: String)) -> Section {
        var notes: [String] = []
        if let why = here.refused { notes.append("\(sides.here): \(why)") }
        if let why = there.refused { notes.append("\(sides.there): \(why)") }
        if here.cut { notes.append("\(sides.here): the first \(limit) read") }
        if there.cut { notes.append("\(sides.there): the first \(limit) read") }
        // A side not read says nothing is "only" on the other.
        guard here.refused == nil, there.refused == nil else { return Section(kind: kind, items: [], notes: notes) }
        var items: [Item] = []
        for name in Set(here.prints.keys).union(there.prints.keys) {
            let a = here.prints[name]
            let b = there.prints[name]
            var detail: String?
            let verdict: Verdict
            switch (a, b) {
            case (nil, _): verdict = .onlyThere
            case (_, nil): verdict = .onlyHere
            case (.present?, .present?): verdict = .bothNamed
            case (.keys(let x)?, .keys(let y)?):
                verdict = x == y ? .same : .differs
                if x != y {
                    let added = Set(x).subtracting(y).sorted().map { "+\($0)" }
                    let removed = Set(y).subtracting(x).sorted().map { "−\($0)" }
                    detail = (added + removed).joined(separator: " ")
                }
            case (let x?, let y?): verdict = x == y ? .same : .differs
            }
            items.append(Item(kind: kind.kind, how: kind.how, name: name, verdict: verdict, detail: detail))
        }
        let order = Verdict.allCases
        items.sort { (order.firstIndex(of: $0.verdict)!, $0.name) < (order.firstIndex(of: $1.verdict)!, $1.name) }
        return Section(kind: kind, items: items, notes: notes)
    }

    /// The whole comparison as words, a line a difference.
    package static func summary(_ sections: [Section]) -> String {
        let differences = sections.reduce(0) { $0 + $1.differences }
        let same = sections.reduce(0) { $0 + $1.items.filter { $0.verdict == .same }.count }
        return differences == 0 ? "No differences (\(same) the same)" : "\(differences) differ, \(same) the same"
    }
}

/// One namespace comparison, the page's while its sheet shows: each kind's
/// list read on both sides — one page each, through each context's proxy
/// in a background slot —, reduced as read. Production's lists are read
/// only once asked (`KubernetesPageModel.compareNamespace`). Closed,
/// nothing is kept.
@MainActor
package final class KubeNamespaceCompareSession: ObservableObject, Identifiable {
    package let here: KubeCompare.Side
    package let there: KubeCompare.Side
    @Published package private(set) var sections: [KubeNamespaceCompare.Section] = []
    @Published package private(set) var reading = true
    @Published package var differencesOnly = true

    private var task: Task<Void, Never>?

    package init(here: KubeCompare.Side, there: KubeCompare.Side) {
        self.here = here
        self.there = there
    }

    package var title: String { "\(here.said) ↔ \(there.said)" }

    /// Read both sides, kind by kind.
    package func start(
        hereClient: KubeClient, thereClient: KubeClient, discovery: @escaping @MainActor (String) -> KubeDiscovery?
    ) {
        task?.cancel()
        let here = self.here
        let there = self.there
        let hereDiscovery = discovery(here.context)
        let thereDiscovery = discovery(there.context)
        task = Task { [weak self] in
            for kind in KubeNamespaceCompare.kinds {
                async let a = Self.read(kind, as: hereDiscovery, client: hereClient, namespace: here.namespace ?? "")
                async let b = Self.read(kind, as: thereDiscovery, client: thereClient, namespace: there.namespace ?? "")
                let (left, right) = await (a, b)
                guard !Task.isCancelled, let self else { return }
                self.sections.append(KubeNamespaceCompare.section(kind, here: left, there: right, sides: (here.said, there.said)))
            }
            self?.reading = false
        }
    }

    package func cancel() {
        task?.cancel()
        task = nil
    }

    /// One kind's list on one side: plain JSON for objects and ConfigMaps
    /// (reduced off the main thread as it is read), Table rows for Secrets.
    private static func read(_ compared: KubeNamespaceCompare.Kind, as discovery: KubeDiscovery?, client: KubeClient, namespace: String) async
        -> KubeNamespaceCompare.Read
    {
        let kind = KubeAllPinned.kind(compared.kind, in: discovery)
        var read = KubeNamespaceCompare.Read()
        do {
            if compared.how == .name {
                let path = KubePath.query(kind.path(namespace: namespace), [("limit", String(KubeNamespaceCompare.limit)), ("includeObject", "None")])
                let body = try await client.get(path, accept: KubeClient.tableAccept).body
                let table = try await KubeBlocking.run { Swift.Result { try KubeTableReader.read(body, namespace: namespace, kind: kind) } }.get()
                for row in table.rows { read.prints[row.id.name] = .present }
                read.cut = table.continueToken != nil
            } else {
                let path = KubePath.query(kind.path(namespace: namespace), [("limit", String(KubeNamespaceCompare.limit))])
                let body = try await client.get(path).body
                let reduced = await KubeBlocking.run { KubeNamespaceCompare.prints(list: body, how: compared.how) }
                read.prints = reduced.prints
                read.cut = reduced.cut
            }
        } catch let error as KubeAPIError where error.status == 404 {
            read.refused = "serves no \(kind.fullName)"
        } catch {
            read.refused = KubernetesModel.said(error)
        }
        return read
    }
}
