import Combine
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermKubernetes
@testable import OvertermShell

@MainActor
final class KubeFollowTests: XCTestCase {
    private let deploy = KubeObjectRef(context: "fake-dev", kind: .deployments, namespace: "shop", name: "web")
    private let start = Date(timeIntervalSince1970: 1_000_000)

    private func follow(_ target: KubeFollow.Target = .rollout) -> KubeFollow { KubeFollow(ref: deploy, target: target, startedAt: start) }

    // MARK: Pure

    func testWhatCanBeFollowed() {
        XCTAssertTrue(KubeFollow.followsRollout(.deployments))
        XCTAssertTrue(KubeFollow.followsRollout(.statefulSets))
        XCTAssertTrue(KubeFollow.followsRollout(.daemonSets))
        XCTAssertFalse(KubeFollow.followsRollout(.pods))
        XCTAssertTrue(KubeFollows.followsAfter(.restart))
        XCTAssertTrue(KubeFollows.followsAfter(.scale))
        XCTAssertFalse(KubeFollows.followsAfter(.delete))
        XCTAssertEqual(follow().object, "deploy/web")
        XCTAssertEqual(follow().said, "Following deploy/web's rollout")
        XCTAssertEqual(follow(.commit(String(repeating: "a", count: 40), checkout: "/x")).said, "Following deploy/web until it applies aaaaaaa")
        XCTAssertEqual(follow().deadline, start.addingTimeInterval(15 * 60))
    }

    func testARolloutsEnd() {
        let f = follow()
        let done = KubeFollowEnd.rollout(KubeRollout(state: .complete, message: "ok"), f, now: start)
        XCTAssertEqual(done?.failed, false)
        XCTAssertEqual(done?.text, "deploy/web rolled out — fake-dev · shop")
        let stuck = KubeFollowEnd.rollout(KubeRollout(state: .stuck, message: "deadline"), f, now: start)
        XCTAssertEqual(stuck?.asksWhy, true, "a stuck one is something to ask about")
        let paused = KubeFollowEnd.rollout(KubeRollout(state: .paused, message: ""), f, now: start)
        XCTAssertEqual(paused?.failed, true)
        XCTAssertEqual(paused?.asksWhy, false)
        let going = KubeRollout(state: .progressing, message: "1 of 2")
        XCTAssertNil(KubeFollowEnd.rollout(going, f, now: start.addingTimeInterval(60)), "still going: nothing yet")
        let late = KubeFollowEnd.rollout(going, f, now: f.deadline)
        XCTAssertEqual(late?.failed, true)
        XCTAssertEqual(late?.reason, "RolloutNotFinished")
        XCTAssertTrue(late?.text.contains("still rolling out after 15 min") == true, late?.text ?? "")
    }

    func testACommitsEnd() {
        let target = String(repeating: "b", count: 40)
        let f = follow(.commit(target, checkout: "/x"))
        XCTAssertEqual(
            KubeFollowEnd.commit(f, applied: .yes, appliedShown: "bbbbbbb", attempted: nil, attemptReason: nil, now: start)?.failed, false)
        let failed = KubeFollowEnd.commit(f, applied: .no, appliedShown: "aaaaaaa", attempted: .yes, attemptReason: "BuildFailed", now: start)
        XCTAssertEqual(failed?.reason, "BuildFailed")
        XCTAssertTrue(failed?.text.contains("aaaaaaa is still applied") == true, failed?.text ?? "")
        XCTAssertNil(KubeFollowEnd.commit(f, applied: .unknown, appliedShown: nil, attempted: .no, attemptReason: nil, now: start))
        XCTAssertEqual(KubeFollowEnd.commit(f, applied: .no, appliedShown: nil, attempted: nil, attemptReason: nil, now: f.deadline)?.reason, "NotApplied")
    }

    func testAFollowsAlertSaysItself() {
        let alert = KubeAttentionAlert(ref: deploy, reason: "RolloutNotFinished", said: "deploy/web still rolling out")
        XCTAssertEqual(alert.note, "deploy/web still rolling out")
        XCTAssertEqual(alert.object, "deploy/web")
    }

    // MARK: Git

