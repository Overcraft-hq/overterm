#if E2E
import AppKit

/// What issue-tracker#99 filled in on the Docker page, against the fake
/// engine: a production engine (DOCK-G1), then each other gap's checks.
extension E2ERunner {
    /// An agent's MCP call, as `agentChecks` makes one: its text, and
    /// whether it was an error.
    func dockerGapsCall(_ name: String, _ arguments: [String: Any] = [:]) async -> (text: String, isError: Bool) {
        let message: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": ["name": name, "arguments": arguments]]
        let answer = await BrowserMCP.handle(message, browser: { nil })
        if let error = answer?["error"] as? [String: Any] { return (error["message"] as? String ?? "", true) }
        let result = answer?["result"] as? [String: Any]
        return (((result?["content"] as? [[String: Any]])?.first?["text"] as? String) ?? "", result?["isError"] as? Bool == true)
    }

    /// The local engine raised to production by hand: the card says so,
    /// stop asks plainly, an agent's write names the engine and asks for
    /// its name, start goes as it did; lowered again, nothing asks.
    func dockerProductionChecks(_ fake: FakeDockerEngine, web: String, socket: String) async {
        let docker = DockerModel.shared
        let page = app.dockerPage
        check("the local engine isn't production by its name", !docker.isProduction, docker.engineName)
        Settings.shared.set("docker.productionEngines", .list(["unix://" + socket]))
        defer { Settings.shared.set("docker.productionEngines", nil) }
        check("raised by hand, it is", docker.isProduction)
        check(
            "its questions say production first",
            docker.confirmationScope?.hasPrefix(WriteConfirmation.productionMark) == true, docker.confirmationScope ?? "nil")
        if app.store.showingOverlay != .docker { app.toggleDockerPage(nil) }
        if let view = app.pages.view(.docker) {
            Self.accessibilityTree(true)
            let marked = await eventually(5) { Self.accessibilityElement("docker.engine.production", in: view)?.text.contains("production engine") == true }
            Self.accessibilityTree(false)
            check("the engine card marks it production", marked)
        }
        let confirm = page.actions?.confirm
        var asked: [String] = []
        page.actions?.confirm = { title, _, _, _ in asked.append(title) }
        defer { if let confirm { page.actions?.confirm = confirm } }
        guard let container = docker.container(web), container.state == .running else { return check("web runs for the production checks", false) }
        page.act(.stop, on: [container])
        await pause(0.3)
        check("a stop on production is asked first", asked.last?.hasPrefix("Stop “ot-shop-web-1” on") == true, "\(asked)")
        check("and not done unasked", fake.summary(web)?.state == .running, "\(String(describing: fake.summary(web)?.state))")
        let before = asked.count
        page.reachIn(container, "Open a Shell") {}
        check("a shell on production is asked, its name typed", asked.count == before + 1 && asked.last?.contains("Open a Shell") == true, "\(asked)")
        var question = ""
        DockerMCP.askOverride = { said in
            question = said
            return false
        }
        defer { DockerMCP.askOverride = nil }
        _ = await dockerGapsCall("docker_action", ["container": "ot-shop-web-1", "action": "restart"])
        check(
            "an agent's write on production names it and asks for its name",
            question.contains(WriteConfirmation.productionMark) && question.contains("Type “\(docker.engineName)”"), question)
        Settings.shared.set("docker.productionEngines", nil)
        let quiet = asked.count
        page.act(.pause, on: [container])
        _ = await eventually(5) { docker.container(web)?.state == .paused }
        page.act(.unpause, on: docker.container(web).map { [$0] } ?? [])
        _ = await eventually(5) { docker.container(web)?.state == .running }
        check("lowered again, nothing is asked", asked.count == quiet, "\(asked)")
    }

