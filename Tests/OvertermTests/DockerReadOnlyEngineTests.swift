import Foundation
import XCTest

@testable import Overterm
@testable import OvertermDocker

/// An engine set `writable: false` in `docker.engines` takes no write from
/// Overterm — the engine's own requests refused before they are sent, the
/// page's verbs greyed with why and its paths refused — while what reads
/// (inspect, logs, stats, a folder listed, files out) goes on. On
/// production, Run, a pull, a tag and a build ask a plain question naming
/// the engine. Against `FakeDockerEngine`, never the user's Docker.
@MainActor
final class DockerReadOnlyEngineTests: XCTestCase {
    private var fake: FakeDockerEngine!
    private var web = ""
    private var image = ""
    private let said = "read-only in Settings ▸ Docker ▸ Engines"

    private func connect(context: String, writable: Bool, production: Bool = false) async throws -> DockerModel {
        let socket = "/tmp/ot-dockerro-\(UUID().uuidString.prefix(8)).sock"
        fake = FakeDockerEngine(socket: socket)
        try fake.start()
        let endpoint = DockerEndpoint(address: .unix(socket), context: context, source: "context \(context)")
        let model = DockerModel(endpoint: { endpoint }, retries: [.milliseconds(50)])
        model.engineSettings = { [context: DockerEngineSettings(engineClass: production ? .production : nil, writable: writable)] }
        web = fake.add(name: "shop-web-1", image: "nginx:1.27", project: "shop", workingDir: "/w/shop", service: "web")
        fake.setFile(web, "/etc/motd", Data("hello\n".utf8))
        image = fake.addImage("nginx:1.27", size: 1_000, containers: 1)
        fake.addVolume("pgdata", size: 10, refCount: 0)
        fake.addNetwork("backend")
        model.start()
        let deadline = Date().addingTimeInterval(5)
        while model.containers.isEmpty || !model.connection.isRunning || model.engine?.writeRefusal == nil && !writable, Date() < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        model.load(.images)
        model.load(.volumes)
        model.load(.networks)
        while model.images.isEmpty || model.volumes.isEmpty || model.networks.isEmpty, Date() < deadline { try await Task.sleep(for: .milliseconds(20)) }
        return model
    }

    override func tearDown() async throws {
        fake?.stop()
    }

    /// What the fake was sent that writes.
    private var writes: [String] {
        fake.requests.filter { !$0.hasPrefix("GET ") && !$0.hasPrefix("HEAD ") }
    }

