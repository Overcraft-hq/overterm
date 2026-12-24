#if E2E
import AppKit
import Foundation

/// Stage 3b's health checks, health across pinned contexts and diff
/// across contexts (docs/design/kubernetes/analysis.md, 3.9, 3.10,
/// decision 17; Section 9: one check each).
///
/// - **Health checks**: fake-dev's shop gains a Deployment on `:latest`
///   without probes or resources, a Service selecting nothing, an Ingress
///   to a Service that isn't there, a pod Pending for ten minutes and a
///   budget that allows no disruption. `1`'s Overview reads its bounded
///   lists once — no Secret, no ConfigMap, no watch, GETs only —, says each
///   finding (drawn) and opens one's detail, which says its own (drawn).
/// - **Pinned contexts**: a second fake as `fake-stage` (its pod crashing,
///   its Deployment not ready) and `fake-prod` pinned; the Overview shows a
///   card each, read through its own proxy as rows (drawn), and hidden,
///   neither fake is asked anything more.
/// - **Compare with…**: a Deployment of fake-dev against fake-stage's —
///   one GET there —, the diff in the changes pane, stripped, its secret
///   env value masked `(before)`/`(after)`, never itself (drawn); a Secret
///   against fake-prod asked first, then compared by keyed hashes alone.
extension E2ERunner {
    package func kubernetesHealth(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI, kubeconfig: URL, port: Int) async {
        let wasShowing = app.store.showingOverlay == .kubernetes
        if !wasShowing { app.toggleKubernetesPage(nil) }
        if model.selectedName != "fake-dev" { model.select("fake-dev") }
        model.setScope(.namespace("shop"))
        page.filter = ""
        page.applySelector()
        page.closeDetail()
        await kubernetesHealthChecks(model, page, fake)

        // fake-stage: a fake of its own, on 127.0.0.1, through the same stand-in kubectl.
        let stageSocket = "/tmp/ot-e2e-kube-stage-\(UUID().uuidString.prefix(6)).sock"
        let stage = FakeKubeAPI(socket: stageSocket)
        let stagePort: Int
        do {
            try stage.start()
            stagePort = try stage.listenTCP()
        } catch {
            return check("fake-stage's server starts", false, "\(error)")
        }
        defer { stage.stop() }
        stage.addNamespace("shop")
        stage.addPod("api-1", namespace: "shop", FakeKubeAPI.Pod(status: "CrashLoopBackOff", ready: 0, restarts: 4, lastRestart: "1m"))
        stage.add("deployments.apps", "api", namespace: "shop", values: ["Ready": "0/1", "Up-to-date": 1, "Available": 0])
        let stagePassword = "acme-e2e-compare-pw-stage-K3d"
        let devPassword = "acme-e2e-compare-pw-dev-T8s"
        for (api, image, password, replicas) in [(fake, "nginx:1.25", devPassword, 1), (stage, "nginx:1.27", stagePassword, 2)] {
            api.add(
                "deployments.apps", "drift", namespace: "shop", values: ["Ready": .text("\(replicas)/\(replicas)"), "Up-to-date": .integer(replicas), "Available": .integer(replicas)],
                fields: [
                    "spec": [
                        "replicas": replicas, "selector": ["matchLabels": ["app": "drift"]],
                        "template": [
                            "metadata": ["labels": ["app": "drift"]],
                            "spec": ["containers": [["name": "app", "image": image, "env": [["name": "DB_PASSWORD", "value": password], ["name": "MODE", "value": "fast"]]]]],
                        ],
                    ]
                ])
        }
        let override = model.connectOverride
        if let override {
            model.connectOverride = { context in
                context.name == "fake-stage" ? KubeSocketConnection(socket: stageSocket, context: context.name) : override(context)
            }
        }
        defer { model.connectOverride = override }
        do {
            try Self.fakeKubeconfig(port: port, kind: true, stagePort: stagePort).write(to: kubeconfig, atomically: true, encoding: .utf8)
        } catch {
            return check("the kubeconfig gains fake-stage", false, "\(error)")
        }
        model.reloadContexts()
        check(
            "fake-stage is read", await eventually(10) { model.contexts.context(named: "fake-stage") != nil }, "\(model.contexts.contexts.map(\.name))")
        check("remote, read-only by its entry", model.contexts.context(named: "fake-stage")?.isWritable == false)
        await kubernetesPinnedHealth(model, page, stage)
        await kubernetesAllPinned(model, page, stage)
        await kubernetesVersionMap(model, page, fake, stage)
        await kubernetesCompare(model, page, fake, stage, devPassword: devPassword, stagePassword: stagePassword)
        await kubernetesNamespaceCompare(model, page, fake, stage)

        Settings.shared.set("kubernetes.pinnedContexts", nil)
        try? Self.fakeKubeconfig(port: port, kind: true).write(to: kubeconfig, atomically: true, encoding: .utf8)
        model.reloadContexts()
        _ = await eventually(10) { model.contexts.context(named: "fake-stage") == nil }
        check("fake-stage was sent no write", stage.writes.isEmpty && stage.requests.allSatisfy { $0.method == "GET" }, "\(stage.writes)")
        check("nor was fake-dev", fake.writes.isEmpty, "\(fake.writes)")
        if app.store.showingOverlay != .kubernetes { app.toggleKubernetesPage(nil) }
        page.closeDetail()
        page.showKind(.pods)
        if !wasShowing { app.toggleKubernetesPage(nil) }
    }

