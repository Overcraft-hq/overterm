import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// The Docker page's smaller readers, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): what a compose project's files say
/// (`ComposeFacts`), an image older than its code (`ComposeStaleImage`), a
/// container saved as an image (`DockerCommit`), a volume's files through a
/// helper (`DockerVolumeFiles`) and a container's folders (`DockerFiles`).
/// Every input is made up.
final class DockerSmallReadersAnswerTests: XCTestCase {
    func testComposeFacts() {
        let projects: [(String, [String], [String]?)] = [
            ("shop", ["/w/shop/compose.yaml"], nil), ("shop", ["/w/shop/compose.yaml", "/w/shop/my override.yaml"], nil),
            ("api", ["/w/api/compose.yaml", "/gone/override.yaml"], ["/w/api/compose.yaml"]), ("empty", [], nil), ("given", ["/a.yaml"], []),
        ]
        SharedAnswers.check(
            "docker", "facts-arguments",
            projects.map { name, files, given in
                let project = ComposeProject(name: name, workingDir: nil, configFiles: files, services: [])
                return SharedAnswers.Case(
                    ["name": name, "configFiles": files, "files": given.map { $0 as Any } ?? NSNull()], ComposeFacts.arguments(project, files: given))
            })
        let configs = [
            #"{"name":"shop","services":{"web":{"image":"nginx","develop":{"watch":[{"path":"./src","action":"sync","target":"/app"}]}},"api":{"build":{"context":"/w/shop/api"}},"db":{"image":"postgres"}}}"#,
            #"{"name":"s","services":{"a":{"build":{"context":"https://github.com/acme/a.git#main"}},"b":{"build":{"context":"relative/b"}},"c":{"build":{"context":"/abs/c"},"develop":{"watch":[]}}}}"#,
            #"{"name":"s","services":{}}"#, "not json", "", #"{"services":"x"}"#,
            #"{"name":"w","services":{"z":{"image":"x","develop":{"watch":[{"path":"a","action":"rebuild"}]}},"y":{"build":{"context":"/y"},"develop":{"watch":[{"path":"b","action":"sync+restart","target":"/b"}]}}}}"#,
        ]
        SharedAnswers.check(
            "docker", "facts-config",
            configs.map { json in
                guard let config = try? ComposeConfig.parse(json) else { return SharedAnswers.Case(["output": json], NSNull()) }
                var contexts: [String: String] = [:]
                for service in config.services { if let context = service.buildContext, context.hasPrefix("/") { contexts[service.name] = context } }
                return SharedAnswers.Case(
                    ["output": json],
                    [
                        "watched": ComposeFacts.watched(fromConfig: json) ?? [], "built": config.services.filter { $0.buildContext != nil }.map(\.name),
                        "contexts": contexts,
                    ])
            })
        let lists = ["dev\ndebug\n", "", "  dev  \n\ndev\r\nprod", "b\na\nc\na"]
        SharedAnswers.check("docker", "facts-profiles", lists.map { SharedAnswers.Case(["output": $0], ComposeFacts.profiles(fromList: $0)) })
        let failures: [(Int32, String)] = [
            (1, "service \"web\" refers to undefined volume data: invalid compose project\n"), (-1, "env timed out after 15 s"), (127, "env: docker: No such file"),
            (126, ""), (14, #"time="2026-01-01" level=warning msg="version is obsolete"\#nvalidating /w/compose.yaml: services.web.ports must be a list"#),
            (1, ""), (2, String(repeating: "x", count: 250)), (0, "fine"),
        ]
        SharedAnswers.check(
            "docker", "facts-problem",
            failures.map { status, stderr in
                let error = GitError(arguments: ["compose"], status: status, stderr: stderr)
                return SharedAnswers.Case(
                    ["status": Int(status), "stderr": stderr], ["isTheFiles": ComposeFacts.isTheFiles(error), "problem": ComposeFacts.problem(error)])
            })
    }

    func testStaleImages() {
        let skips: [(String, Bool, [String])] = [
            ("/w/shop/api", true, []), ("/w/shop/api", false, []), ("/w/shop/api", false, ["/w/shop/api/src"]), ("/w/shop/api", false, ["/w/shop"]),
            ("/w/shop/api", false, ["/host_mnt/w/shop/api"]), ("/w/shop/api", false, ["/w/shop/apiary"]), ("/w/shop/api/", false, ["/w/shop/api"]),
            ("/w/shop/api", false, ["/var/lib/data", "/w/other"]),
        ]
        SharedAnswers.check(
            "docker", "stale-skipped",
            skips.map { context, watched, binds in
                SharedAnswers.Case(
                    ["context": context, "watched": watched, "bindSources": binds],
                    ComposeStaleImage.skipped(context: context, watched: watched, bindSources: binds))
            })
        let logs = ["1700000000\n1690000000\n", "", " 12 \nx\n-3\n", "1700000000"]
        SharedAnswers.check("docker", "stale-commit-times", logs.map { SharedAnswers.Case(["output": $0], ComposeStaleImage.commitTimes(fromLog: $0)) })
        let statuses = [
            " M api/main.go\n?? api/new.go\n", "R  api/old.go -> api/new name.go\n", "?? \"api/with space.go\"\n", "M\n", "", " D api/gone.go",
            "?? \"\"\n",
        ]
        SharedAnswers.check("docker", "stale-paths", statuses.map { SharedAnswers.Case(["output": $0], ComposeStaleImage.paths(fromStatus: $0)) })
        let counts: [([Int], [Int], Int)] = [([10, 20, 30], [25], 15), ([], [], 0), ([5], [Int.max], 10), ([10], [10], 10)]
        SharedAnswers.check(
            "docker", "stale-changes",
            counts.map { commits, dirty, created in
                SharedAnswers.Case(
                    ["commitTimes": commits, "dirtyTimes": dirty, "created": created],
                    ComposeStaleImage.changes(commitTimes: commits, dirtyTimes: dirty, created: created))
            })
        SharedAnswers.check(
            "docker", "stale-said",
            [0, 1, 3, 99, 100, 250, -1].map { SharedAnswers.Case(["service": "web", "changes": $0], orNull(ComposeStaleImage.said(service: "web", changes: $0))) })
    }

    func testCommits() {
        let names: [(String, String)] = [
            ("ot-shop-web-1", "2026-10-28T23:21"), ("My_App.Server", "2027-01-02T03:04"), ("---", "2026-10-28T00:00"), ("a..b__c", "2026-12-31T23:59"),
        ]
        SharedAnswers.check(
            "docker", "commit-name",
            names.map { name, local in
                let parts = local.split(whereSeparator: { "-T:".contains($0) }).compactMap { Int($0) }
                let date = Calendar.current.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2], hour: parts[3], minute: parts[4]))!
                return SharedAnswers.Case(["name": name, "local": local], DockerCommit.suggestedName(for: name, at: date))
            })
        let references = [
            "shop/web:1", "shop/web", "Shop/web:1", "Registry.Example.com/shop/web:1", "localhost:5000/web:dev", "web@sha256:abc", "web :1", "/web:1",
            "shop//web:1", "web:-bad", "web:" + String(repeating: "a", count: 129), "", "web:v1.2_3-rc", "Localhost/Web:1",
        ]
        SharedAnswers.check("docker", "commit-problem", references.map { SharedAnswers.Case(["reference": $0], orNull(DockerCommit.problem($0))) })
        let envs: [([String], [String])] = [
            (["PATH=/usr/bin", "DB_PASSWORD=hunter2", "API_TOKEN=", "GPG_KEY=abc", "DATABASE_URL=postgres://u:pw@db/x", "NOEQUALS"], ["GPG_KEY=abc", "PATH=/usr/bin"]),
            ([], []), (["SECRET_KEY=x", "SECRET_KEY=x"], []), (["A=1", "B_SECRET=2", "PASSWORD=3"], ["PASSWORD=3"]),
        ]
        SharedAnswers.check(
            "docker", "commit-secret-keys",
            envs.map { env, image in SharedAnswers.Case(["env": env, "imageEnv": image], DockerCommit.secretKeys(env: env, imageEnv: image)) })
        let labelSets: [[String: String]] = [
            ["com.docker.compose.project": "shop", "com.docker.compose.service": "web", "org.testcontainers.sessionId": "x", "maintainer": "me"], [:],
            ["org.testcontainers": "true", "app": "web"],
        ]
        SharedAnswers.check(
            "docker", "commit-changes",
            envs.flatMap { env, image in
                labelSets.map { labels in
                    SharedAnswers.Case(
                        ["env": env, "imageEnv": image, "labels": labels],
                        ["changes": DockerCommit.changes(env: env, imageEnv: image, labels: labels), "labels": DockerCommit.bookkeepingLabels(labels)])
                }
            })
        let commands: [([String], [String])] = [
            (["redis-server", "--requirepass", "hunter2"], []), (["postgres"], []), (["sh", "-c", "curl https://u:pw@x/y"], []),
            (["app", "--db", "s3cret-value"], ["s3cret-value"]), ([], ["x"]), (["run", "PASSWORD=abc"], []),
        ]
        SharedAnswers.check(
            "docker", "commit-holds-secret",
            commands.map { words, values in SharedAnswers.Case(["words": words, "values": values], DockerCommit.holdsSecret(words, values: values)) })
        let plans: [DockerCommit.Plan] = [
            DockerCommit.Plan(), DockerCommit.Plan(secrets: ["DB_PASSWORD"], labels: ["com.docker.compose.project"], volumes: ["/data"], running: true),
            DockerCommit.Plan(labels: ["org.testcontainers"], volumes: ["/a", "/b", "/c", "/d"], keeps: ["command", "health check"]),
            DockerCommit.Plan(secrets: ["A", "B"], labels: ["com.docker.compose.x", "org.testcontainers.y"], keeps: ["command"]),
        ]
        SharedAnswers.check(
            "docker", "commit-explanation",
            plans.map { plan in
                let input: [String: Any] = [
                    "secrets": plan.secrets, "labels": plan.labels, "volumes": plan.volumes, "keeps": plan.keeps, "running": plan.running,
                ]
                return SharedAnswers.Case(
                    input,
                    [
                        "explanation": DockerCommit.explanation(plan),
                        "note": DockerCommit.note(name: "web", repository: "shop/web", tag: "20261028-2321", id: "sha256:0123456789abcdef0123", plan: plan),
                    ])
            })
    }

    func testVolumeFiles() {
        let paths = ["/", "", "/conf/app.conf", "conf//app.conf", "/../../etc/passwd", "/./a/./b/", "/a/../b"]
        SharedAnswers.check("docker", "volume-helper-path", paths.map { SharedAnswers.Case(["path": $0], DockerVolumeFiles.helperPath($0)) })
        let messages = [
            "No such folder: /volume/x", "No such folder: /volume", "cp: can't stat '/volume/a b': No such file", "/volume/x and /volume", "/volumes/x",
            "(/volume)", "path=/volume/y", "/volume.bak", "/volume-2", "nothing", "/volume.", "\"/volume\"",
        ]
        SharedAnswers.check("docker", "volume-said", messages.map { SharedAnswers.Case(["message": $0], DockerVolumeFiles.said($0)) })
        let references = [
            "docker.io/library/busybox:1.36", "busybox", "nicolaka/netshoot", "index.docker.io/library/alpine:3", "library/debian@sha256:abc",
            "ghcr.io/acme/tool:1", "localhost:5000/x",
        ]
        SharedAnswers.check("docker", "volume-repository", references.map { SharedAnswers.Case(["reference": $0], DockerVolumeFiles.repository($0)) })
        let images = [
            #"{"Id":"sha256:big","RepoTags":["postgres:16"],"Created":1,"Size":400}"#, #"{"Id":"sha256:bb","RepoTags":["busybox:latest"],"Created":1,"Size":4}"#,
            #"{"Id":"sha256:alp","RepoTags":["docker.io/library/alpine:3.20"],"Created":1,"Size":8}"#,
            #"{"Id":"sha256:dangling","RepoTags":["<none>:<none>"],"Created":1,"Size":1}"#,
            #"{"Id":"sha256:distro","RepoTags":["gcr.io/distroless/static:nonroot"],"Created":1,"Size":2}"#,
            #"{"Id":"sha256:net","RepoTags":["nicolaka/netshoot:latest"],"Created":1,"Size":300}"#, #"{"Id":"sha256:small","RepoTags":["tiny:1"],"Created":1,"Size":3}"#,
        ]
        let containers = [#"{"Id":"c1","Names":["/db"],"Image":"postgres:16","ImageID":"sha256:big","State":"running","Status":"Up","Created":1}"#]
        let decodedImages = images.map { try! JSONDecoder().decode(ImageSummary.self, from: Data($0.utf8)) }
        let decodedContainers = containers.map { try! JSONDecoder().decode(ContainerSummary.self, from: Data($0.utf8)) }
        let asks: [(String, String?, Int, [String], [String])] = [
            ("nicolaka/netshoot:latest", nil, 3, images, containers), ("nicolaka/netshoot:latest", "sha256:net", 3, images, containers),
            ("nicolaka/netshoot:latest", nil, 10, images, containers), ("nicolaka/netshoot", "sha256:gone", 2, images, []),
            ("busybox", nil, 3, [], containers),
        ]
        SharedAnswers.check(
            "docker", "volume-shell-images",
            asks.map { debug, worked, limit, imageTexts, containerTexts in
                let chosen = decodedImages.filter { image in imageTexts.contains { $0.contains("\"\(image.Id)\"") } }
                let users = containerTexts.isEmpty ? [] : decodedContainers
                return SharedAnswers.Case(
                    ["images": imageTexts, "containers": containerTexts, "debugImage": debug, "worked": orNull(worked), "limit": limit],
                    DockerVolumeFiles.shellImages(chosen, debugImage: debug, mountedBy: users, worked: worked, limit: limit))
            })
    }

    func testFolders() {
        SharedAnswers.check("docker", "files-command", ["/", "/etc/nginx", "a b"].map { SharedAnswers.Case(["folder": $0], DockerFiles.command(listing: $0)) })
        let outputs = [
            "d\t-\tetc\nf\t12\tREADME\nl\t-\tlib\nf\t-\tunreadable\no\t-\tfifo\nd\t-\t.hidden\nf\t3\tfile10\nf\t3\tfile2\n", "", "x\t1\tbad kind\n",
            "f\t1\t\n", "f\t1\tname\twith\ttabs\n", "d\t-\tB\nd\t-\ta\nf\t1\tZ\nf\t1\tb\n", "f\tnope\tsized\nf\t-5\tneg\n", "f\t1\n",
        ]
        SharedAnswers.check(
            "docker", "files-parse",
            outputs.map { output in
                SharedAnswers.Case(
                    ["output": output], DockerFiles.parse(output).map { ["name": $0.name, "kind": $0.kind.rawValue, "size": orNull($0.size)] as [String: Any] })
            })
        let joins: [(String, String)] = [("/", "etc"), ("/etc", "nginx"), ("/etc/", "x")]
        SharedAnswers.check("docker", "files-join", joins.map { SharedAnswers.Case(["folder": $0.0, "name": $0.1], DockerFiles.join($0.0, $0.1)) })
        let paths = ["/", "", "/etc", "/etc/nginx", "/etc/nginx/", "etc", "//", "/a//b"]
        SharedAnswers.check(
            "docker", "files-path",
            paths.map { path in
                SharedAnswers.Case(["path": path], ["parent": DockerFiles.parent(path), "crumbs": DockerFiles.crumbs(path).map { [$0.name, $0.path] }])
            })
        let copies: [(String, String, String)] = [
            ("/etc/nginx/nginx.conf", "web", "Containers"), ("/../../x", "web", "Containers"), ("/", "a/b", "Containers"), ("/x", "..", "Volumes"),
            ("./a/../b", "pgdata", "Volumes"),
        ]
        SharedAnswers.check(
            "docker", "files-local-copy",
            copies.map { path, container, folder in
                SharedAnswers.Case(
                    ["path": path, "container": container, "folder": folder],
                    DockerFiles.localCopy(of: path, in: container, under: URL(fileURLWithPath: "/support"), folder: folder).path)
            })
    }
}
