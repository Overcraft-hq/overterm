import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// What issue-tracker#99 filled in on the Docker page, each gap in its own
/// test (DOCK-G1's production engine is `DockerEngineClassTests`).
final class DockerGapsTests: XCTestCase {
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
        // On production a kill is asked as a stop is: plainly.
        let production = DockerEngineGuard(engineClass: .production, name: "acme-prod", scope: "acme-prod")
        XCTAssertEqual(production.gate(.of(.kill)), .plain)
    }
}
