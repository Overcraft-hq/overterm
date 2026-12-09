#if E2E
import AppKit
import Foundation

/// The showcase's pictures of 2.0.0's new features (CHANGELOG), on fakes
/// only, in the photographs' 1400×880 frame: the Disk page over the run's
/// own home (`AppEnvironment.diskHome`) and its treemap; the pull request
/// inbox and a stack in Overgit, each against a stand-in gh; an Obsidian
/// base in the run's own vault; a collection's mock server answering a
/// request; Docker's names for containers over `FakeDockerEngine`, served
/// by the proxy on loopback over HTTP — never the keychain's trust.
/// Fictional names only; nothing reaches the network or the home folder.
extension E2ERunner {
    package func showcaseFeatures() async {
        // The terminal beside the pictures, not the Terraform plan's slot.
        app.setRightPaneShown(false, remember: false)
        await showcaseDisk()
        await showcasePullRequests()
        await showcaseStacks()
        await showcaseBases()
        await showcaseMock()
        await showcaseDockerDomains()
    }

    /// A tab in `folder` running a plain bash whose prompt is the folder's
    /// name alone: the pictures show no user, host or scratch path.
    private func plainTab(in folder: URL, title: String) {
        let rc = out("showcase-features-bashrc")
        try? "PS1='\\W $ '\nprintf '\\033[H\\033[2J\\033[3J'\n".write(to: rc, atomically: true, encoding: .utf8)
        app.newTab(
            in: folder,
            running: "exec /usr/bin/env -i HOME=\"$PWD\" TERM=xterm-256color BASH_SILENCE_DEPRECATION_WARNING=1 /bin/bash --noprofile --rcfile '\(rc.path)' -i")
        app.store.selected?.customTitle = title
    }

    /// The Disk page: Checkouts ranked by what removing each would free,
    /// then a checkout's treemap over Folders.
    private func showcaseDisk() async {
        let home = AppEnvironment.diskHome.standardizedFileURL
        func fill(_ folder: URL, _ name: String, megabytes: Int) {
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try? Data(count: megabytes * 1_048_576).write(to: folder.appendingPathComponent(name))
        }
        func repository(_ name: String, ignore: String, files: [(String, String, Int)]) async -> URL {
            let repo = home.appendingPathComponent("projects/\(name)")
            try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
            try? Data(ignore.utf8).write(to: repo.appendingPathComponent(".gitignore"))
            try? Data("{}".utf8).write(to: repo.appendingPathComponent("package.json"))
            for (folder, file, megabytes) in files { fill(repo.appendingPathComponent(folder), file, megabytes: megabytes) }
            try? await git(["init", "-q", "-b", "main"], in: repo)
            try? await git(["add", "."], in: repo)
            try? await git(["-c", "user.email=acme@example.test", "-c", "user.name=Acme", "commit", "-q", "-m", "acme"], in: repo)
            return repo
        }
        let shop = await repository(
            "shop", ignore: "node_modules\n.next\ndist\n.worktrees\n",
            files: [
                ("node_modules/react", "index.js", 9), ("node_modules/next", "index.js", 14), ("node_modules/typescript", "lib.js", 6),
                (".next/cache", "webpack.pack", 11), ("dist", "bundle.js", 3), ("src", "app.tsx", 1),
            ])
        try? await git(["worktree", "add", "-q", "-b", "feat/checkout", ".worktrees/checkout"], in: shop)
        let worktree = shop.appendingPathComponent(".worktrees/checkout")
        fill(worktree.appendingPathComponent(".next/cache"), "webpack.pack", megabytes: 7)
        fill(worktree.appendingPathComponent("node_modules/next"), "index.js", megabytes: 14)
        let api = await repository(
            "api", ignore: ".venv\n__pycache__\n",
            files: [(".venv/lib", "site.py", 12), ("app", "main.py", 1)])
        let tool = await repository(
            "cli", ignore: "target\n", files: [("target/debug", "cli", 18), ("target/release", "cli", 6), ("src", "main.rs", 1)])
        for repo in [shop, api, tool] { plainTab(in: repo, title: repo.lastPathComponent) }
        let shopPath = DiskCensus.standard(FileTreeModel.realPath(shop))
        let paths = [shop, worktree, api, tool].map { DiskCensus.standard(FileTreeModel.realPath($0)) }

        let page = app.diskPage
        app.toggleDiskPage(nil)
        check("showcase: the Disk page opens", await eventually(3) { self.app.store.showingOverlay == .disk && page.isShown })
        page.setScope(.mac)
        page.section = .checkouts
        check(
            "showcase: every checkout read",
            await eventually(30) { paths.allSatisfy { page.figures[$0].map { !$0.partial } == true } },
            "\(page.figures.keys.sorted())")
        page.selection = ["checkout:" + shopPath]
        await photoFrame()
        await pause(1.2)
        dump("disk")
        check("showcase: m draws the checkout's treemap", page.press("m") && page.section == .folders)
        check("showcase: the treemap drawn", await eventually(20) { page.treemapShown && page.root == shopPath }, page.said ?? "")
        await pause(1.2)
        dump("disk-treemap")
        _ = page.press("m")
        page.section = .checkouts
        app.toggleDiskPage(nil)
        _ = await eventually(3) { self.app.store.showingOverlay != .disk }
    }