    private func kubernetesHealthChecks(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        fake.add(
            "deployments.apps", "lint", namespace: "shop", values: ["Ready": "1/1", "Up-to-date": 1, "Available": 1],
            fields: [
                "spec": [
                    "replicas": 1, "selector": ["matchLabels": ["app": "lint"]],
                    "template": ["metadata": ["labels": ["app": "lint"]], "spec": ["containers": [["name": "app", "image": "acme/lint:latest"]]]],
                ]
            ])
        fake.add(
            "services", "lonely", namespace: "shop", values: ["Type": "ClusterIP", "Port(s)": "80/TCP"],
            fields: ["spec": ["selector": ["app": "nobody"], "ports": [["port": 80]]]])
        fake.add(
            "ingresses.networking.k8s.io", "lint", namespace: "shop",
            fields: ["spec": ["rules": [["host": "lint.example", "http": ["paths": [["path": "/", "backend": ["service": ["name": "missing-svc", "port": ["number": 80]]]]]]]]]])
        fake.addPod(
            "pending-0", namespace: "shop", FakeKubeAPI.Pod(status: "Pending", phase: "Pending", ready: 0), created: Date().addingTimeInterval(-600))
        fake.add("poddisruptionbudgets.policy", "lint", namespace: "shop", fields: ["status": ["disruptionsAllowed": 0, "expectedPods": 1, "currentHealthy": 1]])
        guard await eventually(15, { model.discovery?.kind("poddisruptionbudgets") != nil }) else { return check("fake-dev serves PDBs", false) }
        fake.add(
            "resourcequotas", "health-pods", namespace: "shop",
            fields: ["spec": ["hard": ["pods": "2"]], "status": ["hard": ["pods": "2"], "used": ["pods": "2"]]])
        defer { fake.delete("resourcequotas", "health-pods", namespace: "shop") }
        // Argo CD's checks are the GitOps ladder's (gitops.md, G1): one
        // OutOfSync with auto-sync off (Drift, K603), one auto-sync is
        // syncing (Progressing: nothing said); the tree's Degraded one Failed (K602).
        let argo = model.discovery?.kind("applications") != nil
        check("fake-dev serves Argo CD's Applications (the tree's CRDs)", argo)
        let target = FakeKubeAPI.GitOpsCommit.target
        fake.addApplication(
            "health-drift", namespace: "shop",
            spec: ["source": ["repoURL": "https://git.acme.example/acme/fleet.git", "path": "apps/drift"], "destination": ["namespace": "shop"]],
            status: ["sync": ["status": "OutOfSync", "revision": target], "health": ["status": "Healthy"]])
        fake.addApplication(
            "health-syncing", namespace: "shop",
            spec: [
                "source": ["repoURL": "https://git.acme.example/acme/fleet.git", "path": "apps/syncing"], "destination": ["namespace": "shop"],
                "syncPolicy": ["automated": ["prune": true]],
            ],
            status: [
                "sync": ["status": "OutOfSync", "revision": target], "health": ["status": "Healthy"],
                "operationState": ["phase": "Running", "startedAt": FakeKubeAPI.time(Date().addingTimeInterval(-30))],
            ])
        defer {
            fake.delete("applications.argoproj.io", "health-drift", namespace: "shop")
            fake.delete("applications.argoproj.io", "health-syncing", namespace: "shop")
        }
        fake.forgetRequests()
        check("1 is the Overview", page.press("1") && page.section == .overview)
        let health = page.health
        check("its health checks are read", await eventually(15) { health.state == .loaded }, "\(health.state)")
        let findings = health.report.findings
        func found(_ code: String, _ said: String) -> Bool { findings.contains { $0.check.code == code && $0.subject.said == said } }
        check("a Deployment on :latest, without probes or resources", found("K105", "deployment/lint") && found("K101", "deployment/lint") && found("K103", "deployment/lint"))
        check("a Service selecting no pod", found("K201", "service/lonely"), "\(findings.map(\.sentence))")
        check("an Ingress to a Service that isn't there", found("K301", "ingress/lint"))
        check("a pod Pending for ten minutes", found("K502", "pod/pending-0"))
        check("a budget allowing no disruption", found("K401", "poddisruptionbudget/lint"))
        check("a quota used up, by its own status (K8S-G8)", found("K403", "resourcequota/health-pods"), "\(findings.map(\.sentence))")
        if argo {
            check(
                "an Application auto-sync isn't fixing: drifted (K603), said by the ladder",
                findings.contains { $0.check.code == "K603" && $0.subject.said == "application/health-drift" && $0.sentence == "Drift: OutOfSync, auto-sync off" },
                "\(findings.filter { $0.subject.kind == "Application" }.map { "\($0.check.code) \($0.subject.said) \($0.sentence)" })")
            check("one auto-sync is syncing: nothing said", !findings.contains { $0.subject.said == "application/health-syncing" })
            check(
                "a Degraded one is Failed (K602), no longer K603 too",
                found("K602", "application/tree-shop") && !found("K603", "application/tree-shop"))
            let line = KubeOverviewCards.gitOps(health.report, scope: health.scope)
            check("the Overview's GitOps line counts them", line?.text.hasPrefix("GitOps living in shop: ") == true, line?.text ?? "none")
            check("drawn on the Overview's card", await shownText(15) { $0.contains("GitOps living in shop") } != nil)
        }
        check("its count drawn by the Overview's header", await shownText(15) { $0.contains("Health: \(health.report.said)") } != nil, health.report.said)
        let reads = fake.requests.filter { !$0.isWatch && $0.query["limit"] != nil && $0.query["includeObject"] == nil }
        check("its lists bounded", reads.contains { $0.path == "/api/v1/namespaces/shop/pods" && $0.query["limit"] == String(KubeHealth.podLimit) }, "\(reads.map(\.path))")
        check("never a Secret or a ConfigMap", !fake.requests.contains { $0.path.contains("/secrets") || $0.path.contains("/configmaps") })
        check("GETs only", fake.requests.allSatisfy { $0.method == "GET" })
        check(
            "read once", fake.requests.filter { $0.path == "/apis/networking.k8s.io/v1/namespaces/shop/ingresses" && !$0.isWatch }.count == 1,
            "\(fake.requests.filter { $0.path.hasSuffix("/ingresses") })")

        // K8S-G11: an accepted finding ignored on this context — out of the
        // rows and the counts, "1 ignored" drawn; Stop Ignoring brings it back.
        if let lonely = findings.first(where: { $0.check.code == "K201" && $0.subject.said == "service/lonely" }), let context = health.context {
            let before = health.report.findings.count
            page.ignoreFinding(lonely, context: context)
            check(
                "an ignored finding leaves the rows and the count", await eventually(5) { health.report.findings.count == before - 1 && health.ignored == [lonely] },
                "\(health.report.findings.count) of \(before), \(health.ignored.count) ignored")
            check("its file kept under the support folder", FileManager.default.fileExists(atPath: KubeHealthIgnoreStore.defaultFile.path))
            check("“1 ignored” drawn on the card", await shownText(15) { $0.contains("1 ignored") } != nil)
            check("the header's count follows", await shownText(15) { $0.contains("Health: \(health.report.said)") } != nil, health.report.said)
            if let rule = health.ignores.rules.first { page.stopIgnoring(rule) }
            check("Stop Ignoring brings it back", await eventually(5) { health.report.findings.count == before && health.ignored.isEmpty })
            check("ignoring wrote nothing to the cluster", fake.writes.isEmpty)
        } else {
            check("a finding to ignore", false)
        }

        await kubernetesAgentHealth(model, fake)

        // A finding opens its object's detail, which says its own.
        guard let finding = findings.first(where: { $0.check.code == "K105" }) else { return }
        page.openFinding(finding.subject)
        check(
            "a finding opens its object", await eventually(15) { page.detail?.ref.name == "lint" && page.detail?.state == .loaded },
            "\(String(describing: page.detail?.ref))")
        await kubernetesAgentTree(model, page, fake)
        check("whose detail says its findings", page.detail?.health.contains { $0.check == .latestImage } == true, "\(page.detail?.health ?? [])")
        check("its findings drawn in the detail", await shownText(15) { $0.localizedCaseInsensitiveContains("health checks") } != nil)
        check("2 is Workloads", page.section == .workloads && page.health.state == .idle, "\(page.section)")
    }

