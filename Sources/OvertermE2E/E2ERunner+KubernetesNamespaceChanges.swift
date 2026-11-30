#if E2E
import AppKit
import Foundation

/// A namespace's History (K8S-N5), in the `kubernetes` scenario after the
/// workload timeline's (its `hist` Deployment, revisions, scaling, the
/// ReplicaSet's warning and Helm's records are in fake-dev's shop):
///
/// - Opened from the Namespaces list as a workload's History is, it reads
///   bounded lists once and nothing else: no write, no Secret read whole.
/// - One feed, newest first: the ReplicaSet's warning, the Deployment's
///   scaling within the hour; six hours bring its rollouts and Helm's
///   revisions, read again from nothing.
/// - Drawn; a row opens its object.
extension E2ERunner {
    package func kubernetesNamespaceChanges(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        if app.store.showingOverlay != .kubernetes { app.toggleKubernetesPage(nil) }
        defer { page.closeDetail() }
        if model.selectedName != "fake-dev" { model.select("fake-dev") }
        model.setScope(.namespace("shop"))
        page.filter = ""
        page.applySelector()
        guard await eventually(15, { model.discovery?.kind("namespaces") != nil }), let namespaces = model.discovery?.kind("namespaces") else {
            return check("fake-dev serves Namespaces", false)
        }
        page.closeDetail()
        page.showKind(namespaces)
        check("the Namespaces list", await eventually(15) { model.rows[KubeRowID(namespace: nil, name: "shop")] != nil })
        fake.forgetRequests()
        page.selection = ["shop"]
        check("a namespace has History, opened as a workload's is", page.openHistory() && page.detailTab == .history && page.detail?.ref.isNamespace == true)
        guard let changes = page.detail?.changes else { return check("its changes", false) }
        check("read", await eventually(15) { changes.state == .loaded }, "\(changes.state)")
        let feed = changes.changes
        let times = feed.compactMap(\.time)
        check("newest first", zip(times, times.dropFirst()).allSatisfy { $0 >= $1 } && times.count == feed.count)
        check("the ReplicaSet's warning", feed.contains { $0.kind == .warning && $0.subject == "rs/hist-cccc" }, "\(feed.map { "\($0.kind) \($0.subject)" })")
        check("the Deployment's scaling", feed.contains { $0.kind == .scale && $0.subject == "deploy/hist" })
        check("reads only", fake.writes.isEmpty)
        check(
            "bounded lists, no Secret read whole",
            fake.requests.filter { $0.path.hasSuffix("/replicasets") || $0.path.hasSuffix("/pods") || $0.path.hasSuffix("/events") }
                .allSatisfy { $0.query["limit"] != nil }
                && !fake.requests.contains { $0.path.hasPrefix("/api/v1/namespaces/shop/secrets/") },
            "\(fake.requests.map(\.path))")
        fake.forgetRequests()
        changes.show(window: 6 * 3600)
        check(
            "six hours: its rollouts and Helm's revisions", await eventually(5) { changes.changes.contains { $0.kind == .helm } && changes.changes.contains { $0.kind == .rollout } },
            "\(changes.changes.map { "\($0.kind) \($0.subject)" })")
        check("read from nothing", fake.requests.isEmpty)
        check("drawn", await shownText(15) { $0.contains("deploy/hist") } != nil)
        if let scaled = changes.changes.first(where: { $0.kind == .scale }), let ref = page.detail?.ref {
            page.openNamespaceChange(scaled, in: ref)
            check("a row opens its object", await eventually(5) { page.detail?.ref.name == "hist" && page.detail?.ref.kind.resource == "deployments" })
        }
    }
}
#endif
