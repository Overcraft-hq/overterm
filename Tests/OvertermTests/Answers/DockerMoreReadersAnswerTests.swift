import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// More of the Docker page's readers, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): what a registry says a tag names now
/// (`DockerRegistryDigest`, `DockerImageUpdateState`,
/// `DockerImageUpdateFailure`, `DockerProjectUpdates`), Apple's `container`
/// read from its JSON (`AppleContainers`, `AppleContainerCommands`) and the
/// pure parts of an agent's brief (`DockerAgentText`). Every input is made
/// up.
final class DockerMoreReadersAnswerTests: XCTestCase {
    private static let index = """
        Name:      docker.io/library/nginx:1.27
        MediaType: application/vnd.oci.image.index.v1+json
        Digest:    sha256:aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111

        Manifests:
          Name:        docker.io/library/nginx:1.27@sha256:bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222
          MediaType:   application/vnd.oci.image.manifest.v1+json
          Platform:    linux/amd64

          Name:        docker.io/library/nginx:1.27@sha256:cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333cccc3333
          Platform:    linux/arm64
        """

    private static func digest(_ digest: DockerRegistryDigest?) -> Any {
        guard let digest else { return NSNull() }
        return ["digest": digest.digest, "mediaType": orNull(digest.mediaType), "manifests": digest.manifests]
    }