    /// The pull request inbox across repositories, from a stand-in gh's one answer.
    private func showcasePullRequests() async {
        typealias PR = PullRequestInboxFixture.PR
        func pr(
            _ id: String, _ repository: String, _ number: Int, _ title: String, author: String, updated: String,
            review: String? = "REVIEW_REQUIRED", state: String = "BLOCKED", ci: String? = "SUCCESS", draft: Bool = false
        ) -> PR {
            var made = PR(id: id, repository: repository, number: number, title: title)
            made.author = author
            made.updatedAt = updated
            made.reviewDecision = review
            made.mergeState = state
            made.ci = ci
            made.draft = draft
            return made
        }
        let review = [
            pr("PR_1", "acme/shop", 412, "Checkout: pay with saved cards", author: "ana", updated: "2026-12-09T08:40:00Z"),
            pr("PR_2", "acme/api", 88, "Rate limits per API key", author: "jon", updated: "2026-12-09T07:15:00Z", ci: "PENDING"),
            pr("PR_3", "acme/infra", 230, "Move the queue workers to arm64", author: "mei", updated: "2026-12-08T17:05:00Z"),
        ]
        let mine = [
            pr("PR_4", "acme/shop", 409, "Cart: keep items across devices", author: "me", updated: "2026-12-09T09:02:00Z", review: "APPROVED", state: "CLEAN"),
            pr("PR_5", "acme/cli", 57, "Release builds for Linux", author: "me", updated: "2026-12-08T21:30:00Z", ci: "FAILURE"),
            pr("PR_6", "acme/api", 85, "Orders: idempotency keys", author: "me", updated: "2026-12-08T12:00:00Z", review: "CHANGES_REQUESTED"),
            pr("PR_7", "acme/docs", 31, "Guides for the new checkout", author: "me", updated: "2026-12-07T16:20:00Z", draft: true),
        ]
        let answer = scratch.appendingPathComponent("showcase-inbox.json")
        try? PullRequestInboxFixture.answer(review: review, mine: mine, mentioned: [review[2]]).write(to: answer)
        let gh = scratch.appendingPathComponent("showcase-gh-inbox")
        try? PullRequestInboxFixture.script(answer: answer.path, log: scratch.appendingPathComponent("showcase-gh-inbox.log").path)
            .write(to: gh, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: gh.path)
        GitHub.executableOverride = gh
        defer { GitHub.executableOverride = nil }
        let inbox = app.pullRequestInbox
        app.showPullRequestInbox()
        check("showcase: the inbox's rows", await eventually(10) { inbox.phase == .loaded && inbox.rows.count == 7 }, "\(inbox.phase) \(inbox.rows.count)")
        if let row = inbox.rows.first(where: { $0.number == 409 }) { inbox.markRead([row.id]) }
        await photoFrame()
        await pause(1.2)
        dump("pull-requests")
        app.closeOverlay(.pullRequests)
        _ = await eventually(3) { !inbox.visible }
    }

