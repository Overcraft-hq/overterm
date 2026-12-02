import Foundation

/// A pod's or a Service's Network tab (K8S-N9): read once it shows, off
/// the object the detail read — the namespace's NetworkPolicies, its pods
/// (`limit`), and the cluster's namespaces for their labels (a refusal
/// leaves a namespace selector undecided, said) — three GETs, decoded and
/// answered off the main thread (`KubeBlocking`) by `KubeReachability`.
/// No watch: Refresh reads again; what it read goes with the detail.
@MainActor
package final class KubeNetworkSession: ObservableObject {
    package enum State: Equatable {
        case idle
        case loading
        case loaded
        case failed(String)
    }

    package let ref: KubeObjectRef
    @Published package private(set) var state: State = .idle
    /// The answer, line by line: the scope sentence first, always.
    @Published package private(set) var lines: [String] = []
    /// The policies read, by name: what the answer names.
    @Published package private(set) var policies: [String] = []

    /// At most this many pods and namespaces are listed.
    nonisolated package static let limit = 500

    private let client: KubeClient?
    private var task: Task<Void, Never>?

    package init(ref: KubeObjectRef, client: KubeClient?) {
        self.ref = ref
        self.client = client
    }

    package func fail(_ reason: String) {
        guard state != .loaded else { return }
        state = .failed(reason)
        lines = [KubeReachability.scope]
    }

    /// Read once (`again`: Refresh), off the pod's or Service's object.
    package func load(_ object: KubeObject, again: Bool = false) {
        guard state != .loading, again || state == .idle else { return }
        guard let client else { return fail("Kubernetes is off, or the context is gone.") }
        guard let namespace = ref.namespace else { return fail("An object without a namespace.") }
        state = .loading
        let data = object.data
        let isService = ref.isService
        let segment = KubePath.segment(namespace)
        task?.cancel()
        task = Task { [weak self] in
            async let policyRead = Self.read(client, "/apis/networking.k8s.io/v1/namespaces/\(segment)/networkpolicies")
            async let podRead = Self.read(client, KubePath.query("/api/v1/namespaces/\(segment)/pods", [("limit", "\(Self.limit)")]))
            async let namespaceRead = Self.read(client, KubePath.query("/api/v1/namespaces", [("limit", "\(Self.limit)")]))
            let (policies, pods, namespaces) = await (policyRead, podRead, namespaceRead)
            guard !Task.isCancelled, let self else { return }
            guard case .success(let policyBody) = policies else {
                if case .failure(let said) = policies { self.fail("Couldn't list NetworkPolicies in \(namespace): \(said)") }
                return
            }
            let podBody = (try? pods.get())
            let namespaceBody = (try? namespaces.get())
            let made = await KubeBlocking.run { () -> Made in
                Self.answer(object: data, isService: isService, policies: policyBody, pods: podBody, namespaces: namespaceBody)
            }
            guard !Task.isCancelled else { return }
            self.lines = made.lines
            self.policies = made.policies
            self.state = .loaded
        }
    }

    package struct Made: Sendable, Equatable {
        package var lines: [String]
        package var policies: [String]
    }

    private enum Read: Sendable {
        case success(Data)
        case failure(String)

        func get() throws -> Data {
            guard case .success(let data) = self else { throw CancellationError() }
            return data
        }
    }

    nonisolated private static func read(_ client: KubeClient, _ path: String) async -> Read {
        do {
            return .success(try await client.get(path).body)
        } catch {
            return .failure(await MainActor.run { KubernetesModel.said(error) })
        }
    }

    nonisolated private static func items(_ body: Data?) -> [[String: Any]]? {
        guard let body, let list = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any] else { return nil }
        return list["items"] as? [[String: Any]] ?? []
    }

    nonisolated private static func continues(_ body: Data?) -> Bool {
        guard let body, let list = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any] else { return false }
        return ((list["metadata"] as? [String: Any])?["continue"] as? String).map { !$0.isEmpty } ?? false
    }

    /// The answer from what was read: a pod's, or a Service's for each
    /// distinct set of labels among the pods it selects (at most three).
    /// Pure.
    nonisolated package static func answer(object data: Data, isService: Bool, policies: Data, pods: Data?, namespaces: Data?) -> Made {
        let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        let read = (items(policies) ?? []).compactMap(KubeNetworkPolicy.init(json:))
        let listed = (items(pods) ?? []).compactMap(KubeReachPod.init(json:))
        let labels: [String: [String: String]]? = items(namespaces).map { list in
            Dictionary(
                list.compactMap { item -> (String, [String: String])? in
                    let metadata = item["metadata"] as? [String: Any] ?? [:]
                    guard let name = metadata["name"] as? String else { return nil }
                    return (name, (metadata["labels"] as? [String: Any] ?? [:]).compactMapValues { $0 as? String })
                }, uniquingKeysWith: { first, _ in first })
        }
        let world = KubeReachWorld(policies: read, pods: listed, namespaces: continues(namespaces) ? nil : labels)
        var notes: [String] = []
        if pods == nil { notes.append("The namespace's pods couldn't be listed: no pod is named below, only the rules.") }
        if continues(pods) { notes.append("More than \(limit) pods in the namespace: only the first \(limit) are named.") }
        if read.isEmpty { notes.append("No NetworkPolicy in this namespace.") }
        var lines: [String]
        if isService {
            lines = serviceAnswer(object, world: world)
        } else if let pod = KubeReachPod(json: object) {
            lines = KubeReachability.report(for: pod, in: world)
        } else {
            lines = [KubeReachability.scope, "", "This pod couldn't be read."]
        }
        if !notes.isEmpty { lines += [""] + notes }
        return Made(lines: lines, policies: read.map(\.name).sorted())
    }

    nonisolated private static func serviceAnswer(_ object: [String: Any], world: KubeReachWorld) -> [String] {
        let metadata = object["metadata"] as? [String: Any] ?? [:]
        let said = "\(metadata["namespace"] as? String ?? "")/\(metadata["name"] as? String ?? "")"
        let selector = ((object["spec"] as? [String: Any])?["selector"] as? [String: Any] ?? [:]).compactMapValues { $0 as? String }
        guard !selector.isEmpty else {
            return [KubeReachability.scope, "", "Service \(said) has no selector: its endpoints are set by hand, so its pods aren't known here."]
        }
        let namespace = metadata["namespace"] as? String
        let picked = world.pods.filter { $0.namespace == namespace && KubePolicySelector(labels: selector).matches($0.labels) }
        guard !picked.isEmpty else {
            return [KubeReachability.scope, "", "Service \(said) selects no listed pod (\(KubePolicySelector(labels: selector).said))."]
        }
        // Pods with the same labels are selected by the same policies: one answer each.
        var seen: [[String: String]] = []
        var representatives: [KubeReachPod] = []
        for pod in picked where !seen.contains(pod.labels) {
            seen.append(pod.labels)
            representatives.append(pod)
        }
        var lines = [
            KubeReachability.scope, "", "Service \(said) selects \(picked.count) pod\(picked.count == 1 ? "" : "s"); a connection through it reaches one of them, so their ingress answers for it.",
        ]
        for pod in representatives.prefix(3) {
            lines.append("")
            lines += Array(KubeReachability.report(for: pod, in: world).dropFirst(2))
        }
        if representatives.count > 3 { lines += ["", "And \(representatives.count - 3) more sets of labels among its pods: open one of them for its answer."] }
        return lines
    }

    /// Navigated away: whatever is being read is dropped.
    package func cancel() {
        task?.cancel()
        task = nil
        if state == .loading { state = .idle }
    }
}
