#if E2E
import AppKit
import Foundation

/// Follows (K8S-N1), in the `kubernetes` scenario against `FakeKubeAPI`:
///
/// - **A rollout followed to its end.** A Deployment rolling out in
///   fake-dev/shop, followed from a tab: while it goes it takes one of the
///   background watches' places; rolled out, that tab — not the one in
///   front — is marked done, and the follow ends by itself. Reads only.
/// - **Stuck.** One past its progress deadline marks the tab failed, Ask
///   Why on the mark, in the follow's own words.
/// - **From the page.** Follow Rollout says it follows; a write's rollout
///   is followed when Settings says so.
extension E2ERunner {
    package func kubernetesFollow(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        let follows = KubeFollows.shared
        let afterWrites = follows.afterWrites
        let opened = Set(app.store.tabs.map(\.id))
        var ended: [(follow: KubeFollow, end: KubeFollowEnd, tab: Tab)] = []
        app.kubernetesFollowRecorder = { ended.append(($0, $1, $2)) }
        follows.interval = .milliseconds(200)
        defer {
            follows.stopAll()
            follows.interval = nil
            follows.afterWrites = afterWrites
            app.kubernetesFollowRecorder = nil
            for name in ["followed", "stalls"] { fake.delete("deployments.apps", name, namespace: "shop") }
            app.closeTabsWithoutAsking(app.store.tabs.filter { !opened.contains($0.id) })
        }
        func deployment(updated: Int, stuck: Bool = false) -> [String: Any] {
            var status: [String: Any] = ["observedGeneration": 2, "replicas": 2, "updatedReplicas": updated, "availableReplicas": updated]
            if stuck { status["conditions"] = [["type": "Progressing", "status": "False", "reason": "ProgressDeadlineExceeded"]] }
            return ["metadata": ["generation": 2], "spec": ["replicas": 2], "status": status]
        }
        for name in ["followed", "stalls"] {
            fake.add("deployments.apps", name, namespace: "shop", values: ["Ready": "1/2", "Up-to-date": 1, "Available": 1], fields: deployment(updated: 1))
        }
        app.newTab(in: FileManager.default.temporaryDirectory)
        guard let origin = app.store.selected, !opened.contains(origin.id) else { return check("a tab to follow from", false) }
        app.newTab(in: FileManager.default.temporaryDirectory)
        guard let front = app.store.selected, front !== origin else { return check("another tab in front", false) }
        let ref = KubeObjectRef(context: "fake-dev", kind: .deployments, namespace: "shop", name: "followed")
        let budget = KubeAttentionWatches.shared.budget()

        check("a rollout is followed", follows.start(ref, origin: origin.id) == nil && follows.following(ref) != nil)
        check("taking one of the background watches' places", KubeAttentionWatches.shared.budget() == budget - 1, "\(KubeAttentionWatches.shared.budget())")
        fake.forgetRequests()
        try? await Task.sleep(for: .milliseconds(800))
        check("nothing said while it rolls out", ended.isEmpty)
        fake.setFields("deployments.apps", "followed", namespace: "shop", deployment(updated: 2))
        check("rolled out, its end is said", await eventually(10) { !ended.isEmpty }, "\(ended.map(\.end.text))")
        let done = ended.first
        check("on the tab it began in, not the one in front", done?.tab === origin)
        check("done", done?.end.failed == false && done?.end.text == "deploy/followed rolled out — fake-dev · shop", done?.end.text ?? "none")
        check("the tab marked done", origin.activity.mark == .done && origin.activity.note == done?.end.text, "\(origin.activity.mark)")
        check("the follow ends by itself", follows.following(ref) == nil && KubeAttentionWatches.shared.budget() == budget)
        check(
            "reads only: its object's GETs", fake.writes.isEmpty && fake.requests.allSatisfy { $0.method == "GET" },
            "\(fake.writes.map(\.path))")

        // Stuck: Ask Why on the mark.
        ended = []
        let stalls = KubeObjectRef(context: "fake-dev", kind: .deployments, namespace: "shop", name: "stalls")
        check("another followed", follows.start(stalls, origin: origin.id) == nil)
        fake.setFields("deployments.apps", "stalls", namespace: "shop", deployment(updated: 1, stuck: true))
        check("stuck, its end is said", await eventually(10) { !ended.isEmpty })
        let stuck = ended.first?.end
        check("failed, with something to ask about", stuck?.failed == true && stuck?.asksWhy == true, stuck?.text ?? "none")
        check("the tab marked failed", origin.activity.mark == .failed)
        check("Ask Why on the mark, in the follow's words", origin.kubeAlerts.first?.note == stuck?.text, origin.kubeAlerts.first?.note ?? "none")
        check("its menu offers it", app.kubernetesAttentionMenuItem(for: origin)?.title.hasPrefix("Ask an Agent Why… (deploy/stalls") == true)

        // From the page, and after a write.
        page.followRollout(ref)
        check("Follow Rollout says it follows", page.writeStatus?.text.hasPrefix("Following deploy/followed's rollout") == true, page.writeStatus?.text ?? "none")
        check("once", follows.follows.filter { $0.ref == ref }.count == 1)
        follows.stopAll()
        check("an isolated run follows no write unless told", !follows.followAfterWrite(ref))
        follows.afterWrites = { true }
        check("told, a write's rollout is followed", follows.followAfterWrite(ref) && follows.following(ref) != nil)
        check("a pod's isn't", !follows.followAfterWrite(KubeObjectRef(context: "fake-dev", kind: .pods, namespace: "shop", name: "web-1")))
    }
}
#endif
