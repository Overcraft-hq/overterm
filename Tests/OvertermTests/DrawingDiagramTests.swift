import XCTest

@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermNotes
@testable import OvertermShell

/// NOTE-N9: what Overterm holds, drawn: the layout, the skeletons, the
/// masking, and a compose stack's diagram.
final class DrawingDiagramTests: XCTestCase {
    private func node(_ id: String, _ lines: [String] = []) -> DrawingDiagram.Node { .init(id: id, lines: [id] + lines) }

    func testWhatDependsOnSomethingIsDrawnAboveIt() {
        let diagram = DrawingDiagram(
            title: "t", nodes: [node("web"), node("api"), node("db"), node("cache")],
            edges: [.init(from: "web", to: "api"), .init(from: "api", to: "db"), .init(from: "api", to: "cache"), .init(from: "web", to: "web")])
        XCTAssertEqual(diagram.layers(), ["web": 2, "api": 1, "db": 0, "cache": 0])
        let frames = diagram.frames()
        XCTAssertLessThan(frames["web"]!.y, frames["api"]!.y)
        XCTAssertLessThan(frames["api"]!.y, frames["db"]!.y)
        XCTAssertEqual(frames["db"]!.y, frames["cache"]!.y)
        XCTAssertEqual(diagram.edges.count, 3, "a node's arrow to itself is left out")
    }

    func testACycleIsCutNotFollowedForever() {
        let diagram = DrawingDiagram(title: "t", nodes: [node("a"), node("b")], edges: [.init(from: "a", to: "b"), .init(from: "b", to: "a")])
        XCTAssertEqual(diagram.layers().count, 2)
        XCTAssertEqual(diagram.frames().count, 2)
    }

    func testSkeletonsAreBoxesWithLinksAndBoundArrows() {
        var api = node("api", ["node:20"])
        api.link = "compose.yaml:4"
        let diagram = DrawingDiagram(title: "Compose: shop", nodes: [api, node("db")], edges: [.init(from: "api", to: "db", label: "depends on")])
        let elements = diagram.skeletons()
        XCTAssertEqual(elements.compactMap { $0["type"] as? String }, ["text", "rectangle", "rectangle", "arrow"])
        let box = elements[1]
        XCTAssertEqual(box["id"] as? String, "api")
        XCTAssertEqual(box["link"] as? String, "compose.yaml:4")
        XCTAssertEqual((box["label"] as? [String: Any])?["text"] as? String, "api\nnode:20")
        let arrow = elements[3]
        XCTAssertEqual((arrow["start"] as? [String: String])?["id"], "api")
        XCTAssertEqual((arrow["end"] as? [String: String])?["id"], "db")
        XCTAssertEqual(arrow["y"] as? Double, (box["y"] as! Double) + (box["height"] as! Double), "from the box's bottom")
    }

    func testEveryWordIsMaskedBeforeItGoesIntoTheVault() {
        let token = "ghp_" + String(repeating: "a", count: 36)
        let diagram = DrawingDiagram(title: "x", nodes: [.init(id: "a", lines: ["a", "TOKEN=\(token)"], link: "https://u:pw@host/x")], edges: [])
        let masked = diagram.masked()
        XCTAssertFalse(masked.nodes[0].lines.joined().contains(token))
        XCTAssertFalse(masked.nodes[0].link?.contains("pw@") == true)
    }

    func testAComposeStackIsItsServicesPortsAndDependencies() {
        let api = ComposeConfig.Service(
            name: "api", image: "shop/api:1", buildContext: nil, dependsOn: ["db"], profiles: [],
            ports: [ComposeConfig.Port(published: "8080", target: 80, proto: "tcp")], replicas: 1, containerName: nil)
        let db = ComposeConfig.Service(
            name: "db", image: "postgres:16", buildContext: nil, dependsOn: [], profiles: [], ports: [], replicas: 1, containerName: nil)
        let project = ComposeProject(
            name: "shop", workingDir: nil, configFiles: [],
            services: [
                ComposeService(project: "shop", name: "api", containers: [], dependsOn: [], spec: api),
                ComposeService(project: "shop", name: "db", containers: [], dependsOn: [], spec: db),
            ], planned: true)
        let text = "name: shop\nservices:\n  api:\n    image: shop/api:1\n  \"db\":\n    image: postgres:16\nvolumes:\n  data: {}\n"
        let diagram = ComposeDiagram.diagram(project, composeText: text, composePath: "compose.yaml")
        XCTAssertEqual(diagram.title, "Compose: shop")
        XCTAssertEqual(diagram.nodes.map(\.lines), [["api", "shop/api:1", "8080→80"], ["db", "postgres:16"]])
        XCTAssertEqual(diagram.nodes.map(\.link), ["compose.yaml:3", "compose.yaml:5"])
        XCTAssertEqual(diagram.edges, [.init(from: "service-api", to: "service-db", label: "depends on")])
        XCTAssertNil(ComposeDiagram.line(of: "data", in: text), "a volume isn't a service")
        XCTAssertNil(ComposeDiagram.line(of: "api", in: nil))
    }
}
