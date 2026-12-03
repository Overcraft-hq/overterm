#if E2E
import AppKit
import Foundation

/// K8S-G4's check: a pod's Files tab, against the fake API server and the
/// stand-in kubectl — whose `exec` answers a fixed tree and logs what it
/// was given; nothing reaches the fake but GETs and access reviews.
///
/// On `fake-dev` (remote): the tab shows and the container's root is
/// listed at once, through `kubectl exec` naming the context, namespace
/// and container; a folder opens; a missing one is said; a file's Copy
/// Out goes to `kubectl cp` with its path, asked; a pod whose image has no
/// shell says so. On `fake-prod`: nothing is listed until asked — the tab
/// waits, a press asks in the window every time, Cancel runs nothing.
extension E2ERunner {
    package func kubernetesPodFolders(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI, execLog: URL) async {
        let wasShowing = app.store.showingOverlay == .kubernetes
        if !wasShowing { app.showKubernetesPage() }
        let actions = page.actions
        var asked: [KubeWriteConfirmation] = []
        var yes = false
        page.actions?.confirmWrite = { confirmation, then in
            asked.append(confirmation)
            if yes { then("") }
        }
        let folder = AppEnvironment.supportDirectory.appendingPathComponent("PodFolders", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        page.actions?.pickSave = { name, then in then(folder.appendingPathComponent(name)) }
        let opened = Set(app.store.tabs.map(\.id))
        var recorded: [String] = []
        recordKubernetesCommands { command, _ in recorded.append(command) }
        fake.addPod("folders-0", namespace: "shop")
        fake.addPod("noshell-0", namespace: "shop")
        fake.addPod("folders-1", namespace: "payments")
        defer {
            page.actions = actions
            app.kubernetesCommandRecorder = nil
            app.closeTabsWithoutAsking(app.store.tabs.filter { !opened.contains($0.id) })
            fake.deletePod("folders-0", namespace: "shop")
            fake.deletePod("noshell-0", namespace: "shop")
            fake.deletePod("folders-1", namespace: "payments")
            try? FileManager.default.removeItem(at: folder)
            page.showTab(.overview)
            page.closeDetail()
            page.writeStatus = nil
            model.select("fake-dev")
            model.setScope(.namespace("shop"))
            if !wasShowing, app.store.showingOverlay == .kubernetes { app.toggleKubernetesPage(nil) }
        }
        func execs() -> [String] { ((try? String(contentsOf: execLog, encoding: .utf8)) ?? "").split(separator: "\n").map(String.init) }
        try? FileManager.default.removeItem(at: execLog)
        fake.forgetRequests()

        // fake-dev: listed as the tab shows.
        model.select("fake-dev")
        model.setScope(.namespace("shop"))
        page.closeDetail()
        page.showTab(.files)
        page.open(KubeObjectRef(context: "fake-dev", kind: .pods, namespace: "shop", name: "folders-0"), from: .list)
        check(
            "a pod's detail has a Files tab", page.detail.map { KubeDetailTab.tabs(for: $0.ref).contains(.files) } == true && page.detailTab == .files,
            "\(page.detailTab)")
        guard let files = page.detail?.files else { return check("its Files session", false) }
        check(
            "its root listed at once on fake-dev, folders first",
            await eventually(20) { files.state == .listed && files.entries.map(\.name) == ["etc", "var", "README"] },
            "\(files.state) \(files.entries.map(\.name))")
        check(
            "through kubectl exec, naming context, namespace and container",
            execs().contains { $0.contains("|exec folders-0 -c app --context fake-dev -n shop|/") }, "\(execs())")
        check("drawn", await shownText(15) { $0.contains("README") } != nil)
        page.listPodFolder("/etc")
        check(
            "a folder opens", await eventually(15) { files.folder == "/etc" && files.state == .listed && files.entries.map(\.name) == ["app.conf", "ssl"] },
            "\(files.state) \(files.entries.map(\.name))")
        page.listPodFolder("/nope")
        check("a missing folder said", await eventually(15) { files.state == .noFolder("/nope") }, "\(files.state)")

        // A file's Copy Out: kubectl cp with its path, its container, asked.
        page.copyFiles(.copyOut, on: files.ref, container: files.container, remote: "/etc/app.conf")
        check(
            "a file's Copy Out asks kubectl cp with its path",
            await eventually(15) { asked.last?.kubectl?.contains("kubectl cp folders-0:/etc/app.conf") == true },
            "\(asked.map { $0.kubectl ?? "" }) \(String(describing: page.writeStatus))")
        check("nothing copied unanswered", recorded.isEmpty)

        // An image without a shell.
        page.open(KubeObjectRef(context: "fake-dev", kind: .pods, namespace: "shop", name: "noshell-0"), from: .list)
        if let noShell = page.detail?.files {
            check("an image without sh says so", await eventually(15) { noShell.state == .noShell }, "\(noShell.state)")
            check("said in the tab", await shownText(15) { $0.contains("has no shell") } != nil)
        } else {
            check("the shell-less pod's Files session", false)
        }

        // fake-prod: nothing until asked; every listing asked.
        let before = execs().count
        model.select("fake-prod")
        model.setScope(.namespace("payments"))
        page.open(KubeObjectRef(context: "fake-prod", kind: .pods, namespace: "payments", name: "folders-1"), from: .list)
        guard let prod = page.detail?.files else { return check("fake-prod's Files session", false) }
        check("on production the tab waits", await eventually(15) { prod.state == .waiting }, "\(prod.state)")
        await pause(1)
        check("nothing listed in the background", execs().count == before && prod.listings == 0, "\(execs().count - before)")
        check("the wait drawn", await shownText(15) { $0.contains("On production, each") } != nil)
        let askedBefore = asked.count
        page.listPodFolder("/")
        check(
            "a press asks, PRODUCTION on its scope",
            asked.count == askedBefore + 1 && asked.last?.production == true && asked.last?.scope.contains("fake-prod · namespace payments") == true
                && asked.last?.title == "List / in pod payments/folders-1?", "\(asked.last.map { "\($0.title) \($0.scope)" } ?? "none")")
        await pause(0.5)
        check("unanswered, nothing runs", execs().count == before && prod.state == .waiting, "\(prod.state)")
        yes = true
        page.listPodFolder("/")
        check("answered, listed", await eventually(20) { prod.state == .listed && !prod.entries.isEmpty }, "\(prod.state)")
        check("asked again for that listing", asked.count == askedBefore + 2)
        check("through fake-prod's context", execs().last?.contains("|exec folders-1 -c app --context fake-prod -n payments|/") == true, execs().last ?? "")
        check(
            "nothing but GETs and access reviews reached the fake, no exec there",
            fake.writes.allSatisfy(\.isAccessReview) && !fake.requests.contains { $0.path.contains("/exec") },
            "\(fake.writes.filter { !$0.isAccessReview })")
    }
}
#endif
