#if E2E
import Foundation
import OvertermDocker
import OvertermKubernetes

// The Swift scenarios' fake servers, run on their own for the Rust app's
// tests until each area has fakes of its own (issue-tracker#188): Docker's
// Engine API and a Kubernetes API server, each on a unix socket a test
// names, holding what the scenarios' fakes hold at their start. Never the
// person's Docker or cluster: only the socket given.
//
//   overterm-fakes docker --socket <path> [--tcp]
//   overterm-fakes kube --socket <path> [--tcp]
//
// It says `ready <socket>` (and `tcp <port>` with --tcp) on standard output
// once it answers, and stops when standard input closes or at SIGTERM.

let words = Array(CommandLine.arguments.dropFirst())
func usage() -> Never {
    FileHandle.standardError.write(Data("usage: overterm-fakes docker|kube --socket <path> [--tcp]\n".utf8))
    exit(2)
}
guard let kind = words.first, ["docker", "kube"].contains(kind), let at = words.firstIndex(of: "--socket"), at + 1 < words.count else { usage() }
let socket = words[at + 1]
let tcp = words.contains("--tcp")

var stop: () -> Void = {}
var said = ["ready \(socket)"]
do {
    switch kind {
    case "docker":
        let engine = FakeDockerEngine(socket: socket)
        try engine.start()
        if tcp { said.append("tcp \(try engine.listenTCP())") }
        stop = engine.stop
    default:
        let api = FakeKubeAPI(socket: socket)
        try api.start()
        if tcp { said.append("tcp \(try api.listenTCP())") }
        stop = api.stop
    }
} catch {
    FileHandle.standardError.write(Data("overterm-fakes: \(error)\n".utf8))
    exit(1)
}
print(said.joined(separator: "\n"))
fflush(stdout)

signal(SIGTERM, SIG_IGN)
let terminate = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
terminate.setEventHandler {
    stop()
    exit(0)
}
terminate.resume()
// Standard input closed: whoever started it is gone.
DispatchQueue.global().async {
    _ = FileHandle.standardInput.readDataToEndOfFile()
    DispatchQueue.main.async {
        stop()
        exit(0)
    }
}
dispatchMain()
#else
import Foundation

FileHandle.standardError.write(Data("overterm-fakes: built without the E2E trait, it has no fakes (swift build -c debug).\n".utf8))
exit(1)
#endif
