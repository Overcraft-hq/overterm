import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// The Docker page's lists as issue-tracker#83 left them: a filter each
/// section, what an empty list says.
final class DockerPageUXTests: XCTestCase {
    // MARK: DOCK-U2

    @MainActor
    func testEachSectionKeepsItsOwnFilter() {
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        page.filter = "status:running"
        page.section = .images
        XCTAssertEqual(page.filter, "", "the containers' words don't follow to Images")
        page.filter = "redis"
        page.section = .containers
        XCTAssertEqual(page.filter, "status:running", "kept where it was typed")
        page.section = .images
        XCTAssertEqual(page.filter, "redis")
        page.filter = ""
        XCTAssertNil(page.filters[.images], "an emptied filter is no filter")
        XCTAssertEqual(page.filters[.containers], "status:running")
    }

    @MainActor
    func testTheCommandBarsFilterGoesToTheSectionItNames() {
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        page.openCommand()
        page.command?.text = "images redis"
        page.runCommand()
        XCTAssertEqual(page.section, .images)
        XCTAssertEqual(page.filters[.images], "redis")
        XCTAssertNil(page.filters[.containers])
    }

    func testAnEmptyListSaysWhy() {
        XCTAssertNil(DockerResourceLists.emptySentence(total: 3, shown: 1, filter: "x", none: "No images."))
        XCTAssertEqual(DockerResourceLists.emptySentence(total: 0, shown: 0, filter: "x", none: "No images."), "No images.")
        XCTAssertEqual(DockerResourceLists.emptySentence(total: 3, shown: 0, filter: "", none: "No images."), "No images.")
        XCTAssertEqual(DockerResourceLists.emptySentence(total: 3, shown: 0, filter: "web", none: "No images."), "Nothing matches “web”.")
    }

    // MARK: DOCK-U3

    private func container(_ name: String, project: String? = nil, state: String = "running") -> ContainerSummary {
        ContainerSummary(
            Id: name + "-0123456789", Names: ["/" + name], Image: "nginx", Created: 1,
            Labels: project.map { ["com.docker.compose.project": $0, "com.docker.compose.service": name] } ?? [:], State: state, Status: "Up 1 minute")
    }

    func testImagesFilterWordsAndOrder() {
        let web = container("web", project: "shop")
        let images = [
            ImageSummary(Id: "sha256:aaa", RepoTags: ["nginx:1.27"], Created: 300, Size: 50),
            ImageSummary(Id: "sha256:bbb", RepoTags: ["postgres:16"], Created: 100, Size: 400),
            ImageSummary(Id: "sha256:ccc", RepoTags: nil, Created: 200, Size: 10),
        ]
        let users: (ImageSummary) -> [ContainerSummary] = { $0.Id == "sha256:aaa" ? [web] : [] }
        func ids(_ filter: String, _ sort: ResourceSort? = nil) -> [String] {
            DockerResourceLists.images(images, users: users, filter: DockerFilter(filter), sort: sort).map(\.image.Id)
        }
        XCTAssertEqual(ids(""), ["sha256:aaa", "sha256:bbb", "sha256:ccc"], "nil sort: the model's order")
        XCTAssertEqual(ids("is:unused"), ["sha256:bbb", "sha256:ccc"])
        XCTAssertEqual(ids("is:used"), ["sha256:aaa"])
        XCTAssertEqual(ids("is:dangling"), ["sha256:ccc"])
        XCTAssertEqual(ids("-is:dangling is:unused"), ["sha256:bbb"])
        XCTAssertEqual(ids("project:shop"), ["sha256:aaa"], "through the containers using it")
        XCTAssertEqual(ids("postgres"), ["sha256:bbb"])
        XCTAssertEqual(ids("", ResourceSort(column: "size", ascending: false)), ["sha256:bbb", "sha256:aaa", "sha256:ccc"], "biggest first")
        XCTAssertEqual(ids("", ResourceSort(column: "created")), ["sha256:bbb", "sha256:ccc", "sha256:aaa"])
        XCTAssertEqual(ids("", ResourceSort(column: "users", ascending: false)).first, "sha256:aaa")
        XCTAssertEqual(
            DockerResourceLists.images(images, users: users, filter: DockerFilter(""), sort: nil).first?.users, ["web"], "the row says who uses it")
    }