    private func kubernetesPinnedHealth(_ model: KubernetesModel, _ page: KubernetesPageModel, _ stage: FakeKubeAPI) async {
        page.closeDetail()
        Settings.shared.set("kubernetes.pinnedContexts", .list(["fake-stage", "fake-prod"]))
        _ = await eventually(5) { model.pinnedContexts == ["fake-stage", "fake-prod"] }
        stage.forgetRequests()
        check("1 again", page.press("1") && page.section == .overview)
        let pinned = page.pinnedHealth
        check("a card for each pinned context, in order", await eventually(10) { pinned.cards.map(\.context) == ["fake-stage", "fake-prod"] }, "\(pinned.cards.map(\.context))")
        func summary(_ name: String) -> KubePinnedHealth.Summary? {
            guard case .read(let summary, _) = pinned.cards.first(where: { $0.context == name })?.state else { return nil }
            return summary
        }
        check("fake-stage's read", await eventually(20) { summary("fake-stage") != nil }, "\(pinned.cards.map(\.state))")
        check("its crashing pod", summary("fake-stage")?.failing == ["pod/shop/api-1 CrashLoopBackOff"], "\(String(describing: summary("fake-stage")))")
        check("its Deployment not ready", summary("fake-stage")?.notReady == ["deployment/shop/api"])
        check(
            "fake-prod's too, in the namespace the page would show it in",
            await eventually(20) { summary("fake-prod") != nil } && pinned.cards.last?.scope == model.contexts.context(named: "fake-prod").map { model.agentDefaultScope(for: $0) },
            "\(pinned.cards.map(\.state))")
        check("the cards drawn", await shownText(15) { $0.contains("fake-stage") } != nil)
        check(
            "through fake-stage's own proxy, one page of rows",
            stage.requests.contains { $0.path == "/api/v1/namespaces/shop/pods" && $0.query["limit"] == String(KubePinnedHealth.limit) && $0.query["includeObject"] == "None" },
            "\(stage.requests.map(\.path))")
        check("no watch", !stage.requests.contains(where: \.isWatch))
        // The setting edited while the Overview shows: the cards follow.
        Settings.shared.set("kubernetes.pinnedContexts", .list(["fake-prod"]))
        check(
            "the pins edited while shown: its cards follow", await eventually(10) { pinned.cards.map(\.context) == ["fake-prod"] },
            "\(pinned.cards.map(\.context))")
        check("and read", await eventually(20) { summary("fake-prod") != nil }, "\(pinned.cards.map(\.state))")
        check("2: hidden, it reads nothing", page.press("2") && pinned.cards.isEmpty && !pinned.isReading)
        await pause(0.5)
        stage.forgetRequests()
        await pause(1.5)
        check("and asks fake-stage nothing", stage.requests.isEmpty, "\(stage.requests)")
    }

