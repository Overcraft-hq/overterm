import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// What Overterm reads of the engine's archives and of buildx, for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md): the tar a file browser
/// writes and reads, a build's records, its detail, and BuildKit's progress
/// folded as its plain printer folds it. Every input is made up.
final class DockerReadersAnswerTests: XCTestCase {
    private static func hex(_ data: Data) -> String { data.map { String(format: "%02x", $0) }.joined() }

    private static func data(_ hex: String) -> Data {
        var out = Data()
        var at = hex.startIndex
        while at < hex.endIndex {
            let next = hex.index(at, offsetBy: 2)
            out.append(UInt8(hex[at..<next], radix: 16)!)
            at = next
        }
        return out
    }

    private static func seconds(_ value: Double) -> String { String(format: "%.6f", value) }

    private static let longFolder = String(repeating: "f", count: 120)
    private static let longName = longFolder + "/" + String(repeating: "n", count: 90)

    func testArchives() {
        let cases: [(String, String, Int, Double, Int, Int)] = [
            ("hello.txt", "hello\n", 0o644, 1_700_000_000, 0, 0), ("empty", "", 0o600, 0, 1000, 1000), ("a/b/c.sh", "#!/bin/sh\n", 0o755, -5, 0, 0),
            (Self.longName, "x", 0o644, 1e12, 0, 0), (String(repeating: "z", count: 101), "x", 0o644, 0, 0, 0), ("caf\u{E9}.txt", "\u{E9}", 0o644, 1, 0, 0),
            (String(repeating: "p/", count: 80) + "file", "x", 0o644, 0, 0, 0),
        ]
        SharedAnswers.check(
            "docker", "tar-archive",
            cases.map { name, text, mode, modified, uid, gid in
                let archive = DockerTar.archive(
                    name: name, data: Data(text.utf8), mode: mode, modified: Date(timeIntervalSince1970: modified), uid: uid, gid: gid)
                return SharedAnswers.Case(
                    ["name": name, "data": text, "mode": mode, "modified": modified, "uid": uid, "gid": gid], orNull(archive.map(Self.hex)))
            })
        let names = [
            "short", String(repeating: "a", count: 100), Self.longName, String(repeating: "a", count: 101), String(repeating: "d/", count: 78) + "x",
            String(repeating: "d", count: 156) + "/x", "a/" + String(repeating: "b", count: 100), "a/" + String(repeating: "b", count: 99) + "/",
        ]
        SharedAnswers.check(
            "docker", "tar-split",
            names.map { name in SharedAnswers.Case(["name": name], orNull(DockerTar.split(name).map { [$0.prefix, $0.name] })) })
    }

    func testPlanItems() {
        let items: [(String, String, String?, Int)] = [
            ("site/", "directory", nil, 0), ("site/index.html", "file", nil, 700), ("site/link", "symlink", "index.html", 0),
            ("site/far", "symlink", String(repeating: "../", count: 40) + "x", 0), (Self.longName, "file", nil, 1),
            (String(repeating: "q", count: 300), "directory", nil, 0), ("huge", "file", nil, DockerTar.maximumSize + 1),
        ]
        SharedAnswers.check(
            "docker", "tar-headers",
            items.map { name, kind, target, size in
                let itemKind: DockerTar.Plan.Item.Kind =
                    switch kind {
                    case "directory": .directory
                    case "symlink": .symlink(target ?? "")
                    default: .file(URL(fileURLWithPath: "/nowhere"))
                    }
                let item = DockerTar.Plan.Item(name: name, kind: itemKind, size: size, mode: kind == "directory" ? 0o755 : 0o644)
                return SharedAnswers.Case(
                    ["name": name, "kind": kind, "target": orNull(target), "size": size],
                    ["headers": orNull(DockerTar.headers(for: item).map(Self.hex)), "length": DockerTar.length(of: item)])
            })
        let links: [(String, String)] = [
            ("../x", "a"), ("../x", "d/a"), ("../../x", "d/a"), ("/etc/passwd", "a"), ("./x", "a"), ("x/../../y", "d/a"), ("a/./../b", "./c"), ("", "a"),
        ]
        SharedAnswers.check(
            "docker", "tar-escapes", links.map { SharedAnswers.Case(["target": $0.0, "name": $0.1], DockerTar.escapes($0.0, from: $0.1)) })
        SharedAnswers.check(
            "docker", "tar-summary", [[], ["site"], ["index.html", "site"], ["a", "b", "c"]].map { SharedAnswers.Case(["names": $0], DockerTar.Plan.summary($0)) })
    }

