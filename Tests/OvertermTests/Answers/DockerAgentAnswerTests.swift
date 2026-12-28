import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

private let labels =
    #""com.docker.compose.project":"shop","com.docker.compose.project.config_files":"/w/shop/compose.yaml","com.docker.compose.project.working_dir":"/w/shop""#

private let worker =
    #"{"Id":"worker-1","Names":["/shop-worker-1"],"Image":"node:22","State":"exited","Status":"Exited (137) 3 seconds ago","Created":2,"Labels":{"#
    + labels + #","com.docker.compose.service":"worker","com.docker.compose.depends_on":"db:service_started:false"}}"#
private let db =
    #"{"Id":"db-1","Names":["/shop-db-1"],"Image":"postgres:16","State":"running","Status":"Up 2 minutes (healthy)","Created":1,"Ports":[{"IP":"0.0.0.0","PrivatePort":5432,"PublicPort":5433,"Type":"tcp"},{"IP":"::","PrivatePort":5432,"PublicPort":5433,"Type":"tcp"}],"Labels":{"#
    + labels + #","com.docker.compose.service":"db"}}"#
private let oneOff =
    #"{"Id":"run-1","Names":["/shop-worker-run-1"],"Image":"node:22","State":"exited","Status":"Exited (0) 1 hour ago","Created":3,"Labels":{"#
    + labels + #","com.docker.compose.service":"worker","com.docker.compose.oneoff":"True"}}"#
private let loose =
    #"{"Id":"cache-1","Names":["/cache"],"Image":"redis:7","State":"running","Status":"Up 1 hour (unhealthy)","Created":1,"Ports":[{"IP":"127.0.0.1","PrivatePort":6379,"PublicPort":6379,"Type":"tcp"},{"PrivatePort":9000,"PublicPort":9000,"Type":"udp"}]}"#
private let restarting =
    #"{"Id":"r-1","Names":["/loop"],"Image":"alpine","State":"restarting","Status":"Restarting (1) 5 seconds ago","Created":1}"#
private let restartingBare =
    #"{"Id":"r-2","Names":["/loop2"],"Image":"alpine","State":"restarting","Status":"Restarting","Created":1}"#
private let created =
    #"{"Id":"n-1","Names":["/new"],"Image":"alpine","State":"created","Status":"Created","Created":1,"Labels":{"com.docker.compose.project.config_files":"/w/a/compose.yaml,/w/a/compose.override.yaml","com.docker.compose.project.working_dir":"/w/a"}}"#
private let dead = #"{"Id":"d-1","Names":["/gone"],"Image":"alpine","State":"dead","Status":"Dead","Created":1}"#
private let paused =
    #"{"Id":"p-1","Names":["/held"],"Image":"alpine","State":"paused","Status":"Up 1 hour (Paused)","Created":1}"#
private let fine =
    #"{"Id":"f-1","Names":["/done"],"Image":"alpine","State":"exited","Status":"Exited (0) 3 seconds ago","Created":1,"Health":{"Status":"unhealthy","FailingStreak":2}}"#
private let staleHealth =
    #"{"Id":"s-1","Names":["/stale"],"Image":"alpine","State":"exited","Status":"Exited (1) 3 seconds ago (unhealthy)","Created":1}"#
private let oddExit =
    #"{"Id":"o-1","Names":["/odd"],"Image":"alpine","State":"exited","Status":"Exited","Created":1}"#
private let compose =
    #"{"Id":"c-1","Names":["/shop-api-1"],"Image":"node:22","State":"running","Status":"Up 1 minute","Created":1,"Labels":{"com.docker.compose.project":"web","com.docker.compose.service":"api"}}"#

private let workerDetail =
    #"{"Id":"worker-1","Name":"/shop-worker-1","RestartCount":3,"State":{"Status":"exited","OOMKilled":true,"ExitCode":137,"FinishedAt":"2026-10-29T10:00:00Z","Error":"","Health":{"Status":"unhealthy","FailingStreak":3,"Log":[{"ExitCode":1,"Output":"curl: token s3cr3t-value refused\n"}]}},"Config":{"Image":"node:22","Env":["API_TOKEN=s3cr3t-value","DATABASE_URL=postgres://app:hunter2@db/app","PORT=80","EMPTY"],"Cmd":["node","server.js","--password","pw-on-line"],"Entrypoint":["/entry.sh"],"WorkingDir":"/app","User":"node","ExposedPorts":{"3000/tcp":{},"9229/tcp":{}},"Healthcheck":{"Test":["CMD-SHELL","curl -f http://u:pw@localhost:3000/"],"Interval":30000000000,"Timeout":5000000000,"Retries":3,"StartPeriod":1500000000}},"HostConfig":{"Memory":268435456,"RestartPolicy":{"Name":"on-failure","MaximumRetryCount":5},"PortBindings":{"3000/tcp":[{"HostIp":"","HostPort":"3000"}],"9229/tcp":[{"HostIp":"127.0.0.1","HostPort":""}],"53/udp":[{"HostIp":"0.0.0.0","HostPort":"5353"}],"81/tcp":null}},"Mounts":[{"Type":"bind","Source":"/w/shop","Destination":"/app","RW":false},{"Type":"volume","Name":"data","Source":"/var/lib/docker/volumes/data","Destination":"/data","RW":true}],"NetworkSettings":{"Networks":{"shop_default":{"IPAddress":"172.18.0.3"},"other":{"IPAddress":""}}}}"#
