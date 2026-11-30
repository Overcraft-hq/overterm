import Foundation

/// Follow Rollout (K8S-N1): a workload's rollout followed by hand, the tab
/// you were in marked when it is complete or stuck — or the follow going
/// stopped. A follow a write started is the same follow.
extension KubernetesPageModel {
    package func followVerbs(for picked: [KubeRow]) -> [ResourceVerb] {
        guard picked.count == 1, let row = picked.first, let ref = ref(for: row.id.description), KubeFollow.followsRollout(ref.kind) else { return [] }
        let follows = KubeFollows.shared
        if let going = follows.following(ref) {
            return [
                ResourceVerb(title: "Stop Following Rollout", symbol: "eye.slash", group: 3) { [weak self] in
                    follows.stop(going.id)
                    self?.writeStatus = .done("Stopped following \(going.object)'s rollout")
                }
            ]
        }
        let full = follows.follows.count >= follows.limit()
        return [
            ResourceVerb(
                title: "Follow Rollout", symbol: "eye", unavailable: full ? "As many follows going as background watches allowed" : nil, group: 3
            ) { [weak self] in self?.followRollout(ref) }
        ]
    }

    /// Followed now — or why not, said over the list.
    package func followRollout(_ ref: KubeObjectRef) {
        if let refused = KubeFollows.shared.start(ref) {
            commandProblem = refused
            return
        }
        writeStatus = .done("\(KubeFollows.shared.following(ref)?.said ?? "Following its rollout") — the tab is marked when it ends")
    }
}