    func testVolumesAndNetworksFilterWords() {
        let db = container("db", project: "shop")
        let volumes = [
            VolumeSummary(Name: "shop_data", Driver: "local", Mountpoint: "/v/1", Labels: ["com.docker.compose.project": "shop"]),
            VolumeSummary(Name: String(repeating: "f", count: 64), Driver: "local", Mountpoint: "/v/2", Labels: ["com.docker.volume.anonymous": ""]),
        ]
        func volumeNames(_ filter: String) -> [String] {
            DockerResourceLists.volumes(volumes, users: { $0.Name == "shop_data" ? [db] : [] }, filter: DockerFilter(filter), sort: nil).map(\.volume.Name)
        }
        XCTAssertEqual(volumeNames("is:unused"), [String(repeating: "f", count: 64)])
        XCTAssertEqual(volumeNames("is:anonymous"), [String(repeating: "f", count: 64)])
        XCTAssertEqual(volumeNames("project:shop"), ["shop_data"])
        XCTAssertEqual(volumeNames("status:running"), ["shop_data"], "its users' status")

        let networks = [
            NetworkSummary(Name: "shop_default", Id: "n1", Driver: "bridge", Labels: ["com.docker.compose.project": "shop"]),
            NetworkSummary(Name: "bridge", Id: "n2", Driver: "bridge"),
        ]
        func networkNames(_ filter: String, _ sort: ResourceSort? = nil) -> [String] {
            DockerResourceLists.networks(networks, members: { $0.Id == "n1" ? [db] : [] }, filter: DockerFilter(filter), sort: sort).map(\.network.Name)
        }
        XCTAssertEqual(networkNames("is:unused"), ["bridge"])
        XCTAssertEqual(networkNames("is:builtin"), ["bridge"])
        XCTAssertEqual(networkNames("p:shop"), ["shop_default"])
        XCTAssertEqual(networkNames("", ResourceSort(column: "name")), ["bridge", "shop_default"])
        XCTAssertEqual(DockerResourceLists.users(["a", "b", "c", "d"]), "a, b +2")
        XCTAssertEqual(DockerResourceLists.users([]), "unused")
    }

    // MARK: DOCK-U8

    @MainActor
    func testThePageRemembersWhereItWasButNotItsFilter() async throws {
        let defaults = AppEnvironment.defaults
        let key = "docker.page.test." + UUID().uuidString
        defer { defaults.removeObject(forKey: key) }
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        page.remember(in: defaults, key: key)
        page.section = .volumes
        page.filter = "is:unused"
        page.runningOnly = true
        page.sort = .memory
        page.collapsed = [DockerPageModel.projectTag("shop"), DockerPageModel.sessionTag("run-1")]
        page.detailTab = .stats
        page.volumeTab = .files
        page.selection = ["web-1"]
        page.volumeSelection = ["shop_data"]
        page.imageSort = ResourceSort(column: "size", ascending: false)
        try await Task.sleep(for: .milliseconds(900))
        let saved = try XCTUnwrap(DockerPageMemory.read(defaults, key: key), "written a moment after the last change")

        let again = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        again.apply(saved)
        XCTAssertEqual(again.section, .volumes)
        XCTAssertEqual(again.filter, "", "the filter is never kept")
        XCTAssertTrue(again.runningOnly)
        XCTAssertEqual(again.sort, .memory)
        XCTAssertEqual(again.collapsed, [DockerPageModel.projectTag("shop")], "a test run folds itself")
        XCTAssertEqual(again.detailTab, .stats)
        XCTAssertEqual(again.volumeTab, .overview, "Files would start the volume's helper unasked: its Overview")
        XCTAssertEqual(again.selection, ["web-1"])
        XCTAssertEqual(again.volumeSelection, ["shop_data"])
        XCTAssertEqual(again.imageSort, ResourceSort(column: "size", ascending: false))
        XCTAssertNil(again.volumeSort)
        var images = saved
        images.volumeTab = VolumeTab.overview.rawValue
        again.volumeTab = .files
        again.apply(images)
        XCTAssertEqual(again.volumeTab, .overview, "another tab is restored as it was")
    }

