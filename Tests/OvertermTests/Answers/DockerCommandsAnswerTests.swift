import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// The `docker` commands Overterm types into a terminal tab, for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md). Every input is made up.
final class DockerCommandsAnswerTests: XCTestCase {
    private static let containers = [
        #"{"Id":"a1","Names":["/shop-web-1"],"Image":"nginx:1.27","ImageID":"sha256:aaaa","Created":1,"State":"running","Status":"Up","Labels":{"com.docker.compose.project":"shop","com.docker.compose.service":"web","com.docker.compose.project.config_files":"/w/shop/compose.yaml"}}"#,
        #"{"Id":"b2","Names":["/it's mine"],"Image":"sha256:bbbb","ImageID":"sha256:bbbb","Created":1,"State":"exited","Status":"Exited (1)"}"#,
        #"{"Id":"c3","Names":["/solo"],"Image":"redis","Created":1,"State":"running","Status":"Up"}"#,
    ]

    private static let endpoints: [DockerEndpoint?] = [
        nil, DockerEndpoint(address: .unix("/var/run/docker.sock"), source: "default"),
        DockerEndpoint(address: .unix("/x/docker.sock"), context: "colima-work", source: "docker.context"),
        DockerEndpoint(address: .tcp(host: "10.0.0.5", port: 2376), source: "docker.endpoint"),
        DockerEndpoint(address: .unix("/tmp/a b.sock"), source: "OVERTERM_DOCKER_HOST"),
        DockerEndpoint(address: .unix("/x"), context: nil, source: "docker.context"),
    ]

    private static func endpoint(_ endpoint: DockerEndpoint?) -> Any {
        guard let endpoint else { return NSNull() }
        return ["host": endpoint.host, "context": orNull(endpoint.context), "source": endpoint.source]
    }

    func testCommands() {
        let project = ComposeProject(name: "shop", workingDir: "/w/shop", configFiles: ["/w/shop/compose.yaml", "/w/shop/my override.yaml"], services: [])
        var planned = project
        planned.planned = true
        var cases: [SharedAnswers.Case] = []
        for endpoint in Self.endpoints {
            for (index, text) in Self.containers.enumerated() {
                let container = try! JSONDecoder().decode(ContainerSummary.self, from: Data(text.utf8))
                let arm = DockerPlatform(architecture: "arm64")
                var answer: [String: Any] = [
                    "prefix": DockerCommands.prefix(for: endpoint), "shell": DockerCommands.shell(in: container, endpoint: endpoint),
                    "embeddedShell": DockerCommands.embeddedShell(in: container, endpoint: endpoint),
                    "exec": DockerCommands.exec("echo 'hi' && ls", in: container, endpoint: endpoint),
                    "debugShell": DockerCommands.debugShell(beside: container, image: "nicolaka/netshoot", endpoint: endpoint),
                    "scout": DockerCommands.scout("quickview", image: container.Image, endpoint: endpoint),
                    "followLogs": DockerCommands.followLogs(of: container, endpoint: endpoint),
                    "push": DockerCommands.push(container.Image, endpoint: endpoint),
                    "pull": DockerCommands.pull(container.Image, platform: arm, endpoint: endpoint),
                    "pulls": DockerCommands.pull([container.Image, "busybox"], endpoint: endpoint),
                ]
                for built in [true, false, nil] as [Bool?] {
                    answer["native-\(built.map { "\($0)" } ?? "nil")"] = orNull(
                        DockerCommands.native(
                            container, reference: index == 1 ? "web:dev" : nil, project: index == 0 ? project : nil, platform: arm, built: built, endpoint: endpoint,
                            files: index == 0 ? ["/w/shop/compose.yaml", "/support/ports.yaml"] : nil))
                }
                cases.append(SharedAnswers.Case(["endpoint": Self.endpoint(endpoint), "container": text], answer))
            }
            let verbs: [(String, [String], [String])] = [("up -d", ["web"], []), ("down", [], []), ("logs -f", ["web", "db"], ["dev"]), ("watch", [], [])]
            for (verb, services, profiles) in verbs {
                cases.append(
                    SharedAnswers.Case(
                        ["endpoint": Self.endpoint(endpoint), "verb": verb, "services": services, "profiles": profiles],
                        [
                            "labelled": DockerCommands.compose(project, verb, services: services, profiles: profiles, endpoint: endpoint),
                            "withFiles": DockerCommands.compose(project, verb, services: services, profiles: profiles, endpoint: endpoint, files: ["/o/x.yaml"]),
                            "planned": DockerCommands.compose(planned, verb, services: services, profiles: profiles, endpoint: endpoint),
                            "needsFiles": DockerCommands.needsFiles(verb, profiles: profiles),
                        ]))
            }
        }
        SharedAnswers.check("docker", "commands", cases)
        let builds = DockerBuildRecord.parse(#"{"ref":"default/default/abc123","created_at":"x"}"#)
        SharedAnswers.check(
            "docker", "commands-build-log",
            [SharedAnswers.Case(["ref": "default/default/abc123"], DockerCommands.buildLog(builds[0], endpoint: Self.endpoints[3]))])
        let words = ["plain", "with space", "it's", "", "a\nb", "ü-1", "$HOME", "x=1,y@z:%+/."]
        SharedAnswers.check("docker", "quote", words.map { SharedAnswers.Case(["word": $0], DockerCommands.quote($0)) })
    }
}