    /// All Pinned (K8S-G9): Deployments in fake-dev and fake-stage in one
    /// list, a Context column first, each read as rows through its own
    /// proxy; nothing written from it; ↩ shows a row in its context.
    private func kubernetesAllPinned(_ model: KubernetesModel, _ page: KubernetesPageModel, _ stage: FakeKubeAPI) async {
        page.closeDetail()
        Settings.shared.set("kubernetes.pinnedContexts", .list(["fake-dev", "fake-stage"]))
        _ = await eventually(5) { model.pinnedContexts == ["fake-dev", "fake-stage"] }
        guard let deployments = model.discovery?.kind("deployments") else { return check("fake-dev serves Deployments", false) }
        page.showKind(deployments)
        check("All Pinned is offered on a kind's list", await eventually(5) { page.allPinnedOffered })
        stage.forgetRequests()
        page.allPinned = true
        check("All Pinned shows", await eventually(5) { page.allPinnedShows })
        func row(_ context: String, _ name: String) -> KubeAllPinned.Row? { page.allPinnedRows.first { $0.context == context && $0.row.id.name == name } }
        check(
            "fake-dev's and fake-stage's Deployments in one list", await eventually(20) { row("fake-stage", "api") != nil && row("fake-dev", "drift") != nil },
            "\(page.allPinnedRows.map(\.id)) \(page.allPinnedRead.sources.map(\.said))")
        check("drift twice, once a context", row("fake-stage", "drift") != nil)
        check("a Context column first", page.allPinnedColumns.first?.name == KubeAllPinned.contextColumn, "\(page.allPinnedColumns.map(\.name))")
        check("the merged list's count drawn", await shownText(15) { $0.contains("across 2 pinned contexts") } != nil)
        check("each context's part drawn", await shownText(15) { $0.contains("fake-stage:") } != nil)
        check(
            "fake-stage read through its own proxy, one page of rows",
            stage.requests.contains {
                $0.path == "/apis/apps/v1/namespaces/shop/deployments" && $0.query["limit"] == String(KubeAllPinned.limit) && $0.query["includeObject"] == "None"
            }, "\(stage.requests.map(\.path))")
        check("no watch, GETs only", !stage.requests.contains(where: \.isWatch) && stage.requests.allSatisfy { $0.method == "GET" })
        guard let api = row("fake-stage", "api") else { return }
        page.allPinnedSelection = [api.id]
        check("its menu only shows it in its context", page.allPinnedVerbs(for: [api.id]).map(\.title) == ["Show in fake-stage"])
        check("a write's key is refused", page.press("r") == false)
        check("↩ shows it", page.press("\r"))
        check(
            "in fake-stage, its detail open, the merged list put away",
            await eventually(15) { model.selectedName == "fake-stage" && page.detail?.ref.context == "fake-stage" && page.detail?.ref.name == "api" && !page.allPinned },
            "\(String(describing: model.selectedName)) \(String(describing: page.detail?.ref))")
        check("and reads nothing more", await eventually(5) { !page.allPinnedRead.isReading && page.allPinnedRead.sources.isEmpty })
        page.closeDetail()
        model.select("fake-dev")
        model.setScope(.namespace("shop"))
        _ = await eventually(10) { model.selectedName == "fake-dev" && model.listState == .live }
    }

