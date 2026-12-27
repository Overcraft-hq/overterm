import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// How Overterm finds and speaks to the Docker engine, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): the endpoint as the CLI finds it,
/// an `ssh://` host, which runtime answers and what starts it, a call's path
/// and Inspect's indented JSON. Every input is made up.
final class DockerEngineAnswerTests: XCTestCase {
    private static func address(_ address: DockerEndpoint.Address) -> [String: Any] {
        switch address {
        case .unix(let path): ["unix": path]
        case .tcp(let host, let port): ["tcp": ["host": host, "port": port]]
        case .ssh(let target): ["ssh": target.url]
        case .unsupported(let host): ["unsupported": host]
        }
    }

    private static func endpoint(_ endpoint: DockerEndpoint) -> [String: Any] {
        [
            "address": address(endpoint.address), "context": orNull(endpoint.context), "source": endpoint.source, "host": endpoint.host,
            "identity": endpoint.identity, "remoteHost": orNull(endpoint.remoteHost), "environment": endpoint.environment,
            "runtime": DockerRuntime.of(endpoint).rawValue, "scope": endpoint.confirmationScope(runtime: DockerRuntime.of(endpoint)),
        ]
    }

    func testAddresses() {
        let hosts = [
            "unix:///var/run/docker.sock", "unix:///Users/x/.docker/run/docker.sock", "unix://", "tcp://10.0.0.5:2376", "tcp://10.0.0.5", "tcp://",
            "http://localhost:2375/v1", "tcp://[::1]:2375", "tcp://::1:2375", "tcp://host:notaport", "tcp://127.0.0.1:2375", "ssh://dev@build.example",
            "ssh://build.example:2222/run/docker.sock", "ssh://[fe80::1]:22", "ssh://-oProxyCommand=x", "ssh://a b", "ssh://", "ssh://u@/", "fd://",
            "", "tcp://h:1:2", "ssh://user@host:22/", "ssh://@host", "ssh://u@h@x",
        ]
        SharedAnswers.check(
            "docker", "endpoint-address",
            hosts.map { host in
                SharedAnswers.Case(["host": host], Self.endpoint(DockerEndpoint(address: DockerEndpoint.address(of: host), source: "DOCKER_HOST")))
            })
    }

    func testResolving() {
        let records = ["desktop-linux": "unix:///Users/x/.docker/run/docker.sock", "orbstack": "unix:///Users/x/.orbstack/run/docker.sock", "remote": "ssh://ci@build.example"]
        let cases: [([String: String], String?)] = [
            ([:], nil), (["DOCKER_HOST": "tcp://10.0.0.5:2376"], "orbstack"), (["DOCKER_HOST": ""], "orbstack"), ([:], "desktop-linux"),
            (["DOCKER_CONTEXT": "remote"], "orbstack"), (["DOCKER_CONTEXT": ""], "orbstack"), (["DOCKER_CONTEXT": "default"], "orbstack"),
            ([:], "missing"), ([:], "default"), (["DOCKER_CONTEXT": "colima-work"], nil),
        ]
        SharedAnswers.check(
            "docker", "endpoint-resolve",
            cases.map { environment, current in
                SharedAnswers.Case(
                    ["environment": environment, "currentContext": orNull(current)],
                    Self.endpoint(DockerEndpoint.resolve(environment: environment, currentContext: current) { records[$0] }))
            })
        let names = ["default", "desktop-linux", "orbstack", "colima", "", "café"]
        SharedAnswers.check("docker", "endpoint-meta-folder", names.map { SharedAnswers.Case(["context": $0], DockerEndpoint.metaFolder(for: $0)) })
    }

    func testSSHTargets() {
        let urls = [
            "ssh://dev@build.example", "ssh://build.example:2222/run/docker.sock", "ssh://[fe80::1]:22", "ssh://[fe80::1]", "ssh://user@host:22/",
            "ssh://host:x", "ssh://-oProxyCommand=x", "ssh://-u@host", "ssh://u\u{7}@host", "ssh://", "ssh://@host", "ssh://u@h@x", "ssh://a:b:c",
            "tcp://host", "ssh://host/", "ssh://host:+22",
        ]
        SharedAnswers.check(
            "docker", "ssh-target",
            urls.map { url in
                guard let target = DockerSSHTarget.parse(url) else { return SharedAnswers.Case(["url": url], NSNull()) }
                return SharedAnswers.Case(
                    ["url": url],
                    [
                        "user": orNull(target.user), "host": target.host, "port": orNull(target.port), "socket": orNull(target.socket), "url": target.url,
                        "destination": target.destination, "commands": target.commands.map { [$0.title, $0.command] },
                    ])
            })
        let stderrs = [
            "channel 2: open failed: connect failed: Permission denied\n", "nothing here", "",
            "open failed: first\r\nopen failed: last  \n", "open failed:no space",
        ]
        SharedAnswers.check("docker", "ssh-refusal", stderrs.map { SharedAnswers.Case(["stderr": $0], orNull(DockerSSHForward.refusal(in: $0))) })
    }