    func testRegistryDigests() {
        let outputs = [
            Self.index, "Name: x\nDigest: sha256:dddd4444dddd4444dddd4444dddd4444dddd4444dddd4444dddd4444dddd4444\n", "", "Digest: not-a-digest\n",
            "  Digest: sha256:eeee5555eeee5555eeee5555eeee5555eeee5555eeee5555eeee5555eeee5555\n",
            "Digest: sha256:ffff6666ffff6666ffff6666ffff6666ffff6666ffff6666ffff6666ffff6666\nDigest: sha256:1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111aaaa\nMediaType:\n",
        ]
        SharedAnswers.check("docker", "registry-digest", outputs.map { SharedAnswers.Case(["output": $0], Self.digest(DockerRegistryDigest.parse($0))) })

        let remote = DockerRegistryDigest.parse(Self.index)!
        let a = remote.digest
        let child = remote.manifests[1]
        let other = "sha256:9999000099990000999900009999000099990000999900009999000099990000"
        let checks: [(Set<String>?, String?, Bool, Bool, Bool, Bool)] = [
            (nil, nil, false, false, true, false), ([a], nil, true, false, true, false), ([], nil, false, false, true, false), ([a], nil, false, false, true, false),
            ([a], "remote", false, false, true, false), ([child], "remote", false, false, true, false), ([other], "remote", false, false, true, false),
            ([other], "remote", false, false, false, false), ([other], "failure", false, false, true, false), ([other], "failure", false, false, false, true),
            ([other], "failure", false, false, true, true), ([other], "empty", false, false, true, false),
        ]
        SharedAnswers.check(
            "docker", "update-state",
            checks.map { local, check, checking, _, known, absent in
                let made: DockerImageCheck? =
                    switch check {
                    case "remote": DockerImageCheck(reference: "nginx:1.27", remote: remote, at: Date(timeIntervalSince1970: 0))
                    case "failure": DockerImageCheck(reference: "nginx:1.27", failure: "Docker Hub has no such tag.", absent: absent, at: Date(timeIntervalSince1970: 0))
                    case "empty": DockerImageCheck(reference: "nginx:1.27", at: Date(timeIntervalSince1970: 0))
                    default: nil
                    }
                let state = DockerImageUpdateState.of(local: local, check: made, checking: checking, known: known)
                let said: String =
                    switch state {
                    case .local: "local"
                    case .unchecked: "unchecked"
                    case .checking: "checking"
                    case .current: "current"
                    case .available: "available"
                    case .differs: "differs"
                    case .notInRegistry(let why): "notInRegistry: " + why
                    case .failed(let why): "failed: " + why
                    }
                return SharedAnswers.Case(
                    [
                        "local": local.map { Array($0).sorted() as Any } ?? NSNull(), "check": orNull(check), "checking": checking, "known": known,
                        "absent": absent,
                    ], said)
            })

        let failures: [(String, String, String)] = [
            ("docker: 'buildx' is not a docker command.", "nginx:1.27", "docker.io"),
            ("ERROR: error getting credentials - err: exec: \"docker-credential-desktop\": executable file not found in $PATH, out: ``\nnot found", "nginx", "docker.io"),
            ("ERROR: error getting credentials - err: exit status 1", "nginx", "docker.io"),
            ("ERROR: ghcr.io/acme/web:1: name unknown", "ghcr.io/acme/web:1", "ghcr.io"),
            ("ERROR: docker.io/library/nginx:9.9: not found", "nginx:9.9", "docker.io"),
            ("ERROR: toomanyrequests: You have reached your pull rate limit", "nginx", "docker.io"),
            ("ERROR: 429 Too Many Requests", "quay.io/x/y", "quay.io"),
            ("ERROR: failed to authorize: failed to fetch anonymous token: 401 Unauthorized", "ghcr.io/acme/private:1", "ghcr.io"),
            ("ERROR: 403 Forbidden", "registry.example.com/x:1", "registry.example.com"),
            ("ERROR: dial tcp: lookup registry.example.com: no such host", "registry.example.com/x:1", "registry.example.com"),
            ("ERROR: something odd happened\nmore", "x:1", "docker.io"), ("", "x:1", "docker.io"),
            ("ERROR: " + String(repeating: "z", count: 230), "x:1", "docker.io"),
            ("ERROR: jenkins/jenkins:2.401.3 failed with 401", "jenkins/jenkins:2.401.3", "docker.io"),
            ("ERROR: GET https://registry-1.docker.io/v2/library/nginx/manifests/404-tag: 404", "nginx:404-tag", "docker.io"),
            ("ERROR: sha256:aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111 timed out", "x:1", "docker.io"),
        ]
        SharedAnswers.check(
            "docker", "update-failure",
            failures.map { stderr, reference, registry in
                let failure = DockerImageUpdateFailure.of(stderr, reference: reference, registry: registry)
                let kind: String =
                    switch failure {
                    case .noBuildx: "noBuildx"
                    case .absent: "absent"
                    case .unreachable: "unreachable"
                    case .reason: "reason"
                    case .cancelled: "cancelled"
                    }
                return SharedAnswers.Case(
                    ["stderr": stderr, "reference": reference, "registry": registry],
                    ["kind": kind, "words": orNull(failure.words), "scrubbed": DockerImageUpdateFailure.scrub(stderr, reference: reference)])
            })

        typealias Entry = DockerProjectUpdates.Entry
        let summaries: [DockerProjectUpdates] = [
            DockerProjectUpdates(), DockerProjectUpdates(current: [Entry(service: "web", reference: "nginx")], checkedAt: Date(timeIntervalSince1970: 0)),
            DockerProjectUpdates(available: [Entry(service: "web", reference: "nginx:1"), Entry(service: "db", reference: "postgres:16")], checkedAt: Date()),
            DockerProjectUpdates(current: [Entry(service: "a", reference: "a")], recreate: ["web"]),
            DockerProjectUpdates(current: [Entry(service: "a", reference: "a")], recreate: ["web", "db", "cache"]),
            DockerProjectUpdates(failed: [Entry(service: "api", reference: "ghcr.io/acme/api", reason: "ghcr.io didn't answer.")], differs: [Entry(service: "b", reference: "b:1")]),
            DockerProjectUpdates(failed: [Entry(service: "api", reference: "x")]),
        ]
        SharedAnswers.check(
            "docker", "project-updates",
            summaries.map { summary in
                let entries = { (list: [Entry]) in list.map { [$0.service, $0.reference, orNull($0.reason)] } }
                return SharedAnswers.Case(
                    [
                        "available": entries(summary.available), "current": entries(summary.current), "failed": entries(summary.failed),
                        "differs": entries(summary.differs), "recreate": summary.recreate, "checked": summary.checkedAt != nil,
                    ], orNull(summary.line { _ in "5 min ago" }))
            })
    }

    private static func when(_ date: Date?) -> Any { date.map { $0.timeIntervalSince1970 } ?? NSNull() }