private let dbDetail =
    #"{"Id":"db-1","Name":"/shop-db-1","State":{"Status":"running","ExitCode":0,"Health":{"Status":"healthy","FailingStreak":0}},"Config":{"Image":"postgres:16","Env":["POSTGRES_PASSWORD=postgres","POSTGRES_USER=app"],"Cmd":["postgres"],"ExposedPorts":{"5432/tcp":{}},"Healthcheck":{"Test":["NONE"]}},"HostConfig":{"Memory":0,"RestartPolicy":{"Name":"no"}}}"#
private let looseDetail =
    #"{"Id":"cache-1","Name":"/cache","State":{"Status":"running","Health":{"Status":"unhealthy","FailingStreak":1,"Log":[{"Output":""}]}},"Config":{"Image":"","ExposedPorts":{"6379/tcp":{},"8080/tcp":{}},"Healthcheck":{"Test":["CMD","redis-cli","ping"],"Interval":60000000000,"Retries":1}},"HostConfig":{"PublishAllPorts":true,"RestartPolicy":{"Name":"always"}}}"#
private let restartingDetail =
    #"{"Id":"r-1","Name":"/loop","RestartCount":12,"State":{"Status":"restarting","ExitCode":2,"FinishedAt":"0001-01-01T00:00:00Z"},"Config":{"Image":"alpine","Cmd":[]}}"#
private let restartingBareDetail =
    #"{"Id":"r-2","Name":"/loop2","State":{"Status":"restarting","ExitCode":4},"Config":{}}"#
private let createdDetail =
    #"{"Id":"n-1","Name":"/new","State":{"Status":"created","Error":"  Bind for 0.0.0.0:3000 failed: port is already allocated\n"},"Config":{"Image":"alpine","Env":["SECRET_KEY=abcdef123456"]},"HostConfig":{"PortBindings":{"3000/tcp":[{"HostIp":"","HostPort":"3000"}]}}}"#
private let deadDetail = #"{"Id":"d-1","Name":"/gone","State":{"Status":"dead","ExitCode":255},"Config":{}}"#
private let oomUnlimited =
    #"{"Id":"worker-1","Name":"/shop-worker-1","State":{"Status":"exited","OOMKilled":true,"ExitCode":137},"Config":{"Image":"node:22"}}"#
private let otherDetail = #"{"Id":"someone-else","Name":"/x","State":{"Status":"exited","OOMKilled":true,"ExitCode":9},"Config":{}}"#
private let manyEnv =
    "{\"Id\":\"p-1\",\"Name\":\"/held\",\"State\":{\"Status\":\"paused\",\"Health\":{\"Status\":\"starting\",\"FailingStreak\":1}},\"Config\":{\"Env\":["
    + (0..<55).map { "\"VAR_\($0)=value \($0)\"" }.joined(separator: ",") + "]}}"
private let oddDetail = #"{"Id":"o-1","Name":"/odd","State":{"Status":"exited","ExitCode":3},"Config":{}}"#

/// What an agent is told about a container, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): what is wrong with it
/// (`DockerAttention.trouble`, its detail and question), whose checkout a
/// project run in a folder is (`DockerAttention.belongs`, `closeness`), and
/// the brief's always-sent part (`DockerAgentText.about`) — its project
/// grouped from the containers given, its ports as the list says them.
/// Every input is made up.
final class DockerAgentAnswerTests: XCTestCase {
    private static func orNull(_ value: Any?) -> Any { value ?? NSNull() }

    private static func object(_ text: String) -> Any { try! JSONSerialization.jsonObject(with: Data(text.utf8)) }

    private static func summary(_ text: String) -> ContainerSummary { try! JSONDecoder().decode(ContainerSummary.self, from: Data(text.utf8)) }