    /// The page republishing faster than the memory's moment (its usage,
    /// every few seconds) still lets it be written.
    @MainActor
    func testThePageIsRememberedWhileItKeepsRepublishing() async throws {
        let defaults = AppEnvironment.defaults
        let key = "docker.page.test." + UUID().uuidString
        defer { defaults.removeObject(forKey: key) }
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        page.remember(in: defaults, key: key)
        page.section = .images
        for _ in 0..<15 {
            page.focusList += 1
            try await Task.sleep(for: .milliseconds(100))
        }
        XCTAssertEqual(DockerPageMemory.read(defaults, key: key)?.section, "images", "written while it went on republishing")
    }

    @MainActor
    func testAMemoryNamingNothingKnownChangesNothing() throws {
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        let json = #"{"section":"gone","detailTab":"nope","future":1}"#
        let memory = try JSONDecoder().decode(DockerPageMemory.self, from: Data(json.utf8))
        page.apply(memory)
        XCTAssertEqual(page.section, .containers)
        XCTAssertEqual(page.detailTab, .overview)
        XCTAssertNil(DockerPageMemory.read(AppEnvironment.defaults, key: "docker.page.none." + UUID().uuidString))
    }

    // MARK: DOCK-U10

    func testARemoteEngineIsMarkedAndALocalOneIsNot() {
        let ssh = DockerEndpoint(address: .ssh(DockerSSHTarget(host: "build-box", port: 22, socket: "/var/run/docker.sock")), source: "context remote")
        let tcp = DockerEndpoint(address: .tcp(host: "10.0.0.5", port: 2375), source: "DOCKER_HOST")
        let local = DockerEndpoint(address: .tcp(host: "127.0.0.1", port: 2375), source: "DOCKER_HOST")
        let socket = DockerEndpoint(address: .unix("/var/run/docker.sock"), source: "default")
        XCTAssertEqual(ssh.remoteHost, "build-box")
        XCTAssertEqual(tcp.remoteHost, "10.0.0.5")
        XCTAssertNil(local.remoteHost, "a VM's port on this Mac is no remote engine")
        XCTAssertNil(socket.remoteHost)
        XCTAssertTrue(DockerEngineMark.remoteHelp(host: "build-box").contains("build-box"))
    }

    // MARK: DOCK-U11

    @MainActor
    func testTheEmptyContainersListOffersRunAndImages() {
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        XCTAssertTrue(page.isEmpty)
        XCTAssertEqual(DockerPageModel.EmptyAction.allCases.map(\.title), ["Run an Image…", "Pull an Image…"], "a window comes first: an ellipsis")
        page.perform(.run)
        XCTAssertEqual(page.runSpec?.image, "", "Run's window, as n opens it")
        page.runSpec = nil
        page.perform(.images)
        XCTAssertEqual(page.section, .images)
    }

    // MARK: DOCK-U12

    private func usage(cpu: Double = 50, memory: Int = 100, limit: Int = 1_000, networkIn: Int = 0, diskRead: Int = 0) -> DockerUsage {
        DockerUsage(
            cpuPercent: cpu, memoryBytes: memory, memoryLimit: limit, networkIn: networkIn, networkOut: 0, diskRead: diskRead, diskWrite: 0, processes: 1)
    }