    /// DOCK-G4: Kill ends one at once, the person's and an agent's; Down
    /// names the project's volumes staying, Down and Remove Volumes
    /// names them going, and types `down -v`.
    func dockerKillAndDownChecks(_ fake: FakeDockerEngine, web: String) async {
        let docker = DockerModel.shared
        let page = app.dockerPage
        guard let container = docker.container(web), container.state == .running else { return check("web runs for Kill", false) }
        guard let kill = page.verbs(for: container).first(where: { $0.title == "Kill" }) else {
            return check("a running container offers Kill", false, "\(page.verbs(for: container).map(\.title))")
        }
        check("Kill is offered while it runs", kill.unavailable == nil)
        kill.perform()
        check(
            "Kill ends it at once, as SIGKILL",
            await eventually(5) { docker.container(web)?.state == .exited }
                && fake.requests.contains { $0.hasPrefix("POST") && $0.contains("/containers/\(web)/kill") }, "\(fake.requests.suffix(3))")
        check(
            "a stopped one's Kill is greyed",
            docker.container(web).flatMap { stopped in page.verbs(for: stopped).first { $0.title == "Kill" }?.unavailable } == "It isn't running.")
        page.act(.start, on: docker.container(web).map { [$0] } ?? [])
        _ = await eventually(5) { docker.container(web)?.state == .running }
        DockerMCP.askOverride = { _ in true }
        let killed = await dockerGapsCall("docker_action", ["container": "ot-shop-web-1", "action": "kill"])
        check("an agent can ask to kill one", !killed.isError && fake.summary(web)?.state == .exited, killed.text)
        DockerMCP.askOverride = nil
        page.act(.start, on: docker.container(web).map { [$0] } ?? [])
        _ = await eventually(5) { docker.container(web)?.state == .running }

        fake.addVolume("ot-shop_pgdata", size: 12_000_000, refCount: 1, project: "ot-shop")
        docker.load(.volumes)
        _ = await eventually(5) { docker.volumes.contains { $0.Name == "ot-shop_pgdata" } }
        guard let project = docker.projects.first(where: { $0.name == "ot-shop" }) else { return check("ot-shop runs for Down", false) }
        let confirm = page.actions?.confirm
        var asked: [(title: String, detail: String)] = []
        page.actions?.confirm = { title, detail, _, _ in asked.append((title, detail)) }
        defer { if let confirm { page.actions?.confirm = confirm } }
        let verbs = page.verbs(for: project)
        verbs.first { $0.title == "Down…" }?.perform()
        check(
            "Down names the volumes that stay, with their size",
            asked.last?.detail.contains("Its volumes stay: ot-shop_pgdata (") == true, asked.last?.detail ?? "not asked")
        verbs.first { $0.title == "Down and Remove Volumes…" }?.perform()
        check(
            "Down and Remove Volumes names them going",
            asked.last?.title.contains("remove its volumes") == true && asked.last?.detail.contains("ot-shop_pgdata") == true
                && asked.last?.detail.contains("their data") == true, asked.last.map { "\($0)" } ?? "not asked")
        check(
            "and runs down -v", DockerCommands.compose(project, "down -v", endpoint: docker.endpoint).hasSuffix("down -v"),
            DockerCommands.compose(project, "down -v", endpoint: docker.endpoint))
    }

    /// A container's Overview on the page: its health checks and restarts
    /// (DOCK-G9), its mounts' verbs (DOCK-G8), its secrets' Show (DOCK-G11)
    /// — a container of its own, removed after.
    func dockerOverviewChecks(_ fake: FakeDockerEngine) async {
        let docker = DockerModel.shared
        let page = app.dockerPage
        let id = fake.add(
            name: "ot-gaps-health", image: "postgres:16", env: ["DB_PASSWORD=hunter2-secret", "MODE=dev"], health: "starting", volumes: ["ot-gaps-data"])
        fake.setFailure(
            id, restarts: 4, healthcheck: ["CMD-SHELL", "pg_isready"],
            probes: ["no response", "connect to postgres://app:hunter2-secret@db failed"], failingStreak: 2)
        fake.set(id, state: .running, health: "starting")
        _ = await eventually(5) { docker.container(id) != nil }
        if app.store.showingOverlay != .docker { app.toggleDockerPage(nil) }
        page.section = .containers
        page.selection = [id]
        page.showDetail = true
        page.detailTab = .overview
        check("its inspect is read", await eventually(5) { page.session?.detail?.RestartCount == 4 }, "\(page.session?.detail?.RestartCount ?? -1)")
        if let view = app.pages.view(.docker) {
            Self.accessibilityTree(true)
            let failed = await eventually(5) { Self.accessibilityElement("docker.health.failed", in: view) != nil }
            let texts = Self.accessibilityElementTexts(view)
            check("the Health block lists the engine's checks", failed)
            check("with how many failed in a row", texts.contains { $0.contains("2 checks in a row failed") }, "\(texts.filter { $0.contains("check") })")
            check("and the restarts", texts.contains("Restarted 4 times"), "\(texts.filter { $0.contains("Restart") })")
            check("a check's output masked", !texts.contains { $0.contains("hunter2-secret") }, "\(texts.filter { $0.contains("hunter2") })")
            check("the mount listed", Self.accessibilityElement("docker.mount", in: view) != nil)
            check("a secret's row offers Show", Self.accessibilityElement("docker.env.show", in: view) != nil)
            Self.accessibilityTree(false)
        }
        app.dockerActions.showVolume("ot-gaps-data")
        check(
            "Show Volume opens its section with it selected", page.section == .volumes && page.volumeSelection == ["ot-gaps-data"],
            "\(page.section) \(page.volumeSelection)")
        page.section = .containers
        try? await docker.remove(id, force: true)
    }

