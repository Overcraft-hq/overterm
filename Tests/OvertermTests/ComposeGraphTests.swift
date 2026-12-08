import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// A compose project's Graph tab (DOCK-N8): columns by depends_on, a
/// node's state and ports.
final class ComposeGraphTests: XCTestCase {
    private func container(_ service: String, state: String = "running", status: String = "Up", ports: [DockerPort]? = nil) -> ContainerSummary {
        ContainerSummary(
            Id: "\(service)-id", Names: ["/shop-\(service)-1"], Image: "x", Created: 1, Ports: ports,
            Labels: ["com.docker.compose.project": "shop", "com.docker.compose.service": service], State: state, Status: status)
    }

    private func service(_ name: String, after: [String] = [], _ containers: [ContainerSummary]) -> ComposeService {
        ComposeService(project: "shop", name: name, containers: containers, dependsOn: after)
    }

    func testColumnsFollowWhatEachWaitsFor() {
        let project = ComposeProject(
            name: "shop", workingDir: "/w/shop", configFiles: [],
            services: [
                service("web", after: ["api"], [container("web")]),
                service("api", after: ["db", "cache", "gone"], [container("api")]),
                service("db", [container("db")]),
                service("cache", [container("cache")]),
                service("worker", after: ["db"], [container("worker")]),
            ])
        let graph = ComposeGraph.of(project)
        let layers = Dictionary(uniqueKeysWithValues: graph.nodes.map { ($0.name, $0.layer) })
        XCTAssertEqual(layers, ["cache": 0, "db": 0, "api": 1, "worker": 1, "web": 2])
        XCTAssertEqual(graph.layers, 3)
        XCTAssertEqual(graph.rows, 2)
        // A service that isn't in the project draws no edge.
        XCTAssertEqual(
            graph.edges,
            [.init(from: "api", to: "cache"), .init(from: "api", to: "db"), .init(from: "web", to: "api"), .init(from: "worker", to: "db")])
        XCTAssertEqual(graph.nodes.first { $0.name == "db" }?.row, 1)
    }

    func testACycleEnds() {
        let project = ComposeProject(
            name: "loop", workingDir: nil, configFiles: [], services: [service("a", after: ["b"], []), service("b", after: ["a"], [])])
        XCTAssertEqual(ComposeGraph.of(project).nodes.count, 2)
    }

    func testANodesStateAndPorts() {
        let failed = container("db", state: "exited", status: "Exited (1) 2 minutes ago")
        XCTAssertEqual(ComposeGraph.status(service("db", [failed]), planned: false).kind, .failed)
        XCTAssertEqual(ComposeGraph.status(service("db", [container("db")]), planned: false).kind, .good)
        XCTAssertEqual(ComposeGraph.status(service("db", [container("db"), container("db", state: "exited", status: "Exited (0)")]), planned: false).word, "Partly running")
        XCTAssertEqual(ComposeGraph.status(service("db", []), planned: true).word, "Not created")

        let web = container("web", ports: [DockerPort(IP: "0.0.0.0", PrivatePort: 80, PublicPort: 8080, Type: "tcp"), DockerPort(IP: "::", PrivatePort: 80, PublicPort: 8080, Type: "tcp")])
        XCTAssertEqual(ComposeGraph.ports(of: service("web", [web])), ["8080→80"])
    }
}
