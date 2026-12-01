import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermTerraform

/// Upgrade Providers… and Add Missing Providers… (TF-G5): the only inits
/// that write `.terraform.lock.hcl` — two lines, built whole, `-upgrade`
/// refused anywhere else; asked every time with what is fetched and what
/// the file locks now; each provider's change said after; never an
/// agent's, never an OpenTofu root's. Over scratch folders and a stand-in
/// only: no terraform, no registry.
final class TerraformProviderUpgradeTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-tf-upgrade-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: folder) }

    static let lockBefore = """
        # This file is maintained automatically by "terraform init".
        provider "registry.terraform.io/hashicorp/aws" {
          version     = "5.80.0"
          constraints = ">= 5.0.0"
          hashes = [
            "h1:acme=",
          ]
        }

        provider "registry.terraform.io/hashicorp/random" {
          version = "3.6.0"
        }

        provider "registry.terraform.io/globex/acme" {
          version = "1.2.3"
        }

        """

    static let lockAfter = """
        provider "registry.terraform.io/hashicorp/aws" {
          version     = "6.2.0"
          constraints = ">= 5.0.0"
        }

        provider "registry.terraform.io/hashicorp/random" {
          version = "3.6.0"
        }

        provider "registry.terraform.io/hashicorp/null" {
          version = "3.2.4"
        }

        """

    // MARK: The lines

    func testTheTwoLinesAndNothingElse() {
        XCTAssertEqual(TerraformCommands.LockFileWrite.upgrade.arguments, ["init", "-input=false", "-json", "-upgrade"])
        XCTAssertEqual(TerraformCommands.LockFileWrite.addMissing.arguments, ["init", "-input=false", "-json"])
        for write in TerraformCommands.LockFileWrite.allCases {
            XCTAssertNil(TerraformCommands.refusal(write.arguments), "\(write)")
            XCTAssertTrue(TerraformCommands.isBuilt(write.arguments))
            XCTAssertFalse(write.arguments.contains("-lockfile=readonly"), "these two write the lock file")
        }
        XCTAssertEqual(TerraformCommands.initialize, ["init", "-input=false", "-json", "-lockfile=readonly"], "Init still never writes it")
        XCTAssertTrue(TerraformCommands.forbiddenFlags.contains("-upgrade"))
        let refused: [[String]] = [
            ["init", "-upgrade"], ["init", "-input=false", "-json", "-upgrade", "-reconfigure"], ["init", "-input=false", "-json", "-lockfile=readonly", "-upgrade"],
            ["init", "-input=false", "-upgrade", "-json"], ["init", "-input=false", "-json", "-upgrade=true"], ["init", "-backend=false", "-upgrade"],
            ["init", "-input=false", "-json", "-migrate-state"], ["init", "-input=false", "-json", "-lockfile=readonly", "-plugin-dir=/tmp/acme"],
            ["-chdir=envs/prod", "init", "-input=false", "-json", "-upgrade"], ["providers", "lock"], ["get", "-update"],
        ]
        for arguments in refused { XCTAssertNotNil(TerraformCommands.refusal(arguments), "\(arguments)") }
        XCTAssertFalse(TerraformCommands.all.contains(TerraformCommands.LockFileWrite.upgrade.arguments), "not among the lines with no forbidden flag")
    }

    // MARK: What changed

    func testEachProvidersChange() {
        let before = TerraformLockDrift.versions(in: Self.lockBefore)
        let after = TerraformLockDrift.versions(in: Self.lockAfter)
        let changes = TerraformProviderUpgrade.changes(before: before, after: after)
        XCTAssertEqual(changes.map(\.said), ["globex/acme 1.2.3 (removed)", "aws 5.80.0 → 6.2.0", "null 3.2.4 (new)"])
        let sentence = TerraformProviderUpgrade.sentence(changes)
        XCTAssertTrue(sentence.hasPrefix("Lock file: globex/acme 1.2.3 (removed), aws 5.80.0 → 6.2.0, null 3.2.4 (new)"), sentence)
        XCTAssertTrue(sentence.contains("changes pane"))
        XCTAssertEqual(TerraformProviderUpgrade.changes(before: before, after: before), [])
        XCTAssertEqual(TerraformProviderUpgrade.sentence([]), "No provider's version changed in .terraform.lock.hcl.")
        // No file before: every provider is new.
        XCTAssertEqual(TerraformProviderUpgrade.changes(before: nil, after: ["registry.terraform.io/hashicorp/aws": "6.2.0"]).map(\.said), ["aws 6.2.0 (new)"])
        let many = (0..<11).map { TerraformProviderUpgrade.Change(provider: "p\($0)", before: "1.0.0", after: "2.0.0") }
        XCTAssertTrue(TerraformProviderUpgrade.sentence(many).contains("and 3 more"))
    }

    func testTheLockFileIsReadBounded() throws {
        let url = folder.appendingPathComponent(".terraform.lock.hcl")
        XCTAssertNil(TerraformPlanRun.lockVersions(url), "no file, nil")
        try Self.lockBefore.write(to: url, atomically: true, encoding: .utf8)
        XCTAssertEqual(TerraformPlanRun.lockVersions(url)?["registry.terraform.io/hashicorp/aws"], "5.80.0")
    }

    // MARK: Asked

    func testTheQuestionSaysWhatIsFetchedAndWhatIsLocked() {
        let config = TerraformConfigFacts.read([
            "terraform {\n  required_providers {\n    aws = {\n      source = \"hashicorp/aws\"\n    }\n  }\n}\nmodule \"vpc\" {\n  source = \"git::https://example.test/acme/vpc.git?ref=main\"\n}\n"
        ])
        let items = TerraformInitPlan.items(config: config, lockProviders: TerraformLockFile.providers(in: Self.lockBefore))
        let locked = TerraformLockDrift.versions(in: Self.lockBefore)
        let question = TerraformProviderUpgrade.question(.upgrade, root: "envs/prod", production: true, items: items, locked: locked)
        XCTAssertEqual(question.title, "Upgrade envs/prod's providers?")
        XCTAssertEqual(question.button, "Upgrade")
        XCTAssertTrue(question.production)
        XCTAssertTrue(question.detail.contains("provider aws — hashicorp/aws"), question.detail)
        XCTAssertTrue(question.detail.contains("a branch ref (main)"), "a module's flag shown")
        XCTAssertTrue(question.detail.contains("The lock file locks now: aws 5.80.0, globex/acme 1.2.3, random 3.6.0"), question.detail)
        XCTAssertTrue(question.detail.contains("terraform init -upgrade"))
        XCTAssertTrue(question.detail.contains("changes pane"))
        let none = TerraformProviderUpgrade.question(.addMissing, root: "envs/dev", production: false, items: [], locked: nil)
        XCTAssertEqual(none.button, "Add to Lock File")
        XCTAssertTrue(none.detail.contains("nothing (no .terraform.lock.hcl)"))
        XCTAssertTrue(none.detail.contains("the others kept at their versions"))
    }

    func testAnUnlockedProviderPointsAtAddMissing() {
        let config = TerraformConfigFacts.read(["terraform {\n  required_providers {\n    null = {\n      source = \"hashicorp/null\"\n    }\n  }\n}\n"])
        let items = TerraformInitPlan.items(config: config, lockProviders: TerraformLockFile.providers(in: Self.lockBefore))
        XCTAssertTrue(items.first?.flag?.contains("Add Missing Providers…") == true, "\(items)")
    }

    // MARK: Never an agent's, never OpenTofu's

    func testRefusedForAgentsAndOpenTofu() {
        XCTAssertNil(TerraformProviderUpgrade.refusal(agent: nil, openTofu: nil))
        XCTAssertNotNil(TerraformProviderUpgrade.refusal(agent: "claude in envs/dev", openTofu: nil))
        for sign in [TerraformOpenTofu.Sign.lockRegistry, .tofuFiles, .pin(file: ".opentofu-version")] {
            let why = TerraformProviderUpgrade.refusal(agent: nil, openTofu: sign)
            XCTAssertTrue(why?.contains("OpenTofu") == true, "\(sign)")
        }
        // Whatever binary runs: tofu's TF-G8 allowance isn't the lock file's.
        XCTAssertNil(TerraformOpenTofu.refusal(.lockRegistry, binary: "/opt/acme/bin/tofu"))
        XCTAssertNotNil(TerraformProviderUpgrade.refusal(agent: nil, openTofu: .lockRegistry))
    }

    @MainActor func testAnAgentsRunNeverWritesTheLockFile() async throws {
        let root = folder.appendingPathComponent("envs/dev", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try "resource \"terraform_data\" \"acme\" {}\n".write(to: root.appendingPathComponent("main.tf"), atomically: true, encoding: .utf8)
        let facts = TerraformRootFacts.read(root: root, checkout: folder)
        let card = TerraformRootCard.make(
            folder: TerraformRootFolder(path: "envs/dev", kind: .root, files: ["main.tf"]), at: root, facts: facts, awsProfile: nil, terragruntTree: false,
            settings: TerraformClassSettings(), productionIdentities: [])
        let run = TerraformPlanRun(kind: .initialize, checkout: folder, card: card, agent: "claude in envs/dev", lockFileWrite: .upgrade)
        await run.start(registry: TerraformRunRegistry(), settingPath: "/nonexistent/terraform", classing: .init(settings: .init(), identities: []))
        guard case .refused(let why) = run.phase else { return XCTFail("\(run.phase)") }
        XCTAssertTrue(why.contains("Only you can change a root's lock file"), why)
        // A plan never carries a lock-file write.
        XCTAssertNil(TerraformPlanRun(kind: .plan, checkout: folder, card: card, lockFileWrite: .upgrade).lockFileWrite)
    }

    @MainActor private func devCard() throws -> TerraformRootCard {
        let root = folder.appendingPathComponent("envs/dev", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        if !FileManager.default.fileExists(atPath: root.appendingPathComponent("main.tf").path) {
            try "resource \"terraform_data\" \"acme\" {}\n".write(to: root.appendingPathComponent("main.tf"), atomically: true, encoding: .utf8)
        }
        let names = try FileManager.default.contentsOfDirectory(atPath: root.path)
        return TerraformRootCard.make(
            folder: TerraformRootFolder(path: "envs/dev", kind: .root, files: names), at: root, facts: TerraformRootFacts.read(root: root, checkout: folder),
            awsProfile: nil, terragruntTree: false, settings: TerraformClassSettings(), productionIdentities: [])
    }

    /// What was asked is what runs: a provider added after the question refuses the run.
    @MainActor func testAFetchListChangedSinceTheQuestionIsRefused() async throws {
        let card = try devCard()
        try "terraform {\n  required_providers {\n    aws = {\n      source = \"hashicorp/aws\"\n    }\n  }\n}\n".write(
            to: folder.appendingPathComponent("envs/dev/versions.tf"), atomically: true, encoding: .utf8)
        let run = TerraformPlanRun(kind: .initialize, checkout: folder, card: card, lockFileWrite: .upgrade)
        await run.start(registry: TerraformRunRegistry(), settingPath: "/nonexistent/terraform", classing: .init(settings: .init(), identities: []))
        guard case .refused(let why) = run.phase else { return XCTFail("\(run.phase)") }
        XCTAssertTrue(why.contains("changed since you were asked"), why)
    }

    /// The lock file is the root's: a write never beside another run of it, any workspace's.
    @MainActor func testALockFileWriteNeverRunsBesideAnotherRunOfTheRoot() throws {
        let card = try devCard()
        let registry = TerraformRunRegistry()
        let plan = TerraformPlanRun(kind: .plan, checkout: folder, card: card)
        let upgrade = TerraformPlanRun(kind: .initialize, checkout: folder, card: card, lockFileWrite: .upgrade)
        let otherPlan = TerraformPlanRun(kind: .plan, checkout: folder, card: card)
        registry.add(plan)
        XCTAssertTrue(plan.isGoing)
        XCTAssertTrue(upgrade.rootBusy(registry, root: card.folder)?.contains("A plan of envs/dev is going") == true)
        XCTAssertNil(otherPlan.rootBusy(registry, root: card.folder), "plans beside plans are the state turn's business")
        registry.discard(plan)
        registry.add(upgrade)
        XCTAssertTrue(otherPlan.rootBusy(registry, root: card.folder)?.contains("lock file is being written") == true)
        XCTAssertNil(upgrade.rootBusy(registry, root: card.folder), "never itself")
    }

    // MARK: Said at the end

    func testTheRunsEndSaysTheChanges() {
        let changes = [TerraformProviderUpgrade.Change(provider: "aws", before: "5.80.0", after: "6.2.0")]
        XCTAssertEqual(
            TerraformRunEnd.plan(.planned, root: "envs/dev", workspace: "default", kind: .initialize, refreshOnly: false, counts: nil, lockChanges: changes),
            TerraformRunEnd(text: "Provider update of envs/dev @default: aws 5.80.0 → 6.2.0", failed: false))
        XCTAssertEqual(
            TerraformRunEnd.plan(.planned, root: "envs/dev", workspace: "default", kind: .initialize, refreshOnly: false, counts: nil, lockChanges: []),
            TerraformRunEnd(text: "Provider update of envs/dev @default: no version changed", failed: false))
        XCTAssertEqual(
            TerraformRunEnd.plan(.planned, root: "envs/dev", workspace: "default", kind: .initialize, refreshOnly: false, counts: nil),
            TerraformRunEnd(text: "Init of envs/dev @default done", failed: false))
        XCTAssertEqual(
            TerraformRunEnd.plan(.failed("x"), root: "envs/dev", workspace: "default", kind: .initialize, refreshOnly: false, counts: nil, lockFile: true),
            TerraformRunEnd(text: "Provider update of envs/dev @default failed", failed: true))
    }

    // MARK: The stand-in

    func testTheStandInWritesItsFilesInItsFolder() async throws {
        let standIn = folder.appendingPathComponent("stand-in/terraform")
        try TerraformRecorder.writeStandIn(at: standIn, stdout: "{}\n", writes: [".terraform.lock.hcl": Self.lockAfter, "../escape": "x"])
        let recorder = try TerraformRecorder.make(in: folder.appendingPathComponent("recorder"), target: standIn.path)
        let root = folder.appendingPathComponent("envs/dev", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try Self.lockBefore.write(to: root.appendingPathComponent(".terraform.lock.hcl"), atomically: true, encoding: .utf8)
        let process = Process()
        process.executableURL = recorder.wrapper
        process.arguments = TerraformCommands.LockFileWrite.upgrade.arguments
        process.currentDirectoryURL = root
        process.environment = ["PATH": "/usr/bin:/bin"]
        process.standardOutput = FileHandle.nullDevice
        try process.run()
        process.waitUntilExit()
        XCTAssertEqual(process.terminationStatus, 0)
        XCTAssertEqual(try String(contentsOf: root.appendingPathComponent(".terraform.lock.hcl"), encoding: .utf8), Self.lockAfter)
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder.appendingPathComponent("envs/escape").path))
        XCTAssertEqual(recorder.calls().map(\.arguments), [TerraformCommands.LockFileWrite.upgrade.arguments])
    }
}
