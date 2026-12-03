import Foundation
import XCTest

@testable import OvertermDocker
@testable import OvertermKubernetes

/// K8S-G4: a pod's Files tab — kubectl exec's words, what its answers
/// say, the path typed, the process class check, and the session's
/// states; a listing that began later always wins.
@MainActor
final class KubePodFolderTests: XCTestCase {
    func testTheExecLineNamesContextNamespaceAndContainer() {
        let arguments = KubePodFolder.arguments(pod: "web-0", container: "app", namespace: "shop", context: "dev", folder: "/etc", cacheDirectory: "/tmp/c")
        XCTAssertEqual(Array(arguments.prefix(11)), ["exec", "web-0", "-c", "app", "--context", "dev", "-n", "shop", "--cache-dir", "/tmp/c", "--request-timeout=20s"])
        XCTAssertEqual(Array(arguments.suffix(6)), ["--", "sh", "-c", DockerFiles.script, "overterm-ls", "/etc"])
        XCTAssertEqual(Array(KubePodFolder.arguments(pod: "web-0", container: nil, namespace: "shop", context: "dev", folder: "/").prefix(3)), ["exec", "web-0", "--context"])
        XCTAssertEqual(
            KubePodFolder.said(pod: "web-0", container: "app", namespace: "shop", context: "dev", folder: "/var/log"),
            "kubectl exec web-0 -c app --context dev -n shop -- sh -c '…list one folder…' overterm-ls /var/log")
    }

    func testWhatKubectlSays() {
        XCTAssertEqual(
            KubePodFolder.parse(status: 0, stdout: "f\t12\tREADME\nd\t-\tetc\n", stderr: ""),
            .listed([DockerFiles.Entry(name: "etc", kind: .folder), DockerFiles.Entry(name: "README", kind: .file, size: 12)], cut: false))
        XCTAssertEqual(
            KubePodFolder.parse(status: 0, stdout: "d\t-\tetc\nf\t1\thalf-a-na", stderr: "", truncated: true),
            .listed([DockerFiles.Entry(name: "etc", kind: .folder)], cut: true))
        XCTAssertEqual(
            KubePodFolder.parse(status: 2, stdout: "", stderr: "No such folder: /nope\ncommand terminated with exit code 2\n"), .noFolder("/nope"))
        XCTAssertEqual(
            KubePodFolder.parse(
                status: 1, stdout: "",
                stderr: "error: Internal error occurred: error executing command in container: failed to exec in container: exec: \"sh\": executable file not found in $PATH: unknown\n"),
            .noShell)
        XCTAssertEqual(
            KubePodFolder.parse(status: 1, stdout: "", stderr: "error: pods \"web-0\" is forbidden: User cannot create pods/exec\n"),
            .failed("pods \"web-0\" is forbidden: User cannot create pods/exec"))
    }

    func testAPathTypedIsMadeAbsoluteAgainstTheFolderShown() {
        XCTAssertEqual(KubePodFolder.path("log", from: "/var"), "/var/log")
        XCTAssertEqual(KubePodFolder.path("../etc/./nginx", from: "/var"), "/etc/nginx")
        XCTAssertEqual(KubePodFolder.path("/../..", from: "/var"), "/")
        XCTAssertNil(KubePodFolder.path("  ", from: "/"))
        XCTAssertNil(KubePodFolder.path("a\nb", from: "/"))
        XCTAssertEqual(KubePodFolder.start(workingDirectory: "/app/"), "/app")
        XCTAssertEqual(KubePodFolder.start(workingDirectory: nil), "/")
        XCTAssertEqual(KubePodFolder.start(workingDirectory: "relative"), "/")
    }

    func testListingIsRefusedWhereShellsAreOffAndAskedOnProduction() {
        var settings = KubeContextSettings()
        XCTAssertEqual(
            KubeProcessCheck.rule(.listFiles, class: .remote, writable: false, settings: settings), KubeProcessRule(access: .exec, confirm: false))
        XCTAssertEqual(
            KubeProcessCheck.rule(.listFiles, class: .production, writable: false, settings: settings), KubeProcessRule(access: .exec, confirm: true))
        settings.shells = false
        XCTAssertEqual(KubeProcessCheck.rule(.listFiles, class: .local, writable: true, settings: settings).refused, KubeProcessCheck.listingOff)
        XCTAssertFalse(KubeProcessVerb.listFiles.writes)
    }

    func testTheSessionTakesTheContainersAndTheLatestListing() async {
        let ref = KubeObjectRef(context: "dev", kind: .pods, namespace: "shop", name: "web-0")
        let files = KubePodFilesSession(ref: ref)
        var told = false
        files.whenRead = { told = true }
        files.podRead([
            "metadata": ["annotations": ["kubectl.kubernetes.io/default-container": "app"]],
            "spec": ["containers": [["name": "sidecar"], ["name": "app", "workingDir": "/srv/"]]],
        ])
        XCTAssertTrue(told && files.podKnown)
        XCTAssertEqual(files.containers, ["app", "sidecar"])
        XCTAssertEqual(files.container, "app")
        XCTAssertEqual(files.startFolder, "/srv")

        // A slow listing begun first never lays its answer over a later one's.
        let slow = expectation(description: "slow")
        files.list("/slow") {
            try? await Task.sleep(nanoseconds: 200_000_000)
            slow.fulfill()
            return .listed([DockerFiles.Entry(name: "old", kind: .file)], cut: false)
        }
        files.list("/") { .listed([DockerFiles.Entry(name: "etc", kind: .folder)], cut: false) }
        await fulfillment(of: [slow], timeout: 2)
        try? await Task.sleep(nanoseconds: 50_000_000)
        XCTAssertEqual(files.folder, "/")
        XCTAssertEqual(files.entries.map(\.name), ["etc"])
        XCTAssertEqual(files.state, .listed)

        files.take(.refused("Refused: kubectl auth can-i create pods/exec in shop."))
        XCTAssertEqual(files.state, .refused("Refused: kubectl auth can-i create pods/exec in shop."))
        files.take(.noShell)
        XCTAssertEqual(files.state, .noShell)
        XCTAssertTrue(files.entries.isEmpty)
    }
}