    /// Which version runs where (K8S-N11): drift's detail on fake-dev
    /// says what runs in fake-stage (read, one GET — differs) and in
    /// fake-prod (held until its Read is pressed, then the same); a cell
    /// pressed shows drift in its context.
    private func kubernetesVersionMap(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI, _ stage: FakeKubeAPI) async {
        page.closeDetail()
        Settings.shared.set("kubernetes.pinnedContexts", .list(["fake-stage", "fake-prod"]))
        _ = await eventually(5) { model.pinnedContexts == ["fake-stage", "fake-prod"] }
        guard let deployments = model.discovery?.kind("deployments") else { return check("fake-dev serves Deployments", false) }
        page.showKind(deployments)
        stage.forgetRequests()
        let ref = KubeObjectRef(context: "fake-dev", kind: deployments, namespace: "shop", name: "drift")
        page.open(ref, from: .list)
        page.detailTab = .overview
        check("drift's detail", await eventually(15) { page.detail?.ref == ref && page.detail?.state == .loaded })
        check("offers the map", page.versionMapOffered(ref))
        let map = page.versionMap
        func cell(_ name: String) -> KubeVersionMap.Cell? { map.cells.first { $0.context == name } }
        check(
            "fake-dev's own, fake-stage's read", await eventually(15) { map.ref == ref && cell("fake-dev")?.running != nil && cell("fake-stage")?.running != nil },
            "\(map.cells.map { "\($0.context) \($0.state)" })")
        check("fake-dev runs nginx:1.25", cell("fake-dev")?.running?.said == "nginx:1.25", cell("fake-dev")?.running?.said ?? "")
        check(
            "fake-stage nginx:1.27, said to differ",
            cell("fake-stage")?.running?.said == "nginx:1.27" && cell("fake-stage").map { KubeVersionMap.match($0, against: cell("fake-dev")?.running) } == .differs)
        check(
            "fake-stage asked only drift's object, by GET",
            !stage.requests.isEmpty && stage.requests.allSatisfy { $0.path == "/apis/apps/v1/namespaces/shop/deployments/drift" && $0.method == "GET" },
            "\(stage.requests.map(\.path))")
        check("fake-prod held, production", cell("fake-prod")?.state == .held && cell("fake-prod")?.production == true)
        check("the map drawn", await shownText(15) { $0.contains("nginx:1.27") } != nil)
        check("production's Read drawn", await shownText(15) { $0.contains("PRODUCTION") && $0.contains("Read") } != nil)
        if let prod = cell("fake-prod") { page.pressVersionCell(prod) }
        check("its Read pressed: read, the same as here", await eventually(15) { cell("fake-prod")?.running?.said == "nginx:1.25" }, "\(String(describing: cell("fake-prod")?.state))")
        if let other = cell("fake-stage") { page.pressVersionCell(other) }
        check(
            "a cell pressed shows drift in its context",
            await eventually(15) { model.selectedName == "fake-stage" && page.detail?.ref.context == "fake-stage" && page.detail?.ref.name == "drift" },
            "\(String(describing: page.detail?.ref))")
        page.closeDetail()
        check("closed, nothing kept", map.cells.isEmpty)
        // Pinned production alone again: a detail opened later reads no other context for its map.
        Settings.shared.set("kubernetes.pinnedContexts", .list(["fake-prod"]))
        _ = await eventually(5) { model.pinnedContexts == ["fake-prod"] }
        model.select("fake-dev")
        model.setScope(.namespace("shop"))
        _ = await eventually(10) { model.selectedName == "fake-dev" && model.listState == .live }
    }

