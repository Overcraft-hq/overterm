import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// What issue-tracker#99 filled in on the Docker page: a production
/// engine (DOCK-G1), and the rest each in its own test.
final class DockerGapsTests: XCTestCase {
    // MARK: DOCK-G1

    private func endpoint(_ host: String, context: String? = nil) -> DockerEndpoint {
        DockerEndpoint(address: DockerEndpoint.address(of: host), context: context, source: context.map { "context \($0)" } ?? "DOCKER_HOST")
    }

    func testAnEngineIsProductionByItsContextOrHostAsKubernetesReadsAName() {
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("ssh://deploy@docker.prod.example.com"), raised: []))
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("unix:///var/run/docker.sock", context: "acme-prod"), raised: []))
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("tcp://10.0.0.5:2376", context: "live"), raised: []))
        XCTAssertFalse(DockerEngineClass.isProduction(endpoint("ssh://me@product-builds.example.com"), raised: []), "product isn't prod")
        XCTAssertFalse(DockerEngineClass.isProduction(endpoint("unix:///var/run/docker.sock", context: "desktop-linux"), raised: []))
        XCTAssertFalse(DockerEngineClass.isProduction(endpoint("unix:///var/run/docker.sock"), raised: []), "this Mac's, by nothing")
    }

    func testRaisedByHandByContextHostOrAddressNeverLowered() {
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("ssh://me@builder.example.com"), raised: ["Builder.Example.com"]))
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("unix:///x.sock", context: "shared"), raised: [" shared "]))
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("unix:///tmp/ot.sock"), raised: ["unix:///tmp/ot.sock"]))
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("ssh://me@acme-prod"), raised: ["something-else"]), "a list never lowers")
        XCTAssertFalse(DockerEngineClass.isProduction(endpoint("unix:///x.sock", context: "shared"), raised: ["", "share"]))
    }

    func testTheNameTypedIsTheContextElseTheHost() {
        XCTAssertEqual(DockerEngineClass.name(of: endpoint("unix:///x.sock", context: "acme-prod")), "acme-prod")
        XCTAssertEqual(DockerEngineClass.name(of: endpoint("ssh://deploy@docker.prod.example.com")), "docker.prod.example.com")
        XCTAssertEqual(DockerEngineClass.name(of: endpoint("unix:///tmp/ot.sock")), "unix:///tmp/ot.sock")
        XCTAssertTrue(DockerEngineClass.typedMatches(" acme-prod\n", name: "acme-prod"))
        XCTAssertFalse(DockerEngineClass.typedMatches("acme", name: "acme-prod"))
        XCTAssertFalse(DockerEngineClass.typedMatches(nil, name: "acme-prod"))
    }

    func testProductionAsksPlainlyOnlyWhatInterrupts() {
        let asked: [DockerEngine.ContainerAction] = [.stop, .restart, .pause, .kill]
        for action in asked { XCTAssertTrue(DockerEngineClass.asksPlainly(action), action.rawValue) }
        XCTAssertFalse(DockerEngineClass.asksPlainly(.start))
        XCTAssertFalse(DockerEngineClass.asksPlainly(.unpause))
        let question = DockerEngineClass.plainQuestion(.stop, names: ["web"], engine: "acme-prod")
        XCTAssertEqual(question.title, "Stop “web” on acme-prod?")
        XCTAssertEqual(DockerEngineClass.plainQuestion(.restart, names: ["a", "b"], engine: "acme-prod").title, "Restart 2 containers on acme-prod?")
    }

    func testTheScopeSaysProductionFirst() {
        let scope = DockerEngineClass.scope(endpoint("ssh://deploy@docker.prod.example.com"), runtime: .engine, production: true)
        XCTAssertTrue(scope.hasPrefix(WriteConfirmation.productionMark), scope)
        XCTAssertTrue(scope.contains("docker.prod.example.com"), scope)
        XCTAssertFalse(
            DockerEngineClass.scope(endpoint("unix:///tmp/ot.sock"), runtime: .engine, production: false).hasPrefix(WriteConfirmation.productionMark))
    }

    @MainActor func testTheSettingsAreHeldAndAgentsOffARemoteEngineByDefault() {
        let specs = Dictionary(uniqueKeysWithValues: SettingsSchema.all.map { ($0.key, $0) })
        XCTAssertEqual(specs["docker.agentRemoteWrites"]?.defaultValue, .bool(false))
        XCTAssertTrue(specs["docker.agentRemoteWrites"]?.heldWhenEditedOutside == true)
        XCTAssertTrue(specs["docker.productionEngines"]?.heldWhenEditedOutside == true)
        XCTAssertTrue(DockerEngineClass.remoteRefusal(host: "builder").contains("Settings ▸ Docker"))
    }

    // MARK: DOCK-G4

    private func volume(_ name: String, project: String?, size: Int?) -> VolumeSummary {
        VolumeSummary(
            Name: name, Driver: "local", Mountpoint: "/v/\(name)", CreatedAt: nil, Labels: project.map { ["com.docker.compose.project": $0] },
            Scope: "local", UsageData: size.map { .init(Size: $0, RefCount: 1) })
    }

    func testDownNamesTheProjectsVolumesStayingOrGoing() {
        let all = [
            volume("shop_cache", project: "shop", size: 10), volume("shop_pgdata", project: "shop", size: 5_000_000),
            volume("other_data", project: "other", size: 99), volume("loose", project: nil, size: nil),
        ]
        let mine = ComposeDown.volumes(of: "shop", in: all)
        XCTAssertEqual(mine.map(\.Name), ["shop_pgdata", "shop_cache"], "its own, largest first")
        let staying = ComposeDown.detail(removingVolumes: false, volumes: mine, listed: true)
        XCTAssertTrue(staying.contains("Its volumes stay: shop_pgdata ("), staying)
        let going = ComposeDown.detail(removingVolumes: true, volumes: mine, listed: true)
        XCTAssertTrue(going.contains("-v") && going.contains("their data") && going.contains("shop_cache"), going)
        XCTAssertTrue(ComposeDown.detail(removingVolumes: true, volumes: [], listed: true).hasSuffix("it has none named."))
        XCTAssertTrue(ComposeDown.detail(removingVolumes: true, volumes: [], listed: false).contains("named and anonymous"))
        XCTAssertTrue(ComposeDown.detail(removingVolumes: false, volumes: [], listed: true).hasSuffix("Its volumes stay."))
        XCTAssertEqual(ComposeDown.line(volume("x", project: nil, size: nil)), "x")
    }

    @MainActor func testKillIsAVerbWhileItRunsAndAskedOnProduction() {
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        let running = ContainerSummary(Id: "running-1", Names: ["/running"], Image: "nginx", Created: 1, State: "running", Status: "Up 1 minute")
        let exited = ContainerSummary(Id: "exited-1", Names: ["/exited"], Image: "nginx", Created: 1, State: "exited", Status: "Exited (0)")
        XCTAssertNil(page.verbs(for: running).first { $0.title == "Kill" }?.unavailable)
        XCTAssertEqual(page.verbs(for: exited).first { $0.title == "Kill" }?.unavailable, "It isn't running.")
        XCTAssertTrue(DockerEngineClass.asksPlainly(.kill))
    }

    // MARK: DOCK-G9

    func testHealthChecksNewestFirstMaskedWithTheStreakAndRestarts() {
        let health = ContainerDetail.Health(
            Status: "unhealthy", FailingStreak: 3,
            Log: [
                .init(Start: "2026-12-01T10:00:00Z", End: nil, ExitCode: 0, Output: "ok\n"),
                .init(Start: "2026-12-01T10:00:30Z", End: nil, ExitCode: 1, Output: "dial postgres://app:s3cr3t-pass@db:5432 refused\nmore"),
            ])
        let rows = DockerHealthHistory.rows(health, env: [("DB_PASSWORD", "s3cr3t-pass")])
        XCTAssertEqual(rows.map(\.start), ["2026-12-01T10:00:30Z", "2026-12-01T10:00:00Z"], "newest first")
        XCTAssertFalse(rows[0].passed)
        XCTAssertFalse(rows[0].result.contains("s3cr3t-pass"), rows[0].result)
        XCTAssertTrue(rows[0].result.hasPrefix("exit 1 — dial"), rows[0].result)
        XCTAssertFalse(rows[0].result.contains("more"), "its first line")
        XCTAssertEqual(rows[1].result, "exit 0 — ok")
        XCTAssertEqual(DockerHealthHistory.streak(health), "3 checks in a row failed")
        XCTAssertNil(DockerHealthHistory.streak(.init(Status: "healthy", FailingStreak: 0, Log: [])))
        XCTAssertEqual(DockerHealthHistory.restarts(4), "Restarted 4 times")
        XCTAssertEqual(DockerHealthHistory.restarts(1), "Restarted once")
        XCTAssertNil(DockerHealthHistory.restarts(0))
        let long = DockerHealthHistory.rows(.init(Status: nil, FailingStreak: nil, Log: [.init(Start: nil, End: nil, ExitCode: 2, Output: String(repeating: "x", count: 500))]), env: [])
        XCTAssertEqual(long[0].output.count, DockerHealthHistory.outputLimit + 1, "cut, an ellipsis after")
    }

    // MARK: DOCK-G8

    func testAMountOffersItsHostFolderOnlyOnThisMac() {
        let bind = DockerMountPoint(Type: "bind", Name: nil, Source: "/Users/me/shop/src", Destination: "/app", Mode: nil, RW: true)
        let volume = DockerMountPoint(Type: "volume", Name: "shop_pgdata", Source: "/var/lib/docker/volumes/shop_pgdata/_data", Destination: "/data", Mode: nil, RW: true)
        XCTAssertEqual(DockerMountPlace.offer(bind, remote: false), .init(copy: "/Users/me/shop/src", local: URL(fileURLWithPath: "/Users/me/shop/src"), volume: nil))
        XCTAssertNil(DockerMountPlace.offer(bind, remote: true).local, "a remote engine's path is another machine's")
        XCTAssertEqual(DockerMountPlace.offer(bind, remote: true).copy, "/Users/me/shop/src", "still copied")
        XCTAssertEqual(DockerMountPlace.offer(volume, remote: false).volume, "shop_pgdata")
        XCTAssertNil(DockerMountPlace.offer(volume, remote: false).local, "a volume's folder is the engine's")
        let tmpfs = DockerMountPoint(Type: "tmpfs", Name: nil, Source: nil, Destination: "/tmp", Mode: nil, RW: true)
        XCTAssertEqual(DockerMountPlace.offer(tmpfs, remote: false), .init(copy: "/tmp", local: nil, volume: nil))
    }

    // MARK: DOCK-G11

    func testASecretIsShownOnlyOnALocalEngineNotProduction() {
        XCTAssertNil(DockerSecretReveal.refusal(remoteHost: nil, production: false))
        XCTAssertTrue(DockerSecretReveal.refusal(remoteHost: "builder", production: false)?.contains("remote") == true)
        XCTAssertTrue(DockerSecretReveal.refusal(remoteHost: nil, production: true)?.contains("production") == true)
        XCTAssertGreaterThan(DockerSecretReveal.seconds, 0)
    }

    // MARK: DOCK-G5

    func testANewVolumeOrNetworksNameIsCheckedFirst() {
        XCTAssertNil(DockerNewResource.refusal("shop_data-2.v", kind: "volume", taken: []))
        XCTAssertTrue(DockerNewResource.refusal("shop", kind: "volume", taken: ["shop"])?.contains("there already") == true)
        XCTAssertNotNil(DockerNewResource.refusal("-x", kind: "network", taken: []), "a leading dash")
        XCTAssertNotNil(DockerNewResource.refusal("a b", kind: "network", taken: []), "a space")
        XCTAssertNotNil(DockerNewResource.refusal("a", kind: "volume", taken: []), "two characters at least")
        XCTAssertEqual(DockerCommands.push("ghcr.io/acme/web:1.2"), "docker push ghcr.io/acme/web:1.2")
    }

    // MARK: DOCK-G10

    private func event(_ action: String, _ id: String, _ attributes: [String: String] = [:], type: String = "container", time: Int = 100) -> DockerEvent {
        DockerEvent(Type: type, Action: action, Actor: .init(ID: id, Attributes: attributes), time: time)
    }

    @MainActor func testTheEventLogKeepsContainersEventsNewestFirstAndBounded() {
        let log = DockerEventLog()
        log.add(event("start", "a", ["name": "web", "com.docker.compose.project": "shop", "com.docker.compose.service": "web", "SECRET_LABEL": "x"]))
        log.add(event("die", "a", ["exitCode": "137", "com.docker.compose.project": "shop"], time: 101))
        log.add(event("health_status: unhealthy", "b", ["com.docker.compose.project": "shop"], time: 102))
        log.add(event("pull", "nginx", type: "image"))
        XCTAssertEqual(log.entries.count, 3, "containers' alone")
        XCTAssertEqual(log.of(container: "a").map(\.summary), ["Died — exit 137", "Started"])
        XCTAssertEqual(log.of(project: "shop").map(\.verb), ["health_status", "die", "start"])
        XCTAssertEqual(log.of(project: "shop").first?.summary, "Health: unhealthy")
        XCTAssertEqual(log.entries.first?.service, "web")
        XCTAssertEqual(log.entries.first?.time, Date(timeIntervalSince1970: 100))
        XCTAssertTrue(DockerEventsPane.failed(log.of(container: "a")[0]))
        XCTAssertFalse(DockerEventsPane.failed(log.of(container: "a")[1]))
        for index in 0..<(DockerEventLog.capacity + 10) { log.add(event("restart", "c\(index)")) }
        XCTAssertEqual(log.entries.count, DockerEventLog.capacity, "bounded")
        XCTAssertTrue(log.of(container: "a").isEmpty, "the oldest go first")
        log.clear()
        XCTAssertTrue(log.entries.isEmpty)
        XCTAssertEqual(
            DockerEventLog.summary(event("kill", "a", ["signal": "9"])), "Sent a signal — 9")
        XCTAssertEqual(DockerEventLog.summary(event("rename", "a", ["oldName": "/old"])), "Renamed from old")
    }

    func testCleanUpsSummarySaysWhatGoes() {
        var plan = DockerPrunePlan()
        XCTAssertEqual(plan.summary, "Nothing is listed to remove.")
        plan.buildCache = 10
        XCTAssertEqual(plan.summary, "It removes the build cache.")
    }
}
