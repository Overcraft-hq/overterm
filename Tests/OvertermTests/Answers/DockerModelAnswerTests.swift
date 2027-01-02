import Foundation
import XCTest

@testable import OvertermCore
@testable import OvertermDocker

/// What the app's Docker says when its engine doesn't answer
/// (`DockerModel.reason`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md). Whether a socket's path is on disk is asked of the
/// disk, and written beside the case: the Rust test answers with it. Every
/// input is made up.
final class DockerModelAnswerTests: XCTestCase {
    func testReasons() {
        let errors: [(Int, String)] = [
            (0, "Docker didn't answer within 10 seconds."), (0, "SSH: Permission denied (publickey)."), (500, "Internal Server Error"),
            (404, "page not found"), (0, "Connection refused"),
        ]
        let hosts = [
            "unix:///nowhere/docker.sock", "unix:///dev/null", "unix:///Users/x/.docker/run/docker.sock",
            "unix:///Users/x/.orbstack/run/docker.sock", "tcp://10.0.0.5:2376", "tcp://127.0.0.1:2375", "ssh://dev@build.example",
            "ssh://box:2222/run/docker.sock", "fd://",
        ]
        let refusals: [String?] = [nil, "connect failed: Permission denied"]
        let runtimes: [DockerRuntime] = [.engine, .dockerDesktop, .colima]
        var cases: [SharedAnswers.Case] = []
        for (status, message) in errors {
            for host in hosts {
                let endpoint = DockerEndpoint(address: DockerEndpoint.address(of: host), source: "DOCKER_HOST")
                var exists: Any = NSNull()
                if case .unix(let path) = endpoint.address { exists = FileManager.default.fileExists(atPath: path) }
                for refusal in refusals {
                    for runtime in runtimes {
                        let error = DockerError(status: status, message: message)
                        cases.append(
                            SharedAnswers.Case(
                                [
                                    "status": status, "message": message, "host": host, "exists": exists,
                                    "refusal": refusal.map { $0 as Any } ?? NSNull(), "runtime": runtime.rawValue,
                                ],
                                DockerModel.reason(error, endpoint: endpoint, runtime: runtime, refusal: refusal)))
                    }
                }
            }
        }
        SharedAnswers.check("docker", "model-reason", cases)
    }
}