    func testAppleContainers() {
        let lists = [
            #"[{"configuration":{"id":"web","image":{"reference":"docker.io/library/nginx:alpine"},"initProcess":{"executable":"/docker-entrypoint.sh","arguments":["nginx","--password","hunter2"],"environment":["PATH=/usr/bin","DB_PASSWORD=hunter2","NOEQUALS"],"workingDirectory":"/app"},"publishedPorts":[{"hostAddress":"127.0.0.1","hostPort":8080,"containerPort":80,"proto":"tcp"},{"hostPort":"8000","containerPort":8000,"count":3,"proto":"udp"},{"hostPort":1}],"mounts":[{"source":"/Users/x/site","destination":"/usr/share/nginx/html"},{"destination":"/tmp"},{"source":"/a"}],"labels":{"app":"web","n":3,"o":{"value":"v"}},"platform":{"os":"linux","architecture":"arm64","variant":"v8"},"resources":{"cpus":4,"memoryInBytes":1073741824},"creationDate":"2026-10-28T10:00:00Z"},"status":{"state":"running","networks":[{"network":"default","hostname":"web","ipv4Address":"192.168.64.3/24"}],"startedDate":"2026-10-28T10:00:01.5Z"}}]"#,
            #"[{"configuration":{"id":"old","image":{"reference":"alpine"},"resources":{"memoryInBytes":-5,"cpus":"2"},"creationDate":783000000},"status":"stopped","networks":[{"network":"n","address":"10.0.0.2"}],"startedDate":783000001}]"#,
            #"[{"id":"top","configuration":{},"status":"weird"},{"configuration":{"id":""}},{"status":"running"},5,"x"]"#, "", "  \n", "not json", "{}",
        ]
        SharedAnswers.check(
            "docker", "apple-containers",
            lists.map { text in
                SharedAnswers.Case(
                    ["output": text],
                    AppleContainers.containers(from: Data(text.utf8)).map { c in
                        [
                            "id": c.id, "image": c.image, "state": c.state.rawValue, "isUp": c.state.isUp, "command": c.command, "environment": c.environment,
                            "workingDirectory": orNull(c.workingDirectory),
                            "ports": c.ports.map {
                                [
                                    "hostAddress": $0.hostAddress, "hostPort": $0.hostPort, "containerPort": $0.containerPort, "proto": $0.proto, "count": $0.count,
                                    "label": $0.label, "url": orNull($0.url?.absoluteString),
                                ] as [String: Any]
                            },
                            "networks": c.networks.map { ["name": $0.name, "hostname": orNull($0.hostname), "address": orNull($0.address)] },
                            "mounts": c.mounts.map { [$0.source, $0.destination] }, "labels": c.labels, "platform": orNull(c.platform), "cpus": orNull(c.cpus),
                            "memoryBytes": orNull(c.memoryBytes.map { Int($0) }), "created": Self.when(c.created), "started": Self.when(c.started),
                            "address": orNull(c.address),
                        ] as [String: Any]
                    })
            })
        let images = [
            #"[{"id":"abc","configuration":{"name":"docker.io/library/alpine:3.20","creationDate":"2026-01-01T00:00:00.25Z"},"descriptor":{"digest":"sha256:abc","size":100},"variants":[{"platform":{"os":"linux","architecture":"arm64"},"size":10},{"platform":{"os":"unknown","architecture":"unknown"},"size":5},{"platform":{"os":"linux","architecture":"arm","variant":"v7"}}]}]"#,
            #"[{"reference":"ghcr.io/acme/web:1","descriptor":{"digest":"sha256:def","size":"42"}},{"configuration":{"reference":"x"}},{"configuration":{}},{"configuration":{"name":""}}]"#,
            #"[{"configuration":{"name":"docker.io/nicolaka/netshoot:latest","descriptor":{"digest":"sha256:999"}}}]"#,
        ]
        SharedAnswers.check(
            "docker", "apple-images",
            images.map { text in
                SharedAnswers.Case(
                    ["output": text],
                    AppleContainers.images(from: Data(text.utf8)).map { i in
                        [
                            "id": i.id, "digestID": i.digestID, "reference": i.reference, "digest": orNull(i.digest), "size": orNull(i.size.map { Int($0) }),
                            "platforms": i.platforms, "created": Self.when(i.created), "shortName": i.shortName,
                        ] as [String: Any]
                    })
            })
        let volumes = [
            #"[{"configuration":{"name":"pgdata","driver":"local","format":"ext4","source":"/Users/x/vol.img","sizeInBytes":549755813888,"labels":{"a":"b"},"createdAt":"2026-02-02T02:02:02Z"}}]"#,
            #"[{"name":"flat","sizeInBytes":-1,"creationDate":800000000},{"id":"byid"},{"driver":"x"}]"#,
        ]
        SharedAnswers.check(
            "docker", "apple-volumes",
            volumes.map { text in
                SharedAnswers.Case(
                    ["output": text],
                    AppleContainers.volumes(from: Data(text.utf8)).map { v in
                        [
                            "name": v.name, "driver": orNull(v.driver), "format": orNull(v.format), "source": orNull(v.source),
                            "sizeBytes": orNull(v.sizeBytes.map { Int($0) }), "labels": v.labels, "created": Self.when(v.created),
                        ] as [String: Any]
                    })
            })
        let statuses = [
            #"{"status":"running","server":{"version":"0.5.0"}}"#, #"{"status":"running"}"#, #"{"status":"stopped"}"#, "Error: XPC connection error\n",
            "", #"{"status":3}"#, String(repeating: "y", count: 400),
        ]
        SharedAnswers.check(
            "docker", "apple-service",
            statuses.map { text in
                let said: Any =
                    switch AppleContainers.service(from: Data(text.utf8)) {
                    case .running(let version): ["running": orNull(version)]
                    case .stopped: "stopped"
                    case .unreadable(let words): ["unreadable": words]
                    }
                return SharedAnswers.Case(["output": text], said)
            })
        let references = ["docker.io/library/nginx:alpine", "docker.io/acme/web:1", "ghcr.io/acme/web:1", "docker.io/library/", "nginx"]
        SharedAnswers.check("docker", "apple-short-reference", references.map { SharedAnswers.Case(["reference": $0], AppleContainers.shortReference($0)) })
        let tool = URL(fileURLWithPath: "/usr/local/bin/container")
        SharedAnswers.check(
            "docker", "apple-commands",
            [
                SharedAnswers.Case(
                    ["id": "web 1", "reference": "docker.io/library/nginx:alpine", "tool": tool.path],
                    [
                        "status": AppleContainerCommands.status, "list": AppleContainerCommands.list, "images": AppleContainerCommands.images,
                        "volumes": AppleContainerCommands.volumes, "start": AppleContainerCommands.start("web 1"), "stop": AppleContainerCommands.stop("web 1"),
                        "kill": AppleContainerCommands.kill("web 1"), "delete": AppleContainerCommands.delete("web 1"),
                        "deleteImage": AppleContainerCommands.deleteImage("docker.io/library/nginx:alpine"),
                        "deleteVolume": AppleContainerCommands.deleteVolume("web 1"), "prune": AppleContainerCommands.prune,
                        "pruneImages": AppleContainerCommands.pruneImages, "pruneVolumes": AppleContainerCommands.pruneVolumes,
                        "shell": AppleContainerCommands.shell(tool, in: "web 1"), "followLogs": AppleContainerCommands.followLogs(tool, of: "web 1"),
                        "run": AppleContainerCommands.run(tool, image: "docker.io/library/nginx:alpine"),
                        "pull": AppleContainerCommands.pull(tool, image: "docker.io/library/nginx:alpine"),
                        "startService": AppleContainerCommands.startService(tool), "stopService": AppleContainerCommands.stopService(tool),
                    ])
            ])
    }

