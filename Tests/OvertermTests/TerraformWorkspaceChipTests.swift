import XCTest

@testable import OvertermCore
@testable import OvertermTerraform

/// TF-U12: the workspace chip's list — a remote backend's kept and shown
/// at once with Read Again, read again only when asked; a local one's
/// folders read each time, nothing kept. The terraform behind the list is
/// a recording stand-in.
@MainActor
final class TerraformWorkspaceChipTests: XCTestCase {
    private var checkout: URL!

    override func setUp() async throws {
        let base = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-tf-chip-\(UUID().uuidString)", isDirectory: true)
        checkout = base.appendingPathComponent("acme-live", isDirectory: true)
        let local = checkout.appendingPathComponent("envs/dev", isDirectory: true)
        let remote = checkout.appendingPathComponent("envs/qa", isDirectory: true)
        for folder in [local, remote] { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
        try "resource \"terraform_data\" \"acme\" {\n  input = \"acme\"\n}\n".write(to: local.appendingPathComponent("main.tf"), atomically: true, encoding: .utf8)
        try FileManager.default.createDirectory(at: local.appendingPathComponent("terraform.tfstate.d/acme-stage"), withIntermediateDirectories: true)
        try """
        terraform {
          backend "http" {
            address = "http://127.0.0.1:9/acme-qa"
          }
        }

        resource "terraform_data" "acme" {
          input = "acme"
        }

        """.write(to: remote.appendingPathComponent("main.tf"), atomically: true, encoding: .utf8)
        let git = URL(fileURLWithPath: "/usr/bin/git")
        _ = try Git.runBlocking(git, ["init", "-q", "-b", "main"], in: checkout, success: [0], timeout: 10)
        _ = try Git.runBlocking(git, ["add", "-A"], in: checkout, success: [0], timeout: 10)
        _ = try Git.runBlocking(
            git, ["-c", "user.name=Acme", "-c", "user.email=acme@example.test", "commit", "-q", "-m", "acme"], in: checkout, success: [0], timeout: 10)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: checkout.deletingLastPathComponent())
    }

    private func recorder(workspaces: String) throws -> TerraformRecorder {
        let folder = checkout.deletingLastPathComponent().appendingPathComponent("tf-\(UUID().uuidString.prefix(8))", isDirectory: true)
        let standIn = folder.appendingPathComponent("stand-in/terraform")
        try FileManager.default.createDirectory(at: standIn.deletingLastPathComponent(), withIntermediateDirectories: true)
        let script = """
            #!/bin/bash -p
            case "$1 $2" in
              "workspace list") printf '%s' \(TerraformRecorder.quoted(workspaces)) ;;
              *) exit 9 ;;
            esac

            """
        try Data(script.utf8).write(to: standIn)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: standIn.path)
        return try TerraformRecorder.make(in: folder.appendingPathComponent("recorder"), target: standIn.path)
    }

    private func card(_ path: String) async throws -> TerraformRootCard {
        let listed = await TerraformMCP.read(checkout)
        return try XCTUnwrap(listed?.roots.first { $0.path == path }, "\(listed?.roots.map(\.path) ?? [])")
    }

    func testARemoteListIsKeptAndShownAtOnceUntilReadAgain() async throws {
        let card = try await card("envs/qa")
        let registry = TerraformRunRegistry()
        XCTAssertNil(TerraformWorkspaces.remembered(card, registry: registry), "nothing read yet: the chip reads")
        let first = try recorder(workspaces: "* default\n  acme-stage\n")
        let answer = await TerraformWorkspaces.read(card, checkout: checkout, registry: registry, settingPath: "", binary: first.wrapper)
        XCTAssertEqual(answer, .names(["default", "acme-stage"]))
        XCTAssertEqual(first.calls().map(\.arguments), [TerraformCommands.workspaceList])
        XCTAssertEqual(TerraformWorkspaces.remembered(card, registry: registry), ["default", "acme-stage"], "the next press shows it at once")
        // The list a run checks its workspace against is the same one.
        XCTAssertNotNil(registry.workspaceLists[TerraformWorkspaces.listKey(backend: card.facts.backend, root: card.folder)])

        let again = try recorder(workspaces: "* default\n  acme-stage\n  acme-prod\n")
        _ = await TerraformWorkspaces.read(card, checkout: checkout, registry: registry, settingPath: "", binary: again.wrapper)
        XCTAssertEqual(TerraformWorkspaces.remembered(card, registry: registry), ["default", "acme-stage", "acme-prod"], "Read Again replaces it")
    }

    func testALocalListIsReadEachTimeAndNotKept() async throws {
        let card = try await card("envs/dev")
        let registry = TerraformRunRegistry()
        let recorder = try recorder(workspaces: "* default\n")
        let answer = await TerraformWorkspaces.read(card, checkout: checkout, registry: registry, settingPath: "", binary: recorder.wrapper)
        XCTAssertEqual(answer, .names(["default", "acme-stage"]))
        XCTAssertTrue(recorder.calls().isEmpty, "a local backend's folders, no terraform")
        XCTAssertNil(TerraformWorkspaces.remembered(card, registry: registry))
        XCTAssertTrue(registry.workspaceLists.isEmpty)
    }

    func testTheMenusEntries() {
        let remote = TerraformWorkspaces.menu(names: ["default", "acme-stage"], current: "acme-stage", rootName: "envs/qa", remembered: true)
        XCTAssertEqual(
            remote,
            [
                .note("Select writes envs/qa/.terraform/environment: every terminal there follows it"), .separator,
                .workspace("default", current: false), .workspace("acme-stage", current: true), .separator, .readAgain,
            ])
        let local = TerraformWorkspaces.menu(names: ["default"], current: "default", rootName: "envs/dev", remembered: false)
        XCTAssertFalse(local.contains(.readAgain), "a local list is read each time")
        let gone = TerraformWorkspaces.menu(names: ["default"], current: "acme-gone", rootName: "envs/qa", remembered: true)
        XCTAssertEqual(gone[1], .note("acme-gone isn't in the list"), "a kept list that lacks the selected one says so")
    }
}
