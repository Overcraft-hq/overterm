import Foundation
import XCTest

@testable import OvertermCore
@testable import OvertermDocker

/// What Overterm reads of the Docker engine's answers, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): its log frames and JSON lines,
/// an image's name, a stats sample, published ports, sizes, platforms and
/// the list rows' own words. Every input is made up.
final class DockerAnswerTests: XCTestCase {
    private static func bytes(_ data: Data) -> [Int] { data.map { Int($0) } }

    private static func frame(_ stream: UInt8, _ text: String) -> [Int] {
        let body = Array(text.utf8)
        let length = body.count
        return [Int(stream), 0, 0, 0, length >> 24 & 0xFF, length >> 16 & 0xFF, length >> 8 & 0xFF, length & 0xFF] + body.map { Int($0) }
    }

    private static func chunk(_ chunk: DockerLogChunk) -> [String: Any] { ["stream": Int(chunk.stream.rawValue), "text": chunk.text] }

    func testLogFrames() {
        let two = Self.frame(1, "2026-01-01T00:00:00Z hello\n") + Self.frame(2, "oops\n")
        let cut = Self.frame(1, "a whole line\n")
        let inputs: [(Bool, [[Int]])] = [
            (true, [two]),
            (true, [Array(two[0..<5]), Array(two[5..<20]), Array(two[20...])]),
            (true, [Array(cut[0..<8])]),
            (true, [Array(cut.dropLast(3))]),
            (true, [Self.frame(0, "stdin?\n"), Self.frame(7, "unknown stream\n")]),
            (true, [Self.frame(1, "")]),
            (true, [[1, 0, 0, 0, 0, 0, 0, 2, 0xC3, 0x28]]),
            (true, [Self.frame(1, "caf\u{E9} \u{1F600}\n")]),
            (true, [[]]),
            (false, [Array("one\ntwo\nthr".utf8).map { Int($0) }, Array("ee\n".utf8).map { Int($0) }]),
            (false, [Array("no newline at all".utf8).map { Int($0) }]),
            (false, [[0x63, 0x61, 0x66, 0xC3], [0xA9, 0x0A]]),
            (false, [Array("a\r\nb\r\n".utf8).map { Int($0) }]),
            (false, [[]]),
            (false, [[0xFF, 0xFE, 0x0A, 0x41]]),
        ]
        SharedAnswers.check(
            "docker", "log-frames",
            inputs.map { framed, pieces in
                var demuxer = DockerLogDemuxer(framed: framed)
                let fed = pieces.map { piece in demuxer.feed(Data(piece.map { UInt8($0) })).map(Self.chunk) }
                return SharedAnswers.Case(["framed": framed, "pieces": pieces], ["fed": fed, "flushed": demuxer.flush().map(Self.chunk)])
            })
    }

    func testJSONLines() {
        let inputs: [[String]] = [
            ["{\"a\":1}\n{\"b\":2}\n"],
            ["{\"a\":", "1}\n{\"b\"", ":2}"],
            ["\n\n\n"],
            [""],
            ["one\r\ntwo\n"],
            ["no end"],
        ]
        SharedAnswers.check(
            "docker", "json-lines",
            inputs.map { pieces in
                var splitter = DockerLineSplitter()
                let fed = pieces.map { splitter.feed(Data($0.utf8)).map(Self.bytes) }
                return SharedAnswers.Case(["pieces": pieces], ["fed": fed, "finished": orNull(splitter.finish().map(Self.bytes))])
            })
    }

