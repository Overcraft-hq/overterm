import XCTest

@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermKubernetes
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

    private func change(_ address: String, _ actions: [String]) -> TerraformPlan.ResourceChange {
        TerraformPlan.ResourceChange(
            address: address, previousAddress: nil, module: nil, mode: "managed", type: "t", name: "n", index: nil, provider: "aws", actions: actions,
            reason: nil, replacePaths: [], importingID: nil, before: nil, after: nil, changedPaths: [])
    }

    func testAPlansChangesAndWhatTheyRead() {
        var plan = TerraformPlan(formatVersion: "1.2", applyable: true, complete: true, errored: false)
        plan.resourceChanges = [
            change("aws_instance.web[0]", ["update"]), change("aws_instance.web[1]", ["update"]), change("aws_security_group.sg", ["delete", "create"]),
            change("module.net.aws_subnet.a", ["create"]), change("module.net.aws_vpc.main", ["create"]), change("aws_s3_bucket.logs", ["no-op"]),
        ]
        plan.references = [
            "aws_instance.web": ["vpc_security_group_ids": ["aws_security_group.sg.id", "aws_security_group.sg"], "subnet_id": ["module.net.subnet_id"]],
            "module.net.aws_subnet.a": ["vpc_id": ["aws_vpc.main.id", "aws_vpc.main"]],
        ]
        let diagram = TerraformDiagram.diagram(plan, root: "infra/prod", workspace: "default")
        XCTAssertEqual(diagram.title, "Terraform plan infra/prod @default")
        XCTAssertEqual(diagram.nodes.count, 5, "no-op left out")
        XCTAssertEqual(diagram.nodes.first { $0.id == "aws_security_group.sg" }?.lines.last, "replace")
        XCTAssertEqual(
            diagram.edges.map { $0.from + " → " + $0.to },
            [
                "aws_instance.web[0] → aws_security_group.sg", "aws_instance.web[1] → aws_security_group.sg",
                "module.net.aws_subnet.a → module.net.aws_vpc.main",
            ], "each instance its arrow, once; a module's references read inside it; an output isn't a resource")
        XCTAssertEqual(TerraformDiagram.configAddress("module.a[\"x\"].aws_x.y[2]"), "module.a.aws_x.y")
        XCTAssertEqual(TerraformDiagram.modulePrefix(of: "module.a.module.b.aws_x.y"), "module.a.module.b")
        XCTAssertEqual(TerraformDiagram.modulePrefix(of: "aws_x.y"), "")
    }

    func testAKubernetesTreeIsItsOwnerChainAndWhatItUses() {
        func node(_ kind: String, _ name: String, _ relation: KubeTreeNode.Relation, how: String? = nil, children: [KubeTreeNode] = []) -> KubeTreeNode {
            KubeTreeNode(
                id: kind + "/" + name, kind: kind, name: name, namespace: "shop", apiVersion: "v1", relation: relation, how: how, health: .good,
                status: nil, children: children)
        }
        let pod = node("Pod", "web-1", .owns)
        let tree = KubeTree(
            root: node(
                "Deployment", "web", .root,
                children: [node("ReplicaSet", "web-7d", .owns, children: [pod]), node("ConfigMap", "web-config", .uses, how: "envFrom")]))
        let diagram = KubeDiagram.diagram(tree)
        XCTAssertEqual(diagram.title, "Kubernetes: Deployment web")
        XCTAssertEqual(diagram.nodes.map { $0.lines[0] }, ["Deployment web", "ReplicaSet web-7d", "Pod web-1", "ConfigMap web-config"])
        XCTAssertEqual(diagram.nodes[0].lines[1], "Healthy · shop")
        XCTAssertEqual(diagram.edges.map(\.label), [nil, nil, "envFrom"])
        XCTAssertEqual(diagram.layers()["k0"], 2, "the owner above what it owns")
    }
}
