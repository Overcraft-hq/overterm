import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// What the Docker page checks before it changes something, for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md): a container's settings as
/// `docker update` takes them, and a checkout's stack moved onto free ports.
/// Every input is made up.
final class DockerSettingsAnswerTests: XCTestCase {
    func testSizes() {
        let texts = ["512m", "1.5g", "2GiB", "512 MB", "1,5g", "100", "0", "0.5", "-1m", "1x", "", "1t", "1.25k", "9999999999t", "1kb", " 64 M "]
        SharedAnswers.check("docker", "size-parse", texts.map { SharedAnswers.Case(["text": $0], orNull(DockerSize.parse($0))) })
        let bytes = [1, 1023, 1024, 1536, 1_048_576, 1_572_864, 1_073_741_824, 1_610_612_736, 1_288_490_189, 6 << 20, 1 << 40, 5_000_000]
        SharedAnswers.check("docker", "size-format", bytes.map { SharedAnswers.Case(["bytes": $0], DockerSize.format($0)) })
        let names = ["web", "w", "web-1_a.b", "-web", "we b", "", "Web2", "ü1"]
        SharedAnswers.check("docker", "container-name", names.map { SharedAnswers.Case(["name": $0], orNull(DockerContainerName.problem($0))) })
    }

    func testSettings() {
        let container =
            #"{"Id":"abc123","Names":["/shop-web-1"],"Image":"nginx","Created":1,"State":"running","Status":"Up","Labels":{"com.docker.compose.project":"shop","com.docker.compose.service":"web"}}"#
        let stopped = #"{"Id":"def456","Names":["/it's"],"Image":"nginx","Created":1,"State":"exited","Status":"Exited (0)"}"#
        let hosts = [
            "{}", #"{"Memory":536870912,"MemorySwap":1073741824,"NanoCpus":1500000000,"RestartPolicy":{"Name":"unless-stopped"}}"#,
            #"{"Memory":536870912,"MemorySwap":536870912,"CpuQuota":50000,"CpuPeriod":100000,"RestartPolicy":{"Name":"on-failure","MaximumRetryCount":3}}"#,
            #"{"Memory":536870912,"MemorySwap":-1,"AutoRemove":true}"#, #"{"Memory":536870912,"MemorySwap":805306368,"CpuQuota":25000}"#,
        ]
        let edits: [(String, String, String, Int, Int?)] = [
            ("", "", "no", 0, nil), ("1g", "2", "always", 0, 700 << 20), ("256m", "0.5", "on-failure", 5, 300 << 20), ("abc", "", "no", 0, nil),
            ("1m", "", "no", 0, nil), ("", "x", "no", 0, nil), ("512m", "0.001", "no", 0, nil), ("512m", "64", "no", 0, nil), ("512m", "2000", "no", 0, nil),
            ("512m", "1.5", "sometimes", 0, nil), ("512m", "1.5", "on-failure", -1, nil), ("512m", "1,5", "unless-stopped", 0, nil),
            ("768m", "0.25", "on-failure", 1, nil), ("512m", "17179869184", "no", 0, nil),
        ]
        let engines = [#"{"NCPU":8,"MemTotal":8589934592}"#, "{}"]
        var cases: [SharedAnswers.Case] = []
        for (index, host) in hosts.enumerated() {
            for (memory, cpus, restart, retries, inUse) in edits {
                for engine in engines where engine == engines[0] || index == 0 {
                    let summaryText = index == 4 ? stopped : container
                    let summary = try! JSONDecoder().decode(ContainerSummary.self, from: Data(summaryText.utf8))
                    let detail = try! JSONDecoder().decode(
                        ContainerDetail.self, from: Data(#"{"Id":"x","Name":"/x","State":{"Status":"running"},"Config":{},"HostConfig":\#(host)}"#.utf8))
                    let info = try! JSONDecoder().decode(EngineInfo.self, from: Data(engine.utf8))
                    var settings = DockerContainerSettings(summary, detail, engine: info)
                    let initial: [String: Any] = ["memory": settings.memory, "cpus": settings.cpus, "restart": settings.restart, "retries": settings.retries]
                    settings.memory = memory
                    settings.cpus = cpus
                    settings.restart = restart
                    settings.retries = retries
                    settings.inUse = inUse
                    let update = settings.update.map { change -> [String: Any] in
                        [
                            "Memory": orNull(change.Memory), "MemorySwap": orNull(change.MemorySwap), "NanoCpus": orNull(change.NanoCpus),
                            "CpuQuota": orNull(change.CpuQuota),
                            "RestartPolicy": orNull(change.RestartPolicy.map { ["Name": orNull($0.Name), "MaximumRetryCount": orNull($0.MaximumRetryCount)] }),
                        ]
                    }
                    cases.append(
                        SharedAnswers.Case(
                            [
                                "container": summaryText, "hostConfig": host, "engine": engine, "memory": memory, "cpus": cpus, "restart": restart,
                                "retries": retries, "inUse": orNull(inUse),
                            ],
                            [
                                "initial": initial, "problem": orNull(settings.problem), "caution": orNull(settings.caution), "changed": settings.changed,
                                "memoryChanged": settings.memoryChanged, "cpusChanged": settings.cpusChanged, "restartChanged": settings.restartChanged,
                                "update": orNull(update), "line": settings.line(prefix: "$ "), "summary": settings.summary,
                                "byQuota": settings.current.byQuota, "currentCPUs": orNull(settings.current.cpus.map { String(format: "%.6f", $0) }),
                            ]))
                }
            }
        }
        SharedAnswers.check("docker", "container-settings", cases)
        let words: [(String, Int)] = [("always", 0), ("unless-stopped", 0), ("on-failure", 0), ("on-failure", 1), ("on-failure", 4), ("no", 0), ("x", 2)]
        SharedAnswers.check(
            "docker", "restart-words",
            words.map { SharedAnswers.Case(["policy": $0.0, "retries": $0.1], DockerContainerSettings.restartWords($0.0, retries: $0.1)) })
        let numbers = [1.5, 2, 0.25, 0.001, 1e-7, 123456789, 1.0 / 3]
        SharedAnswers.check(
            "docker", "settings-number", numbers.map { SharedAnswers.Case(["value": String(format: "%.17g", $0)], DockerContainerSettings.number($0)) })
    }

    private static let config =
        #"{"name":"shop","services":{"web":{"image":"nginx","ports":[{"target":80,"published":"8080","protocol":"tcp"},{"target":80,"published":"8080","protocol":"tcp","host_ip":"::"},{"target":443,"published":"8443","protocol":"tcp","host_ip":"127.0.0.1","mode":"host","name":"https","app_protocol":"https"},{"target":53,"published":"5353","protocol":"udp"},{"target":9000,"published":"9000-9010"},{"target":9100}]},"db":{"image":"postgres","container_name":"shop-db","ports":[{"target":5432,"published":"5432"}],"profiles":["data"]},"cache":{"image":"redis","ports":[{"target":6379,"published":"$PORT"},{"target":6380,"published":"18080"}]}},"volumes":{"data":{"name":"shop_data"}}}"#

    private static func holder(_ text: String) -> DockerPortConflict.Holder {
        if text == "unknown" { return .unknown }
        return .container(id: "c1", name: text, project: "other", folder: "/w/other")
    }

    private static func plan(_ plan: ComposePortPlan) -> [String: Any] {
        func conflicts(_ list: [ComposePortConflict]) -> [Any] {
            list.map { ["service": $0.service, "port": $0.port, "proto": $0.proto, "holder": PortConflicts.holderText($0.holder)] }
        }
        return [
            "fileName": plan.fileName, "name": plan.name, "nameHolder": orNull(plan.nameHolder),
            "moves": plan.moves.map { ["service": $0.service, "target": $0.target, "proto": $0.proto, "from": $0.from, "to": $0.to, "label": $0.label] },
            "blocking": conflicts(plan.blocking), "unmovable": conflicts(plan.unmovable), "ownVolumes": plan.ownVolumes, "fixedNames": plan.fixedNames,
            "needsAsking": plan.needsAsking, "changes": plan.changes,
        ]
    }

    func testPortPlans() throws {
        let config = try ComposeConfig.parse(Self.config)
        struct Input {
            var active: [String]
            var taken: [(Int, String, String)]
            var bound: [Int]
            var reserved: [Int]
            var keep: [(String, Int, String, Int, Int)]
            var name: String
            var holder: String?
        }
        let inputs: [Input] = [
            Input(active: [], taken: [], bound: [], reserved: [], keep: [], name: "shop", holder: nil),
            Input(active: [], taken: [(8080, "tcp", "other-web-1"), (5432, "tcp", "unknown")], bound: [], reserved: [], keep: [], name: "shop", holder: nil),
            Input(active: ["data"], taken: [(8080, "tcp", "other-web-1"), (5432, "tcp", "unknown")], bound: [18080], reserved: [28080], keep: [], name: "shop-2", holder: "/w/other"),
            Input(active: ["*"], taken: [(8443, "tcp", "x"), (5353, "udp", "y")], bound: [], reserved: [], keep: [("web", 443, "tcp", 8443, 9443)], name: "shop", holder: nil),
            Input(active: [], taken: [], bound: [], reserved: [], keep: [("web", 80, "tcp", 8080, 18081)], name: "shop", holder: nil),
            Input(active: [], taken: [(8080, "tcp", "z")], bound: Array(8081...8180) + [18080, 28080, 38080, 48080], reserved: [], keep: [], name: "shop", holder: nil),
        ]
        SharedAnswers.check(
            "docker", "port-plan",
            inputs.map { input in
                var taken: [ComposePortKey: DockerPortConflict.Holder] = [:]
                for (port, proto, holder) in input.taken { taken[ComposePortKey(port: port, proto: proto)] = Self.holder(holder) }
                let keep = input.keep.map { ComposePortMove(service: $0.0, target: $0.1, proto: $0.2, from: $0.3, to: $0.4) }
                let plan = ComposePortPlan.make(
                    config: config, active: Set(input.active), taken: taken, isFree: { port, _ in !input.bound.contains(port) }, reserved: Set(input.reserved),
                    keep: keep, name: input.name, nameHolder: input.holder)
                let question = ComposePorts.question(plan)
                return SharedAnswers.Case(
                    [
                        "config": Self.config, "active": input.active, "taken": input.taken.map { [$0.0, $0.1, $0.2] }, "bound": input.bound,
                        "reserved": input.reserved, "keep": input.keep.map { [$0.0, $0.1, $0.2, $0.3, $0.4] }, "name": input.name,
                        "nameHolder": orNull(input.holder),
                    ],
                    [
                        "plan": Self.plan(plan), "yaml": ComposePorts.overrideYAML(plan: plan, config: config, folder: "/w/shop\nwt"),
                        "question": [question.title, question.detail], "changes": ComposePorts.changes(from: keep, to: plan.moves, config: config),
                    ])
            })
        SharedAnswers.check(
            "docker", "port-candidates", [80, 8080, 39151, 39152, 49000, 65500, 65535].map { SharedAnswers.Case(["port": $0], ComposePortPlan.candidates(for: $0)) })
        let slugs = ["shop", "Feat/X Y", "--a__b", "çay", "wt.feat-x", "", "___", "A1"]
        SharedAnswers.check("docker", "project-slug", slugs.map { SharedAnswers.Case(["text": $0], ComposePortPlan.slug($0)) })
        let versions = ["5.6.0", "v2.24.4", "2.29.1-desktop.1", "2.24.3", "1.29.2", "x", "", "2.24", "v3", " 2.30.0\n"]
        SharedAnswers.check("docker", "compose-override-version", versions.map { SharedAnswers.Case(["version": $0], ComposePorts.supportsOverride(version: $0)) })
        let envs: [([String: String], [String])] = [([:], []), (["COMPOSE_PROFILES": "a, b,,c "], ["d"]), (["COMPOSE_PROFILES": ""], ["a", "a"])]
        SharedAnswers.check(
            "docker", "active-profiles",
            envs.map { SharedAnswers.Case(["dotEnv": $0.0, "extra": $0.1], ComposePorts.activeProfiles(dotEnv: $0.0, extra: $0.1).sorted()) })
        let projects = [
            ComposeProject(name: "shop", workingDir: "/w/other", configFiles: [], services: []),
            ComposeProject(name: "shop-wt-feat", workingDir: "/w/third", configFiles: [], services: []),
            ComposeProject(name: "mine", workingDir: "/w/shop-wt-feat", configFiles: [], services: []),
            ComposeProject(name: "nowhere", workingDir: nil, configFiles: [], services: []),
        ]
        let names: [(String, String, String?, [String: String])] = [
            ("shop", "/w/shop-wt-feat", nil, [:]), ("shop", "/w/shop-wt-feat", "running-name", [:]), ("free", "/w/a", nil, [:]),
            ("mine", "/w/shop-wt-feat", nil, [:]), ("shop", "/w/Feat X", nil, ["shop-feat-x": "/w/q"]), ("nowhere", "/w/z", nil, [:]),
            ("held", "/w/h", nil, ["held": "/w/elsewhere"]),
        ]
        SharedAnswers.check(
            "docker", "project-name",
            names.map { fileName, folder, running, reserved in
                let answer = ComposePortPlan.projectName(fileName: fileName, folder: folder, running: running, projects: projects, reserved: reserved)
                return SharedAnswers.Case(
                    ["fileName": fileName, "folder": folder, "running": orNull(running), "reserved": reserved], ["name": answer.name, "holder": orNull(answer.holder)])
            })
    }
}
