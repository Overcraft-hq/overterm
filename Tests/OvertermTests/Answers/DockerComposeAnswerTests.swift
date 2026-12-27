import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// What the Docker page makes of its lists, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): the filter field, Testcontainers'
/// runs, Compose's projects from labels and from `docker compose config`.
/// Every input is made up.
final class DockerComposeAnswerTests: XCTestCase {
    private static func decode<T: Decodable>(_ type: T.Type, _ text: String) -> T? { try? JSONDecoder().decode(type, from: Data(text.utf8)) }

    private static let containers: [String] = [
        #"{"Id":"0123456789abcdef","Names":["/shop-web-1"],"Image":"nginx:1.27","ImageID":"sha256:aaaa","Created":10,"State":"running","Status":"Up 2 minutes (healthy)","Ports":[{"IP":"0.0.0.0","PrivatePort":80,"PublicPort":8080,"Type":"tcp"}],"Labels":{"com.docker.compose.project":"shop","com.docker.compose.service":"web","com.docker.compose.project.working_dir":"/w/shop","com.docker.compose.project.config_files":"/w/shop/compose.yaml","com.docker.compose.container-number":"1","com.docker.compose.depends_on":"db:service_healthy:false,cache:service_started:true"}}"#,
        #"{"Id":"1123456789abcdef","Names":["/shop-web-2"],"Image":"nginx:1.27","Created":11,"State":"exited","Status":"Exited (1) 3 minutes ago","Labels":{"com.docker.compose.project":"shop","com.docker.compose.service":"web","com.docker.compose.project.working_dir":"/w/shop","com.docker.compose.container-number":"2"}}"#,
        #"{"Id":"2123456789abcdef","Names":["/shop-db-1"],"Image":"postgres:16","Created":5,"State":"running","Status":"Up 5 minutes (unhealthy)","Ports":[{"PrivatePort":5432,"Type":"tcp"}],"Labels":{"com.docker.compose.project":"shop","com.docker.compose.service":"db","com.docker.compose.project.working_dir":"/w/old-shop","com.docker.compose.project.config_files":"/w/old-shop/compose.yaml"}}"#,
        #"{"Id":"3123456789abcdef","Names":["/shop-migrate-run-1"],"Image":"shop-migrate","Created":20,"State":"exited","Status":"Exited (0) 1 minute ago","Labels":{"com.docker.compose.project":"shop","com.docker.compose.service":"migrate","com.docker.compose.oneoff":"True"}}"#,
        #"{"Id":"4123456789abcdef","Names":["/testcontainers-ryuk-3f2a9b1c-0000"],"Image":"testcontainers/ryuk:0.14.0","Created":100,"State":"running","Status":"Up","Labels":{"org.testcontainers":"true","org.testcontainers.lang":"java","org.testcontainers.version":"1.20.4"}}"#,
        #"{"Id":"5123456789abcdef","Names":["/bold_kare"],"Image":"redis:7","Created":101,"State":"running","Status":"Up","Ports":[{"IP":"127.0.0.1","PrivatePort":6379,"PublicPort":32768,"Type":"tcp"}],"Labels":{"org.testcontainers":"true","org.testcontainers.sessionId":"3f2a9b1c-0000","org.testcontainers.lang":"java"}}"#,
        #"{"Id":"6123456789abcdef","Names":["/reaper_abcdef"],"Image":"mirror.example/testcontainers/ryuk@sha256:0000","Created":50,"State":"running","Status":"Up","Labels":{"org.testcontainers.reaper":"true"}}"#,
        #"{"Id":"7123456789abcdef","Names":["/kept"],"Image":"kafka","Created":40,"State":"created","Status":"Created","Labels":{"org.testcontainers":"TRUE","org.testcontainers.hash":"abc"}}"#,
        #"{"Id":"8123456789abcdef","Names":["/loose"],"Image":"alpine","Created":1,"State":"dead","Status":"Dead","Labels":{}}"#,
        #"{"Id":"9123456789abcdef","Names":["/other-api-1"],"Image":"api:dev","Created":2,"State":"paused","Status":"Up (Paused)","Labels":{"com.docker.compose.project":"other","com.docker.compose.service":"api","com.docker.compose.project.working_dir":"/w/shop/services/other"}}"#,
    ]