    func testStatsKeepFifteenMinutesAndDrawRates() {
        var stats = DockerStatsHistory()
        let t0 = Date(timeIntervalSince1970: 1_000_000)
        for second in 0..<(20 * 60) {
            stats.add(usage(networkIn: second * 1_000, diskRead: second * 10), at: t0.addingTimeInterval(TimeInterval(second)))
        }
        XCTAssertLessThanOrEqual(stats.samples.count, DockerStatsHistory.cap)
        let window = try? XCTUnwrap(stats.window)
        XCTAssertLessThanOrEqual((window?.end.timeIntervalSince(window?.start ?? .distantPast)) ?? .infinity, DockerStatsHistory.span)
        let charts = stats.charts(id: "abcdef0123456789")
        XCTAssertEqual(charts.map(\.id), ["container.abcdef012345.cpu", "container.abcdef012345.memory", "container.abcdef012345.network", "container.abcdef012345.disk"])
        XCTAssertTrue(charts.allSatisfy { $0.scope == "docker" })
        XCTAssertEqual(charts[0].series.first?.points.last?.value, 0.5, "CPU as a share of one core")
        XCTAssertEqual(charts[1].series.map(\.role), [.usage, .limit], "memory against its limit")
        XCTAssertEqual(charts[2].series.first?.points.last?.value, 1_000, "received: bytes a second")
        XCTAssertEqual(charts[3].series.first?.points.last?.value, 10)
    }

    @MainActor
    func testAGapOrARestartIsNoRate() {
        var stats = DockerStatsHistory()
        let t0 = Date(timeIntervalSince1970: 1_000_000)
        stats.add(usage(networkIn: 0), at: t0)
        stats.add(usage(networkIn: 500), at: t0.addingTimeInterval(1))
        stats.add(usage(networkIn: 900), at: t0.addingTimeInterval(60))  // the tab was hidden
        stats.add(usage(networkIn: 100), at: t0.addingTimeInterval(61))  // restarted: its counter went back
        stats.add(usage(networkIn: 300), at: t0.addingTimeInterval(62))
        XCTAssertEqual(stats.rates(\.networkIn).map(\.value), [500, 200])
        XCTAssertEqual(stats.samples.count, 5)
        stats.add(usage(), at: t0)
        XCTAssertEqual(stats.samples.count, 1, "a clock gone back starts again")
        XCTAssertEqual(DockerStatsPane.span(stats), "last 1 min")
    }