    func testImageReference() {
        let names = [
            "nginx", "nginx:1.27", "library/nginx", "docker.io/library/nginx:1.27", "index.docker.io/nginx", "bitnami/redis:7",
            "ghcr.io/acme/web:1.2", "localhost:5000/app", "localhost/app:dev", "Registry.Example/app", "registry.example.com:443/team/app/api:v1",
            "nginx@sha256:" + String(repeating: "a", count: 64), "nginx:1.27@sha256:" + String(repeating: "b", count: 64), "nginx@sha256:short",
            "", "-nginx", "ngi nx", "NGINX", "nginx:", ":tag", "a//b", "a/b/", "my_app", "my__app", "my-app", "my.app", "my-app-", "_app",
            "nginx:" + String(repeating: "t", count: 129), "nginx:" + String(repeating: "t", count: 128), "[::1]:5000/app", "a:b:c",
            String(repeating: "a", count: 513), "docker.io/" + String(repeating: "a", count: 250) + "/b", "foo/bar:tag/x", "sha256:abc",
            "repo@sha512:" + String(repeating: "c", count: 128), "caf\u{E9}",
        ]
        SharedAnswers.check(
            "docker", "image-reference",
            names.map { name in
                guard let reference = DockerImageReference(name) else { return SharedAnswers.Case(["name": name], NSNull()) }
                return SharedAnswers.Case(
                    ["name": name],
                    [
                        "domain": reference.domain, "path": reference.path, "tag": orNull(reference.tag), "digest": orNull(reference.digest),
                        "repository": reference.repository, "key": orNull(reference.key), "familiar": reference.familiar,
                    ])
            })
        let digests = [
            "nginx@sha256:" + String(repeating: "a", count: 64), "ghcr.io/acme/web@sha256:" + String(repeating: "f", count: 64),
            "sha256:" + String(repeating: "a", count: 64), "nginx:1.27", "@sha256:" + String(repeating: "a", count: 64), "",
        ]
        SharedAnswers.check(
            "docker", "image-digested",
            digests.map { text in
                let digested = DockerImageReference.digested(text)
                return SharedAnswers.Case(
                    ["text": text],
                    [
                        "digested": orNull(digested.map { ["repository": $0.repository, "digest": $0.digest] }),
                        "isDigest": DockerImageReference.isDigest(text),
                    ])
            })
    }

    private static let samples = [
        #"{"cpu_stats":{"cpu_usage":{"total_usage":2000},"system_cpu_usage":20000,"online_cpus":4},"precpu_stats":{"cpu_usage":{"total_usage":1000},"system_cpu_usage":10000},"memory_stats":{"usage":104857600,"limit":209715200,"stats":{"inactive_file":4857600}},"networks":{"eth0":{"rx_bytes":100,"tx_bytes":200},"eth1":{"rx_bytes":5,"tx_bytes":6}},"blkio_stats":{"io_service_bytes_recursive":[{"op":"Read","value":10},{"op":"write","value":20},{"op":"read","value":1},{"op":"Total","value":31}]},"pids_stats":{"current":7}}"#,
        #"{"cpu_stats":{"cpu_usage":{"total_usage":3000},"system_cpu_usage":3000},"precpu_stats":{},"memory_stats":{"usage":1000,"limit":1050,"stats":{"cache":10}}}"#,
        #"{"memory_stats":{"usage":100,"stats":{"total_inactive_file":500}}}"#,
        #"{"cpu_stats":{"cpu_usage":{"total_usage":10},"system_cpu_usage":30,"online_cpus":3}}"#,
        #"{"cpu_stats":{"cpu_usage":{"total_usage":10},"system_cpu_usage":10,"online_cpus":0},"precpu_stats":{"cpu_usage":{"total_usage":20},"system_cpu_usage":5}}"#,
        "{}",
        "[]",
        #"{"cpu_stats":{"online_cpus":"four"}}"#,
        "",
        #"{"read":"2026-01-01T00:00:00Z","memory_stats":{"usage":5000000000,"limit":8000000000}}"#,
        #"{"memory_stats":{"usage":7300000000,"limit":8000000000}}"#,
        #"{"cpu_stats":{"cpu_usage":{"total_usage":99960},"system_cpu_usage":100000,"online_cpus":1},"precpu_stats":{"cpu_usage":{"total_usage":0},"system_cpu_usage":0}}"#,
        #"{"cpu_stats":{"cpu_usage":{"total_usage":99940},"system_cpu_usage":100000,"online_cpus":1},"precpu_stats":{"cpu_usage":{"total_usage":0},"system_cpu_usage":0}}"#,
    ]