    /// A stack of three branches in Overgit's Branches, each with its pull
    /// request, the bottom moved so the next says it needs a restack.
    private func showcaseStacks() async {
        let remote = scratch.appendingPathComponent("showcase-shop.git")
        let repo = scratch.appendingPathComponent("showcase-stack/shop")
        try? FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try? await git(["init", "-q", "--bare", "-b", "main", remote.path], in: scratch)
        try? await git(["init", "-q", "-b", "main"], in: repo)
        for (key, value) in [("user.email", "acme@example.test"), ("user.name", "Acme"), ("commit.gpgsign", "false")] {
            try? await git(["config", key, value], in: repo)
        }
        func commit(_ name: String, _ text: String, _ message: String) async {
            try? text.write(to: repo.appendingPathComponent(name), atomically: true, encoding: .utf8)
            try? await git(["add", "-A"], in: repo)
            try? await git(["commit", "-q", "-m", message], in: repo)
        }
        await commit("README.md", "# shop\n", "Start the shop")
        try? await git(["remote", "add", "origin", remote.path], in: repo)
        try? await git(["push", "-q", "-u", "origin", "main"], in: repo)
        try? await git(["remote", "set-head", "origin", "main"], in: repo)
        let stack = [
            ("checkout/api", "api.ts", "Checkout API: saved cards"), ("checkout/ui", "ui.tsx", "Checkout UI: pick a saved card"),
            ("checkout/docs", "docs.md", "Docs: paying with a saved card"),
        ]
        for (branch, file, message) in stack {
            try? await git(["checkout", "-q", "-b", branch], in: repo)
            await commit(file, "\(message)\n", message)
        }
        try? await git(["checkout", "-q", "checkout/api"], in: repo)
        await commit("api.ts", "Checkout API: saved cards, v2\n", "Checkout API: review fixes")
        try? await git(["checkout", "-q", "main"], in: repo)
        let gh = scratch.appendingPathComponent("showcase-gh-stack")
        try? #"""
        #!/usr/bin/python3
        import json, sys
        args = sys.argv[1:]
        def pr(number, branch, base, review, ci):
            return {"number": number, "title": branch, "headRefName": branch, "headRefOid": "x", "isCrossRepository": False,
                    "baseRefName": base, "state": "OPEN", "isDraft": False, "url": "https://github.com/acme/shop/pull/%d" % number,
                    "statusCheckRollup": [{"__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": ci}],
                    "author": {"login": "me"}, "reviewDecision": review, "mergeable": "MERGEABLE", "reviewRequests": []}
        if args[:2] == ["api", "user"]:
            print("me")
        elif args[:2] == ["pr", "list"]:
            print(json.dumps([pr(412, "checkout/api", "main", "APPROVED", "SUCCESS"), pr(413, "checkout/ui", "checkout/api", "REVIEW_REQUIRED", "SUCCESS"),
                              pr(414, "checkout/docs", "checkout/ui", "REVIEW_REQUIRED", "FAILURE")]))
        else:
            sys.exit(2)
        """#.write(to: gh, atomically: true, encoding: .utf8)
        try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: gh.path)
        GitHub.executableOverride = gh
        defer { GitHub.executableOverride = nil }

        plainTab(in: repo, title: "shop")
        await eventually(10) { self.app.diff.branch == "main" }
        await app.worktrees.refresh()
        app.showOvergit(nil)
        let overgit = app.overgit
        if !overgit.isExpanded(.branches) { overgit.toggle(.branches) }
        await overgit.refresh([.branches])
        check(
            "showcase: the stack in Branches",
            await eventually(15) { overgit.stacks.stacks.first?.branches == stack.map(\.0) && overgit.stacks.stacks.first?.needsRestack == true },
            "\(overgit.stacks.stacks.map(\.branches))")
        // The sidebar wide enough for the stack's rows.
        app.sidebarItem?.minimumThickness = 440
        await photoFrame()
        await pause(1.2)
        dump("stacks")
        app.sizeSidebarColumn()
    }

    /// An Obsidian base over the run's own vault: a table view of its notes.
    private func showcaseBases() async {
        let notes = app.notes
        let root = notes.vault.root
        func write(_ path: String, _ text: String) {
            let url = root.appendingPathComponent(path)
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? text.write(to: url, atomically: true, encoding: .utf8)
        }
        write(
            "Bases/Services.base",
            """
            filters:
              and:
                - file.inFolder("Services")
            formulas:
              uptime: 'if(slo >= 99.9, "tight", "relaxed")'
            properties:
              owner:
                displayName: Owner
              tier:
                displayName: Tier
            views:
              - type: table
                name: All services
                order: [file.name, owner, tier, language, slo, formula.uptime]
                sort:
                  - property: tier
                    direction: ASC
              - type: cards
                name: By owner
                order: [file.name, owner]
              - type: list
                name: Tier 1
                filters: 'tier == 1'

            """)
        let services: [(String, String, Int, String, Double)] = [
            ("checkout", "payments", 1, "TypeScript", 99.95), ("orders", "payments", 1, "Go", 99.9), ("catalog", "storefront", 2, "Python", 99.5),
            ("search", "storefront", 2, "Rust", 99.5), ("notifications", "platform", 3, "Go", 99.0), ("reports", "data", 3, "Python", 98.5),
        ]
        for (name, owner, tier, language, slo) in services {
            write("Services/\(name).md", "---\nowner: \(owner)\ntier: \(tier)\nlanguage: \(language)\nslo: \(slo)\n---\n# \(name)\n")
        }
        notes.settingsChanged()
        notes.reload()
        _ = await eventually(5) { notes.index.resolver.files.contains("Bases/Services.base") }
        app.showNotes(nil)
        app.openNote(root.appendingPathComponent("Bases/Services.base"))
        guard let editor = app.editor else { return check("showcase: the editor", false) }
        check(
            "showcase: the base drawn",
            await eventually(10) { (editor.shownBase?.baseRowsDrawn ?? 0) == services.count }, "\(editor.shownBase?.baseRowsDrawn ?? -1)")
        await photoFrame()
        await pause(1.4)
        dump("bases")
        editor.closeBuffers(editor.buffers, showing: nil)
    }

    /// A collection served by its mock server: the panel says where it
    /// listens, and a request sent through Use Mock gets its example.
    private func showcaseMock() async {
        let checkout = out("acme-shop-api")
        let root = checkout.appendingPathComponent("bruno", isDirectory: true)
        func write(_ path: String, _ text: String) {
            let url = root.appendingPathComponent(path)
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? text.write(to: url, atomically: true, encoding: .utf8)
        }
        write("bruno.json", #"{"version":"1","name":"Shop API","type":"collection"}"#)
        write("environments/Local.bru", "vars {\n  baseUrl: http://127.0.0.1:9\n}\n")
        var product = BruFile.newRequest(name: "Get product", url: "{{baseUrl}}/products/:id", seq: 1)
        product.addExample(
            BruExample(
                name: "Found", url: "{{baseUrl}}/products/:id", status: 200, statusText: "OK",
                responseHeaders: [BruPair(key: "Content-Type", value: "application/json")], bodyType: "json",
                body: #"{"id": 42, "name": "Desk lamp", "price": 39.0, "currency": "EUR", "stock": 18, "tags": ["lighting", "office"]}"#))
        product.addExample(
            BruExample(name: "Missing", url: "{{baseUrl}}/products/:id", status: 404, statusText: "Not Found", bodyType: "json", body: #"{"error": "no such product"}"#))
        write("Products/Get product.bru", product.text)
        var list = BruFile.newRequest(name: "List products", url: "{{baseUrl}}/products", seq: 2)
        list.addExample(BruExample(name: "Two", url: "{{baseUrl}}/products", status: 200, statusText: "OK", bodyType: "json", body: #"[{"id": 42}, {"id": 43}]"#))
        write("Products/List products.bru", list.text)
        write("Orders/Get order.bru", BruFile.newRequest(name: "Get order", url: "{{baseUrl}}/orders/:id", seq: 1).text)

        plainTab(in: checkout, title: "shop-api")
        let api = app.apiWorkspace
        api.setRoot(checkout)
        app.showAPIClient(nil)
        api.loadNow()
        func real(_ url: URL) -> String { url.resolvingSymlinksInPath().standardizedFileURL.path }
        guard let collection = api.collections.first(where: { real($0.root) == real(root) }) else {
            return check("showcase: the mock's collection is read", false, "\(api.collections.map(\.root.path))")
        }
        api.selectedRoot = collection.root
        api.environmentName = "Local"
        let session: APIMockSession
        do { session = try await api.startMock(collection) } catch { return check("showcase: Start Mock Server", false, "\(error)") }
        defer { api.stopAllMocks() }
        api.useMock(session, variable: session.variable, environment: "Local")
        let request = root.appendingPathComponent("Products/Get product.bru")
        app.openInEditor(request)
        guard let editor = app.editor,
            await eventually(3, { editor.active?.url.map(real) == real(request) && editor.active?.request != nil }),
            let model = editor.active?.request
        else { return check("showcase: the request opens", false) }
        model.send()
        check(
            "showcase: the mock answers with its example",
            await eventually(5) { model.result?.response?.status == 200 && model.result?.response?.text.contains("Desk lamp") == true },
            model.result?.error ?? "")
        app.sidebarItem?.minimumThickness = 400
        await photoFrame()
        await pause(1.4)
        dump("mock")
        app.sizeSidebarColumn()
        api.stopUsingMock(session)
        editor.closeBuffers(editor.buffers, showing: nil)
    }

    /// Docker's names for a checkout's compose services, on the page's rows.
    private func showcaseDockerDomains() async {
        let socket = "/tmp/ot-e2e-show-docker-\(UUID().uuidString.prefix(6)).sock"
        let fake = FakeDockerEngine(socket: socket)
        do { try fake.start() } catch { return check("showcase: the fake engine starts", false, "\(error)") }
        defer { fake.stop() }
        let folder = out("shop")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let real = FileTreeModel.realPath(folder)
        let services: [(String, String, Int, Int, String?)] = [
            ("web", "acme/shop-web:dev", 3000, 53000, nil), ("api", "acme/shop-api:dev", 8080, 58080, "healthy"),
            ("worker", "acme/shop-worker:dev", 9000, 59000, nil), ("db", "postgres:17", 5432, 55432, "healthy"),
            ("cache", "redis:8", 6379, 56379, nil),
        ]
        for (service, image, inside, published, health) in services {
            _ = fake.add(
                name: "shop-\(service)-1", image: image, project: "shop", workingDir: real, service: service,
                ports: [DockerPort(IP: "127.0.0.1", PrivatePort: inside, PublicPort: published, Type: "tcp")], health: health)
        }
        let docker = DockerModel.shared
        docker.use(DockerEndpoint(address: .unix(socket), context: nil, source: "OVERTERM_DOCKER_HOST"))
        let domains = DockerDomains.shared
        // HTTP on Overterm's own port when it is free, else one of the system's.
        let port = Self.portAnswers(8480) ? 0 : 8480
        Settings.shared.set("docker.domainsScheme", .string("http"))
        if port != 0 { Settings.shared.set("docker.domainsHTTPPort", .int(port)) }
        Settings.shared.set("docker.domains", .bool(true))
        defer {
            Settings.shared.set("docker.domains", nil)
            Settings.shared.set("docker.domainsScheme", nil)
            Settings.shared.set("docker.domainsHTTPPort", nil)
        }
        plainTab(in: folder, title: "shop")
        app.toggleDockerPage(nil)
        // The web services have names; a database's port isn't served.
        check(
            "showcase: each web service has its name",
            await eventually(10) { Set(domains.routes.map(\.host)) == ["web.shop.localhost", "api.shop.localhost", "worker.shop.localhost"] },
            "\(domains.status) \(domains.routes.map(\.host))")
        app.dockerPage.selection = []
        await photoFrame()
        await pause(1.4)
        dump("docker-domains")
        app.toggleDockerPage(nil)
        Settings.shared.set("docker.domains", .bool(false))
        _ = await eventually(5) { domains.running == nil }
        docker.use(nil)
    }
}
#endif