    private func refused(_ write: () async throws -> Void) async -> String? {
        do {
            try await write()
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    /// Every write through the engine refused before it is sent, saying
    /// why: rename, `docker update`, start, a tag, a pull, a network
    /// connect, a file written or copied in, a commit, removes, a prune.
    func testTheEngineRefusesEveryWriteUnsent() async throws {
        let model = try await connect(context: "ro", writable: false)
        defer { model.stop() }
        let engine = try XCTUnwrap(model.engine)
        XCTAssertNotNil(engine.writeRefusal)
        let before = writes
        let attempts: [(String, () async throws -> Void)] = [
            ("rename", { try await engine.rename(container: self.web, to: "other") }),
            ("update", { try await engine.update(container: self.web, DockerEngine.ContainerUpdate(Memory: 1 << 30)) }),
            ("stop", { try await engine.perform(.stop, on: self.web) }),
            ("tag", { try await engine.tag(image: self.image, repository: "mine", tag: "1") }),
            ("connect", { try await engine.connect(container: self.web, to: "backend") }),
            ("write", { try await engine.write(self.web, file: "/etc/motd", data: Data("x".utf8)) }),
            ("commit", { _ = try await engine.commit(container: self.web, repository: "saved") }),
            ("remove container", { try await engine.remove(container: self.web, force: true) }),
            ("remove image", { try await engine.remove(image: self.image) }),
            ("remove volume", { try await engine.remove(volume: "pgdata") }),
            ("remove network", { try await engine.remove(network: "backend") }),
            ("prune", { _ = try await engine.prune(.images) }),
            (
                "pull",
                {
                    for try await _ in engine.pull("alpine:3") {}
                }
            ),
        ]
        for (name, attempt) in attempts {
            let why = await refused(attempt)
            XCTAssertTrue(why?.contains(said) == true, "\(name): \(why ?? "done")")
        }
        XCTAssertEqual(writes, before, "nothing that writes was sent")
        XCTAssertEqual(fake.file(web, "/etc/motd"), Data("hello\n".utf8))
    }

    /// Reads go on: inspect, logs, stats, a file read, a folder listed
    /// (an exec, allowed as a read), a container's archive out.
    func testReadsGoOn() async throws {
        let model = try await connect(context: "ro", writable: false)
        defer { model.stop() }
        let engine = try XCTUnwrap(model.engine)
        _ = try await engine.container(web)
        _ = try await engine.oneShotStats(web)
        let data = try await engine.read(web, file: "/etc/motd")
        XCTAssertEqual(data, Data("hello\n".utf8))
        let entries = try await engine.list(web, folder: "/etc")
        XCTAssertTrue(entries.contains { $0.name == "motd" }, "\(entries.map(\.name))")
        let out = FileManager.default.temporaryDirectory.appendingPathComponent("ot-ro-\(UUID().uuidString).tar")
        defer { try? FileManager.default.removeItem(at: out) }
        try await engine.export(container: web, to: out)
        XCTAssertTrue(FileManager.default.fileExists(atPath: out.path))
        // A plain exec — a shell's command — is a write.
        let exec = await refused { _ = try await engine.exec(self.web, ["touch", "/tmp/x"]) }
        XCTAssertTrue(exec?.contains(said) == true, exec ?? "ran")
    }

    /// Writable again: the engine takes writes at once.
    func testWritableAgainTakesWrites() async throws {
        let model = try await connect(context: "ro", writable: false)
        defer { model.stop() }
        model.engineSettings = { ["ro": DockerEngineSettings(writable: true)] }
        let engine = try XCTUnwrap(model.engine)
        XCTAssertNil(engine.writeRefusal)
        try await engine.rename(container: web, to: "shop-web-2")
        XCTAssertTrue(fake.requests.contains { $0.hasPrefix("POST /containers/\(web)/rename") || $0.contains("/rename") })
    }

    private func page(_ model: DockerModel) -> (DockerPageModel, Recorder) {
        let page = DockerPageModel(docker: model)
        let recorder = Recorder()
        var actions = DockerActions(
            run: { line, _ in recorder.ran.append(line) }, confirm: { title, detail, _, _ in recorder.plain.append(title + "\n" + detail) },
            open: { _ in }, copy: { _ in }, settings: {})
        actions.destroy = { title, _, _, _ in recorder.destroyed.append(title) }
        actions.confirmTyped = { title, _, _, name, _, _ in recorder.typed.append((title, name)) }
        actions.alert = { title, detail in recorder.alerts.append(title + ": " + detail) }
        actions.askName = { title, _, _, _ in recorder.asked.append(title) }
        page.actions = actions
        return (page, recorder)
    }

    private final class Recorder {
        var ran: [String] = []
        var plain: [String] = []
        var destroyed: [String] = []
        var typed: [(String, String)] = []
        var alerts: [String] = []
        var asked: [String] = []
    }

    /// Every verb that writes greyed with why, its submenu's too; what
    /// reads offered as before.
    func testTheVerbsThatWriteAreGreyed() async throws {
        let model = try await connect(context: "ro", writable: false)
        defer { model.stop() }
        let (page, _) = page(model)
        let container = try XCTUnwrap(model.container(web))
        let verbs = page.verbs(for: container)
        func check(_ verbs: [ResourceVerb], greyed: [String], open: [String], _ what: String) {
            for title in greyed {
                let verb = verbs.first { $0.title.hasPrefix(title) }
                XCTAssertTrue(verb?.unavailable?.contains(said) == true, "\(what) \(title): \(verb?.unavailable ?? "missing")")
            }
            for title in open {
                let verb = verbs.first { $0.title.hasPrefix(title) }
                XCTAssertNotNil(verb, "\(what) \(title) missing")
                XCTAssertFalse(verb?.unavailable?.contains(said) == true, "\(what) \(title) greyed")
            }
        }
        check(
            verbs, greyed: ["Stop", "Restart", "Shell", "Shell in a Tab", "Pause", "Settings…", "Rename…", "Save as Image…", "Run Another Like It…", "Remove"],
            open: ["Follow Logs in a Tab", "Copy Name", "Copy as docker run", "Export Filesystem…"], "container")
        let summary = try XCTUnwrap(model.images.first)
        check(page.verbs(for: summary), greyed: ["Run…", "Tag…", "Run in a Tab", "Remove…"], open: ["Save as tar…", "Copy ID"], "image")
        let volume = try XCTUnwrap(model.volumes.first { $0.Name == "pgdata" })
        check(page.verbs(for: volume), greyed: ["Clone…", "Import Into a New Volume…", "Shell in a Tab", "Remove…"], open: ["Browse Files", "Export…", "Copy Name"], "volume")
        let network = try XCTUnwrap(model.networks.first { $0.Name == "backend" })
        let networkVerbs = page.verbs(for: network)
        check(networkVerbs, greyed: ["Connect a Container", "Remove…"], open: ["Copy Name"], "network")
        XCTAssertTrue(networkVerbs.first?.children.allSatisfy { $0.unavailable != nil } == true)
        let project = try XCTUnwrap(model.projects.first { $0.name == "shop" })
        check(
            page.verbs(for: project), greyed: ["Up (in a Tab)", "Restart", "Stop", "Down…", "Rebuild and Up in a Tab", "Pull Images in a Tab"], open: ["Follow Logs in a Tab", "Open Compose File"],
            "project")
    }

    /// What doesn't go by a verb is refused too, saying why: no tab
    /// typed, no sheet opened, nothing sent.
    func testThePagesPathsAreRefused() async throws {
        let model = try await connect(context: "ro", writable: false)
        defer { model.stop() }
        let (page, recorder) = page(model)
        let container = try XCTUnwrap(model.container(web))
        let summary = try XCTUnwrap(model.images.first)
        let volume = try XCTUnwrap(model.volumes.first { $0.Name == "pgdata" })
        let project = try XCTUnwrap(model.projects.first { $0.name == "shop" })
        let before = writes
        page.rename(container, to: "other")
        page.editSettings(container)
        page.run(DockerRunSpec(image: "alpine:3"))
        page.runAnother(like: container)
        page.pull("alpine:3")
        page.tag(summary, as: "mine:1")
        page.cloneVolume(volume, as: "copy")
        page.importVolumeAsking()
        page.compose("up", project)
        page.compose("pull", project)
        page.compose("watch", project)
        page.rebuild([ComposeRebuild(project: project, services: [])])
        page.startUp(.project(project))
        page.composeService("run --rm", project.services[0], project)
        page.pullModel()
        page.act(.stop, on: [container])
        page.confirmRemove([container])
        page.cleanUp()
        XCTAssertTrue(page.press("n"), "Run's key")
        XCTAssertNil(page.runSpec, "no Run window")
        let problem = await page.applySettings(DockerContainerSettings(container, try await model.engine!.container(web), engine: model.info))
        XCTAssertTrue(problem?.contains(said) == true, problem ?? "applied")
        XCTAssertTrue(recorder.ran.isEmpty, "\(recorder.ran)")
        XCTAssertTrue(recorder.plain.isEmpty && recorder.destroyed.isEmpty && recorder.typed.isEmpty && recorder.asked.isEmpty)
        XCTAssertTrue(recorder.alerts.count >= 18 && recorder.alerts.allSatisfy { $0.contains(said) }, "\(recorder.alerts)")
        XCTAssertNil(page.containerSettings)
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(writes, before)
        // A file dropped into a Files tab: said at its foot, not sent.
        let transfers = DockerFileTransfers(engine: { model.engine })
        let local = FileManager.default.temporaryDirectory.appendingPathComponent("ot-ro-\(UUID().uuidString).txt")
        try Data("x".utf8).write(to: local)
        defer { try? FileManager.default.removeItem(at: local) }
        transfers.copyIn([local], into: "/etc", of: .of(container), listed: [], confirm: { _, _, _, _ in XCTFail("asked") })
        XCTAssertTrue(transfers.transfers.first?.error?.contains(said) == true, "\(transfers.transfers)")
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(writes, before)
    }

    /// Production: Run, a pull, a tag and a build ask a plain question
    /// naming the engine; volume and network removes take its name typed.
    func testProductionAsksForRunPullTagAndBuild() async throws {
        let model = try await connect(context: "acme-prod", writable: true, production: true)
        defer { model.stop() }
        let (page, recorder) = page(model)
        let summary = try XCTUnwrap(model.images.first)
        let volume = try XCTUnwrap(model.volumes.first { $0.Name == "pgdata" })
        let network = try XCTUnwrap(model.networks.first { $0.Name == "backend" })
        let project = try XCTUnwrap(model.projects.first { $0.name == "shop" })
        page.run(DockerRunSpec(image: "alpine:3"))
        page.pull("alpine:3")
        page.tag(summary, as: "mine:1")
        page.rebuild([ComposeRebuild(project: project, services: [])])
        page.compose("pull", project)
        XCTAssertEqual(recorder.plain.count, 5, "\(recorder.plain)")
        XCTAssertTrue(recorder.plain.allSatisfy { $0.contains(WriteConfirmation.productionMark) && $0.contains("acme-prod") }, "\(recorder.plain)")
        XCTAssertTrue(recorder.plain[0].hasPrefix("Run alpine:3 on acme-prod?"), recorder.plain[0])
        XCTAssertTrue(recorder.ran.isEmpty, "nothing before the answer: \(recorder.ran)")
        page.confirmRemove(volumes: [volume])
        page.confirmRemove(networks: [network])
        XCTAssertEqual(recorder.typed.map(\.1), ["acme-prod", "acme-prod"])
        // Not production: Run goes straight to its tab, as before.
        let local = try await connect(context: "dev", writable: true)
        defer { local.stop() }
        let (devPage, devRecorder) = self.page(local)
        devPage.run(DockerRunSpec(image: "alpine:3"))
        XCTAssertTrue(devRecorder.plain.isEmpty)
        XCTAssertEqual(devRecorder.ran.count, 1)
    }
}