    private static func usage(_ usage: DockerUsage?) -> Any {
        guard let usage else { return NSNull() }
        return [
            "cpuPercent": String(format: "%.6f", usage.cpuPercent), "memoryBytes": usage.memoryBytes, "memoryLimit": usage.memoryLimit,
            "networkIn": usage.networkIn, "networkOut": usage.networkOut, "diskRead": usage.diskRead, "diskWrite": usage.diskWrite,
            "processes": usage.processes, "memoryPercent": String(format: "%.6f", usage.memoryPercent), "cpuLabel": usage.cpuLabel,
            "memoryLabel": english(usage.memoryLabel), "nearMemoryLimit": usage.nearMemoryLimit,
        ]
    }

    private static func sample(_ text: String) -> ContainerStatsSample? { try? JSONDecoder().decode(ContainerStatsSample.self, from: Data(text.utf8)) }

    func testUsage() {
        SharedAnswers.check(
            "docker", "usage",
            Self.samples.map { text in SharedAnswers.Case(["sample": text], Self.usage(Self.sample(text).map { DockerUsage($0) })) })
        let sums: [[String]] = [[], [Self.samples[0]], [Self.samples[0], Self.samples[1], Self.samples[9]]]
        SharedAnswers.check(
            "docker", "usage-sum",
            sums.map { texts in SharedAnswers.Case(["samples": texts], Self.usage(DockerUsage.sum(texts.compactMap(Self.sample).map { DockerUsage($0) }))) })
    }

    func testUsageReadings() {
        func read(_ total: Int, _ system: Int, cpus: Int = 2, memory: Int = 0) -> String {
            #"{"cpu_stats":{"cpu_usage":{"total_usage":\#(total)},"system_cpu_usage":\#(system),"online_cpus":\#(cpus)},"memory_stats":{"usage":\#(memory)}}"#
        }
        let runs: [[[String: Any]]] = [
            [["id": "a", "sample": read(100, 1000)], ["id": "a", "sample": read(200, 2000, memory: 5)], ["id": "a", "sample": read(250, 3000)]],
            [["id": "a", "sample": read(100, 1000)], ["id": "a", "sample": read(50, 2000)], ["id": "a", "sample": read(80, 3000)]],
            [["id": "a", "sample": read(100, 1000)], ["id": "a", "sample": read(150, 1000)]],
            [["id": "a", "sample": read(100, 1000)], ["id": "a", "sample": "{}"], ["id": "a", "sample": read(200, 2000)]],
            [
                ["id": "a", "sample": read(100, 1000)], ["id": "b", "sample": read(10, 1000)], ["keep": ["b"]], ["id": "a", "sample": read(200, 2000)],
                ["id": "b", "sample": read(20, 2000)],
            ],
            [["id": "a", "sample": read(100, 0)], ["id": "a", "sample": read(200, 2000)]],
        ]
        SharedAnswers.check(
            "docker", "usage-readings",
            runs.map { steps in
                var readings = DockerUsageReadings()
                let answers: [Any] = steps.map { step in
                    if let keep = step["keep"] as? [String] {
                        readings.keep(Set(keep))
                        return NSNull()
                    }
                    let id = step["id"] as! String
                    let usage = Self.sample(step["sample"] as! String).flatMap { readings.add($0, for: id) }
                    return ["usage": Self.usage(usage), "has": readings.has(id)]
                }
                return SharedAnswers.Case(["steps": steps], answers)
            })
    }