    /// Compare Namespace with… (K8S-N6): fake-dev's shop against
    /// fake-stage's — drift differs, one of its own only there —, Secrets as Table
    /// rows only and no ConfigMap value kept; a row opens drift's masked
    /// diff; against fake-prod it is asked first, nothing read before.
    private func kubernetesNamespaceCompare(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI, _ stage: FakeKubeAPI) async {
        let diffWas = app.diffItem?.isCollapsed ?? true
        defer {
            if app.rightPane.mode == .manifest { app.rightPane.mode = .changes }
            if diffWas, app.diffItem?.isCollapsed == false { app.toggleDiff(nil) }
            if app.store.showingOverlay != .kubernetes { app.toggleKubernetesPage(nil) }
        }
        if app.store.showingOverlay != .kubernetes { app.toggleKubernetesPage(nil) }
        if model.selectedName != "fake-dev" { model.select("fake-dev") }
        page.closeDetail()
        stage.add("deployments.apps", "nsc-only-stage", namespace: "shop", values: ["Ready": "1/1"])
        guard let namespaces = model.discovery?.kind("namespaces") else { return check("fake-dev serves namespaces", false) }
        let ns = KubeObjectRef(context: "fake-dev", kind: namespaces, namespace: nil, name: "shop")
        check("a namespace offers Compare Namespace with…", page.detailVerbs(for: ns).contains { $0.title == KubernetesPageModel.compareNamespaceTitle })
        stage.forgetRequests()
        page.openCompareNamespace(context: "fake-dev", namespace: "shop")
        check("its picker: the other contexts", page.picker?.items.map(\.title).contains("fake-stage") == true, "\(page.picker?.items.map(\.title) ?? [])")
        page.picker?.query = "stage"
        page.choosePicked()
        guard let session = page.namespaceCompare else { return check("the comparison starts", false, page.commandProblem ?? "") }
        check("read", await eventually(20) { !session.reading }, "\(session.sections.count)")
        func verdict(_ resource: String, _ name: String) -> String? {
            session.sections.first { $0.kind.kind.resource == resource }?.items.first { $0.name == name }?.verdict.rawValue
        }
        check("drift differs", verdict("deployments", "drift") == "differs", "\(session.sections.map { $0.items.map(\.id) })")
        check("one of stage's alone is only there", verdict("deployments", "nsc-only-stage") == "only there")
        check("every kind said", session.sections.count == KubeNamespaceCompare.kinds.count)
        let secrets = stage.requests.filter { $0.path.contains("/secrets") }
        check(
            "Secrets as Table rows only", !secrets.isEmpty && secrets.allSatisfy { $0.query["includeObject"] == "None" && $0.accept.contains("as=Table") },
            "\(secrets.map { "\($0.path) \($0.accept)" })")
        check("lists only, GETs only", !stage.requests.contains(where: \.isWatch) && stage.requests.allSatisfy { $0.method == "GET" })
        check("the sheet drawn", await shownText(15) { $0.contains("Compare Namespace") } != nil)
        if let drift = session.sections.first(where: { $0.kind.kind.resource == "deployments" })?.items.first(where: { $0.name == "drift" }) {
            page.openNamespaceItem(drift)
        }
        check(
            "a row opens its masked diff",
            await eventually(15) { app.kubernetesManifest.change?.title == "deployment/drift: fake-dev/shop ↔ fake-stage/shop" },
            page.compareStatus?.text ?? app.kubernetesManifest.change?.title ?? "none")
        if app.store.showingOverlay != .kubernetes { app.toggleKubernetesPage(nil) }
        check("Esc closes the sheet", page.press("\u{1B}") && page.namespaceCompare == nil)

        // Production: asked first, nothing listed before the button.
        fake.forgetRequests()
        page.compareNamespace(context: "fake-dev", namespace: "shop", with: "fake-prod", otherNamespace: "shop")
        check("production is asked first", await eventually(5) { self.window.attachedSheet != nil })
        check("naming it", sheetTexts().contains { $0.contains("fake-prod") }, "\(sheetTexts())")
        check("nothing listed before the button", page.namespaceCompare == nil && !fake.requests.contains { $0.path.hasSuffix("/configmaps") })
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check("then read", await eventually(20) { page.namespaceCompare?.reading == false }, "\(String(describing: page.namespaceCompare?.sections.count))")
        check(
            "the same fake on both sides: drift the same",
            page.namespaceCompare.map { s in
                s.sections.first { $0.kind.kind.resource == "deployments" }?.items.first { $0.name == "drift" }?.verdict == .same
            } == true)
        page.closeNamespaceCompare()
    }

