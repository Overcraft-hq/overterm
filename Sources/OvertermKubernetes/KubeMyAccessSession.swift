import Foundation

/// A namespace's rules, or why they couldn't be had.
package enum KubeRulesAnswer: Equatable, Sendable {
    case rules(KubeAccessRules)
    case failed(String)
}

extension KubeClient {
    /// A review's POST — a SelfSubjectRulesReview, a SelfSubjectReview —
    /// through the (writable) context's socket: it reads and changes
    /// nothing, but a read-only socket refuses every method but GET.
    private func postReview(_ request: KubeWriteRequest) async -> Result<Data, KubeReviewFailure> {
        guard connection.writable else { return .failure(KubeReviewFailure(reason: "The context is read-only: its socket takes no review.", status: nil)) }
        do {
            let response = try await connection.write(
                request.method, request.path, body: request.body, headers: [("Content-Type", request.contentType), ("Accept", "application/json")])
            guard (200..<300).contains(response.status) else {
                if let problem = KubeProxyProblem.classify(
                    status: response.status, contentType: response.header("Content-Type"),
                    text: String(decoding: response.body.prefix(4096), as: UTF8.self), stderr: "", signIn: connection.signIn)
                {
                    return .failure(KubeReviewFailure(reason: problem.reason, status: response.status))
                }
                return .failure(KubeReviewFailure(reason: KubeAPIError.from(response).message, status: response.status))
            }
            return .success(response.body)
        } catch {
            return .failure(KubeReviewFailure(reason: KubernetesModel.said(Self.mapped(error, signIn: connection.signIn)), status: nil))
        }
    }

    /// What this user may do in `namespace`: a SelfSubjectRulesReview.
    package func rulesReview(namespace: String) async -> KubeRulesAnswer {
        switch await postReview(KubeRulesReview.request(namespace: namespace)) {
        case .failure(let failure): return .failed(failure.reason)
        case .success(let body):
            guard let rules = KubeAccessRules.review(body) else { return .failed("The rules review's answer couldn't be read.") }
            return .rules(rules)
        }
    }

    /// Who the cluster takes this user for (a SelfSubjectReview); nil
    /// where it isn't served (before 1.28) or can't be asked.
    package func whoAmI() async -> String? {
        guard case .success(let body) = await postReview(KubeRulesReview.whoAmIRequest()) else { return nil }
        return KubeRulesReview.whoAmI(body)
    }

    /// The two lists Who Holds reads: ClusterRoleBindings, and RoleBindings
    /// where the window looks — one page each, `limit` long, what was cut
    /// or refused said.
    package func roleBindings(namespaces: [String]?, limit: Int = KubeRoleHolders.bindingLimit) async -> (bindings: [KubeRoleBinding], notes: [String]) {
        var bindings: [KubeRoleBinding] = []
        var notes: [String] = []
        for (path, kind, place) in KubeRoleHolders.paths(namespaces: namespaces, limit: limit) {
            do {
                let body = try await get(path, maxBytes: KubeRoleHolders.bindingBytes)
                let read = await KubeBlocking.run { KubeRoleBinding.list(body, kind: kind) }
                bindings += read.bindings
                if read.more { notes.append("More than \(limit) \(kind)s in \(place): only \(limit) were read.") }
            } catch let error as KubeAPIError where error.isForbidden {
                notes.append("Not allowed to list \(kind)s in \(place).")
            } catch {
                notes.append("\(kind)s in \(place) couldn't be read: \(KubernetesModel.said(error))")
            }
        }
        return (bindings, notes)
    }
}

package struct KubeReviewFailure: Error, Equatable, Sendable {
    package var reason: String
    package var status: Int?
}