    /// DOCK-G5: New Volume… and New Network… make one by the name given,
    /// refuse a name there is; a tagged image is pushed in a tab.
    func dockerNewResourceChecks(_ fake: FakeDockerEngine) async {
        let docker = DockerModel.shared
        let page = app.dockerPage
        let askName = page.actions?.askName
        let run = page.actions?.run
        var answer = "ot-gaps-new"
        var typed: [String] = []
        page.actions?.askName = { _, _, _, then in then(answer) }
        page.actions?.run = { command, _ in typed.append(command) }
        defer {
            if let askName { page.actions?.askName = askName }
            if let run { page.actions?.run = run }
        }
        page.error = nil
        page.newVolumeAsking()
        check("New Volume makes an empty one", await eventually(5) { fake.volumeNames.contains("ot-gaps-new") }, "\(fake.volumeNames)")
        page.newNetworkAsking()
        check("New Network makes a bridge network", await eventually(5) { fake.networkNames.contains("ot-gaps-new") }, "\(fake.networkNames)")
        docker.load(.volumes)
        _ = await eventually(5) { docker.volumes.contains { $0.Name == "ot-gaps-new" } }
        page.newVolumeAsking()
        check("a name there is is refused before the engine is asked", page.error?.contains("there already") == true, page.error ?? "nil")
        answer = "-bad name"
        page.newNetworkAsking()
        check("and one Docker wouldn't take", page.error?.contains("isn't a network name") == true, page.error ?? "nil")
        page.error = nil
        docker.load(.images)
        _ = await eventually(5) { docker.images.contains { !$0.tags.isEmpty } }
        if let image = docker.images.first(where: { !$0.tags.isEmpty }), let push = page.verbs(for: image).first(where: { $0.title == "Push in a Tab" }) {
            push.perform()
            check("Push in a Tab types docker push of its tag", typed.last?.hasSuffix("docker push \(DockerCommands.quote(image.tags[0]))") == true, "\(typed)")
        } else {
            check("a tagged image offers Push in a Tab", false, "\(docker.images.map(\.tags))")
        }
        _ = try? await docker.engine?.send(.DELETE, "/volumes/ot-gaps-new")
        _ = try? await docker.engine?.send(.DELETE, "/networks/ot-gaps-new")
        docker.load(.volumes)
        docker.load(.networks)
    }

    /// DOCK-G10: what Kill did earlier is on web's and its project's
    /// Events tab, newest first, from the events the model kept.
    func dockerEventsChecks(web: String) async {
        let docker = DockerModel.shared
        let page = app.dockerPage
        let kept = docker.eventLog.of(container: web)
        check(
            "the engine's events are kept: Kill's signal and death",
            kept.contains { $0.summary == "Sent a signal — 9" }
                && kept.contains { $0.summary == "Died — exit 137" }, "\(kept.prefix(6).map(\.summary))")
        check("newest first", zip(kept, kept.dropFirst()).allSatisfy { $0.id > $1.id })
        check("and on its project's", docker.eventLog.of(project: "ot-shop").contains { $0.container == web })
        if app.store.showingOverlay != .docker { app.toggleDockerPage(nil) }
        page.section = .containers
        page.selection = [web]
        page.showDetail = true
        page.detailTab = .events
        if let view = app.pages.view(.docker) {
            Self.accessibilityTree(true)
            let listed = await eventually(5) { Self.accessibilityElement("docker.event", in: view) != nil }
            Self.accessibilityTree(false)
            check("the container's Events tab lists them", listed)
        }
        page.detailTab = .overview
    }

    /// While the engine is remote: an agent reads it, its writes refused
    /// until Settings ▸ Docker lets them be asked.
    func dockerRemoteAgentChecks() async {
        let read = await dockerGapsCall("docker_containers")
        check("an agent reads a remote engine", !read.isError && read.text.contains("ot-shop-web-1"), read.text)
        let refused = await dockerGapsCall("docker_action", ["container": "ot-shop-web-1", "action": "stop"])
        check("its writes there are refused by default", refused.isError && refused.text.contains("remote"), refused.text)
    }
}
#endif
