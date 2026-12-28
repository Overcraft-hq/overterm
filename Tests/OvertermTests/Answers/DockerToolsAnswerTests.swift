import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// Docker's tools for agents, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): whose a container or a project is to the agent
/// asking (`DockerAgentScope`), and what `docker_containers`,
/// `docker_projects`, `docker_inspect` and `docker_exec` answer, and what
/// `docker_compose` runs (`DockerMCP.describe`, `testRun`, `execText`,
/// `bounded`, `composeCommand`). Every input is made up.
final class DockerToolsAnswerTests: XCTestCase {
    /// A value, or JSON's null.
    private static func said(_ value: String?) -> Any { value.map { $0 as Any } ?? NSNull() }

    private static func decode<T: Decodable>(_ type: T.Type, _ value: Any) -> T {
        let data = try! JSONSerialization.data(withJSONObject: value)
        return try! JSONDecoder().decode(type, from: data)
    }

    private static let labels: [String: String] = [
        "com.docker.compose.project": "shop", "com.docker.compose.project.working_dir": "/work/shop",
        "com.docker.compose.project.config_files": "/work/shop/compose.yaml",
    ]

    private static func container(_ id: String, _ name: String, _ extra: [String: Any] = [:]) -> [String: Any] {
        var it: [String: Any] = ["Id": id, "Names": ["/" + name], "Image": "nginx:1.27", "Created": 1, "State": "running", "Status": "Up 2 minutes"]
        for (key, value) in extra { it[key] = value }
        return it
    }

    private static func service(_ name: String, _ extra: [String: String] = [:]) -> [String: String] {
        var labels = labels
        labels["com.docker.compose.service"] = name
        for (key, value) in extra { labels[key] = value }
        return labels
    }

    private static let containers: [[String: Any]] = [
        container(
            "w1", "shop-web-1",
            ["Labels": service("web"), "Ports": [["IP": "0.0.0.0", "PrivatePort": 80, "PublicPort": 8080, "Type": "tcp"], ["IP": "::", "PrivatePort": 80, "PublicPort": 8080, "Type": "tcp"]]]),
        container(
            "d1", "shop-db-1",
            ["Image": "postgres:16", "Labels": service("db"), "Ports": [["IP": "127.0.0.1", "PrivatePort": 5432, "PublicPort": 5433, "Type": "tcp"]]]),
        container(
            "k1", "shop-worker-1",
            ["Image": "node:22", "State": "exited", "Status": "Exited (1) 3 minutes ago", "Labels": service("worker", ["com.docker.compose.depends_on": "db:service_started:false"])]),
        container("r1", "cache", ["Image": "redis:7", "Ports": [["PrivatePort": 6379, "Type": "tcp"]]]),
        container("t1", "pg-test", ["Image": "postgres:16", "Labels": ["org.testcontainers": "true", "org.testcontainers.sessionId": "0123456789abcdef"]]),
        container("t2", "testcontainers-ryuk-x", ["Image": "testcontainers/ryuk:0.6", "Labels": ["org.testcontainers": "true", "org.testcontainers.sessionId": "0123456789abcdef"]]),
        container("t3", "kept", ["Image": "redis:7", "Labels": ["org.testcontainers": "true", "org.testcontainers.reuse.enable": "true"]]),
        container("t4", "lonely", ["Image": "redis:7", "Labels": ["org.testcontainers": "true"]]),
        container(
            "o1", "other-api-1",
            ["Labels": ["com.docker.compose.project": "other", "com.docker.compose.service": "api", "com.docker.compose.project.working_dir": "/work/other"]]),
    ]

    func testScopes() {
        let cases: [(String, [String], String)] = [
            ("/work/shop", [], "/work/shop"), ("/work/shop/api", [], "/work/shop/"), ("/work/shopping", [], "/work/shop"),
            ("/elsewhere", ["/work/shop/compose.yaml"], "/work/shop"), ("/work/other/", [], "/work/shop"), ("/work/shop", [], "/"),
            ("/a/b\u{202E}c", [], "/x"),
        ]
        SharedAnswers.check(
            "docker", "tools-scope",
            cases.map { folder, files, checkout in
                let scope = DockerAgentScope.of(workingDir: folder, configFiles: files, checkout: checkout)
                return SharedAnswers.Case(
                    ["workingDir": folder, "configFiles": files, "checkout": checkout], ["listed": scope.listed, "titleNote": Self.said(scope.titleNote)])
            })
    }

    func testContainers() {
        let all = Self.decode([ContainerSummary].self, Self.containers)
        let cases: [(String?, String?)] = [(nil, nil), ("/work/shop", nil), ("/work/shop", "remote.example"), (nil, "remote.example")]
        var answers = cases.map { checkout, host in
            SharedAnswers.Case(
                ["containers": Self.containers, "checkout": Self.said(checkout), "remoteHost": Self.said(host)],
                DockerMCP.describe(all, remoteHost: host, scope: { container in checkout.map { DockerAgentScope.of(container, checkout: $0) } }))
        }
        answers.append(SharedAnswers.Case(["containers": [] as [Any], "checkout": NSNull(), "remoteHost": NSNull()], DockerMCP.describe([ContainerSummary]())))
        SharedAnswers.check("docker", "tools-containers", answers)
        SharedAnswers.check("docker", "tools-test-run", Self.containers.map { SharedAnswers.Case($0, Self.said(DockerMCP.testRun(of: Self.decode(ContainerSummary.self, $0)))) })
    }