/// My Access (K8S-G7): what the user may do, kind by kind, in each
/// namespace the page shows (≤ 10; the context's own when it shows all),
/// and who holds which role. Read once when the window opens — and on
/// Refresh — never on a timer; dropped when it closes. The rules come
/// from a SelfSubjectRulesReview a namespace (`rules`: the writable
/// socket's POST, or `kubectl auth can-i --list` on a read-only
/// context); the holders from two lists (ClusterRoleBindings and
/// RoleBindings), read when that tab first shows.
@MainActor
package final class KubeMyAccessSession: ObservableObject {
    package typealias Rules = @Sendable (String) async -> KubeRulesAnswer
    package enum Tab: String, CaseIterable, Sendable {
        case access, holders
        package var title: String { self == .access ? "What I May Do" : "Who Holds Which Role" }
    }

    package enum State: Equatable {
        case idle
        case loading
        case loaded
    }

    package let context: KubeContext
    /// The namespaces reviewed, in order.
    package let namespaces: [String]
    /// The page showed all of them: the context's own is reviewed.
    package let allNamespaces: Bool
    /// The namespaces past the cap, left out.
    package let cut: Int
    package let kinds: (namespaced: [KubeResourceKind], cluster: [KubeResourceKind])

    @Published package var tab: Tab = .access {
        didSet { if tab == .holders { loadHolders() } }
    }
    @Published package private(set) var state: State = .idle
    /// Each namespace's answer, as it comes.
    @Published package private(set) var answers: [String: KubeRulesAnswer] = [:]
    @Published package private(set) var whoAmI: String?
    @Published package private(set) var holdersState: State = .idle
    @Published package private(set) var bindings: [KubeRoleBinding] = []
    @Published package private(set) var holderNotes: [String] = []
    @Published package var filter = ""

    private let rules: Rules
    private let client: KubeClient?
    private var task: Task<Void, Never>?
    private var holdersTask: Task<Void, Never>?
    /// How many reviews were sent, for the tests.
    package private(set) var asked = 0

    package init(context: KubeContext, scope: KubeScope, catalog: KubeKindCatalog, client: KubeClient?, rules: @escaping Rules) {
        self.context = context
        let picked = KubeMyAccess.namespaces(scope: scope, context: context)
        namespaces = picked.names
        cut = picked.cut
        allNamespaces = picked.all
        kinds = KubeMyAccess.kinds(in: catalog)
        self.client = client
        self.rules = rules
    }

    /// Read once (`again`: Refresh): a review a namespace, one after
    /// another — each may run the context's sign-in.
    package func load(again: Bool = false) {
        guard state != .loading, again || state == .idle else { return }
        state = .loading
        if again { answers = [:] }
        let namespaces = namespaces
        let rules = rules
        let client = client
        let writable = context.isWritable
        task = Task { [weak self] in
            if writable, let client, let who = await client.whoAmI() {
                guard !Task.isCancelled else { return }
                self?.whoAmI = who
            }
            for namespace in namespaces {
                guard !Task.isCancelled else { return }
                self?.asked += 1
                let answer = await rules(namespace)
                guard !Task.isCancelled, let self else { return }
                self.answers[namespace] = answer
            }
            self?.state = .loaded
        }
        if again, holdersState != .idle {
            holdersState = .idle
            loadHolders()
        }
    }

    /// The holders' two lists, read the first time their tab shows.
    package func loadHolders() {
        guard holdersState == .idle else { return }
        guard let client else {
            holderNotes = ["Kubernetes is off, or the context is gone."]
            holdersState = .loaded
            return
        }
        holdersState = .loading
        let namespaces = allNamespaces ? nil : namespaces
        holdersTask = Task { [weak self] in
            let read = await client.roleBindings(namespaces: namespaces)
            guard !Task.isCancelled, let self else { return }
            self.bindings = read.bindings
            self.holderNotes = read.notes
            self.holdersState = .loaded
        }
    }

    /// The rules of each namespace answered, in the window's order.
    package var rulesByColumn: [KubeAccessRules?] {
        namespaces.map { if case .rules(let rules) = answers[$0] { rules } else { nil } }
    }

    package var namespacedRows: [KubeMyAccess.Row] { KubeMyAccess.rows(kinds.namespaced, columns: rulesByColumn) }

    /// The cluster's kinds, from the first namespace answered.
    package var clusterRows: [KubeMyAccess.Row] {
        KubeMyAccess.rows(kinds.cluster, columns: [rulesByColumn.compactMap { $0 }.first])
    }

    package var notes: [String] {
        var notes: [String] = []
        for namespace in namespaces { if case .failed(let reason) = answers[namespace] { notes.append("\(namespace): \(reason)") } }
        notes += KubeMyAccess.notes(
            namespaces.compactMap { namespace in
                if case .rules(let rules) = answers[namespace] { (namespace, rules) } else { nil }
            })
        if cut > 0 { notes.append("\(cut) more namespace\(cut == 1 ? "" : "s") shown on the page left out: \(KubeMyAccess.namespaceCap) at most.") }
        return notes
    }

    package var holdings: (holdings: [KubeRoleHolders.Holding], cut: Int) { KubeRoleHolders.holdings(bindings, filter: filter) }

    package func cancel() {
        task?.cancel()
        holdersTask?.cancel()
        task = nil
        holdersTask = nil
    }
}
