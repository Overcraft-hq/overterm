#if E2E
import AppKit
import Foundation

/// K8S-N10's check: two failing pods of `fake-dev`'s shop. Space on the
/// first, by the window's key path, opens the card over the list: the row's
/// cells, why it fails, the crashed instance's last log lines, its newest
/// events — the detail's own GETs, the log once and bounded, nothing
/// followed. ↓ moves the list and the card follows to the next pod; any
/// other key closes it; ↩ closes it and opens the detail. Reads only.
extension E2ERunner {
    package func kubernetesQuickLook(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        let wasShowing = app.store.showingOverlay == .kubernetes
        if !wasShowing { app.toggleKubernetesPage(nil) }
        fake.addPod(
            "ql-a-crash", namespace: "shop",
            FakeKubeAPI.Pod(status: "CrashLoopBackOff", ready: 0, restarts: 6, lastRestart: "1m", lastReason: "Error", lastExitCode: 127))
        fake.addPod("ql-b-pull", namespace: "shop", FakeKubeAPI.Pod(status: "ImagePullBackOff", ready: 0, image: "registry.example/web:nope"))
        fake.setLog("ql-a-crash", namespace: "shop", ["booting", "exec: /app/server: not found"], previous: true)
        fake.addEvent(about: "pods", "ql-a-crash", namespace: "shop", type: "Warning", reason: "BackOff", message: "Back-off restarting failed container", count: 14)
        fake.addEvent(about: "pods", "ql-b-pull", namespace: "shop", type: "Warning", reason: "Failed", message: "Failed to pull image registry.example/web:nope")
        if model.selectedName != "fake-dev" { model.select("fake-dev") }
        model.setScope(.namespace("shop"))
        page.closeDetail()
        page.showKind(.pods)
        page.filter = "ql-"
        page.applySelector()
        check(
            "the failing pods listed",
            await eventually(15) { page.rows.map(\.id) == ["shop/ql-a-crash", "shop/ql-b-pull"] }, "\(page.rows.map(\.id))")
        page.sort = nil
        fake.forgetRequests()
        page.giveListTheKeyboard()
        page.selection = ["shop/ql-a-crash"]
        check("Space opens the card, by the window's key path", await pressKubernetesKey(" ", keyCode: 49) && page.quickLook?.ref.name == "ql-a-crash")
        check("no detail opened", page.detail == nil)
        guard let card = page.quickLook else { return check("the card", false) }
        check("read", await eventually(10) { card.isRead })
        check("its cells", card.facts.contains { $0.name == "Status" && $0.value == "CrashLoopBackOff" }, "\(card.facts)")
        check("why", card.reasons.value?.first?.text.hasPrefix("CrashLoopBackOff") == true, "\(card.reasons)")
        check(
            "how it last ended, said", card.reasons.value?.contains { $0.text.contains("exit 127") && $0.text.contains("wasn't found") } == true, "\(card.reasons)")
        check("the crashed instance's last lines", card.log.value?.map(\.text) == ["booting", "exec: /app/server: not found"], "\(card.log)")
        check("the newest events", card.events.value?.first?.text.hasPrefix("BackOff ×14") == true, "\(card.events)")
        let logs = fake.requests.filter { $0.path.hasSuffix("/log") }
        check(
            "the log once, bounded, not followed",
            logs.count == 1 && logs.first?.query["previous"] == "true" && logs.first?.query["tailLines"] == String(KubeQuickLook.logLines)
                && logs.first?.query["follow"] == nil, "\(logs.map(\.query))")
        check(
            "no watch of its events, no follow of its log",
            !fake.requests.contains { ($0.isWatch && $0.path.hasSuffix("/events")) || ($0.path.hasSuffix("/log") && $0.query["follow"] != nil) })
        check("drawn: the card", await shownText(15) { $0.contains("exec: /app/server: not found") } != nil)

        // ↓: the list moves, the card follows.
        check("↓ goes on to the list", !page.press("\u{F701}") && page.quickLook != nil)
        page.selection = ["shop/ql-b-pull"]
        check("the card follows the selection", page.quickLook?.ref.name == "ql-b-pull")
        if let next = page.quickLook {
            check("read again", await eventually(10) { next.isRead })
            if case .said(let said) = next.log {
                check("an image that can't be pulled has no log yet", said.hasPrefix("No log yet") && said.contains("ImagePullBackOff"), said)
            } else {
                check("an image that can't be pulled has no log yet", false, "\(next.log)")
            }
            check("its own events", next.events.value?.first?.text.hasPrefix("Failed") == true, "\(next.events)")
        }
        check("any other key closes it, and does nothing else", page.press("x") && page.quickLook == nil && page.detail == nil)
        check("Space opens it again", page.press(" ") && page.quickLook != nil)
        check("↩ closes it and opens the detail", page.press("\r") && page.quickLook == nil && page.detail?.ref.name == "ql-b-pull")
        check("reads only", fake.writes.isEmpty, "\(fake.writes)")

        page.closeDetail()
        page.filter = ""
        page.applySelector()
        page.selection = []
        if !wasShowing { app.toggleKubernetesPage(nil) }
    }
}
#endif