    func testProjects() {
        let all = Self.decode([ContainerSummary].self, Self.containers)
        let projects = ComposeProjects.group(all).projects
        var answers = [nil, "/work/shop"].map { (checkout: String?) in
            SharedAnswers.Case(
                ["containers": Self.containers, "checkout": Self.said(checkout)],
                DockerMCP.describe(projects, scope: { project in checkout.map { DockerAgentScope.of(project, checkout: $0) } }))
        }
        answers.append(SharedAnswers.Case(["containers": [] as [Any], "checkout": NSNull()], DockerMCP.describe([ComposeProject]())))
        SharedAnswers.check("docker", "tools-projects", answers)
    }

    func testInspect() {
        let details: [[String: Any]] = [
            [
                "Id": "w1", "Name": "/shop-web-1",
                "State": [
                    "Status": "running", "Error": "dial postgres://app:hunter2@db/app refused", "OOMKilled": true,
                    "Health": ["Status": "unhealthy", "Log": [["Output": "  curl: token s3cr3t-value refused\n"]]],
                ],
                "Config": [
                    "Image": "nginx:1.27", "Env": ["API_TOKEN=s3cr3t-value", "PORT=80", "REDIS_ARGS=--requirepass s3cr3t-value", "EMPTY"],
                    "Entrypoint": ["/entry.sh"], "Cmd": ["nginx", "--password", "pw-on-line"],
                ],
                "HostConfig": ["Memory": 268_435_456, "NanoCpus": 1_500_000_000, "RestartPolicy": ["Name": "on-failure", "MaximumRetryCount": 3]],
                "Mounts": [["Type": "volume", "Name": "data", "Destination": "/data"], ["Type": "bind", "Source": "/work/shop", "Destination": "/app"]],
                "NetworkSettings": ["Networks": ["shop_default": ["IPAddress": "172.18.0.3"], "a_net": ["IPAddress": ""]]],
            ],
            ["Id": "r1", "Name": "/cache", "State": ["Status": "running"], "Config": ["Image": "redis:7"], "HostConfig": ["RestartPolicy": ["Name": "always"], "NanoCpus": 1_000_000_000]],
            ["Id": "k1", "Name": "/x", "State": ["Status": "exited"], "Config": [:] as [String: Any]],
        ]
        let summaries = [Self.containers[0], Self.containers[3], Self.containers[2]]
        let cases = zip(summaries, details).flatMap { summary, detail in
            [nil, "remote.example"].map { (host: String?) in
                SharedAnswers.Case(
                    ["container": summary, "detail": detail, "remoteHost": Self.said(host)],
                    DockerMCP.describe(Self.decode(ContainerSummary.self, summary), Self.decode(ContainerDetail.self, detail), remoteHost: host))
            }
        }
        SharedAnswers.check("docker", "tools-inspect", cases)
    }

    func testExecAndBounds() {
        let results: [(String, String, Int, String?, Bool)] = [
            ("hello\n", "", 0, nil, false), ("", "boom\n", 2, nil, false), ("partial", "", 0, "past 1 MB", true), ("a", "b", 137, "the deadline", false),
        ]
        SharedAnswers.check(
            "docker", "tools-exec-text",
            results.map { stdout, stderr, code, cut, running in
                let result = DockerEngine.ExecResult(stdout: stdout, stderr: stderr, exitCode: code, cut: cut, running: running)
                return SharedAnswers.Case(
                    ["stdout": stdout, "stderr": stderr, "exitCode": code, "cut": Self.said(cut), "running": running], DockerMCP.execText(result))
            })
        let bounds: [(String, Int)] = [("short", 10), ("0123456789abc", 10), ("", 0), ("çok uzun bir satır", 5), ("👍🏽👍🏽👍🏽", 2)]
        SharedAnswers.check("docker", "tools-bounded", bounds.map { SharedAnswers.Case(["text": $0.0, "max": $0.1], DockerMCP.bounded($0.0, max: $0.1)) })
    }

    func testComposeCommands() {
        let all = Self.decode([ContainerSummary].self, Self.containers)
        let shop = ComposeProjects.group(all).projects.first { $0.name == "shop" }!
        let cases: [(String, String?)] = [
            ("up", nil), ("rebuild", nil), ("down", nil), ("restart", "web"), ("stop", nil), ("start", "db"), ("down", "web"), ("up", "nope"), ("build", nil),
            ("up", "web"),
        ]
        SharedAnswers.check(
            "docker", "tools-compose-command",
            cases.map { action, service in
                let answer: Any
                do {
                    answer = ["command": try DockerMCP.composeCommand(shop, action: action, service: service, endpoint: nil)]
                } catch let error as BrowserMCP.ToolError {
                    answer = ["error": error.message, "isResult": error.kind == .result]
                } catch {
                    answer = ["error": "\(error)"]
                }
                return SharedAnswers.Case(["containers": Self.containers, "action": action, "service": Self.said(service)], answer)
            })
    }
}
