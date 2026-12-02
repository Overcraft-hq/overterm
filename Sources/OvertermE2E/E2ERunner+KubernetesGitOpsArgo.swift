#if E2E
import AppKit
import Foundation

/// K8S-G3 against the fake API server, never a real cluster, on
/// `kind-fake` (local, writable) with the window's own sheets: an
/// Application's Hard Refresh sets the annotation's `hard`; Turn Off
/// Auto-Sync names the prune and self-heal that go with it and takes
/// `automated` away; Terminate Operation is refused while nothing runs,
/// then sets a running one's phase `Terminating`; Roll Back from the
/// detail's History runs argocd's rollback in a tab — recorded, not
/// typed — pinned to Argo CD's namespace. Every sheet is ended by the runner.
extension E2ERunner {
    package func kubernetesGitOpsArgoVerbs(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        let opened = Set(app.store.tabs.map(\.id))
        var recorded: [(command: String, tab: Tab)] = []
        recordKubernetesCommands { recorded.append(($0, $1)) }
        defer {
            app.kubernetesCommandRecorder = nil
            app.closeTabsWithoutAsking(app.store.tabs.filter { !opened.contains($0.id) })
        }
        let apps = "applications.argoproj.io"
        let row = KubeRowID(namespace: "shop", name: "acme-rollback")
        fake.add(
            apps, row.name, namespace: "shop",
            fields: [
                "spec": [
                    "destination": ["server": "https://kubernetes.default.svc", "namespace": "shop"],
                    "syncPolicy": ["automated": ["prune": true, "selfHeal": true]],
                ],
                "status": [
                    "sync": ["status": "Synced"], "health": ["status": "Healthy"],
                    "history": [["id": 4, "revision": "a4a4a4a4"], ["id": 5, "revision": "b5b5b5b5"], ["id": 6, "revision": "c6c6c6c6"]],
                ],
            ])
        // Argo CD's argocd-cm in argocd is kubernetesGitOpsVerbs' own, its caller's.
        defer { fake.delete(apps, row.name, namespace: "shop") }
        func object() -> [String: Any] { fake.object(apps, row.name, namespace: "shop") ?? [:] }
        func confirmSheet() { if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) } }
        guard await showKubernetesKind(model, page, "applications", row: row) else { return }
        page.selection = [row.description]
        guard let ref = page.writeTarget else { return check("the Application is the write's target", false) }
        func verb(_ title: String) -> ResourceVerb? { page.verbs(for: [row.description]).first { $0.title == title } }
        check(
            "the new verbs are in its menu, once reviewed",
            await eventually(10) {
                [KubeWriteVerb.hardRefresh, .terminateOperation, .autoSyncOff, .autoSyncOn].allSatisfy { verb($0.title)?.unavailable == nil }
                    && verb(KubeTabWrite.title(.argoRollback))?.unavailable == nil
            }, page.verbs(for: [row.description]).map { "\($0.title) \($0.unavailable ?? "")" }.joined(separator: "; "))

        // Hard Refresh.
        page.writeStatus = nil
        verb(KubeWriteVerb.hardRefresh.title)?.perform()
        check("the hard refresh is asked", await eventually(10) { self.window.attachedSheet != nil }, "\(String(describing: page.writeStatus))")
        let hard = sheetTexts().joined(separator: "\n")
        check("naming it and the annotation", hard.contains("Hard refresh application shop/acme-rollback?") && hard.contains("refresh=hard"), hard)
        confirmSheet()
        check(
            "confirmed, Argo CD is asked for a hard one",
            await eventually(10) { ((object()["metadata"] as? [String: Any])?["annotations"] as? [String: String])?[KubeGitOps.refresh] == "hard" })

        // Roll Back while auto-sync is on: refused, nothing asked.
        page.writeStatus = nil
        page.runTabWrite(.argoRollback, on: ref, entry: 5)
        check(
            "a rollback with auto-sync on is refused", await eventually(10) { page.writeStatus == .failed(KubeGitOps.rollbackAutoSync) } && window.attachedSheet == nil,
            "\(String(describing: page.writeStatus))")

        // Turn Off Auto-Sync: what goes with it said.
        page.writeStatus = nil
        page.write(.autoSyncOff, on: ref)
        check("turning auto-sync off is asked", await eventually(10) { self.window.attachedSheet != nil }, "\(String(describing: page.writeStatus))")
        let off = sheetTexts().joined(separator: "\n")
        check(
            "naming its prune and self-heal",
            off.contains("Turn off auto-sync of application shop/acme-rollback?") && off.contains("Its prune and self-heal settings go with it"), off)
        confirmSheet()
        check("confirmed, automated is taken away", await eventually(10) { !KubeGitOps.ArgoAutoSync(object()).present })

        // Terminate Operation: nothing runs, refused; a running one, Terminating.
        page.writeStatus = nil
        page.write(.terminateOperation, on: ref)
        check(
            "nothing to terminate", await eventually(10) { page.writeStatus == .failed("No operation is running on application shop/acme-rollback: nothing to terminate.") },
            "\(String(describing: page.writeStatus))")
        fake.modify(apps, row.name, namespace: "shop") { body in
            var status = body["status"] as? [String: Any] ?? [:]
            status["operationState"] = ["phase": "Running", "startedAt": FakeKubeAPI.time(Date().addingTimeInterval(-60))]
            body["status"] = status
        }
        page.writeStatus = nil
        page.write(.terminateOperation, on: ref)
        check("the terminate is asked", await eventually(10) { self.window.attachedSheet != nil }, "\(String(describing: page.writeStatus))")
        let terminate = sheetTexts().joined(separator: "\n")
        check("naming it", terminate.contains("Terminate application shop/acme-rollback's operation?"), terminate)
        confirmSheet()
        check(
            "confirmed, its phase is Terminating",
            await eventually(10) { KubeGitOps.operationGoing(object()) == "Terminating" })

        // Roll Back to entry 5, as the detail's History asks it.
        page.writeStatus = nil
        page.runTabWrite(.argoRollback, on: ref, entry: 5)
        check("the rollback is asked", await eventually(10) { self.window.attachedSheet != nil }, "\(String(describing: page.writeStatus))")
        let rollback = sheetTexts().joined(separator: "\n")
        let line = "env -u ARGOCD_SERVER -u ARGOCD_AUTH_TOKEN -u ARGOCD_OPTS argocd app rollback acme-rollback 5 --app-namespace shop --core --kube-context kind-fake"
        check(
            "naming the entry and the command its tab runs",
            rollback.contains("Roll back application shop/acme-rollback to history entry 5") && rollback.contains(line), rollback)
        check("nothing recorded while it asks", recorded.isEmpty)
        confirmSheet()
        check("confirmed, it is recorded, not typed", await eventually(10) { recorded.count == 1 }, "\(String(describing: page.writeStatus))")
        check("argocd's rollback", recorded.first?.command == line, recorded.first?.command ?? "")
        check("pinned to Argo CD's namespace", recorded.first?.tab.kubePin?.namespace == "argocd", "\(String(describing: recorded.first?.tab.kubePin))")
        if app.store.showingOverlay != .kubernetes { app.showKubernetesPage() }
        page.writeStatus = nil
    }
}
#endif