    private static var rows: [ContainerSummary] { containers.compactMap { decode(ContainerSummary.self, $0) } }

    func testTheFilter() {
        let filters = [
            "", "web", "WEB", "name:db", "n:shop-web", "status:running", "status:up", "is:stopped", "state:down", "is:healthy", "is:unhealthy",
            "is:starting", "is:test", "is:tc", "project:shop", "p:SHOP", "stack:oth", "service:web", "s:db", "image:nginx", "i:redis", "port:8080",
            "port:5432", "port:80", "session:3f2a", "tc:abc", "-status:exited", "status:exited|dead", "-status:exited|dead", "status:running|",
            "status:", "- -", "-", "http://x", "nope:value", "web status:running", ":web", "0123", "status:EXITED", "port:", "a\u{00A0}b",
            "-is:test web",
        ]
        let rows = Self.rows
        SharedAnswers.check(
            "docker", "filter-containers",
            filters.map { text in
                let filter = DockerFilter(text)
                return SharedAnswers.Case(
                    ["filter": text],
                    [
                        "terms": filter.terms.map { ["key": $0.key.rawValue, "value": $0.value, "negated": $0.negated, "raw": $0.raw] },
                        "matches": rows.filter { filter.matches($0) }.map(\.name),
                    ])
            })
    }

    func testTheFilterOnImagesVolumesAndNetworks() {
        let rows = Self.rows
        let images = [
            #"{"Id":"sha256:aaaa","RepoTags":["nginx:1.27"],"Created":1,"Size":1,"Labels":{"com.docker.compose.project":"shop"}}"#,
            #"{"Id":"sha256:dddd","RepoTags":["<none>:<none>"],"Created":1,"Size":1}"#,
            #"{"Id":"sha256:eeee","RepoTags":["redis:7"],"Created":1,"Size":1}"#,
        ].compactMap { Self.decode(ImageSummary.self, $0) }
        let volumes = [
            #"{"Name":"shop_data","Driver":"local","Mountpoint":"/m","Labels":{"com.docker.compose.project":"shop"}}"#,
            #"{"Name":"abcdef","Driver":"nfs","Mountpoint":"/m","Labels":{"com.docker.volume.anonymous":""}}"#,
        ].compactMap { Self.decode(VolumeSummary.self, $0) }
        let networks = [
            #"{"Name":"bridge","Id":"n1","Driver":"bridge","IPAM":{"Config":[{"Subnet":"172.17.0.0/16"}]}}"#,
            #"{"Name":"shop_default","Id":"n2","Driver":"bridge","Internal":true,"Labels":{"com.docker.compose.project":"shop"}}"#,
            #"{"Name":"empty_net","Id":"n3"}"#,
        ].compactMap { Self.decode(NetworkSummary.self, $0) }
        // Each resource's users: by index into the containers.
        let imageUsers = [[0, 1], [], [5]]
        let volumeUsers = [[2], []]
        let networkUsers = [[8], [0, 2], []]
        let filters = [
            "", "nginx", "<none>", "name:none", "image:redis", "is:unused", "is:used", "is:inuse", "is:dangling", "is:anonymous", "is:builtin",
            "is:own", "is:empty", "is:internal", "is:running", "project:shop", "service:web", "port:8080", "session:3f2a", "172.17", "nfs", "local",
            "bridge", "-is:unused", "is:dangling|anonymous",
        ]
        SharedAnswers.check(
            "docker", "filter-resources",
            filters.map { text in
                let filter = DockerFilter(text)
                return SharedAnswers.Case(
                    ["filter": text],
                    [
                        "images": images.indices.filter { filter.matches(images[$0], users: imageUsers[$0].map { rows[$0] }) }.map { images[$0].Id },
                        "volumes": volumes.indices.filter { filter.matches(volumes[$0], users: volumeUsers[$0].map { rows[$0] }) }.map { volumes[$0].Name },
                        "networks": networks.indices.filter { filter.matches(networks[$0], members: networkUsers[$0].map { rows[$0] }) }.map {
                            networks[$0].Name
                        },
                    ])
            })
    }

