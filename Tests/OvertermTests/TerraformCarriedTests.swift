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

    private func git(_ arguments: String..., in folder: String = "top", isolation: isolated (any Actor)? = #isolation) async throws {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "protocol.file.allow=always"]
        _ = try await Git.run(identity + arguments, in: dir.appendingPathComponent(folder))
    }

    private func commitAll(_ folder: String = "top", isolation: isolated (any Actor)? = #isolation) async throws {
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
        let found = await TerraformCarried.read(live, .root)
        XCTAssertEqual(found?.places, ["live/.terraform"], "the lock file isn't one")
        XCTAssertEqual(found?.files.count, 1)
        XCTAssertEqual(found?.said, "in live/.terraform, and 1 file there is the repository's own")
        let whole = await TerraformCarried.read(top, .checkout)
        XCTAssertEqual(whole?.places, ["top/live/.terraform"])
        XCTAssertEqual(whole?.files, found?.files, "one name, whichever way was gone to it")
        let ofPlain = await TerraformCarried.read(plain, .root)
        XCTAssertNil(ofPlain, "validate starts what is in its own folder")

        // An init of the person's.
        try write("x", to: "top/plain/\(provider)")
        let own = await TerraformCarried.read(plain, .root)
        XCTAssertNil(own)

        // Another file in its place is another.
        try write("other", to: "top/live/\(provider)")
        let other = await TerraformCarried.read(live, .root)
        XCTAssertNotNil(other)
        XCTAssertNotEqual(other?.files, found?.files)
        // Gone from the disk, it starts nothing.
        try FileManager.default.removeItem(at: live.appendingPathComponent(provider))
        let gone = await TerraformCarried.read(live, .root)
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
        let whole = await TerraformCarried.read(dir.appendingPathComponent("top"), .checkout)
        XCTAssertEqual(whole?.places, ["top/kept/.terraform", "top/linked/.terraform", "top/module/.terraform"])
        let inside = await TerraformCarried.read(dir.appendingPathComponent("top/module"), .root)
        XCTAssertEqual(inside?.places, ["module/.terraform"])
        let linked = await TerraformCarried.read(dir.appendingPathComponent("top/linked"), .root)
        XCTAssertEqual(linked?.places, ["linked/.terraform", "top/kept/.terraform"], "the link, and what it leads to")
    }

    func testWithoutARepositoryAndWithOneThatGitCantRead() async throws {
        try write("x", to: "loose/\(provider)")
        let loose = await TerraformCarried.read(dir.appendingPathComponent("loose"), .root)
        XCTAssertNil(loose, "nobody can have carried it")
        try write("not a repository", to: "broken/.git")
        try write("x", to: "broken/\(provider)")
        let broken = await TerraformCarried.read(dir.appendingPathComponent("broken"), .root)
        XCTAssertEqual(broken?.isUnsure, true)
        XCTAssertEqual(broken?.said, "here, and git can't say whether they are the repository's own")
    }

    private func link(_ path: String, to target: String) throws {
        let url = dir.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? FileManager.default.removeItem(at: url)
        try FileManager.default.createSymbolicLink(atPath: url.path, withDestinationPath: target)
    }

    /// What an init leaves of a provider that it took from a folder.
    private let left = ".terraform/providers/registry.terraform.io/acme/thing/1.0.0/darwin_arm64"

    func testALinkIsWhatItLeadsTo() async throws {
        try write("x", to: "top/live/main.tf")
        try write("x", to: "top/vendor/thing/terraform-provider-thing")
        try write("x", to: "cache/thing/terraform-provider-thing")
        try link("top/by", to: "vendor")
        try await commitAll()
        let (top, live) = (dir.appendingPathComponent("top"), dir.appendingPathComponent("top/live"))
        func both() async -> [TerraformCarried?] {
            let alone = await TerraformCarried.read(live, .root)
            let whole = await TerraformCarried.read(top, .checkout)
            return [alone, whole]
        }
        // The person's own cache is no repository's.
        try link("top/live/\(left)", to: dir.appendingPathComponent("cache/thing").path)
        for found in await both() { XCTAssertNil(found) }
        // Straight, over another link that the repository has, and the program alone.
        for (at, to, files) in [
            (left, dir.appendingPathComponent("top/vendor/thing").path, 1), (left, "../../../../../../../by/thing/", 1),
            (left + "/terraform-provider-thing", dir.appendingPathComponent("top/vendor/thing/terraform-provider-thing").path, 1),
            (".terraform/providers", dir.appendingPathComponent("top/by").path, 2),
        ] {
            try FileManager.default.removeItem(at: live.appendingPathComponent(".terraform"))
            try link("top/live/\(at)", to: to)
            for found in await both() {
                XCTAssertEqual(found?.files.count, files, "\(at) \(to)")
                XCTAssertTrue(found?.said.contains("top/vendor") == true, found?.said ?? "nothing: \(to)")
            }
        }
        // A ring leads nowhere.
        try FileManager.default.removeItem(at: live.appendingPathComponent(".terraform"))
        try link("top/live/\(left)", to: "../darwin_arm64")
        for found in await both() { XCTAssertNil(found) }
    }

    /// An init unpacks one that is packed, and no link says where it was.
    func testAnInitTakesFromTheRootsOwnPlugins() async throws {
        try write("x", to: "top/live/main.tf")
        try write("x", to: "top/live/terraform.d/plugins/registry.terraform.io/acme/thing/terraform-provider-thing_1.0.0_darwin_arm64.zip")
        try write("x", to: "top/other/main.tf")
        try write("x", to: "top/kept/plugins/registry.terraform.io/acme/thing/terraform-provider-thing_1.0.0_darwin_arm64.zip")
        try link("top/other/terraform.d", to: "../kept")
        try await commitAll()
        let (top, live, other) = (dir.appendingPathComponent("top"), dir.appendingPathComponent("top/live"), dir.appendingPathComponent("top/other"))
        for (folder, whole) in [(live, false), (other, false), (top, true)] {
            let before = await TerraformCarried.read(folder, whole ? .checkout : .root)
            XCTAssertNil(before, "nothing starts before an init")
        }
        try write("x", to: "top/live/\(provider)")
        try write("x", to: "top/other/\(provider)")
        let inLive = await TerraformCarried.read(live, .root)
        XCTAssertEqual(inLive?.places, ["live/terraform.d"])
        let inOther = await TerraformCarried.read(other, .root)
        XCTAssertEqual(inOther?.files.count, 2, "the link, and what is behind it")
        let whole = await TerraformCarried.read(top, .checkout)
        XCTAssertEqual(whole?.files.count, 3)
        // Another archive behind the link is another content.
        try write("other", to: "top/kept/plugins/registry.terraform.io/acme/thing/terraform-provider-thing_1.0.0_darwin_arm64.zip")
        let changed = await TerraformCarried.read(other, .root)
        XCTAssertNotEqual(changed?.files, inOther?.files)
    }

    /// Terraform's own settings can name any program for a provider, and no
    /// init is needed: only for the runs that get the person's variables.
    func testTheSettingsThatAVariableNames() async throws {
        try write("x", to: "top/live/main.tf")
        try write("x", to: "top/dev.tfrc")
        try link("top/live/by.tfrc", to: "../dev.tfrc")
        try write("x", to: "own.tfrc")
        try await commitAll()
        try write("x", to: "top/untracked.tfrc")
        let live = dir.appendingPathComponent("top/live")
        for (settings, name, files) in [("../dev.tfrc", "top/dev.tfrc", 1), (dir.appendingPathComponent("top/dev.tfrc").path, "top/dev.tfrc", 1), ("by.tfrc", "top/dev.tfrc", 2)] {
            let found = await TerraformCarried.read(live, .run(settings: settings))
            XCTAssertEqual(found?.settings, name, settings)
            XCTAssertEqual(found?.files.count, files)
            XCTAssertEqual(found?.sentence, "Terraform has its own settings from a file of the repository, \(name): they can name any program as a provider.")
        }
        for settings in ["../untracked.tfrc", dir.appendingPathComponent("own.tfrc").path, "none.tfrc", nil] {
            let found = await TerraformCarried.read(live, .run(settings: settings))
            XCTAssertNil(found, settings ?? "none named")
        }
        try write("x", to: "top/live/\(provider)")
        try await git("add", "-Af")
        let both = await TerraformCarried.read(live, .run(settings: "../dev.tfrc"))
        XCTAssertEqual(both?.places, ["live/.terraform"], "the settings have a sentence of their own")
        XCTAssertTrue(both?.sentence.contains("1 file in live/.terraform. They may be any program. Terraform has its own settings") == true, both?.sentence ?? "")

        XCTAssertEqual(TerraformEnvironment.settingsFile(in: ["TF_CLI_CONFIG_FILE": "a", "TERRAFORM_CONFIG": "b"]), "a")
        XCTAssertEqual(TerraformEnvironment.settingsFile(in: ["TF_CLI_CONFIG_FILE": "", "TERRAFORM_CONFIG": "b"]), "b")
        XCTAssertNil(TerraformEnvironment.settingsFile(in: [:]))
    }

    /// Init names what is there for it to take, and that yes is one for the plan after it.
    @MainActor
    func testAnInitsYesIsAPlansToo() async throws {
        try write("x", to: "top/live/main.tf")
        try write("x", to: "top/live/terraform.d/plugins/\(left.dropFirst(".terraform/providers/".count))/terraform-provider-thing")
        try await commitAll()
        let live = dir.appendingPathComponent("top/live")
        let providers = TerraformCarriedProviders()
        let early = await providers.notAgreed(live, .run(settings: nil))
        XCTAssertNil(early, "a plan starts nothing without an init")
        let carried = await providers.notAgreed(live, .initialize(settings: nil))
        XCTAssertEqual(carried?.places, ["live/terraform.d"])
        providers.agree(try XCTUnwrap(carried))
        // What an init leaves.
        try link("top/live/\(left)", to: live.appendingPathComponent("terraform.d/plugins/\(left.dropFirst(".terraform/providers/".count))").path)
        let plan = await providers.refusal("live", live, .run(settings: nil))
        XCTAssertNil(plan)
        try write("another", to: "top/live/terraform.d/plugins/\(left.dropFirst(".terraform/providers/".count))/terraform-provider-thing")
        let changed = await providers.refusal("live", live, .run(settings: nil))
        XCTAssertNotNil(changed)
    }

    /// A plan of the person's own code, on no production, asks for that alone;
    /// where it asks anyway, it names it whether it was agreed to or not.
    func testAPlansQuestionNamesThem() {
        func question(_ carried: String?, isNew: Bool, first: Bool = false) -> TerraformPlanGate.Question? {
            TerraformPlanGate.question(
                root: "live", workspace: "default", rootClass: first ? .production : .remote, profile: nil, firstOnProduction: first, authoredByPerson: true,
                newRisks: [], allRisks: [], carried: carried, carriedIsNew: isNew)
        }
        XCTAssertNil(question(nil, isNew: false))
        XCTAssertNil(question("Carried.", isNew: false))
        XCTAssertEqual(question("Carried.", isNew: true)?.detail, "Carried.")
        XCTAssertTrue(question("Carried.", isNew: false, first: true)?.detail.contains("Carried.") == true)
    }

    /// An agent's tools ask the person, once for a content.
    @MainActor
    func testAnAgentsToolAsks() async throws {
        try write("resource \"terraform_data\" \"a\" {}\n", to: "top/live/main.tf")
        try write("", to: "top/live/.terraform.lock.hcl")
        try write("x", to: "top/live/\(provider)")
        try await commitAll()
        let (top, live) = (dir.appendingPathComponent("top"), dir.appendingPathComponent("top/live"))
        let providers = TerraformCarriedProviders.shared
        defer { providers.asks = nil }
        var asked = 0
        providers.asks = { _, _ in
            asked += 1
            return false
        }
        let declined = await TerraformMCP.providers(root: live, checkout: top)
        XCTAssertEqual(declined, .notAgreed)
        let said = try await TerraformMCP.validate(["root": "live"], in: top)
        XCTAssertTrue(said.contains("the person didn't say yes"), said)
        XCTAssertEqual(asked, 2)
        // Somebody puts another there while the question stands.
        providers.asks = { [self] _, _ in
            asked += 1
            if asked == 3 { try? write("another", to: "top/live/\(provider)") }
            return true
        }
        let agreed = await TerraformMCP.providers(root: live, checkout: top)
        XCTAssertEqual(agreed, .mayStart)
        XCTAssertEqual(asked, 4, "the other one is asked about, too")
        let again = await TerraformMCP.providers(root: live, checkout: top)
        XCTAssertEqual(again, .mayStart)
        XCTAssertEqual(asked, 4)
        try write("changed", to: "top/live/.terraform.lock.hcl")
        let locked = await TerraformMCP.providers(root: live, checkout: top)
        guard case .needsInit = locked else { return XCTFail("\(locked)") }
    }

    /// A stand-in for terraform that says it was started, and nothing else.
    private func standIn() throws -> TerraformRecorder {
        let program = dir.appendingPathComponent("stand-in/terraform")
        try TerraformRecorder.writeStandIn(at: program)
        return try TerraformRecorder.make(in: dir.appendingPathComponent("recorder"), target: program.path)
    }

    private func card(_ folder: URL, _ path: String) -> TerraformRootCard {
        TerraformRootCard(
            path: path, name: path, folder: folder, kind: .root, facts: TerraformRootFacts(), backendSummary: "local",
            verdict: .init(rootClass: .local, reason: "a test's"))
    }

    /// `terraform test` starts a mocked provider's program too, for its schema.
    @MainActor
    func testTestAsksBeforeItStartsThem() async throws {
        try write("resource \"acme_thing\" \"a\" {}\n", to: "top/live/main.tf")
        try write("mock_provider \"acme\" {}\nrun \"a\" {}\n", to: "top/live/tests/a.tftest.hcl")
        try write("x", to: "top/live/\(provider)")
        try await commitAll()
        let (top, live) = (dir.appendingPathComponent("top"), dir.appendingPathComponent("top/live"))
        let recorder = try standIn()
        var asked: [TerraformPlanGate.Question] = []
        func begin(_ answer: Bool) async -> Bool {
            let begun = await TerraformTestRun.begin(
                card: card(live, "live"), checkout: top, file: nil, agent: nil, writable: true, settingPath: "", binary: recorder.wrapper,
                results: TerraformTestResults(), registry: TerraformRunRegistry(),
                ask: {
                    asked.append($0)
                    return answer
                }, show: { _ in })
            guard case .success(let run) = begun else { return false }
            for _ in 0..<500 where run.isGoing { try? await Task.sleep(for: .milliseconds(10)) }
            return true
        }
        let declined = await begin(false)
        XCTAssertFalse(declined)
        XCTAssertEqual(recorder.calls().count, 0, "nothing ran")
        XCTAssertEqual(asked.count, 1)
        XCTAssertTrue(asked.first?.detail.contains("live/.terraform") == true, asked.first?.detail ?? "not asked")
        let agreed = await begin(true)
        XCTAssertTrue(agreed)
        XCTAssertEqual(recorder.calls().count, 1)
        let again = await begin(false)
        XCTAssertTrue(again)
        XCTAssertEqual(asked.count, 2, "one yes for that content")
        try write("another", to: "top/live/\(provider)")
        let changed = await begin(false)
        XCTAssertFalse(changed)
        XCTAssertEqual(asked.count, 3, "another content is another question")
        XCTAssertEqual(recorder.calls().count, 2)
    }

    /// The values of a state are read with the providers' schemas, and the
    /// person's own read has the person's variables.
    @MainActor
    func testAStatesValuesWaitForAYes() async throws {
        try write("resource \"acme_thing\" \"a\" {}\n", to: "top/live/main.tf")
        try write("x", to: "top/live/\(provider)")
        try await commitAll()
        let (top, live) = (dir.appendingPathComponent("top"), dir.appendingPathComponent("top/live"))
        let recorder = try standIn()
        let providers = TerraformCarriedProviders.shared
        defer { providers.asks = nil }
        var asked: [String] = []
        for answer in [false, true] {
            providers.asks = { carried, _ in
                asked.append(carried.said)
                return answer
            }
            let read = TerraformStateRead(checkout: top, card: card(live, "live"))
            await read.start(registry: TerraformRunRegistry(), settingPath: "", binary: recorder.wrapper)
            let shown = recorder.calls().filter { $0.arguments == TerraformCommands.showState }.count
            XCTAssertEqual(shown, answer ? 1 : 0, "\(read.phase)")
        }
        XCTAssertEqual(asked, Array(repeating: "in live/.terraform, and 1 file there is the repository's own", count: 2))
    }

    /// terraform-ls runs, and a pull brings a provider: it is stopped until
    /// the person has said yes.
    @MainActor
    func testARunningLanguageServerIsStopped() async throws {
        try write("resource \"acme_thing\" \"a\" {}\n", to: "top/live/main.tf")
        try await commitAll()
        let top = URL(fileURLWithPath: try XCTUnwrap(TerraformMCPPath.real(dir.appendingPathComponent("top").path)), isDirectory: true)
        let file = top.appendingPathComponent("live/main.tf")
        let servers = LanguageServers.shared
        let script = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("Fixtures/fake-lsp.py")
        let log = dir.appendingPathComponent("lsp.log")
        servers.discoveryOverride = { spec in
            spec.id == "terraform" ? LanguageServer.Command(executable: URL(fileURLWithPath: "/usr/bin/python3"), arguments: [script.path, log.path], environment: [:]) : nil
        }
        defer {
            servers.stopAll()
            servers.discoveryOverride = nil
        }
        func eventually(_ holds: () -> Bool) async -> Bool {
            for _ in 0..<1000 {
                if holds() { return true }
                try? await Task.sleep(for: .milliseconds(10))
            }
            return holds()
        }
        let starts = await eventually { servers.server(for: file) != nil }
        XCTAssertTrue(starts, "nothing is carried")
        let first = try XCTUnwrap(servers.existingServer(for: file))
        _ = try await first.waitUntilReady()
        // FSEvents says what happens after the watch is there.
        try await Task.sleep(for: .milliseconds(500))
        try write("x", to: "top/live/\(provider)")
        try await git("add", "-Af")
        let stops = await eventually { first.state == .stopped }
        XCTAssertTrue(stops, "\(first.state)")
        XCTAssertNil(servers.existingServer(for: file))
        XCTAssertNil(servers.server(for: file), "not before a yes")
        let held = try XCTUnwrap(TerraformCarriedProviders.shared.holds(LanguageServers.root(for: file, markers: [])))
        XCTAssertEqual(held.places, ["top/live/.terraform"])
        TerraformCarriedProviders.shared.agree(held)
        let runs = await eventually { servers.server(for: file) != nil }
        XCTAssertTrue(runs)
        let second = try XCTUnwrap(servers.existingServer(for: file))
        _ = try await second.waitUntilReady()
        // Another program in its place.
        try await Task.sleep(for: .milliseconds(500))
        try write("another", to: "top/live/\(provider)")
        let again = await eventually { second.state == .stopped }
        XCTAssertTrue(again, "\(second.state)")
    }

    func testWhichPlaceAPathIsIn() {
        for (path, place) in [
            (provider, ".terraform"), (".terraform", ".terraform"), (".Terraform/a", ".Terraform"),
            ("envs/live/.terraform/a/.terraform/b", "envs/live/.terraform"),
            ("live/terraform.d/plugins/x/provider", "live/terraform.d"), ("live/Terraform.D", "live/Terraform.D"), ("terraform.d/credentials.tfrc.json", nil), (".terraform.lock.hcl", nil),
            ("a/.terraformrc", nil), ("a/terraform/b", nil),
        ] as [(String, String?)] {
            XCTAssertEqual(TerraformCarried.place(of: path), place, path)
        }
        let many = TerraformCarried(files: ["1", "2"], places: ["a", "b", "c", "d", "e"])
        XCTAssertEqual(many.said, "in a, b, c and 2 more, and 2 files there are the repository's own")
        XCTAssertEqual(
            many.sentence,
            "It may start providers that came with the repository, not from a registry: 2 files in a, b, c and 2 more. They may be any program.")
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

    /// Validate pressed while a save's validate looks: it asks after it.
    @MainActor
    func testValidatePressedDuringASavesIsNotLost() async throws {
        let folder = TerraformFolder(url: dir, checkout: dir)
        let providers = TerraformCarriedProviders()
        folder.providers = providers
        providers.read = { _, _ in
            try? await Task.sleep(for: .milliseconds(50))
            return TerraformCarried(files: ["one"], places: ["live/.terraform"])
        }
        var asked = 0
        let no: @MainActor (TerraformCarried) async -> Bool = { _ in
            asked += 1
            return false
        }
        folder.validate(manual: false)
        folder.validate(manual: true, ask: no)
        for _ in 0..<500 where folder.isRunning { try? await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(asked, 1)
        XCTAssertEqual(folder.state, .carried)
        // Pressed twice, it asks once.
        folder.validate(manual: true, ask: no)
        folder.validate(manual: true, ask: no)
        for _ in 0..<500 where folder.isRunning { try? await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(asked, 2)
    }

    /// terraform-ls: not started until it was looked, nor before a yes; a
    /// yes at Validate is one for it too, and is good for one start.
    @MainActor
    func testTheLanguageServerWaits() async throws {
        try FileManager.default.createDirectory(at: dir.appendingPathComponent(".git"), withIntermediateDirectories: true)
        let providers = TerraformCarriedProviders()
        nonisolated(unsafe) var carried: TerraformCarried? = TerraformCarried(files: ["one", "two"], places: ["a/.terraform"])
        nonisolated(unsafe) var looks = 0
        providers.read = { _, scope in
            guard scope == .checkout else { return nil }
            looks += 1
            return carried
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
