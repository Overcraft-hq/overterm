#if E2E
import AppKit
import Foundation

/// My Access (K8S-G7), in the `kubernetes` scenario after Docker's part:
///
/// - On fake-prod (writable) in shop and payments: a SelfSubjectRulesReview
///   a namespace through its writable socket, and who the user is — reviews
///   only, nothing written; the grid drawn, kind by kind.
/// - Who holds which role: the bindings read only once its tab shows, a
///   role found by a subject's name.
/// - On fake-dev (read-only, its socket takes no POST): `kubectl auth can-i
///   --list` (the stand-in's table), nothing sent to the fake's socket.
extension E2ERunner {
    package func kubernetesMyAccess(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI, canI: URL) async {
        // The page as it was found: the scenario's end toggles it on again.
        let wasShown = app.store.showingOverlay == .kubernetes
        if !wasShown { app.toggleKubernetesPage(nil) }
        page.closeDetail()
        defer {
            page.closeMyAccess()
            if !wasShown, app.store.showingOverlay == .kubernetes { app.toggleKubernetesPage(nil) }
            fake.userName = nil
            fake.forgetRequests()
            if model.selectedName != "fake-dev" { model.select("fake-dev") }
            model.setScope(.namespace("shop"))
        }
        fake.serveRBAC()
        fake.userName = "alice"
        fake.setAccessRules(
            [["verbs": ["get", "list", "watch"], "apiGroups": ["*"], "resources": ["*"]], ["verbs": ["delete"], "apiGroups": [""], "resources": ["pods"]]],
            namespace: "shop")
        fake.setAccessRules([["verbs": ["get"], "apiGroups": [""], "resources": ["pods"]]], namespace: "payments")
        fake.addBinding("readers", namespace: "shop", roleKind: "Role", role: "reader", subjects: [["kind": "User", "name": "alice"]])
        fake.addBinding("platform-admins", roleKind: "ClusterRole", role: "cluster-admin", subjects: [["kind": "Group", "name": "platform"]])

        model.select("fake-prod")
        check("fake-prod is discovered", await eventually(15) { model.selectedName == "fake-prod" && !model.catalog.kinds(in: .workloads).isEmpty })
        model.setScope(.of(["shop", "payments"]))
        fake.forgetRequests()
        page.openMyAccess()
        guard let session = page.myAccess else { return check("My Access opens", false) }
        check("it reviews the namespaces shown", session.namespaces == ["payments", "shop"], "\(session.namespaces)")
        check("reviewed", await eventually(15) { session.state == .loaded }, "\(session.answers)")
        let pods = session.namespacedRows.first { $0.kind.fullName == "pods" }?.cells.map { $0?.said }
        check("pods: get in payments, read and delete in shop", pods == ["get", "read, delete"], "\(String(describing: pods)) \(session.notes)")
        check("who the cluster takes the user for", session.whoAmI?.hasPrefix("alice") == true, session.whoAmI ?? "")
        check(
            "reviews only, nothing written",
            !fake.writes.isEmpty && fake.writes.allSatisfy { $0.path == FakeKubeAPI.rulesReviewPath || $0.path == FakeKubeAPI.whoAmIPath },
            "\(fake.writes)")
        check("the bindings aren't read before their tab shows", !fake.requests.contains { $0.path.contains("rolebindings") })
        check("drawn", await shownText(15) { $0.contains("My Access") } != nil)
        check("its cells drawn", await shownText(15) { $0.contains("read, delete") } != nil)

        session.tab = .holders
        check("the holders read", await eventually(15) { session.holdersState == .loaded }, "\(session.holderNotes)")
        session.filter = "alice"
        check("a role found by its subject", session.holdings.holdings.map(\.role.said) == ["Role shop/reader"], "\(session.holdings.holdings.map(\.role.said))")
        check("its binding drawn", await shownText(15) { $0.contains("RoleBinding shop/readers") } != nil)
        check("still nothing written", fake.writes.allSatisfy { $0.path == FakeKubeAPI.rulesReviewPath || $0.path == FakeKubeAPI.whoAmIPath })
        check("Esc closes it", page.press("\u{1B}") && page.myAccess == nil)

        // A read-only context: kubectl's list, never a POST to its socket.
        guard let dev = model.contexts.context(named: "fake-dev"), !dev.isWritable else { return check("fake-dev is read-only", false) }
        fake.forgetRequests()
        page.openMyAccess(dev)
        guard let devSession = page.myAccess else { return check("My Access opens on fake-dev", false) }
        check("fake-dev reviewed", await eventually(20) { devSession.state == .loaded }, "\(devSession.answers)")
        let devPods = devSession.namespacedRows.first { $0.kind.fullName == "pods" }?.cells.first??.said
        check("from kubectl auth can-i --list", devPods == "read", "\(String(describing: devPods)) \(devSession.notes)")
        let asked = (try? String(contentsOf: canI, encoding: .utf8)) ?? ""
        check("kubectl was asked with --context fake-dev", asked.contains("auth can-i --list --context fake-dev"), asked)
        check("no POST reached the fake", fake.writes.isEmpty, "\(fake.writes)")
    }
}
#endif