    private static let configs: [String] = [
        #"{"name":"shop","services":{"web":{"image":"nginx:1.27","build":{"context":"/w/shop/web"},"depends_on":{"db":{"condition":"service_healthy"},"cache":{}},"ports":[{"target":80,"published":"8080","protocol":"tcp"},{"target":443,"published":8443,"host_ip":"127.0.0.1","mode":"ingress"},{"target":53,"protocol":"udp","published":""},{"target":"9000","published":"7000-7010","mode":"host","name":"admin","app_protocol":"http"},{"published":"1"}],"deploy":{"replicas":2},"profiles":["dev"],"develop":{"watch":[{"path":"./web","action":"sync"}]}},"db":{"image":"postgres:16","container_name":"shop-db","scale":"3","environment":{"POSTGRES_PASSWORD":"made-up-pw"}},"worker":{"build":"/elsewhere/worker","depends_on":["db","cache"],"develop":{"watch":[]},"deploy":{"replicas":true}},"bad":"not an object","odd":{"profiles":["a",1],"depends_on":["x",2],"scale":2.0}},"volumes":{"data":{"name":"shop_data"},"ext":{"name":"shared","external":true},"other":{"name":"custom"},"plain":{},"one":{"name":"shop_one","external":1},"weird":"text"}}"#,
        "warning: something first\n" + #"{"name":"tiny","services":{}}"#,
        #"{"name":"","services":{}}"#,
        #"{"services":{}}"#,
        "not json",
        "",
        "[1,2]",
        #"{"name":"x","services":[]}"#,
    ]

    private static func config(_ config: ComposeConfig) -> [String: Any] {
        [
            "name": config.name,
            "services": config.services.map { service -> [String: Any] in
                [
                    "name": service.name, "image": orNull(service.image), "buildContext": orNull(service.buildContext),
                    "dependsOn": service.dependsOn, "profiles": service.profiles, "replicas": service.replicas,
                    "containerName": orNull(service.containerName), "watched": service.watched, "summary": service.summary(in: "/w/shop"),
                    "ports": service.ports.map { port -> [String: Any] in
                        [
                            "published": orNull(port.published), "target": port.target, "proto": port.proto, "hostIP": orNull(port.hostIP),
                            "mode": orNull(port.mode), "name": orNull(port.name), "appProtocol": orNull(port.appProtocol),
                            "label": port.label, "hostPort": orNull(port.hostPort),
                        ]
                    },
                ]
            },
            "volumes": config.volumes.mapValues { ["name": orNull($0.name), "external": $0.external] },
            "projectVolumes": config.projectVolumes,
        ]
    }

    func testComposeConfig() {
        SharedAnswers.check(
            "docker", "compose-config",
            Self.configs.map { output in
                guard let config = try? ComposeConfig.parse(output) else { return SharedAnswers.Case(["output": output], NSNull()) }
                return SharedAnswers.Case(["output": output], Self.config(config))
            })
        SharedAnswers.check(
            "docker", "compose-arguments",
            [[], ["dev"], ["dev", "debug"]].map { profiles in
                SharedAnswers.Case(["profiles": profiles], ComposeConfig.arguments(profiles: profiles))
            })
    }

    func testComposeMessages() {
        let cases: [(Int32, String)] = [
            (1, "time=\"2026\" level=warning msg=\"The \\\"X\\\" variable is not set\"\nservice \"web\" refers to undefined volume data: invalid compose project\n"),
            (1, "level=error msg=\"no configuration file provided: not found\""),
            (15, ""),
            (-1, "anything"),
            (1, "a\r\nb\n\nc\nd\n   \n"),
            (2, "  msg=\"only\"   "),
            (1, "msg=\"unterminated"),
        ]
        SharedAnswers.check(
            "docker", "compose-message",
            cases.map { status, stderr in
                SharedAnswers.Case(
                    ["status": Int(status), "stderr": stderr], ComposeConfig.message(GitError(arguments: ["compose", "config"], status: status, stderr: stderr)))
            })
    }