    private func kubernetesCompare(
        _ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI, _ stage: FakeKubeAPI, devPassword: String, stagePassword: String
    ) async {
        let diffWas = app.diffItem?.isCollapsed ?? true
        defer {
            if app.rightPane.mode == .manifest { app.rightPane.mode = .changes }
            if diffWas, app.diffItem?.isCollapsed == false { app.toggleDiff(nil) }
        }
        guard let deployments = model.discovery?.kind("deployments"), let secrets = model.discovery?.kind("secrets") else {
            return check("fake-dev serves Deployments and Secrets", false)
        }
        page.showKind(deployments)
        let ref = KubeObjectRef(context: "fake-dev", kind: deployments, namespace: "shop", name: "drift")
        page.open(ref, from: .list)
        check("drift's detail", await eventually(15) { page.detail?.ref == ref && page.detail?.state == .loaded })
        check("offers Compare with…", page.detailVerbs(for: ref).contains { $0.title == KubernetesPageModel.compareTitle && $0.unavailable == nil })
        page.openCompare(ref)
        check("its picker: the other contexts", page.picker?.items.map(\.title).contains("fake-stage") == true, "\(page.picker?.items.map(\.title) ?? [])")
        page.picker?.query = "stage"
        check("stage finds fake-stage", page.picker?.selected?.choice == .compare(context: "fake-stage", namespace: "shop"))
        stage.forgetRequests()
        page.choosePicked()
        let title = "deployment/drift: fake-dev/shop ↔ fake-stage/shop"
        check(
            "the two in the changes pane", await eventually(15) { app.kubernetesManifest.shown == .change && app.kubernetesManifest.change?.title == title },
            page.compareStatus?.text ?? app.kubernetesManifest.change?.title ?? "none")
        check("the page steps aside", app.store.showingOverlay == nil)
        check(
            "one GET of fake-stage's", stage.requests.map(\.path) == ["/apis/apps/v1/namespaces/shop/deployments/drift"] && stage.requests.allSatisfy { $0.method == "GET" },
            "\(stage.requests.map(\.path))")
        let text = app.kubernetesManifest.change?.diff.items.map(\.diff).joined() ?? ""
        let lines = text.split(separator: "\n")
        check(
            "the image and replicas differ",
            lines.contains { $0.hasPrefix("-") && $0.contains("image: nginx:1.25") } && lines.contains { $0.hasPrefix("+") && $0.contains("replicas: 2") }, text)
        check("the secret env value masked, said different", text.contains("(before)") && text.contains("(after)"))
        check("and never itself", !text.contains(devPassword) && !text.contains(stagePassword))
        check("stripped of what names each copy", !text.contains("uid:") && !text.contains("resourceVersion") && !text.contains("managedFields"))
        check("the comparison drawn", await shownText(15) { $0.contains("deployment/drift:") } != nil)

        // A Secret against production: asked first, then keys and keyed hashes.
        app.toggleKubernetesPage(nil)
        let secret = KubeObjectRef(context: "fake-dev", kind: secrets, namespace: "shop", name: "web-db")
        let asks = model.secretConsent.needsAsking("fake-prod", production: true)
        fake.forgetRequests()
        page.compare(secret, with: "fake-prod", namespace: nil)
        if asks {
            check("a Secret on production is asked first", await eventually(5) { self.window.attachedSheet != nil })
            check("naming it", sheetTexts().contains { $0.contains("fake-prod") }, "\(sheetTexts())")
            check("nothing read before the button", !fake.requests.contains { $0.path.contains("/secrets/") })
            if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        } else {
            note("fake-prod's Secrets were shown this session already: not asked again")
        }
        check(
            "compared", await eventually(15) { app.kubernetesManifest.change?.title == "secret/web-db: fake-dev/shop ↔ fake-prod/shop" },
            page.compareStatus?.text ?? app.kubernetesManifest.change?.title ?? "none")
        let item = app.kubernetesManifest.change?.diff.items.first
        check("the same on both: unchanged", item?.change == .unchanged, "\(String(describing: item?.change)) \(item?.diff ?? "")")
        check("by its keys and keyed hashes, said", app.kubernetesManifest.change?.label.contains("hash keyed for this comparison") == true)
        check(
            "one GET a side", fake.requests.filter { $0.path == "/api/v1/namespaces/shop/secrets/web-db" }.count == 2,
            "\(fake.requests.map(\.path))")
        check("production said in the pane", app.kubernetesManifest.change?.production == true)
    }

