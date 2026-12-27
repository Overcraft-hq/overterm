import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermTerraform

/// Providers that came with a repository: which they are, and that neither
/// validate nor terraform-ls starts them before the person has said yes.
final class TerraformCarriedTests: XCTestCase {
    private var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("carried-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDown() { try? FileManager.default.removeItem(at: dir) }

    private let provider = ".terraform/providers/registry.terraform.io/acme/acme/1.0.0/darwin_arm64/terraform-provider-acme"

    private func write(_ text: String, to path: String) throws {
        let url = dir.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func git(_ arguments: String..., in folder: String = "top") async throws {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "protocol.file.allow=always"]
        _ = try await Git.run(identity + arguments, in: dir.appendingPathComponent(folder))
    }

    private func commitAll(_ folder: String = "top") async throws {
        try await git("init", "-q", in: folder)
        try await git("add", "-Af", in: folder)
        try await git("commit", "-qm", "all", in: folder)
    }

    func testWhatTheRepositoryCarries() async throws {
        try write("x", to: "top/live/\(provider)")
        try write("x", to: "top/live/main.tf")
        try write("x", to: "top/live/.terraform.lock.hcl")
        try write("x", to: "top/plain/main.tf")
        try await commitAll()
        let (top, live, plain) = (dir.appendingPathComponent("top"), dir.appendingPathComponent("top/live"), dir.appendingPathComponent("top/plain"))
        let found = await TerraformCarried.read(live, whole: false)
        XCTAssertEqual(found?.places, ["live/.terraform"], "the lock file isn't one")
        XCTAssertEqual(found?.files.count, 1)
        XCTAssertEqual(found?.said, "in live/.terraform, and 1 file there is the repository's own")
        let whole = await TerraformCarried.read(top, whole: true)
        XCTAssertEqual(whole?.places, ["top/live/.terraform"])
        XCTAssertEqual(whole?.files, found?.files, "one name, whichever way was gone to it")
        let ofPlain = await TerraformCarried.read(plain, whole: false)
        XCTAssertNil(ofPlain, "validate starts what is in its own folder")

        // An init of the person's.
        try write("x", to: "top/plain/\(provider)")
        let own = await TerraformCarried.read(plain, whole: false)
        XCTAssertNil(own)

        // Another file in its place is another.
        try write("other", to: "top/live/\(provider)")
        let other = await TerraformCarried.read(live, whole: false)
        XCTAssertNotNil(other)
        XCTAssertNotEqual(other?.files, found?.files)
        // Gone from the disk, it starts nothing.
        try FileManager.default.removeItem(at: live.appendingPathComponent(provider))
        let gone = await TerraformCarried.read(live, whole: false)
        XCTAssertNil(gone)
    }

    /// terraform-ls reads the submodules' folders too, and git lists them
    /// only when it is asked to. A link is one in its place.
    func testInASubmoduleAndBehindALink() async throws {
        try write("x", to: "module/\(provider)")
        try await commitAll("module")
        try write("x", to: "top/main.tf")
        try write("x", to: "top/kept/\(provider)")
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("top/linked"), withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(
            atPath: dir.appendingPathComponent("top/linked/.terraform").path, withDestinationPath: "../kept/.terraform")
        try await git("init", "-q")
        try await git("submodule", "--quiet", "add", "../module", "module")
        try await git("add", "-Af")
        try await git("commit", "-qm", "all")
        let whole = await TerraformCarried.read(dir.appendingPathComponent("top"), whole: true)
        XCTAssertEqual(whole?.places, ["top/kept/.terraform", "top/linked/.terraform", "top/module/.terraform"])
        let inside = await TerraformCarried.read(dir.appendingPathComponent("top/module"), whole: false)
        XCTAssertEqual(inside?.places, ["module/.terraform"])
        let linked = await TerraformCarried.read(dir.appendingPathComponent("top/linked"), whole: false)
        XCTAssertEqual(linked?.places, ["linked/.terraform"])
    }

    func testWithoutARepositoryAndWithOneThatGitCantRead() async throws {
        try write("x", to: "loose/\(provider)")
        let loose = await TerraformCarried.read(dir.appendingPathComponent("loose"), whole: false)
        XCTAssertNil(loose, "nobody can have carried it")
        try write("not a repository", to: "broken/.git")
        try write("x", to: "broken/\(provider)")
        let broken = await TerraformCarried.read(dir.appendingPathComponent("broken"), whole: false)
        XCTAssertEqual(broken?.isUnsure, true)
        XCTAssertEqual(broken?.said, "here, and git can't say whether they are the repository's own")
    }

    func testWhichPlaceAPathIsIn() {
        for (path, place) in [
            (provider, ".terraform"), (".terraform", ".terraform"), (".Terraform/a", ".Terraform"),
            ("envs/live/.terraform/a/.terraform/b", "envs/live/.terraform"), (".terraform.lock.hcl", nil), ("a/.terraformrc", nil), ("a/terraform/b", nil),
        ] as [(String, String?)] {
            XCTAssertEqual(TerraformCarried.place(of: path), place, path)
        }
        let many = TerraformCarried(files: ["1", "2"], places: ["a", "b", "c", "d", "e"])
        XCTAssertEqual(many.said, "in a, b, c and 2 more, and 2 files there are the repository's own")
    }

    /// Validate: a save starts nothing, the button asks, and a yes is for
    /// those files and no others.
    @MainActor
    func testValidateAsksBeforeItStartsThem() async throws {
        let folder = TerraformFolder(url: dir, checkout: dir)
        let providers = TerraformCarriedProviders()
        folder.providers = providers
        nonisolated(unsafe) var file = "one"
        providers.read = { _, _ in TerraformCarried(files: [file], places: ["live/.terraform"]) }
        func settled() async -> TerraformFolder.State {
            for _ in 0..<500 where folder.isRunning { try? await Task.sleep(for: .milliseconds(10)) }
            return folder.state
        }
        folder.validate(manual: false)
        var state = await settled()
        XCTAssertEqual(state, .carried)
        var asked: [Set<String>] = []
        folder.validate(manual: true) {
            asked.append($0.files)
            return false
        }
        state = await settled()
        XCTAssertEqual(state, .carried)
        folder.validate(manual: true) {
            asked.append($0.files)
            return true
        }
        state = await settled()
        XCTAssertNotEqual(state, .carried, "it went on to terraform")
        XCTAssertEqual(asked, [["one"], ["one"]])
        folder.validate(manual: false)
        state = await settled()
        XCTAssertNotEqual(state, .carried, "said yes to once")
        file = "another in its place"
        folder.validate(manual: false)
        state = await settled()
        XCTAssertEqual(state, .carried)
    }

    /// terraform-ls: not started until it was looked, nor before a yes; a
    /// yes at Validate is one for it too, and is good for one start.
    @MainActor
    func testTheLanguageServerWaits() async throws {
        try FileManager.default.createDirectory(at: dir.appendingPathComponent(".git"), withIntermediateDirectories: true)
        let providers = TerraformCarriedProviders()
        nonisolated(unsafe) var carried: TerraformCarried? = TerraformCarried(files: ["one", "two"], places: ["a/.terraform"])
        nonisolated(unsafe) var looks = 0
        providers.read = { _, whole in
            if whole { looks += 1 }
            return whole ? carried : nil
        }
        func looked(_ count: Int) async { for _ in 0..<500 where looks < count { try? await Task.sleep(for: .milliseconds(10)) } }
        XCTAssertFalse(providers.mayServe(dir), "nobody knows yet")
        await looked(1)
        for _ in 0..<500 where providers.holds(dir) == nil { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertFalse(providers.mayServe(dir))
        XCTAssertFalse(providers.mayServe(dir))
        XCTAssertEqual(looks, 1, "asked again and again, it is looked once")

        let told = expectation(forNotification: .languageServersMayStart, object: nil)
        let folder = TerraformFolder(url: dir, checkout: dir)
        folder.providers = providers
        folder.validate(manual: true) { question in
            XCTAssertEqual(question.files, ["one", "two"], "the folder has none, and the server waits")
            return true
        }
        await fulfillment(of: [told], timeout: 10)
        XCTAssertNil(providers.holds(dir))
        XCTAssertTrue(providers.mayServe(dir))

        // The next start is another look: somebody pulled.
        carried = TerraformCarried(files: ["three"])
        XCTAssertFalse(providers.mayServe(dir))
        await looked(2)
        for _ in 0..<500 where providers.holds(dir) == nil { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertFalse(providers.mayServe(dir))
        // And gone again: opening a file looks once more.
        carried = nil
        let free = expectation(forNotification: .languageServersMayStart, object: nil)
        providers.lookAgain(dir)
        await fulfillment(of: [free], timeout: 10)
        XCTAssertTrue(providers.mayServe(dir))

        let loose = dir.appendingPathComponent("loose", isDirectory: true)
        XCTAssertFalse(providers.mayServe(loose), "in the repository above it")
        XCTAssertTrue(providers.mayServe(URL(fileURLWithPath: "/usr/share")), "no repository, nobody carried it")
    }
}