    func testGitSaysWhetherACommitHoldsAnother() async throws {
        let repo = FileManager.default.temporaryDirectory.appendingPathComponent("follow-git-\(UUID().uuidString)").resolvingSymlinksInPath()
        defer { try? FileManager.default.removeItem(at: repo) }
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        func git(_ args: [String]) async throws -> String {
            try await Git.run(["-c", "user.email=t@t", "-c", "user.name=t"] + args, in: repo).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        _ = try await git(["init", "-q", "-b", "main"])
        _ = try await git(["commit", "-q", "--allow-empty", "-m", "a"])
        let a = try await git(["rev-parse", "HEAD"])
        _ = try await git(["commit", "-q", "--allow-empty", "-m", "b"])
        let b = try await git(["rev-parse", "HEAD"])
        let holds = KubeFollows.gitHolds
        let yes = await holds(b, a, repo.path)
        let no = await holds(a, b, repo.path)
        let same = await holds(String(a.prefix(12)), a, repo.path)
        let unknown = await holds(String(repeating: "c", count: 40), a, repo.path)
        let refused = await holds("--output=/tmp/x", a, repo.path)
        XCTAssertEqual(yes, .yes, "applied after the target holds it")
        XCTAssertEqual(no, .no)
        XCTAssertEqual(same, .yes, "a prefix of it")
        XCTAssertEqual(unknown, .unknown, "a commit this checkout hasn't fetched")
        XCTAssertEqual(refused, .unknown, "never handed to git")
    }

    // MARK: Against the fake API

    nonisolated(unsafe) private var api: FakeKubeAPI!
    nonisolated(unsafe) private var socket: String!

    override func tearDown() { api?.stop() }

    private func follows() throws -> KubeFollows {
        socket = "/tmp/otkf-\(UInt32.random(in: 0...UInt32.max)).sock"
        api = FakeKubeAPI(socket: socket)
        try api.start()
        api.addNamespace("shop")
        let follows = KubeFollows(kubernetes: KubernetesModel(proxies: KubeProxies()))
        let list = KubeMCPTests.listForPanel()
        follows.contexts = { list }
        follows.enabled = { true }
        follows.limit = { 2 }
        follows.interval = .milliseconds(100)
        let socket = self.socket!
        follows.clientFor = { context in KubeClient(KubeSocketConnection(socket: socket, context: context.name)) }
        return follows
    }

    private func deployment(updated: Int, available: Int, generation: Int = 2, observed: Int = 2) -> [String: Any] {
        [
            "metadata": ["generation": generation],
            "spec": ["replicas": 2],
            "status": ["observedGeneration": observed, "replicas": 2, "updatedReplicas": updated, "availableReplicas": available],
        ]
    }

    private func until(_ seconds: Double, _ condition: () -> Bool) async {
        let end = Date().addingTimeInterval(seconds)
        while !condition(), Date() < end { try? await Task.sleep(for: .milliseconds(50)) }
    }

    func testARolloutFollowedToItsEnd() async throws {
        let follows = try follows()
        api.add("deployments.apps", "web", namespace: "shop", fields: deployment(updated: 1, available: 1))
        var ended: [(KubeFollow, KubeFollowEnd)] = []
        let sink = follows.ends.sink { ended.append($0) }
        defer { sink.cancel() }
        let tab = UUID()
        XCTAssertNil(follows.start(deploy, origin: tab))
        XCTAssertNil(follows.start(deploy), "the same follow isn't started twice")
        XCTAssertEqual(follows.follows.count, 1)
        try? await Task.sleep(for: .milliseconds(300))
        XCTAssertTrue(ended.isEmpty, "still rolling out")
        api.setFields("deployments.apps", "web", namespace: "shop", deployment(updated: 2, available: 2))
        await until(10) { !ended.isEmpty }
        XCTAssertEqual(ended.first?.1.failed, false)
        XCTAssertEqual(ended.first?.0.origin, tab, "the tab it began in")
        XCTAssertTrue(follows.follows.isEmpty, "it ends by itself")
        XCTAssertTrue(api.writes.isEmpty, "reads only")
        XCTAssertTrue(api.requests.allSatisfy { $0.path == "/apis/apps/v1/namespaces/shop/deployments/web" }, "one GET of its object, nothing else")
    }

    func testADeletedOneEndsAndTheLimitHolds() async throws {
        let follows = try follows()
        api.add("deployments.apps", "web", namespace: "shop", fields: deployment(updated: 1, available: 1))
        var ended: [KubeFollowEnd] = []
        let sink = follows.ends.sink { ended.append($0.1) }
        defer { sink.cancel() }
        XCTAssertNil(follows.start(deploy))
        var other = deploy
        other.name = "api"
        XCTAssertNil(follows.start(other))
        var third = deploy
        third.name = "jobs"
        XCTAssertNotNil(follows.start(third), "no more than the background watches' places")
        XCTAssertNotNil(follows.start(KubeObjectRef(context: "fake-dev", kind: .pods, namespace: "shop", name: "p")), "a pod has no rollout")
        follows.follows.filter { $0.ref == other }.forEach { follows.stop($0.id) }
        api.delete("deployments.apps", "web", namespace: "shop")
        await until(10) { !ended.isEmpty }
        XCTAssertEqual(ended.first?.text, "deploy/web was deleted while it was followed — fake-dev · shop")
        XCTAssertTrue(follows.follows.isEmpty)
    }

    func testAKustomizationFollowedUntilItAppliesTheBranch() async throws {
        let follows = try follows()
        api.serveFlux()
        let repo = FileManager.default.temporaryDirectory.appendingPathComponent("follow-ks-\(UUID().uuidString)").resolvingSymlinksInPath()
        defer { try? FileManager.default.removeItem(at: repo) }
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        func git(_ args: [String]) async throws -> String {
            try await Git.run(["-c", "user.email=t@t", "-c", "user.name=t"] + args, in: repo).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        _ = try await git(["init", "-q", "-b", "main"])
        _ = try await git(["commit", "-q", "--allow-empty", "-m", "a"])
        let a = try await git(["rev-parse", "HEAD"])
        _ = try await git(["commit", "-q", "--allow-empty", "-m", "b"])
        let b = try await git(["rev-parse", "HEAD"])
        let resource = "kustomizations.kustomize.toolkit.fluxcd.io"
        func ready(_ status: String, _ reason: String) -> [String: Any] {
            ["type": "Ready", "status": status, "reason": reason, "message": reason, "lastTransitionTime": "2026-11-30T00:00:00Z"]
        }
        for name in ["apps", "broken"] {
            api.addFlux(
                resource, name, spec: ["interval": "1m", "path": "./deploy", "sourceRef": ["kind": "GitRepository", "name": "acme"]],
                status: ["lastAppliedRevision": "main@sha1:\(a)", "conditions": [ready("True", "ReconciliationSucceeded")]])
        }
        let kind = KubeResourceKind(
            group: "kustomize.toolkit.fluxcd.io", version: "v1", resource: "kustomizations", kind: "Kustomization", singular: "kustomization", namespaced: true,
            verbs: ["get", "list", "watch"])
        var ended: [String: KubeFollowEnd] = [:]
        let sink = follows.ends.sink { ended[$0.0.ref.name] = $0.1 }
        defer { sink.cancel() }
        for name in ["apps", "broken"] {
            XCTAssertNil(follows.start(KubeObjectRef(context: "fake-dev", kind: kind, namespace: "flux-system", name: name), target: .commit(b, checkout: repo.path)))
        }
        try? await Task.sleep(for: .milliseconds(400))
        XCTAssertTrue(ended.isEmpty, "\(a.prefix(7)) applied: not yet")
        api.setFluxStatus(resource, "apps") { $0["lastAppliedRevision"] = "main@sha1:\(b)" }
        api.setFluxStatus(resource, "broken") {
            $0["lastAttemptedRevision"] = "main@sha1:\(b)"
            $0["conditions"] = [ready("False", "BuildFailed")]
        }
        await until(25) { ended.count == 2 }
        XCTAssertEqual(ended["apps"]?.failed, false, ended["apps"]?.text ?? "none")
        XCTAssertEqual(ended["apps"]?.text, "Kustomization apps applied \(b.prefix(7)) — fake-dev · flux-system")
        XCTAssertEqual(ended["broken"]?.reason, "BuildFailed", ended["broken"]?.text ?? "none")
        XCTAssertTrue(ended["broken"]?.text.contains("\(a.prefix(7)) is still applied") == true, ended["broken"]?.text ?? "")
    }
}
