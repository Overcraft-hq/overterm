import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// The repository's worktrees' stacks side by side (DOCK-N1).
final class DockerWorktreeStacksTests: XCTestCase {
    private func container(_ project: String, _ service: String, dir: String, state: String = "running", port: Int? = nil) -> ContainerSummary {
        ContainerSummary(
            Id: "\(project)-\(service)", Names: ["/\(project)-\(service)-1"], Image: "\(project)-\(service)", Created: 1,
            Ports: port.map { [DockerPort(IP: "0.0.0.0", PrivatePort: 80, PublicPort: $0, Type: "tcp")] },
            Labels: [
                "com.docker.compose.project": project, "com.docker.compose.service": service, "com.docker.compose.project.working_dir": dir,
            ], State: state, Status: state == "running" ? "Up" : "Exited (0)")
    }

    func testEachWorktreeItsOwnStackTheCheckoutFirst() {
        let worktrees = [
            DockerWorktree(path: URL(fileURLWithPath: "/w/shop"), name: "main"),
            DockerWorktree(path: URL(fileURLWithPath: "/w/shop/.claude/worktrees/fix"), name: "fix"),
            DockerWorktree(path: URL(fileURLWithPath: "/w/shop-feature"), name: "feature"),
        ]
        let main = ComposeProject(
            name: "shop", workingDir: "/w/shop", configFiles: [],
            services: [ComposeService(project: "shop", name: "web", containers: [container("shop", "web", dir: "/w/shop", port: 8080)], dependsOn: [])])
        let fix = ComposeProject(
            name: "fix", workingDir: "/w/shop/.claude/worktrees/fix", configFiles: [],
            services: [
                ComposeService(
                    project: "fix", name: "web", containers: [container("fix", "web", dir: "/w/shop/.claude/worktrees/fix", state: "exited")], dependsOn: [])
            ])
        let rows = DockerWorktreeStacks.rows(
            worktrees, projects: [main, fix], current: URL(fileURLWithPath: "/w/shop-feature"), moved: { $0.name == "shop" })
        XCTAssertEqual(rows.map(\.worktree.name), ["feature", "main", "fix"])
        XCTAssertEqual(rows[0].state, "no stack")
        XCTAssertTrue(rows[0].current)
        XCTAssertEqual(rows[1].project?.name, "shop", "the main worktree's own, not the nested one's")
        XCTAssertEqual(rows[1].ports, ["8080→80"])
        XCTAssertTrue(rows[1].moved)
        XCTAssertEqual(rows[1].images, ["web: shop-web"])
        XCTAssertEqual(rows[2].project?.name, "fix")
        XCTAssertEqual(rows[2].state, "stopped")
    }
}