    private static func detail(_ text: String?) -> ContainerDetail? {
        text.map { try! JSONDecoder().decode(ContainerDetail.self, from: Data($0.utf8)) }
    }

    private static func trouble(_ trouble: DockerAttention.Trouble?) -> Any {
        guard let trouble else { return NSNull() }
        return ["detail": trouble.detail, "question": trouble.question("w")]
    }

    func testTrouble() {
        let cases: [(String, String?)] = [
            (worker, nil), (worker, workerDetail), (worker, oomUnlimited), (worker, otherDetail), (db, nil), (db, dbDetail), (loose, nil),
            (loose, looseDetail), (restarting, nil), (restarting, restartingDetail), (restartingBare, nil), (restartingBare, restartingBareDetail),
            (created, nil), (created, createdDetail), (dead, nil), (paused, nil), (fine, nil), (staleHealth, nil), (oddExit, nil), (oddExit, oddDetail),
        ]
        SharedAnswers.check(
            "docker", "attention-trouble",
            cases.map { container, detail in
                SharedAnswers.Case(
                    ["container": Self.object(container), "detail": Self.orNull(detail.map(Self.object))],
                    Self.trouble(DockerAttention.trouble(of: Self.summary(container), detail: Self.detail(detail))))
            })
        let statuses = ["Restarting (1) 5 seconds ago", "Restarting (137)", "Restarting", "Restarting ()", "Restarting (x) 1s", "Up (1)", "Restarting (+2) a", ""]
        SharedAnswers.check(
            "docker", "attention-restarting-exit", statuses.map { SharedAnswers.Case($0, Self.orNull(DockerAttention.restartingExit($0))) })
    }

    func testCloseness() {
        let cases: [(String, String, Bool)] = [
            ("/w/shop", "/w/shop", true), ("/w/shop/api", "/w/shop", false), ("/w", "/w/shop", false), ("/w", "/w/shop", true),
            ("/", "/w/shop", true), ("/w/shop", "/", true), ("/w/shopping", "/w/shop", true), ("/w/shop", "/w/shop/services/api", true),
            ("/a/b", "/a/b/c/d", true), ("", "", true), ("/w/shop/", "/w/shop", true),
        ]
        SharedAnswers.check(
            "docker", "attention-closeness",
            cases.map { checkout, folder, repository in
                SharedAnswers.Case(
                    ["checkout": checkout, "workingDir": folder, "isRepository": repository],
                    [
                        "belongs": DockerAttention.belongs(folder, to: checkout),
                        "closeness": Self.orNull(DockerAttention.closeness(of: checkout, to: folder, isRepository: repository)),
                    ])
            })
    }

    func testAbout() {
        let everyone = [worker, db, oneOff, loose, restarting, created, dead, paused, compose]
        let cases: [(String, String, String, Int?, Int?)] = [
            ("worker-1", workerDetail, "Docker Desktop", 8 << 30, nil), ("worker-1", oomUnlimited, "OrbStack", 8 << 30, 0),
            ("worker-1", oomUnlimited, "OrbStack", nil, 4), ("db-1", dbDetail, "a remote engine at build.example", nil, 12),
            ("cache-1", looseDetail, "Colima", nil, nil), ("r-1", restartingDetail, "Docker Desktop", nil, nil),
            ("n-1", createdDetail, "Docker Desktop", nil, nil), ("d-1", deadDetail, "Docker Desktop", nil, nil),
            ("p-1", manyEnv, "Docker Desktop", nil, nil), ("c-1", #"{"Id":"c-1","Name":"/shop-api-1","State":{"Status":"running"},"Config":{}}"#, "Podman", nil, nil),
        ]
        let containers = everyone.map(Self.summary)
        let projects = ComposeProjects.group(containers).projects
        SharedAnswers.check(
            "docker", "brief-about",
            cases.map { id, detail, engine, memory, logs in
                let container = containers.first { $0.Id == id }!
                let inspect = Self.detail(detail)!
                let text = DockerAgentText.about(
                    container, inspect, trouble: DockerAttention.trouble(of: container, detail: inspect),
                    ports: PublishedPort.of(container.Ports ?? [], remoteHost: nil), project: projects.first { $0.name == container.composeProject },
                    engine: engine, memoryTotal: memory, logs: logs)
                return SharedAnswers.Case(
                    [
                        "containers": everyone.map(Self.object), "id": id, "detail": Self.object(detail), "engine": engine,
                        "memoryTotal": Self.orNull(memory), "logs": Self.orNull(logs),
                    ], text)
            })
    }
}
