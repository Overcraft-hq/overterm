import Combine
import Foundation

/// The follows going (K8S-N1): each a GET of its object every few seconds
/// through the context's proxy in a background slot — the attention
/// watches' — until it settles, its deadline passes or it is stopped.
/// Each one takes a place of `kubernetes.backgroundWatches`: while it goes,
/// one bound namespace fewer is watched (`KubeAttentionWatches.budget`),
/// and no more follow than that at once. Reads only.
@MainActor
package final class KubeFollows: ObservableObject {
    package static let shared = KubeFollows()

    @Published package private(set) var follows: [KubeFollow] = []
    /// A follow that settled (or gave up), with how: the windows mark its tab.
    package let ends = PassthroughSubject<(KubeFollow, KubeFollowEnd), Never>()

    package let kubernetes: KubernetesModel
    package var enabled: () -> Bool = { Settings.shared.kubernetesEnabled }
    /// Whether a write's rollout is followed after it. An isolated run or a
    /// unit test follows only when its scenario says so: a follow its
    /// fake's rollout never ends would hold a background place for 15 min.
    package var afterWrites: () -> Bool = { Settings.shared.kubernetesFollowAfterWrite && !AppEnvironment.guardsKubeconfig }
    /// At most this many at once: they share the background watches' places.
    package var limit: () -> Int = { Settings.shared.kubernetesBackgroundWatches }
    /// The context's client (a test's connection instead).
    package var clientFor: ((KubeContext) -> KubeClient)?
    package var contexts: (() async -> KubeContextList?)?
    /// The tab a follow begins in: the key window's selected one (set by the shell).
    package var originTab: () -> UUID? = { nil }
    /// Whether `commit` holds `target` in `checkout` (it, or one after it).
    package var holds: (_ commit: String, _ target: String, _ checkout: String) async -> KubeFollowEnd.Holds = KubeFollows.gitHolds
    package var now: () -> Date = { Date() }
    /// A read that fails this many times in a row stops the follow.
    package var attempts = 5
    /// The pause between reads, when not the follow's own (tests, scenarios).
    package var interval: Duration?

    private var tasks: [UUID: Task<Void, Never>] = [:]

    package init(kubernetes: KubernetesModel = .shared) {
        self.kubernetes = kubernetes
    }

    /// Followed; nil, or why it can't be. The same object and target
    /// followed already isn't followed twice (that one goes on).
    @discardableResult
    package func start(_ ref: KubeObjectRef, target: KubeFollow.Target = .rollout, origin: UUID? = nil) -> String? {
        guard enabled() else { return "Kubernetes is off." }
        if case .rollout = target, !KubeFollow.followsRollout(ref.kind) {
            return "Only a Deployment's, a StatefulSet's or a DaemonSet's rollout can be followed."
        }
        let follow = KubeFollow(ref: ref, target: target, startedAt: now(), origin: origin ?? originTab())
        if follows.contains(where: { $0.sameAs(follow) }) { return nil }
        guard follows.count < limit() else {
            return "Following \(follows.count) already — as many as Settings ▸ Kubernetes ▸ Bound namespaces watched at once allows."
        }
        follows.append(follow)
        KubeAttentionWatches.shared.refresh()
        tasks[follow.id] = Task { [weak self] in await self?.run(follow) }
        return nil
    }

    /// Stopped by hand: no mark.
    package func stop(_ id: UUID) {
        tasks.removeValue(forKey: id)?.cancel()
        guard follows.contains(where: { $0.id == id }) else { return }
        follows.removeAll { $0.id == id }
        KubeAttentionWatches.shared.refresh()
    }

    package func stopAll() { follows.map(\.id).forEach(stop) }

    package func following(_ ref: KubeObjectRef) -> KubeFollow? { follows.first { $0.ref == ref } }

    private func end(_ follow: KubeFollow, _ end: KubeFollowEnd) {
        tasks.removeValue(forKey: follow.id)
        guard follows.contains(where: { $0.id == follow.id }) else { return }
        follows.removeAll { $0.id == follow.id }
        KubeAttentionWatches.shared.refresh()
        ends.send((follow, end))
    }

    // MARK: The reads

    private func run(_ follow: KubeFollow) async {
        var failures = 0
        // The context looked up once (the kubeconfig read locally), again after a failure.
        var client: KubeClient?
        while !Task.isCancelled {
            do {
                if client == nil { client = try await self.client(follow) }
                if let settled = try await read(follow, client: client!) { return end(follow, settled) }
                failures = 0
            } catch let error as KubeAPIError where error.isNotFound {
                return end(follow, .gone(follow))
            } catch is CancellationError {
                return
            } catch {
                client = nil
                failures += 1
                if failures >= attempts { return end(follow, .unreadable(follow, KubernetesModel.said(error))) }
            }
            try? await Task.sleep(for: interval ?? follow.interval)
        }
    }

    private struct NoContext: Error, LocalizedError {
        var name: String
        var errorDescription: String? { "\(name) is no longer in the kubeconfig" }
    }

    private func client(_ follow: KubeFollow) async throws -> KubeClient {
        let list: KubeContextList?
        if let contexts { list = await contexts() } else { list = await kubernetes.contextsForAgents() }
        guard let context = list?.context(named: follow.ref.context) else { throw NoContext(name: follow.ref.context) }
        return clientFor?(context) ?? kubernetes.attentionClient(for: context)
    }

    /// One read: how it ended, or nil while it goes on.
    private func read(_ follow: KubeFollow, client: KubeClient) async throws -> KubeFollowEnd? {
        let ref = follow.ref
        let path = ref.kind.path(namespace: ref.namespace, name: ref.name)
        let data = try await client.get(path, maxBytes: KubeFollows.maxBytes)
        let at = now()
        switch follow.target {
        case .rollout:
            let rollout = await KubeBlocking.run {
                (try? JSONSerialization.jsonObject(with: data) as? [String: Any]).flatMap(KubeRollout.of)
            }
            return KubeFollowEnd.rollout(rollout, follow, now: at)
        case .commit(let target, let checkout):
            guard let object = await KubeBlocking.run({ try? KubeGitOpsSummary.object(data, readAt: at) }) else {
                return KubeFollowEnd("\(follow.object) isn't an Argo CD or Flux object — \(follow.place)", failed: true)
            }
            var applied = KubeFollowEnd.Holds.no
            var shown: String?
            if case .commit(let commit, _) = KubeGitOpsReach.applied(object, source: 0, peers: [:]) {
                applied = await holds(commit, target, checkout)
                shown = String(commit.prefix(7))
            }
            var attempted: KubeFollowEnd.Holds?
            let attempt = KubeGitOpsReach.attempted(object)
            if applied != .yes, let commit = attempt?.commit { attempted = await holds(commit, target, checkout) }
            return KubeFollowEnd.commit(follow, applied: applied, appliedShown: shown, attempted: attempted, attemptReason: attempt?.reason, now: at)
        }
    }

    /// An object's answer read at most this big.
    package static let maxBytes = 4 << 20

    /// Git's answer, in the checkout: `commit` is `target`, or has it as
    /// an ancestor. Unknown when git hasn't the commit (not fetched).
    /// Both checked SHA-shaped before git sees them (`KubeGitOpsGitArgs`).
    package nonisolated static func gitHolds(_ commit: String, _ target: String, _ checkout: String) async -> KubeFollowEnd.Holds {
        guard let commit = KubeGitOpsGitArgs.revision(commit), let target = KubeGitOpsGitArgs.revision(target) else { return .unknown }
        if commit.hasPrefix(target) || target.hasPrefix(commit) { return .yes }
        let root = URL(fileURLWithPath: checkout, isDirectory: true)
        guard (try? await Git.run(["cat-file", "-e", commit + "^{commit}"], in: root)) != nil else { return .unknown }
        return (try? await Git.run(["merge-base", "--is-ancestor", target, commit], in: root)) != nil ? .yes : .no
    }
}

// MARK: After a write

extension KubeFollows {
    /// The page's writes whose rollout is followed after them.
    package nonisolated static func followsAfter(_ verb: KubeWriteVerb) -> Bool {
        switch verb {
        case .restart, .scale, .resume, .resize: true
        default: false
        }
    }

    /// A workload a write just changed, followed when Settings says so:
    /// true when it is followed now.
    @discardableResult
    package func followAfterWrite(_ ref: KubeObjectRef) -> Bool {
        guard afterWrites(), KubeFollow.followsRollout(ref.kind) else { return false }
        return start(ref) == nil
    }
}