    /// K8S-G10: an agent's `k8s_health` answers from the Overview's
    /// report, asking the cluster nothing for it.
    private func kubernetesAgentHealth(_ model: KubernetesModel, _ fake: FakeKubeAPI) async {
        fake.forgetRequests()
        let result = try? await KubeMCP.call("k8s_health", ["context": "fake-dev", "namespace": "shop"], kubernetes: model)
        let text = Self.mcpText(result)
        check("k8s_health answers from the Overview's checks", text.contains("From the Kubernetes page's Overview"), text)
        check("with its findings", text.contains("K201 problem service/lonely in shop"), text)
        check("asking the cluster nothing for it", !fake.requests.contains { $0.query["limit"] == String(KubeHealth.podLimit) }, "\(fake.requests)")
    }

    /// K8S-G10: an agent's `k8s_tree` answers from the open detail's tree.
    private func kubernetesAgentTree(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        guard let ref = page.detail?.ref, let context = model.contexts.context(named: ref.context) else { return check("a detail open", false) }
        check(
            "the detail's tree kept for agents",
            await eventually(15) { model.pageFacts.tree(of: context, kind: ref.kind, namespace: ref.namespace, name: ref.name) != nil })
        fake.forgetRequests()
        let result = try? await KubeMCP.call("k8s_tree", ["kind": "deployment", "name": ref.name, "namespace": "shop", "context": "fake-dev"], kubernetes: model)
        let text = Self.mcpText(result)
        check("k8s_tree answers from the detail's tree", text.contains("From the object's detail on the Kubernetes page"), text)
        check("its root first", text.contains("- deployment/\(ref.name)"), text)
        check("and asks nothing for it", !fake.requests.contains { $0.path.hasSuffix("/deployments/\(ref.name)") }, "\(fake.requests)")
    }

    private static func mcpText(_ result: [String: Any]?) -> String {
        ((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "\(result ?? [:])"
    }
}
#endif