    private static func pax(_ records: [(String, String)]) -> Data {
        var out = Data()
        for (key, value) in records {
            let body = " \(key)=\(value)\n"
            var length = body.utf8.count + 1
            while "\(length)".utf8.count + body.utf8.count != length { length += 1 }
            out += Data(("\(length)" + body).utf8)
        }
        return out
    }

    private static func rawEntry(_ type: Character, name: String, body: Data) -> Data {
        var out = DockerTar.header(name: name, size: body.count, mode: 0o644, modified: Date(timeIntervalSince1970: 0), type: type)!
        out += body
        out += Data(count: DockerTar.padding(body.count))
        return out
    }

    /// Archives as the engine sends them, in hex: what the reader is fed.
    private static var archives: [String] {
        let one = DockerTar.archive(name: "etc/hosts", data: Data("127.0.0.1 localhost\n".utf8), modified: Date(timeIntervalSince1970: 1_700_000_000))!
        let folder =
            DockerTar.headers(for: .init(name: "app/", kind: .directory, mode: 0o755))! + DockerTar.headers(for: .init(name: "app/link", kind: .symlink("../x")))!
            + rawEntry("0", name: "app/data.bin", body: Data((0..<700).map { UInt8($0 % 256) })) + Data(count: 1024)
        let long =
            DockerTar.headers(for: .init(name: longName, kind: .file(URL(fileURLWithPath: "/x")), size: 3))! + Data("abc".utf8)
            + Data(count: DockerTar.padding(3)) + Data(count: 1024)
        let paxed =
            rawEntry("x", name: "PaxHeaders/x", body: pax([("path", "very/long/pax/name.txt"), ("linkpath", "t"), ("size", "4")]))
            + rawEntry("0", name: "short", body: Data("data".utf8)) + rawEntry("g", name: "global", body: pax([("comment", "hi")]))
            + rawEntry("1", name: "hard", body: Data()) + rawEntry("3", name: "dev", body: Data()) + Data(count: 1024)
        var base256 = rawEntry("0", name: "big", body: Data("12".utf8))
        // The size field in base-256: 0x80, then 2 big-endian; the checksum is not read.
        base256.replaceSubrange(124..<136, with: [0x80] + [UInt8](repeating: 0, count: 10) + [2])
        let cut = DockerTar.archive(name: "cut.txt", data: Data(repeating: 65, count: 600), modified: Date(timeIntervalSince1970: 0))!.prefix(700)
        return [Self.hex(one), Self.hex(folder), Self.hex(long), Self.hex(paxed), Self.hex(base256 + Data(count: 1024)), Self.hex(cut), "", Self.hex(Data(count: 512))]
    }

    private static func header(_ header: DockerTar.Reader.Header) -> [String: Any] {
        [
            "name": header.name, "kind": "\(header.kind)", "size": header.size, "mode": header.mode, "modified": Int(header.modified.timeIntervalSince1970),
            "linkTarget": header.linkTarget, "uid": header.uid, "gid": header.gid,
        ]
    }