    func testComposeMasked() {
        let yamls: [(String, [String])] = [
            (
                """
                name: shop
                services:
                  db:
                    command:
                      - --requirepass
                      - made-up-pw-123
                    environment:
                      POSTGRES_PASSWORD: made-up-pw-123
                      POSTGRES_USER: shop
                      "API_TOKEN": "tok-made-up"
                      DATABASE_URL: postgres://shop:made-up-pw-123@db:5432/shop
                      EMPTY_SECRET: ""
                      NULL_SECRET: null
                      BLOCK_SECRET: |
                        line one
                        line two
                    image: postgres:16
                  web:
                    build:
                      args:
                        - NPM_TOKEN=npm-made-up
                        - PLAIN=value
                    healthcheck:
                      test: curl -H "Authorization: tok-made-up" localhost
                """, ["dotenv-made-up-secret"]
            ),
            ("services:\n  a:\n    command: echo dotenv-made-up-secret xdotenv-made-up-secret\n", ["dotenv-made-up-secret"]),
            ("", []),
            ("environment:\n  SECRET: ab\n  PASSWORD: abcd\nother: abcd\n", []),
            ("  environment:\n    - KEY_ONLY\n    - =x\n    TOKEN:\n  next: 1", []),
        ]
        SharedAnswers.check(
            "docker", "compose-masked",
            yamls.map { yaml, secrets in SharedAnswers.Case(["yaml": yaml, "secrets": secrets], ComposeConfig.masked(yaml, secrets: secrets)) })
        let redactions: [(String, [String])] = [
            ("pw=made-up made-up made-up_x _made-up (made-up)", ["made-up"]),
            ("abc abcdef", ["abc", "abcdef"]),
            ("a.b a.b", ["a.b"]),
            ("café caf", ["caf"]),
            ("nothing", []),
            ("x", [""]),
        ]
        SharedAnswers.check(
            "docker", "compose-redact",
            redactions.map { text, values in SharedAnswers.Case(["text": text, "values": values], ComposeConfig.redact(text, values)) })
    }

    func testComposeWords() {
        let relatives: [(String, String?)] = [
            ("/w/shop/web", "/w/shop"), ("/w/shop", "/w/shop/"), ("/w/shop", "/w/shop"), ("/w/shopping", "/w/shop"), ("/w/other", "/w/shop"),
            ("/w/other", nil), ("/w/other", ""), ("git@example.com:acme/web.git", "/w/shop"),
        ]
        SharedAnswers.check(
            "docker", "compose-relative",
            relatives.map { path, folder in SharedAnswers.Case(["path": path, "folder": orNull(folder)], ComposeConfig.relative(path, to: folder)) })
        let names = [".env", "prod.env", "compose.yaml", "compose.yml", "x.YAML", "README.md", "env", ""]
        SharedAnswers.check("docker", "compose-input", names.map { SharedAnswers.Case(["name": $0], ComposeConfig.isComposeInput($0)) })
        let touches: [([String], String)] = [
            (["/w/shop"], "/w/shop"), (["/w/shop/"], "/w/shop"), (["/w/shop///"], "/w/shop"), (["/w/shop/sub"], "/w/shop"), (["/tmp/x"], "/private/tmp/x"),
            (["/var/folders/x/"], "/private/var/folders/x"), (["/"], "/"), ([], "/w"),
        ]
        SharedAnswers.check(
            "docker", "compose-touches",
            touches.map { paths, folder in SharedAnswers.Case(["paths": paths, "folder": folder], ComposeConfig.touches(paths, folder: folder)) })
        let labels: [String?] = ["db:service_started:false,cache:service_healthy:true", "db", ",,db,:x,", "", nil, "a:b:c,d"]
        SharedAnswers.check(
            "docker", "compose-dependencies", labels.map { SharedAnswers.Case(["label": orNull($0)], ComposeProjects.dependencies($0)) })
    }

    private static func project(_ project: ComposeProject) -> [String: Any] {
        let status: String =
            switch project.status {
            case .running: "running"
            case .partial: "partial"
            case .stopped: "stopped"
            }
        return [
            "name": project.name, "workingDir": orNull(project.workingDir), "configFiles": project.configFiles, "planned": project.planned,
            "services": project.services.map { ["name": $0.name, "containers": $0.containers.map(\.name), "dependsOn": $0.dependsOn] },
            "status": status, "running": project.running, "expected": project.expected, "failing": project.failing.map(\.name),
        ]
    }