    /// What the forward's ssh is told, and what is read of what ssh says:
    /// the engine's socket on the host, the host's real name.
    func testSSHForward() {
        let saved = DockerSSHForward.testOptions
        DockerSSHForward.testOptions = []
        defer { DockerSSHForward.testOptions = saved }
        let targets = ["ssh://dev@build.example", "ssh://build.example:2222/run/docker.sock", "ssh://[fe80::1]:22", "ssh://ci@[::1]:2200"]
        SharedAnswers.check(
            "docker", "ssh-arguments",
            targets.compactMap { url in
                DockerSSHTarget.parse(url).map { target in
                    SharedAnswers.Case(
                        ["url": url, "local": "/tmp/ot-docker-1-a-k.sock", "remote": "/var/run/docker.sock"],
                        [
                            "forward": DockerSSHForward.arguments(target, localSocket: "/tmp/ot-docker-1-a-k.sock", remoteSocket: "/var/run/docker.sock"),
                            "socketQuery": DockerSSHForward.socketQuery(target),
                        ])
                }
            })
        let outputs = [
            "unix:///var/run/docker.sock\n", "unix:///run/user/1000/docker.sock", "tcp://127.0.0.1:2375\n", "unix://", "", "\n\n",
            "Warning: x\nunix:///home/ci/.docker/run/docker.sock  \n", "  unix:///a b.sock\r\n", "npipe:////./pipe/docker_engine",
        ]
        SharedAnswers.check(
            "docker", "ssh-remote-socket", outputs.map { SharedAnswers.Case(["output": $0], orNull(DockerSSHForward.remoteSocket(fromOutput: $0))) })
        let configs = [
            "user ci\nhostname build.internal\nport 22\n", "hostname \nport 22", "port 22\n", "", "hostname  10.0.0.5  \r\nhostname other\n",
            "  hostname indented\n", "hostnames x\nhostname y",
        ]
        SharedAnswers.check(
            "docker", "ssh-host-name", configs.map { SharedAnswers.Case(["config": $0], orNull(DockerSSHForward.hostName(fromConfig: $0))) })
    }