    func testReading() {
        var cases: [SharedAnswers.Case] = []
        for archive in Self.archives {
            for piece in [0, 1, 100, 513] {
                let bytes = Self.data(archive)
                var reader = DockerTar.Reader()
                var events: [Any] = []
                let size = piece == 0 ? max(bytes.count, 1) : piece
                var at = 0
                repeat {
                    let chunk = bytes.subdata(in: at..<min(at + size, bytes.count))
                    for event in reader.feed(chunk) {
                        switch event {
                        case .entry(let entry): events.append(["entry": Self.header(entry)])
                        case .data(let data): events.append(["data": Self.hex(data)])
                        case .end: events.append("end")
                        }
                    }
                    at += size
                } while at < bytes.count
                // Data pieces depend on how it was fed: joined, as one file's bytes.
                var joined: [Any] = []
                for event in events {
                    if let data = (event as? [String: Any])?["data"] as? String, let last = (joined.last as? [String: Any])?["data"] as? String {
                        joined[joined.count - 1] = ["data": last + data]
                    } else {
                        joined.append(event)
                    }
                }
                cases.append(
                    SharedAnswers.Case(
                        ["archive": archive, "piece": piece], ["events": joined, "finished": reader.finished, "atBoundary": reader.atBoundary]))
            }
        }
        SharedAnswers.check("docker", "tar-reader", cases)
        SharedAnswers.check(
            "docker", "tar-entries",
            Self.archives.map { archive in
                SharedAnswers.Case(
                    ["archive": archive],
                    DockerTar.entries(of: Self.data(archive)).map { entry -> [String: Any] in
                        [
                            "name": entry.name, "kind": "\(entry.kind)", "size": entry.size, "mode": entry.mode,
                            "modified": Int(entry.modified.timeIntervalSince1970), "linkTarget": entry.linkTarget, "data": Self.hex(entry.data),
                            "uid": entry.uid, "gid": entry.gid,
                        ]
                    })
            })
        let paxes = [
            Self.hex(Self.pax([("path", "a/b"), ("size", "12")])), Self.hex(Data("5 x=\n".utf8)), Self.hex(Data("99 path=x\n".utf8)),
            Self.hex(Data("abc".utf8)), Self.hex(Data("12 noequals\n".utf8)), "",
        ]
        SharedAnswers.check("docker", "tar-pax", paxes.map { SharedAnswers.Case(["records": $0], DockerTar.paxRecords(Self.data($0))) })
        let stats = [
            Data(#"{"name":"hosts","size":174,"mode":420,"mtime":"2026-01-01T00:00:00Z","linkTarget":""}"#.utf8).base64EncodedString(),
            Data(#"{"name":"etc","size":4096,"mode":2147484141,"mtime":"x","linkTarget":""}"#.utf8).base64EncodedString(),
            Data(#"{"name":"l","size":4,"mode":134218239,"mtime":"x","linkTarget":"/x"}"#.utf8).base64EncodedString(),
            "not base64!", Data("{}".utf8).base64EncodedString(), "", "e30",
        ]
        SharedAnswers.check(
            "docker", "tar-path-stat",
            stats.map { header in
                SharedAnswers.Case(
                    ["header": header],
                    orNull(
                        DockerTar.pathStat(header).map {
                            [
                                "name": $0.name, "size": $0.size, "mode": Int($0.mode), "mtime": $0.mtime, "linkTarget": $0.linkTarget,
                                "isDirectory": $0.isDirectory, "isSymlink": $0.isSymlink,
                            ]
                        }))
            })
    }

    func testBuildRecords() {
        let outputs = [
            [
                #"{"ref":"default/default/abc123","name":"web","status":"Completed","created_at":"2026-10-28T10:00:00.123456789Z","completed_at":"2026-10-28T10:02:14.5Z","total_steps":11,"cached_steps":2,"completed_steps":11}"#,
                #"{"ref":"default/default/run1","name":"api","status":"Running","created_at":"2026-10-28T09:00:00Z"}"#,
                #"{"ref":"b/n/err","status":"Error","created_at":"2026-10-28T11:00:00Z","completed_at":"2026-10-28T11:00:06.9Z","total_steps":"x"}"#,
                "not json", #"{"name":"no ref"}"#, "",
            ].joined(separator: "\n"),
            "", #"{"ref":"only","created_at":"bad","completed_at":"2026-10-28T11:00:06+02:00"}"#,
        ]
        let now = Date(timeIntervalSince1970: 1_793_181_600)  // 2026-10-28T10:00:00Z
        SharedAnswers.check(
            "docker", "build-records",
            outputs.map { output in
                SharedAnswers.Case(
                    ["output": output],
                    DockerBuildRecord.parse(output).map { record -> [String: Any] in
                        [
                            "ref": record.ref, "name": record.name, "status": record.status, "createdAt": record.createdAt,
                            "completedAt": orNull(record.completedAt), "totalSteps": record.totalSteps, "cachedSteps": record.cachedSteps,
                            "completedSteps": record.completedSteps, "shortRef": record.shortRef, "failed": record.failed, "running": record.running,
                            "duration": orNull(record.duration.map(Self.seconds)), "elapsed": Self.seconds(record.elapsed(now: now)),
                        ]
                    })
            })
        SharedAnswers.check(
            "docker", "build-duration", [0, 6.94, 59.96, 60, 134.5, 3725].map { SharedAnswers.Case(["seconds": $0], DockerBuildRecord.duration($0)) })
    }

    private static func detail(_ detail: DockerBuildDetail?) -> Any {
        guard let detail else { return NSNull() }
        return [
            "context": orNull(detail.context), "dockerfile": orNull(detail.dockerfile), "buildArgs": detail.buildArgs.map { [$0.key, $0.value] },
            "repository": orNull(detail.repository), "revision": orNull(detail.revision), "error": orNull(detail.error), "status": orNull(detail.status),
            "errorStep": orNull(detail.errorStep), "errorSource": orNull(detail.errorSource), "secrets": detail.secrets, "platforms": detail.platforms,
        ]
    }

    func testBuildDetails() {
        let source = Data("FROM alpine\n>>> RUN echo npm-made-up-token > .npmrc\n".utf8).base64EncodedString()
        let jsons = [
            #"{"Context":"/w/shop","Dockerfile":"web/Dockerfile","BuildArgs":[{"Name":"NPM_TOKEN","Value":"npm-made-up-token"},{"Name":"MODE","Value":"prod"},{"Name":"DB_URL","Value":"postgres://u:pw-made-up@db/x"},{"Value":"no name"}],"VCSRepository":"https://example.com/acme/shop.git","VCSRevision":"abc123","Status":"failed","Error":{"Message":"process \"/bin/sh -c echo npm-made-up-token\" did not complete","Name":"[web 3/6] RUN echo npm-made-up-token > .npmrc","Sources":"\#(source)"},"Platform":["linux/amd64","linux/arm64"]}"#,
            #"{"Context":"https://example.com/x.git","Error":"plain error","Platform":"linux/arm64","Status":"completed"}"#,
            "{}", "[]", "not json", #"{"Error":{"Sources":"not base64!"}}"#,
        ]
        SharedAnswers.check("docker", "build-detail", jsons.map { SharedAnswers.Case(["output": $0], Self.detail(DockerBuildDetail.parse($0))) })
        let plains = [
            [
                "Context:\t\t/w/shop", "Dockerfile:\tDockerfile", "VCS Repository:\thttps://example.com/acme/shop.git", "VCS Revision:\tabc123",
                "Started:\t2026-10-28 10:00:00", "Duration:\t6.9s", "Build Steps:\t11/11 (2 cached)", "Platform:\tlinux/amd64, linux/arm64 ,",
                "", "BUILD ARG\tVALUE", "NPM_TOKEN\tnpm-made-up-token", "MODE   \t  prod", "LONELY", "", "Error:\tUnknown process \"npm-made-up-token\" failed",
            ].joined(separator: "\n"),
            "Started:\t2026-10-28\r\nDuration:\t1m 2s (running)\r\n", "Build Steps:\t3/3\nStatus:\tCanceled\n", "Nothing: here\nat all", "",
            "Duration:\t5s\nKey\twith:\ttab\nError:\tsingle",
        ]
        SharedAnswers.check("docker", "build-detail-plain", plains.map { SharedAnswers.Case(["output": $0], Self.detail(DockerBuildDetail.parsePlain($0))) })
    }

    private static func state(_ state: DockerBuildProgress.Step.State) -> String { "\(state)" }

    private static func progress(_ progress: DockerBuildProgress, now: Date) -> [String: Any] {
        let until = progress.lastSeen ?? now
        let summary = progress.summary
        return [
            "steps": progress.steps.map { step -> [String: Any] in
                [
                    "digest": step.digest, "number": step.number, "name": step.name, "cached": step.cached, "error": orNull(step.error),
                    "state": Self.state(progress.state(of: step)), "isInternal": step.isInternal, "duration": Self.seconds(step.duration(until: until)),
                    "merged": step.merged.map { [Self.seconds($0.start.timeIntervalSince1970), orNull($0.stop.map { Self.seconds($0.timeIntervalSince1970) })] },
                    "statuses": step.statuses.map(\.plain), "log": step.log.map { [$0.offsetText, $0.text, $0.stderr] }, "logBytes": step.logBytes,
                    "clipped": step.clipped, "warnings": step.warnings.map(\.short),
                    "lastOutput": orNull(step.lastOutput.map { Self.seconds($0.timeIntervalSince1970) }),
                ]
            },
            "warnings": progress.warnings.map { warning -> [String: Any] in
                [
                    "short": warning.short, "detail": warning.detail, "url": orNull(warning.url), "file": orNull(warning.file), "line": orNull(warning.line),
                    "source": orNull(warning.source), "step": orNull(warning.step),
                ]
            },
            "said": progress.said, "ended": progress.ended, "lost": progress.lost,
            "lastSeen": orNull(progress.lastSeen.map { Self.seconds($0.timeIntervalSince1970) }),
            "failedStep": orNull(progress.failedStep?.number), "automaticStep": orNull(progress.automaticStep?.number),
            "summary": [
                "steps": summary.steps, "running": summary.running, "done": summary.done, "cached": summary.cached, "failed": summary.failed,
                "canceled": summary.canceled, "unknown": summary.unknown,
                "started": orNull(summary.started.map { Self.seconds($0.timeIntervalSince1970) }),
                "finished": orNull(summary.finished.map { Self.seconds($0.timeIntervalSince1970) }),
            ],
            "elapsed": orNull(progress.elapsed(now: now).map(Self.seconds)), "plain": progress.plainText(),
            "redacted": progress.plainText(redacting: ["npm-secret", "made-up"]),
        ]
    }

    func testBuildProgress() throws {
        let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Fixtures")
        func lines(_ name: String) throws -> [String] {
            try String(contentsOf: fixtures.appendingPathComponent(name), encoding: .utf8).split(separator: "\n").map(String.init)
        }
        let built = try lines("buildkit-rawjson-built.jsonl")
        let failed = try lines("buildkit-rawjson-failed.jsonl")
        let chunk = Data((String(repeating: "x", count: 63) + "\n").utf8)
        let noisy = Array(repeating: chunk, count: 8).reduce(Data(), +).base64EncodedString()
        let made: [String] = [
            #"{"vertexes":[{"digest":"sha256:a","name":"RUN noisy","started":"2026-10-28T10:00:00Z"}]}"#,
            #"{"logs":[{"vertex":"sha256:a","stream":1,"data":"\#(noisy)","timestamp":"2026-10-28T10:00:01.5Z"}]}"#,
            #"{"logs":[{"vertex":"sha256:a","stream":2,"data":"\#(Data("half ".utf8).base64EncodedString())","timestamp":"2026-10-28T10:00:02Z"}]}"#,
            #"{"logs":[{"vertex":"sha256:a","stream":1,"data":"\#(Data("line\n\u{1B}[31mred\u{1B}[0m 10%\r50%\r100%\nend".utf8).base64EncodedString())","timestamp":"2026-10-28T10:00:15Z"}]}"#,
            #"{"vertexes":[{"digest":"sha256:b","name":"[internal] waiting"}]}"#,
            #"{"statuses":[{"id":"layer","vertex":"sha256:b","current":1203,"total":3640000,"started":"2026-10-28T10:00:00Z","timestamp":"2026-10-28T10:00:00.4Z"}]}"#,
            #"{"warnings":[{"vertex":"sha256:b","level":1,"short":"\#(Data("JSONArgsRecommended".utf8).base64EncodedString())","detail":["\#(Data("Use JSON".utf8).base64EncodedString())"],"url":"https://docs.example/x","sourceInfo":{"filename":"Dockerfile","data":"\#(Data("FROM a\nCMD x\n".utf8).base64EncodedString())"},"range":[{"start":{"line":2,"character":0}}]}]}"#,
            #"{"warnings":[{"vertex":"sha256:a","short":"\#(Data("JSONArgsRecommended".utf8).base64EncodedString())","sourceInfo":{"filename":"Dockerfile"},"range":[{"start":{"line":2}}]}]}"#,
            #"{"vertexes":[{"digest":"sha256:b","name":"[internal] waiting","started":"2026-10-28T10:00:20Z","completed":"0001-01-01T00:00:00Z"}]}"#,
            #"{"statuses":[{"id":"x","vertex":"sha256:b","current":0,"timestamp":"0001-01-01T00:00:00Z"}]}"#,
            "ERROR: something buildx said", "   ", #"{"vertexes":[{"name":"no digest"}]}"#, #"{"vertexes":[{"digest":"sha256:c","error":"failed: context canceled"}]}"#,
            #"{"vertexes":[{"digest":"sha256:d","started":"bad time"}]}"#,
        ]
        let now = Date(timeIntervalSince1970: 1_793_181_700)
        var cases: [SharedAnswers.Case] = []
        for (name, lines) in [("built", built), ("failed", failed), ("made", made)] {
            for (ending, limit) in [("end", 2 << 20), ("open", 2 << 20), ("lose", 1024)] {
                var progress = DockerBuildProgress(logLimit: limit)
                for line in lines { progress.add(line) }
                if ending == "end" { progress.end() }
                if ending == "lose" { progress.lose() }
                cases.append(SharedAnswers.Case(["lines": lines, "ending": ending, "logLimit": limit, "name": name], Self.progress(progress, now: now)))
            }
        }
        SharedAnswers.check("docker", "build-progress", cases)
        let counts: [Int64] = [0, 214, 999, 1000, 1203, 3_640_000, 999_999_999, 1_000_000_000_000_000_000, Int64.max]
        SharedAnswers.check("docker", "build-bytes", counts.map { SharedAnswers.Case(["count": $0], DockerBuildProgress.bytes($0)) })
        let stamps = [
            "2026-10-28T10:00:00Z", "2026-10-28T10:00:00.01Z", "2026-10-28T10:00:00.123456789Z", "2026-10-28T12:00:00.5+02:00", "0001-01-01T00:00:00Z",
            "2026-10-28 10:00:00", "", "2026-10-28T10:00:00.Z",
        ]
        SharedAnswers.check(
            "docker", "build-time",
            stamps.map { stamp in SharedAnswers.Case(["stamp": stamp], orNull(DockerSolveStatus.date(stamp).map { Self.seconds($0.timeIntervalSince1970) })) })
    }
}