    func testAgentText() {
        let codes: [(Int, Bool)] = [
            (0, false), (1, false), (126, false), (127, false), (137, false), (137, true), (139, false), (143, false), (130, false), (160, false), (128, false), (159, false), (191, false),
        ]
        SharedAnswers.check(
            "docker", "brief-exit",
            codes.map { SharedAnswers.Case(["code": $0.0, "outOfMemory": $0.1], orNull(DockerAgentText.exitMeaning($0.0, outOfMemory: $0.1))) })
        let containers = [
            #"{"Id":"c1","Names":["/shop-postgres-1"],"Image":"postgres:16","State":"running","Status":"Up","Created":1,"Labels":{"com.docker.compose.project":"shop","com.docker.compose.service":"postgres"}}"#,
            #"{"Id":"c2","Names":["/x"],"Image":"registry:5000/team/api:1.2@sha256:abc","State":"exited","Status":"Exited","Created":1}"#,
            #"{"Id":"c3","Names":[],"Image":"sha256:deadbeef","State":"exited","Status":"Exited","Created":1}"#,
        ]
        SharedAnswers.check(
            "docker", "brief-names",
            containers.flatMap { text in
                [nil, "ghcr.io/acme/web:2"].map { image in
                    let container = try! JSONDecoder().decode(ContainerSummary.self, from: Data(text.utf8))
                    return SharedAnswers.Case(["container": text, "image": orNull(image)], Array(DockerAgentText.names(of: container, image: image)).sorted())
                }
            })
        SharedAnswers.check(
            "docker", "brief-duration",
            [30_000_000_000, 1_500_000_000, 120_000_000_000, 90_000_000_000, 0, 250_000_000, 3_600_000_000_000].map {
                SharedAnswers.Case(["nanoseconds": $0], DockerAgentText.duration($0))
            })
        let cuts: [(String, Int)] = [("hello", 10), ("hello", 3), ("héllo", 2), ("👍🏽ok", 4), ("👍🏽ok", 8), ("", 0), ("abc", 0)]
        SharedAnswers.check("docker", "brief-cut", cuts.map { SharedAnswers.Case(["text": $0.0, "bytes": $0.1], DockerAgentText.cut($0.0, bytes: $0.1)) })
        let env: [(key: String, value: String)] = [("POSTGRES_PASSWORD", "hunter2-long"), ("POSTGRES_USER", "app"), ("PGPASS", "postgres")]
        let logs: [[String]] = [
            ["starting", "connecting with hunter2-long", "postgres://app:pw@db:5432/x ready", "{\"level\":\"error\",\"msg\":\"boom\",\"code\":3}"], [],
            [String(repeating: "x", count: 13_000)], (0..<400).map { "line \($0) " + String(repeating: "y", count: 40) },
        ]
        SharedAnswers.check(
            "docker", "brief-logs",
            logs.map { raw in
                let lines = raw.map { LogLine.parse($0, stream: .stdout, timestamps: false) }
                let said = DockerAgentText.logs(lines, env: env, keeping: ["postgres", "shop"])
                return SharedAnswers.Case(
                    ["lines": raw, "env": env.map { [$0.key, $0.value] }, "keeping": ["postgres", "shop"]],
                    said.map { ["count": $0.count, "text": $0.text] as Any } ?? NSNull())
            })
        let configs = [
            #"{"services":{"db":{"image":"postgres:16","environment":["POSTGRES_PASSWORD=hunter2-long","POSTGRES_USER=app","REF=${SECRET}","DATABASE_URL=postgres://u:pw@h/x"],"command":["postgres","--password","s3cr3t"],"healthcheck":{"test":["CMD","pg_isready","-U","app"]},"build":{"args":["NPM_TOKEN=abc","MODE=prod"]},"x-secret-token":"literal","api_key":"${KEY}","password":12345,"labels":{"url":"https://u:pw@x/y"}}}}"#,
            #"{"services":{"web":{"image":"nginx","command":"nginx -g daemon off; --token abc"}}}"#, #"{"services":{}}"#, "nope",
            #"{"services":{"db":{"image":"y","environment":{"PASSWORD":"plain","USER":"u"}}}}"#,
        ]
        SharedAnswers.check(
            "docker", "brief-service",
            configs.flatMap { json in
                ["db", "web"].map { name in
                    SharedAnswers.Case(
                        ["name": name, "config": json, "env": env.map { [$0.key, $0.value] }],
                        orNull(DockerAgentText.service(name, inConfig: Data(json.utf8), env: env, keeping: ["postgres"])))
                }
            })
    }
}