    func testRuntimes() {
        let cases: [(String, String?, String?)] = [
            ("unix:///Users/x/.docker/run/docker.sock", nil, nil), ("unix:///var/run/docker.sock", nil, "Docker Desktop"),
            ("unix:///var/run/docker.sock", "desktop-linux", nil), ("unix:///Users/x/.orbstack/run/docker.sock", nil, nil),
            ("unix:///var/run/docker.sock", nil, "OrbStack"), ("unix:///Users/x/.colima/default/docker.sock", nil, nil),
            ("unix:///var/run/docker.sock", "colima-work", nil), ("unix:///Users/x/.rd/docker.sock", nil, nil),
            ("unix:///var/run/docker.sock", "rancher-desktop", nil), ("unix:///run/podman/podman.sock", nil, nil),
            ("unix:///var/run/docker.sock", "my-podman", nil), ("unix:///var/run/docker.sock", nil, "Ubuntu 24.04"),
            ("tcp://10.0.0.5:2376", "desktop-linux", "Docker Desktop"), ("tcp://127.0.0.1:2375", nil, "OrbStack"), ("ssh://ci@build", nil, nil),
        ]
        SharedAnswers.check(
            "docker", "runtime",
            cases.map { host, context, os in
                let endpoint = DockerEndpoint(address: DockerEndpoint.address(of: host), context: context, source: "test")
                let runtime = DockerRuntime.of(endpoint, operatingSystem: os)
                let actions: [DockerRuntime.Action] = [.start, .stop, .restart]
                let status = runtime.statusCommand(context: context)
                return SharedAnswers.Case(
                    ["host": host, "context": orNull(context), "operatingSystem": orNull(os)],
                    [
                        "runtime": runtime.rawValue, "name": runtime.name, "commands": actions.map { orNull(runtime.command($0, context: context)) },
                        "extras": runtime.extras(context: context).map { [$0.title, $0.command] },
                        "configFile": orNull(runtime.configFile(context: context, home: URL(fileURLWithPath: "/home/someone"))?.path),
                        "statusCommand": orNull(status.map { [$0.tool] + $0.arguments }),
                        "colimaProfile": orNull(DockerRuntime.colimaProfile(context)),
                    ])
            })
        let outputs: [(DockerRuntime, String)] = [
            (.dockerDesktop, #"{"Status":"running"}"#), (.dockerDesktop, #"{"Status":"stopped","PauseType":""}"#),
            (.dockerDesktop, #"{"Status":"running","PauseType":"resourceSaver"}"#), (.dockerDesktop, "not json"), (.dockerDesktop, #"{"Status":"Starting"}"#),
            (.colima, #"{"display_name":"colima"}"#), (.colima, "FATA[0000] colima is not running"), (.colima, ""),
            (.orbStack, "Running\n"), (.orbStack, "\nStopped"), (.orbStack, "weird"), (.podman, "  running  "), (.podman, "Booting"),
            (.rancherDesktop, #"{"vmState":"STARTED","locked":false}"#), (.rancherDesktop, #"{"vmState":"DISABLED"}"#),
            (.rancherDesktop, #"{"vmState":"ERROR"}"#), (.rancherDesktop, #"{"vmState":"STOPPING"}"#), (.rancherDesktop, "{}"), (.engine, "running"),
        ]
        func word(_ status: DockerRuntime.Status) -> String {
            switch status {
            case .running: "running"
            case .starting: "starting"
            case .stopped: "stopped"
            case .paused: "paused"
            case .unknown: "unknown"
            }
        }
        SharedAnswers.check(
            "docker", "runtime-status",
            outputs.map { runtime, output in
                SharedAnswers.Case(["runtime": runtime.rawValue, "output": output], word(runtime.status(fromOutput: output)))
            })
    }

    func testPaths() {
        let engine = DockerEngine(endpoint: DockerEndpoint(address: .unix("/nowhere/docker.sock"), source: "test"))
        let cases: [(String, [String: String], String?)] = [
            ("/containers/json", ["all": "1"], nil), ("/containers/abc/logs", ["tail": "500", "follow": "1", "until": "1730000000.123456789"], nil),
            ("/containers/json", [:], "1.48"),
            ("/events", ["filters": #"{"type":["container"],"event":["die","start"]}"#], nil),
            ("/commit", ["container": "abc", "comment": "a+b; c&d=e f/g?h#i%j", "changes": "ENV A=\"\"\nENV B=1"], nil),
            ("/images/ghcr.io/acme/web:1.2/json", [:], nil), ("/containers/my container/json", ["name": "ü ñ"], nil),
            ("/volumes/x", ["force": "0", "": "empty", "a b": "c"], nil),
        ]
        SharedAnswers.check(
            "docker", "engine-path",
            cases.map { path, query, version in
                SharedAnswers.Case(["path": path, "query": query, "version": orNull(version)], engine.path(path, query, version: version))
            })
        let versions: [(String, String)] = [("1.44", "1.47"), ("1.47", "1.44"), ("1.48", "1.47"), ("1.9", "1.10"), ("2", "1.47"), ("1.47", "1.47"), ("x", "1.47"), ("", "1.0")]
        SharedAnswers.check("docker", "engine-older", versions.map { SharedAnswers.Case(["a": $0.0, "b": $0.1], DockerEngine.older($0.0, $0.1)) })
        let documents = [
            #"{"b":1,"a":{"z":[1,2,{"y":null}],"x":"a/b"},"c":[],"d":{},"e":true,"f":1.5,"g":"é\n\"q\""}"#, "[]", "{}", "[1,[2,[]],{}]",
            #""text""#, "12", "not json", #"{"n":-0.0,"big":12345678901234567890,"small":1e-7,"exp":1e300}"#,
        ]
        SharedAnswers.check(
            "docker", "pretty-json", documents.map { SharedAnswers.Case(["json": $0], orNull(try? engine.prettyJSON(Data($0.utf8)))) })
    }
}
