#if E2E
import AppKit
import Foundation

/// K8S-N12's check: a CronJob of `fake-dev` with three Jobs of its own
/// (one succeeded, then two failed) and a look-alike of another's. `h` on
/// it opens its Runs tab: one bounded list of the namespace's Jobs, its
/// own as runs newest first, the next run from its schedule, K503 said
/// on the tab and in its Overview's health; Tab into the runs, ↓ and ↩
/// open a run's Job on its Logs tab, its pods' logs merged; `[` back is
/// the CronJob's Runs again. Reads only.
extension E2ERunner {
    package func kubernetesCronJobRuns(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        let wasShowing = app.store.showingOverlay == .kubernetes
        if !wasShowing { app.toggleKubernetesPage(nil) }
        let now = Date()
        fake.add(
            "cronjobs.batch", "runs-nightly", namespace: "shop", values: ["Schedule": "0 3 * * *", "Suspend": "False", "Active": 0],
            fields: ["spec": ["schedule": "0 3 * * *", "timeZone": "Europe/Istanbul", "jobTemplate": ["spec": ["template": ["spec": ["containers": []]]]]]])
        guard let uid = fake.uid("cronjobs.batch", "runs-nightly", namespace: "shop") else { return check("the CronJob added", false) }
        let owner: [[String: Any]] = [["apiVersion": "batch/v1", "kind": "CronJob", "name": "runs-nightly", "uid": uid, "controller": true]]
        func job(_ name: String, hoursAgo: Double, _ status: [String: Any]) {
            let at = now.addingTimeInterval(-hoursAgo * 3600)
            fake.add(
                "jobs.batch", name, namespace: "shop", annotations: [KubeCronJobRun.scheduledAnnotation: FakeKubeAPI.time(at)], created: at,
                fields: [
                    "metadata": ["ownerReferences": owner],
                    "spec": ["selector": ["matchLabels": ["job-name": name]]],
                    "status": status.merging(["startTime": FakeKubeAPI.time(at.addingTimeInterval(1))]) { a, _ in a },
                ])
        }
        job("runs-nightly-1", hoursAgo: 50, ["succeeded": 1, "conditions": [["type": "Complete", "status": "True"]]])
        job("runs-nightly-2", hoursAgo: 26, ["failed": 6, "conditions": [["type": "Failed", "status": "True", "reason": "BackoffLimitExceeded"]]])
        job("runs-nightly-3", hoursAgo: 2, ["failed": 6, "conditions": [["type": "Failed", "status": "True", "reason": "BackoffLimitExceeded"]]])
        fake.add("jobs.batch", "runs-lookalike", namespace: "shop", fields: ["status": ["failed": 1]])
        fake.addPod("runs-nightly-3-x7k2p", namespace: "shop", labels: ["job-name": "runs-nightly-3"])
        fake.appendLog("runs-nightly-3-x7k2p", namespace: "shop", "backup failed: disk full", at: now.addingTimeInterval(-7000))
        if model.selectedName != "fake-dev" { model.select("fake-dev") }
        model.setScope(.namespace("shop"))
        page.filter = ""
        page.applySelector()
        guard await eventually(15, { model.discovery?.kind("cronjobs") != nil }), let cronJobs = model.discovery?.kind("cronjobs") else {
            return check("fake-dev serves CronJobs", false)
        }
        page.closeDetail()
        page.showKind(cronJobs)
        check(
            "the CronJobs of fake-dev's shop",
            await eventually(15) { model.kind.fullName == "cronjobs.batch" && model.rows[KubeRowID(namespace: "shop", name: "runs-nightly")] != nil })
        fake.forgetRequests()
        page.giveListTheKeyboard()
        page.selection = ["shop/runs-nightly"]
        check(
            "h on a CronJob is its Runs, by the window's key path",
            await pressKubernetesKey("h", keyCode: 4) && page.detailTab == .runs && page.detail?.ref.name == "runs-nightly")
        check("a CronJob's detail has a Runs tab", page.detail.map { KubeDetailTab.tabs(for: $0.ref).contains(.runs) } ?? false)
        guard let runs = page.detail?.runs else { return check("its runs", false) }
        check("read", await eventually(15) { runs.state == .loaded }, "\(runs.state)")
        check("its own Jobs, newest first", runs.runs.map(\.name) == ["runs-nightly-3", "runs-nightly-2", "runs-nightly-1"], "\(runs.runs.map(\.name))")
        check("how each ended", runs.runs.map(\.outcome) == [.failed("BackoffLimitExceeded"), .failed("BackoffLimitExceeded"), .succeeded])
        check("K503 said", runs.finding?.sentence == "its last 2 runs failed; the latest, job/runs-nightly-3: BackoffLimitExceeded", runs.finding?.sentence ?? "none")
        if case .at(_, let zone, let assumed)? = runs.next {
            check("the next run in its own zone", zone == "Europe/Istanbul" && !assumed)
        } else {
            check("its next run", false, "\(String(describing: runs.next))")
        }
        let lists = fake.requests.filter { $0.path == "/apis/batch/v1/namespaces/shop/jobs" }
        check("one list of the namespace's Jobs, bounded", lists.count == 1 && lists.first?.query["limit"] == String(KubeTree.listLimit), "\(lists.map(\.query))")
        check("no watch for it", !fake.requests.contains { $0.isWatch && $0.path.hasSuffix("/jobs") })
        check("drawn: the runs", await shownText(15) { $0.contains("runs-nightly-2") } != nil)
        check("drawn: the finding", await shownText(15) { $0.contains("K503") } != nil)
        check("drawn: the next run", await shownText(15) { $0.contains("Next run in") && $0.contains("Europe/Istanbul") } != nil)

        // The keyboard into the runs, then a run's logs.
        check("Tab takes the keyboard into the runs", page.press("\t") && page.runFocus == "runs-nightly-3")
        check("↓ moves along them", page.press("\u{F701}") && page.runFocus == "runs-nightly-2")
        check("↑ back", page.press("\u{F700}") && page.runFocus == "runs-nightly-3")
        check("↩ opens the run's logs", page.press("\r") && page.detailTab == .logs && page.detail?.ref.name == "runs-nightly-3" && page.detail?.ref.kind.resource == "jobs")
        guard await eventually(10, { page.detail?.merged != nil }), let merged = page.detail?.merged else {
            return check("its pods' logs, merged", false, "\(String(describing: page.detail?.state))")
        }
        check("of the pods its Job picks", merged.selector == "job-name=runs-nightly-3", merged.selector)
        check("its pod's log", await eventually(15) { merged.feed.lines.contains { $0.message == "backup failed: disk full" } }, "\(merged.feed.lines.map(\.message))")
        page.goBack()
        check("back is the CronJob's Runs", page.detailTab == .runs && page.detail?.ref.name == "runs-nightly")
        check(
            "its Overview's health says K503 too",
            await eventually(15) {
                page.showTab(.overview)
                return page.detail?.tree?.findings.contains { $0.check == .cronJobFailing } == true
            })
        check("reads only", fake.writes.isEmpty, "\(fake.writes)")

        page.closeDetail()
        page.showKind(.pods)
        if !wasShowing { app.toggleKubernetesPage(nil) }
    }
}
#endif
