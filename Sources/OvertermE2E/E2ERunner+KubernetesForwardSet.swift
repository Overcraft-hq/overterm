#if E2E
import AppKit

/// A checkout's forward set (K8S-N2), in the `kubernetes` scenario against
/// `FakeKubeAPI` and the stand-in kubectl: a fixture checkout bound to
/// fake-dev/shop, its set kept in the run's support folder (nothing in the
/// repository), started from the rail with one press while another
/// worktree's forward holds one of its ports — that entry on a free port,
/// said — both forwarding; the database's address offered to the Database
/// form, the web one's written into the checkout's API environment (the
/// rest of the file kept); Stop ends only the set's own.
extension E2ERunner {
    package func kubernetesForwardSet(_ model: KubernetesModel, _ fake: FakeKubeAPI) async {
        let panel = app.kubernetesPanel
        let forwards = KubeForwards.shared
        let sets = KubeForwardSets.shared
        Settings.shared.set("kubernetes.notifyOnFailure", .bool(false))
        Settings.shared.set("api.enabled", .bool(true))
        Settings.shared.set("database.enabled", .bool(true))
        defer {
            Settings.shared.set("kubernetes.notifyOnFailure", nil)
            Settings.shared.set("api.enabled", nil)
            Settings.shared.set("database.enabled", nil)
            TerminalWindowController.apiVariableAnswer = nil
        }
        if app.store.showingOverlay != nil { app.hideOverlay(focus: false) }
        guard let fixture = await E2EKubeCheckoutFixture.make(in: scratch, name: "ot-kube-forwards") else { return check("the fixture checkout is made", false) }
        let repo = fixture.repo
        let bruno = repo.appendingPathComponent("bruno", isDirectory: true)
        try? FileManager.default.createDirectory(at: bruno.appendingPathComponent("environments"), withIntermediateDirectories: true)
        try? #"{"version":"1","name":"Shop API","type":"collection"}"#.write(to: bruno.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        let environment = bruno.appendingPathComponent("environments/Local.bru")
        try? "vars {\n  baseUrl: http://localhost:1\n}\n".write(to: environment, atomically: true, encoding: .utf8)
        fake.addPod("orders-db-0", namespace: "shop", FakeKubeAPI.Pod(ports: [FakeKubeAPI.ContainerPort(5432, name: "postgres")]))

        let previous = app.store.selected
        app.newTab(in: repo)
        guard let tab = app.store.selected else { return check("the checkout's tab opens", false) }
        let real = FileTreeModel.realPath(repo)
        _ = await eventually(10) { panel.checkout.map(FileTreeModel.realPath) == real }
        app.showKubernetesPanel(nil)
        check("bound to fake-dev/shop", panel.bind(KubeBinding(checkout: real, context: "fake-dev", namespace: "shop")))

        // Another worktree's set forwards web-8k2:8080 on the port this one wants.
        guard let dev = model.contexts.context(named: "fake-dev"),
            let wanted = KubeForwardPortChoice.free(taken: forwards.takenPorts, isBound: { ListeningPorts.isBound($0) })
        else { return check("fake-dev and a free port", false) }
        let theirs = KubeForwardSpec(
            KubeForwardSet.Entry(context: "fake-dev", namespace: "shop", target: .pod("web-8k2"), remotePort: 8080, localPort: wanted), localPort: wanted,
            checkout: scratch.appendingPathComponent("shop-fix").path)
        let theirID = forwards.start(theirs, in: dev)
        check("the other worktree's forward runs", await eventually(20) { forwards.forward(theirID)?.isForwarding == true }, forwards.forward(theirID)?.state.text ?? "gone")

        let database = KubeForwardPortChoice.free(taken: forwards.takenPorts.union([wanted]), isBound: { ListeningPorts.isBound($0) }) ?? 0
        sets.save(
            KubeForwardSet(
                checkout: real, name: "shop dev",
                entries: [
                    KubeForwardSet.Entry(context: "fake-dev", namespace: "shop", target: .pod("web-8k2"), remotePort: 8080, localPort: wanted),
                    KubeForwardSet.Entry(context: "fake-dev", namespace: "shop", target: .pod("orders-db-0"), remotePort: 5432, localPort: database),
                ]))
        let kept = KubeForwardSetStore.load()
        check(
            "kept in the run's own support folder, by the checkout's path", kept[real]?.name == "shop dev" && kept[real]?.entries.count == 2,
            "\(kept.keys.sorted())")
        check("drawn in the rail", await shownText(15) { $0.contains("shop dev") && $0.contains("0/2") } != nil)

        // Start, one press.
        panel.startForwardSet()
        func mine() -> [KubeForward] { sets.forwards(of: real, in: forwards) }
        check(
            "Start forwards every one of the set",
            await eventually(20) { mine().count == 2 && mine().allSatisfy(\.isForwarding) }, "\(mine().map(\.state.text)) \(panel.forwardSetProblem ?? "")")
        let web = mine().first { $0.spec.target == .pod("web-8k2") }
        let db = mine().first { $0.spec.target == .pod("orders-db-0") }
        check("the port another worktree holds opens on a free one", web.map { $0.spec.localPort != wanted } == true, "\(web?.spec.localPort ?? 0)")
        check("its own port where it is free", db?.spec.localPort == database)
        check(
            "and says who holds it", sets.notes[real]?.contains { $0.contains("\(wanted) is held by shop-fix — on \(web?.spec.localPort ?? 0) instead") } == true,
            "\(sets.notes[real] ?? [])")
        check("the other worktree's is left as it was", forwards.forward(theirID)?.isForwarding == true && forwards.forward(theirID)?.spec.localPort == wanted)
        check("its pills in the tab under the rail", mine().allSatisfy { $0.spec.tab == tab.id })
        if let web { check("it answers on its own port", await answer(web.spec.localPort) == "web-8k2") }
        check("drawn: both forwarding", await shownText(15) { $0.contains("2/2") } != nil)
        check("and the moved port said", await shownText(15) { $0.contains("shop-fix") } != nil)

        // Offered: the database's to the Database form, the web's to the API environment.
        if let db, let offer = KubeForwardSetOffer.offers(for: db).first {
            panel.offer(offer)
            check("the database's address in the Database form", await eventually(10) { self.window.attachedSheet != nil })
            let draft = app.databaseDraft?.connection
            check(
                "postgres on 127.0.0.1 and the forward's local port, no password",
                draft?.kind == .postgres && draft?.host == "127.0.0.1" && draft?.port == db.spec.localPort && app.databaseDraft?.password == nil,
                "\(String(describing: draft))")
            if let sheet = window.attachedSheet { window.endSheet(sheet) }
            _ = await eventually(2) { self.window.attachedSheet == nil }
        } else {
            check("the database forward offers a connection", false)
        }
        if let web, let offer = KubeForwardSetOffer.offers(for: web, among: mine()).first {
            var asked: [String] = []
            TerminalWindowController.apiVariableAnswer = { name, value in
                asked.append("\(name)=\(value)")
                return true
            }
            panel.offer(offer)
            let line = "web8k2Url: http://127.0.0.1:\(web.spec.localPort)"
            check(
                "the web one's URL written into the checkout's API environment, asked",
                await eventually(10) { ((try? String(contentsOf: environment, encoding: .utf8)) ?? "").contains(line) },
                (try? String(contentsOf: environment, encoding: .utf8)) ?? "")
            check("the rest of the file kept", ((try? String(contentsOf: environment, encoding: .utf8)) ?? "").contains("baseUrl: http://localhost:1"))
            check("asked once", asked == ["web8k2Url=http://127.0.0.1:\(web.spec.localPort)"], "\(asked)")
        } else {
            check("the web forward offers an API variable", false)
        }
        let status = ((try? await Git.run(["status", "--porcelain"], in: repo)) ?? "?")
        let changed = status.split(separator: "\n").map(String.init)
        check("nothing of the set in the repository: only the API collection made here", changed == ["?? bruno/"], status)

        // Stop: only the set's own.
        panel.stopForwardSet()
        check("Stop ends the set's forwards", await eventually(10) { mine().isEmpty })
        check("not the other worktree's", forwards.forward(theirID)?.isForwarding == true)
        forwards.stop(theirID)
        panel.forgetForwardSet()
        check("Forget leaves nothing kept", sets.set(for: real) == nil)

        // Back as it was.
        panel.unbind()
        app.sidebarPanel.panel = .files
        app.closeTabsWithoutAsking([tab])
        if let previous { app.store.select(previous) }
        fake.deletePod("orders-db-0", namespace: "shop")
    }
}
#endif