    func testComposeProjects() {
        let sets: [[Int]] = [Array(0..<Self.containers.count), [0, 1], [3], [8], []]
        let rows = Self.rows
        SharedAnswers.check(
            "docker", "compose-projects",
            sets.map { set in
                let (projects, loose) = ComposeProjects.group(set.map { rows[$0] })
                return SharedAnswers.Case(
                    ["containers": set.map { Self.containers[$0] }],
                    [
                        "projects": projects.map(Self.project), "loose": loose.map(\.name),
                        "inShop": ComposeProjects.projects(projects, in: "/w/shop").map(\.name),
                        "inShopSlash": ComposeProjects.projects(projects, in: "/w/shop/").map(\.name),
                        "inRoot": ComposeProjects.projects(projects, in: "/").map(\.name),
                        "inOld": ComposeProjects.projects(projects, in: "/w/old-shop").map(\.name),
                    ])
            })
        let planned = (try? ComposeConfig.parse(Self.configs[0]))!.project(in: "/w/shop")
        SharedAnswers.check("docker", "compose-planned", [SharedAnswers.Case(["output": Self.configs[0], "folder": "/w/shop"], Self.project(planned))])
        func labelled(_ name: String, _ dir: String?, _ files: [String]) -> ComposeProject {
            ComposeProject(name: name, workingDir: dir, configFiles: files, services: [])
        }
        let replacing: [(ComposeProject, ComposeProject)] = [
            (labelled("shop", nil, []), labelled("shop", "/w/shop", [])),
            (labelled("other", "/w/shop", []), labelled("shop", "/w/shop/", [])),
            (labelled("other", "/w/shop", ["/w/shop/compose.yaml"]), labelled("shop", "/w/shop", [])),
            (labelled("other", "/w/shop", ["/w/shop/custom.yaml"]), labelled("shop", "/w/shop", [])),
            (labelled("other", "/w/x", ["/w/shop/docker-compose.yml"]), labelled("shop", "/w/shop/", [])),
            (labelled("other", "/w/shop", []), labelled("shop", nil, [])),
        ]
        SharedAnswers.check(
            "docker", "compose-replaces",
            replacing.map { project, plan in
                SharedAnswers.Case(
                    [
                        "project": ["name": project.name, "workingDir": orNull(project.workingDir), "configFiles": project.configFiles],
                        "planned": ["name": plan.name, "workingDir": orNull(plan.workingDir)],
                    ], ComposeProjects.replaces(project, plan))
            })
    }

    func testTestcontainers() {
        let images = [
            "testcontainers/ryuk:0.14.0", "testcontainers/ryuk", "TestContainers/Ryuk:1", "mirror.example:5000/testcontainers/ryuk:0.5",
            "localhost:5000/testcontainers/ryuk", "testcontainers/ryuk@sha256:abc", "testcontainers/ryukx", "ryuk", "", "x/testcontainers/ryuk:1@sha256:0",
        ]
        SharedAnswers.check("docker", "ryuk-image", images.map { SharedAnswers.Case(["image": $0], Testcontainers.isRyukImage($0)) })
        let rows = Self.rows
        let (sessions, rest) = Testcontainers.sessions(rows)
        let networks = [
            #"{"Name":"tc-net","Id":"n1","Labels":{"org.testcontainers.sessionId":"3f2a9b1c-0000"}}"#,
            #"{"Name":"other","Id":"n2","Labels":{"org.testcontainers.session-id":"zzz"}}"#,
            #"{"Name":"bare","Id":"n3"}"#,
        ].compactMap { Self.decode(NetworkSummary.self, $0) }
        SharedAnswers.check(
            "docker", "testcontainers-sessions",
            [
                SharedAnswers.Case(
                    ["containers": Self.containers],
                    [
                        "sessions": sessions.map { session -> [String: Any] in
                            [
                                "id": session.id, "containers": session.containers.map(\.name), "members": session.members.map(\.name),
                                "reaper": orNull(session.reaper?.name), "lang": orNull(session.lang), "version": orNull(session.version),
                                "started": session.started, "running": session.running, "reused": session.reused, "shortID": session.shortID,
                                "subtitle": session.subtitle, "networks": Testcontainers.networks(of: session.id, in: networks).map(\.Name),
                            ]
                        },
                        "rest": rest.map(\.name),
                        "groups": rows.map { orNull(Testcontainers.groupID(of: $0)) },
                        "reused": rows.map { Testcontainers.isReused($0) },
                    ])
            ])
    }
}