    /// A sample is timed by the engine's `read`, to the fraction: two
    /// samples a second apart by it make a rate over that second, however
    /// late Overterm got to the second. No `read`, or Go's zero time: now.
    @MainActor
    func testStatsAreTimedWhenTheEngineTookThem() throws {
        func sample(_ read: String?) throws -> ContainerStatsSample {
            let json = read.map { #"{"read":"\#($0)"}"# } ?? "{}"
            return try JSONDecoder().decode(ContainerStatsSample.self, from: Data(json.utf8))
        }
        let now = Date(timeIntervalSince1970: 2_000_000_000)
        let first = DockerStatsHistory.time(of: try sample("2026-10-27T10:00:00.25Z"), else: now)
        let second = DockerStatsHistory.time(of: try sample("2026-10-27T10:00:01.250000000Z"), else: now)
        XCTAssertEqual(first.timeIntervalSince1970, 1_793_095_200.25, accuracy: 0.0001)
        XCTAssertEqual(second.timeIntervalSince(first), 1, accuracy: 0.0001, "nanoseconds read too")
        XCTAssertEqual(DockerStatsHistory.time(of: try sample(nil), else: now), now)
        XCTAssertEqual(DockerStatsHistory.time(of: try sample("0001-01-01T00:00:00Z"), else: now), now, "a stopped one's zero time")
        var stats = DockerStatsHistory()
        stats.add(usage(networkIn: 0), at: first)
        stats.add(usage(networkIn: 500), at: second)
        XCTAssertEqual(stats.rates(\.networkIn).map(\.value), [500], "over the engine's second")
    }

    // MARK: DOCK-U13

    private func inspectText() throws -> String {
        let object: [String: Any] = [
            "Id": "abc", "Config": ["Env": ["A=1", "NGINX_PORT=80"], "Labels": [String: String](), "Image": "nginx"], "State": ["Status": "running"],
        ]
        let data = try JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys])
        return String(decoding: data, as: UTF8.self)
    }

    func testInspectFoldsByItsStructure() throws {
        let outline = try DockerInspectOutline(inspectText())
        let all = outline.visible(folded: [])
        XCTAssertEqual(all.map(\.text), outline.lines, "nothing folded: every line")
        let top = outline.visible(folded: outline.folds(deeperThan: 1))
        let config = try XCTUnwrap(top.first { $0.text.contains("\"Config\"") })
        XCTAssertTrue(config.text.hasSuffix("{ … },"), config.text)
        XCTAssertNotNil(config.hidden)
        XCTAssertFalse(top.contains { $0.text.contains("NGINX_PORT") })
        XCTAssertEqual(top.first?.text, "{", "the outer object never folds at depth 1")
        let state = try XCTUnwrap(top.first { $0.text.contains("\"State\"") })
        XCTAssertTrue(state.text.hasSuffix("{ … }"), "the last key has no comma: \(state.text)")
        XCTAssertEqual(outline.visible(folded: outline.folds(deeperThan: nil)).count, outline.lines.count)
    }

    func testASearchOpensTheFoldsAroundItsMatches() throws {
        let outline = try DockerInspectOutline(inspectText())
        let folded = outline.folds(deeperThan: 1)
        XCTAssertEqual(outline.matches("nginx_port").count, 1, "any case")
        let shown = outline.visible(folded: folded, query: "nginx_port")
        XCTAssertTrue(shown.contains { $0.text.contains("NGINX_PORT=80") })
        XCTAssertTrue(shown.contains { $0.text.contains("\"State\"") && $0.hidden != nil }, "a fold without a match stays folded")
        XCTAssertEqual(outline.matches(""), [])
    }

    func testAValueChangedInPlaceChangesTheInspectRevision() {
        let before = DockerInspectOutline("{\n  \"HostConfig\": {\n    \"Memory\": 0\n  }\n}")
        let after = DockerInspectOutline("{\n  \"HostConfig\": {\n    \"Memory\": 536870912\n  }\n}")
        let old = before.visible(folded: [])
        let new = after.visible(folded: [])
        XCTAssertEqual(old.map(\.source), new.map(\.source), "the same shape")
        XCTAssertEqual(old.first?.text, new.first?.text)
        XCTAssertNotEqual(
            DockerInspectPane.revision(old, query: "", target: nil, dark: true),
            DockerInspectPane.revision(new, query: "", target: nil, dark: true),
            "a changed value is drawn again")
        XCTAssertEqual(
            DockerInspectPane.revision(old, query: "", target: nil, dark: true),
            DockerInspectPane.revision(before.visible(folded: []), query: "", target: nil, dark: true))
    }

    func testADoubleClickFindsItsLine() {
        let starts = [0, 10, 25, 40]
        XCTAssertEqual(DockerInspectText.Coordinator.line(at: 0, starts: starts), 0)
        XCTAssertEqual(DockerInspectText.Coordinator.line(at: 9, starts: starts), 0)
        XCTAssertEqual(DockerInspectText.Coordinator.line(at: 10, starts: starts), 1)
        XCTAssertEqual(DockerInspectText.Coordinator.line(at: 39, starts: starts), 2)
        XCTAssertEqual(DockerInspectText.Coordinator.line(at: 400, starts: starts), 3)
        XCTAssertNil(DockerInspectText.Coordinator.line(at: 3, starts: []))
    }

    func testBuildsAndModelsAreFiltered() {
        let builds = [
            DockerBuildRecord(
                ref: "default/default/abc", name: "shop-web", status: "Completed", createdAt: "", completedAt: nil, totalSteps: 1, cachedSteps: 0,
                completedSteps: 1),
            DockerBuildRecord(
                ref: "default/default/def", name: "api", status: "Error", createdAt: "", completedAt: nil, totalSteps: 1, cachedSteps: 0, completedSteps: 0),
        ]
        XCTAssertEqual(DockerResourceLists.builds(builds, filter: "").map(\.name), ["shop-web", "api"])
        XCTAssertEqual(DockerResourceLists.builds(builds, filter: "web").map(\.name), ["shop-web"])
        XCTAssertEqual(DockerResourceLists.builds(builds, filter: "-web").map(\.name), ["api"])
        let models = [RunnerModel(id: "sha256:1", tags: ["ai/smollm2:latest"], created: 1), RunnerModel(id: "sha256:2", tags: ["ai/llama3.2"], created: 1)]
        XCTAssertEqual(DockerResourceLists.models(models, filter: "llama").map(\.name), ["llama3.2"])
    }
}
