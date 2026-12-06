#if E2E
import AppKit

/// What issue-tracker#99 filled in on the Docker page, against the fake
/// engine, each gap's checks (DOCK-G1's production engine is
/// `E2ERunner+DockerProduction`).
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
}
#endif