    func testPublishedPorts() {
        let inputs: [(String, String?)] = [
            (#"[{"IP":"0.0.0.0","PrivatePort":80,"PublicPort":8080,"Type":"tcp"},{"IP":"::","PrivatePort":80,"PublicPort":8080,"Type":"tcp"}]"#, nil),
            (#"[{"IP":"::1","PrivatePort":80,"PublicPort":8080,"Type":"tcp"},{"IP":"127.0.0.1","PrivatePort":80,"PublicPort":8080,"Type":"tcp"}]"#, nil),
            (#"[{"IP":"127.0.0.1","PrivatePort":80,"PublicPort":8080,"Type":"tcp"},{"IP":"::1","PrivatePort":80,"PublicPort":8080,"Type":"tcp"}]"#, nil),
            (#"[{"PrivatePort":5432,"Type":"tcp"},{"IP":"","PrivatePort":53,"PublicPort":5353,"Type":"udp"},{"PrivatePort":54,"PublicPort":5353,"Type":"tcp"}]"#, nil),
            (#"[{"IP":"0.0.0.0","PrivatePort":80,"PublicPort":9000,"Type":"tcp"},{"IP":"0.0.0.0","PrivatePort":81,"PublicPort":80,"Type":"tcp"}]"#, nil),
            (
                #"[{"IP":"127.0.0.1","PrivatePort":80,"PublicPort":8080,"Type":"tcp"},{"IP":"10.0.0.5","PrivatePort":81,"PublicPort":8081,"Type":"tcp"},{"PrivatePort":82,"PublicPort":8082,"Type":"tcp"}]"#,
                "build.example"
            ),
            (#"[{"IP":"fe80::1","PrivatePort":80,"PublicPort":8080,"Type":"tcp"}]"#, nil),
            ("[]", nil),
        ]
        SharedAnswers.check(
            "docker", "published-ports",
            inputs.map { ports, remote in
                let decoded = (try? JSONDecoder().decode([DockerPort].self, from: Data(ports.utf8))) ?? []
                let answer = PublishedPort.of(decoded, remoteHost: remote).map { port -> [String: Any] in
                    [
                        "hostPort": port.hostPort, "containerPort": port.containerPort, "proto": port.proto, "hostIP": orNull(port.hostIP),
                        "address": orNull(port.address), "url": orNull(port.url?.absoluteString), "label": port.label, "spoken": port.spoken,
                    ]
                }
                return SharedAnswers.Case(["ports": ports, "remoteHost": orNull(remote)], answer)
            })
    }

    func testBytes() {
        let counts = [
            0, 1, 2, 999, 1000, 1023, 1024, 1500, 1536, 9999, 10_000, 999_499, 999_500, 1_000_000, 1_048_576, 1_572_864, 12_345_678, 104_857_600,
            999_999_999, 1_000_000_000, 1_073_741_824, 1_610_612_736, 5_000_000_000, 7_300_000_000, 1_099_511_627_776, 1_500_000_000_000,
            -1, -1500, Int(Int32.max), 1_125_899_906_842_624, 2_000_000_000_000_000,
        ]
        var cases: [SharedAnswers.Case] = []
        for memory in [false, true] {
            for count in counts {
                cases.append(SharedAnswers.Case(["count": count, "memory": memory], english(DockerBytes.string(count, memory: memory))))
            }
        }
        SharedAnswers.check("docker", "bytes", cases)
    }

    private static func platform(_ platform: DockerPlatform?) -> Any {
        guard let platform else { return NSNull() }
        return ["os": platform.os, "architecture": platform.architecture, "variant": orNull(platform.variant), "description": platform.description, "short": platform.short]
    }

    func testPlatforms() {
        let images: [(String?, String?, String?)] = [
            ("linux", "arm64", "v8"), ("linux", "arm", "v7"), ("linux", "amd64", "v3"), ("", "AMD64", ""), (nil, "arm", nil), ("Windows", "amd64", nil),
            ("linux", "", "v7"), ("linux", nil, nil), ("linux", "386", "x"), ("linux", "ARM", "V6"),
        ]
        SharedAnswers.check(
            "docker", "platform-image",
            images.map { os, architecture, variant in
                SharedAnswers.Case(
                    ["os": orNull(os), "architecture": orNull(architecture), "variant": orNull(variant)],
                    Self.platform(DockerPlatform(os: os, architecture: architecture, variant: variant)))
            })
        let engines: [(String?, String?)] = [
            ("aarch64", "linux"), ("arm64", "linux"), ("x86_64", "linux"), ("AMD64", "linux"), ("armv7l", "linux"), ("armv6", "linux"), ("i686", "linux"),
            ("i386", "linux"), ("riscv64", "linux"), ("", "linux"), (nil, "linux"), ("x86_64", nil), ("x86_64", ""), ("x86_64", "Windows"),
        ]
        SharedAnswers.check(
            "docker", "platform-engine",
            engines.map { machine, os in
                SharedAnswers.Case(["machine": orNull(machine), "os": orNull(os)], Self.platform(DockerPlatform(engine: machine, os: os)))
            })
    }

    private static let containers = [
        #"{"Id":"0123456789abcdef","Names":["/web-1"],"Image":"nginx:1.27","ImageID":"sha256:aaaa","Created":1,"State":"running","Status":"Up 2 minutes (healthy)","Labels":{"com.docker.compose.project":"shop","com.docker.compose.service":"web","com.docker.compose.project.working_dir":"/w/shop"}}"#,
        #"{"Id":"fedcba9876543210ff","Names":[],"Image":"sha256:bbbb","ImageID":"sha256:bbbb","Created":2,"State":"exited","Status":"Exited (137) 3 hours ago","Labels":{"com.docker.compose.project":"shop","com.docker.compose.service":"migrate","com.docker.compose.oneoff":"True"}}"#,
        #"{"Id":"abc","Names":["//db/"],"Image":"postgres","Created":3,"State":"weird","Status":"Up (health: starting)","Health":{"Status":"none"},"Labels":{"com.docker.compose.project":"","overterm.helper":"1"}}"#,
        #"{"Id":"abc2","Names":["/db"],"Image":"postgres","Created":3,"State":"exited","Status":"Exited (x) now","Health":{"Status":"unhealthy","FailingStreak":3},"NetworkSettings":{"Networks":{"zeta":{},"alpha":{"IPAddress":"172.0.0.2"}}}}"#,
        #"{"Id":"abc3","Names":["/p"],"Image":"redis","Created":3,"State":"paused","Status":"Up 1 second (Paused)","Health":{"Status":""}}"#,
        #"{"Id":"abc4","Names":["/r"],"Image":"redis","Created":3,"State":"restarting","Status":"Restarting (1) 2 seconds ago (unhealthy)"}"#,
        #"{"Id":"abc5","Names":["/e"],"Image":"redis","Created":3,"State":"exited","Status":"Exited (0) 2 seconds ago"}"#,
        #"{"Id":"abc6","Names":["/c"],"Image":"redis","Created":3,"State":"created","Status":"Created"}"#,
        #"{"Id":"x","Names":["/x"],"Image":"y","Created":"soon","State":"running","Status":""}"#,
        #"{"Names":["/x"]}"#,
    ]

    private static func summary(_ text: String) -> ContainerSummary? { try? JSONDecoder().decode(ContainerSummary.self, from: Data(text.utf8)) }

    func testContainerRows() {
        SharedAnswers.check(
            "docker", "container-rows",
            Self.containers.map { text in
                guard let row = Self.summary(text) else { return SharedAnswers.Case(["container": text], NSNull()) }
                return SharedAnswers.Case(
                    ["container": text],
                    [
                        "name": row.name, "shortID": row.shortID, "state": row.state.rawValue, "isUp": row.state.isUp, "hasStats": row.state.hasStats,
                        "health": orNull(row.health), "exitCode": orNull(row.exitCode), "composeProject": orNull(row.composeProject),
                        "composeService": orNull(row.composeService), "composeWorkingDir": orNull(row.composeWorkingDir), "isOneOff": row.isOneOff,
                        "isHelper": row.isHelper, "imageMovedOn": row.imageMovedOn, "networkNames": row.networkNames,
                        "listsImageByID": DockerClient.listsImageByID(row),
                        "nameToPull": orNull(DockerPlatform.nameToPull(row)),
                        "nameToPullWithReference": orNull(DockerPlatform.nameToPull(row, reference: "nginx:1.27")),
                    ])
            })
    }

    func testEmulation() {
        let pairs: [(DockerPlatform?, DockerPlatform?)] = [
            (DockerPlatform(architecture: "amd64"), DockerPlatform(architecture: "arm64")),
            (DockerPlatform(architecture: "arm", variant: "v7"), DockerPlatform(architecture: "amd64")),
            (DockerPlatform(architecture: "386"), DockerPlatform(architecture: "amd64")),
            (DockerPlatform(architecture: "amd64"), DockerPlatform(architecture: "amd64")),
            (DockerPlatform(architecture: "amd64", os: "windows"), DockerPlatform(architecture: "arm64")),
            (nil, DockerPlatform(architecture: "arm64")),
        ]
        var cases: [SharedAnswers.Case] = []
        for (image, engine) in pairs {
            let emulation = DockerEmulation(image: image, engine: engine)
            for (index, text) in Self.containers.enumerated() {
                guard let row = Self.summary(text) else { continue }
                for built in [true, false, nil] as [Bool?] {
                    if emulation == nil, index > 0 || built != true { continue }
                    let input: [String: Any] = [
                        "image": orNull(image.map { $0.description }), "engine": orNull(engine.map { $0.description }), "container": text,
                        "built": orNull(built),
                    ]
                    guard let emulation else {
                        cases.append(SharedAnswers.Case(input, NSNull()))
                        continue
                    }
                    cases.append(
                        SharedAnswers.Case(
                            input,
                            [
                                "title": emulation.title, "summary": emulation.summary, "advice": emulation.advice(for: row, built: built),
                                "imageAdvice": emulation.imageAdvice, "verbTitle": emulation.verbTitle(for: row, built: built),
                                "imageVerbTitle": emulation.imageVerbTitle, "help": emulation.help, "isService": DockerEmulation.isService(row),
                            ]))
                }
            }
        }
        SharedAnswers.check("docker", "emulation", cases)
    }

    func testOtherRows() {
        let images = [
            #"{"Id":"sha256:0123456789abcdef0123","RepoTags":["nginx:1.27","<none>:<none>"],"Created":1,"Size":100}"#,
            #"{"Id":"sha256:ff","RepoTags":["<none>:<none>"],"Created":1,"Size":100}"#,
            #"{"Id":"plainid0123456789","Created":1,"Size":100,"Containers":-1}"#,
            #"{"Id":"x","Created":1}"#,
        ]
        SharedAnswers.check(
            "docker", "image-rows",
            images.map { text in
                guard let row = try? JSONDecoder().decode(ImageSummary.self, from: Data(text.utf8)) else { return SharedAnswers.Case(["image": text], NSNull()) }
                return SharedAnswers.Case(["image": text], ["shortID": row.shortID, "tags": row.tags, "isDangling": row.isDangling])
            })
        let hash = String(repeating: "ab12", count: 16)
        let volumes = [
            #"{"Name":"shop_data","Driver":"local","Mountpoint":"/var/lib/docker/volumes/shop_data/_data","Labels":{"com.docker.compose.project":"shop"}}"#,
            #"{"Name":"\#(hash)","Driver":"local","Mountpoint":"/m"}"#,
            #"{"Name":"\#(hash)z","Driver":"local","Mountpoint":"/m"}"#,
            #"{"Name":"anon-but-named","Driver":"local","Mountpoint":"/m","Labels":{"com.docker.volume.anonymous":""}}"#,
            #"{"Name":"x","Driver":"local"}"#,
        ]
        SharedAnswers.check(
            "docker", "volume-rows",
            volumes.map { text in
                guard let row = try? JSONDecoder().decode(VolumeSummary.self, from: Data(text.utf8)) else { return SharedAnswers.Case(["volume": text], NSNull()) }
                return SharedAnswers.Case(
                    ["volume": text], ["composeProject": orNull(row.composeProject), "isAnonymous": row.isAnonymous, "shortName": row.shortName])
            })
        let networks = [
            #"{"Name":"bridge","Id":"n1","IPAM":{"Config":[{"Subnet":"172.17.0.0/16"},{"Subnet":"fd00::/64"}]}}"#,
            #"{"Name":"shop_default","Id":"n2","IPAM":{"Config":[]}}"#,
            #"{"Name":"none","Id":"n3"}"#,
            #"{"Id":"n4"}"#,
        ]
        SharedAnswers.check(
            "docker", "network-rows",
            networks.map { text in
                guard let row = try? JSONDecoder().decode(NetworkSummary.self, from: Data(text.utf8)) else { return SharedAnswers.Case(["network": text], NSNull()) }
                return SharedAnswers.Case(["network": text], ["subnet": orNull(row.subnet), "isBuiltIn": row.isBuiltIn])
            })
        let events = [
            #"{"Type":"container","Action":"health_status: healthy","Actor":{"ID":"abc","Attributes":{"name":"web"}},"time":1}"#,
            #"{"Type":"container","Action":"exec_start: sh -c true","Actor":{"ID":"abc"}}"#,
            #"{"Type":"image","Action":"pull","Actor":{"ID":"nginx"}}"#,
            #"{"Type":"container","Action":"","Actor":{"ID":"abc"}}"#,
            #"{"Type":"container","Action":" stop ","Actor":{"ID":"abc"}}"#,
            #"{"Type":"container","Action":"stop"}"#,
        ]
        SharedAnswers.check(
            "docker", "events",
            events.map { text in
                guard let event = try? JSONDecoder().decode(DockerEvent.self, from: Data(text.utf8)) else { return SharedAnswers.Case(["event": text], NSNull()) }
                return SharedAnswers.Case(
                    ["event": text],
                    ["verb": event.verb, "listed": DockerEvent.listed.contains(event.verb), "typeRead": DockerEvent.types.contains(event.Type)])
            })
        let infos = [
            #"{"DriverStatus":[["driver-type","io.containerd.snapshotter.v1"]]}"#,
            #"{"DriverStatus":[["Backing Filesystem","extfs"]],"Architecture":"aarch64","OSType":"linux"}"#,
            "{}",
        ]
        SharedAnswers.check(
            "docker", "engine-info",
            infos.map { text in
                let info = try? JSONDecoder().decode(EngineInfo.self, from: Data(text.utf8))
                return SharedAnswers.Case(
                    ["info": text],
                    [
                        "containerdStore": orNull(info?.containerdStore),
                        "platform": Self.platform(DockerPlatform(engine: info?.Architecture, os: info?.OSType)),
                    ])
            })
    }
}

/// A value, or JSON's null for none: any optional, whatever its type.
func orNull(_ value: Any?) -> Any { value ?? NSNull() }

/// A number as English writes it, whatever this Mac's locale (Turkish writes
/// `1,6 MB` and `1.000 bytes`): the files are the same on every machine.
func english(_ text: String) -> String {
    let decimal = Locale.current.decimalSeparator ?? "."
    let grouping = Locale.current.groupingSeparator ?? ","
    guard decimal != "." || grouping != "," else { return text }
    return text.replacingOccurrences(of: grouping, with: "\u{0}").replacingOccurrences(of: decimal, with: ".")
        .replacingOccurrences(of: "\u{0}", with: ",")
}
