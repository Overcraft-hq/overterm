import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermTerraform

/// An OpenTofu root (TF-G8): told by a tofu pin, `registry.opentofu.org`
/// in its lock file or a `.tofu` file; Overterm's plan and init — which
/// run terraform — refused there, said, unless the binary set is a tofu.
/// Over scratch folders; nothing runs.
final class TerraformOpenTofuTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-tf-tofu-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: folder) }

    private func write(_ path: String, _ text: String) throws {
        let url = folder.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func facts(_ path: String) -> TerraformRootFacts {
        TerraformRootFacts.read(root: folder.appendingPathComponent(path, isDirectory: true), checkout: folder)
    }

    private let lockText = """
        provider "registry.opentofu.org/hashicorp/random" {
          version     = "3.6.3"
          constraints = "~> 3.6"
          hashes = [
            "h1:acme=",
          ]
        }
        """

    func testPinFilesRead() {
        XCTAssertTrue(TerraformOpenTofu.pins(".opentofu-version", "1.8.3\n"))
        XCTAssertFalse(TerraformOpenTofu.pins(".opentofu-version", "\n"))
        XCTAssertTrue(TerraformOpenTofu.pins(".tool-versions", "nodejs 22.1.0\nopentofu 1.8.3\n"))
        XCTAssertFalse(TerraformOpenTofu.pins(".tool-versions", "terraform 1.9.0\n"), "terraform's pin isn't tofu's")
        XCTAssertTrue(TerraformOpenTofu.pins("mise.toml", "[env]\nX = \"1\"\n[tools]\nopentofu = \"1.8\"\n"))
        XCTAssertTrue(TerraformOpenTofu.pins("mise.toml", "[tools]\n\"aqua:opentofu/opentofu\" = \"1.8\"\n"))
        XCTAssertFalse(TerraformOpenTofu.pins("mise.toml", "[env]\nopentofu = \"1.8\"\n"), "only under [tools]")
        XCTAssertFalse(TerraformOpenTofu.pins("mise.toml", "[tools]\nterraform = \"1.9\"\n"))
    }

    func testSigns() {
        XCTAssertEqual(TerraformOpenTofu.sign(pinFile: nil, lockProviders: nil, fileNames: ["main.tf"]), nil)
        XCTAssertEqual(TerraformOpenTofu.sign(pinFile: nil, lockProviders: nil, fileNames: ["main.tf", "override.tofu"]), .tofuFiles)
        XCTAssertEqual(TerraformOpenTofu.sign(pinFile: nil, lockProviders: nil, fileNames: ["main.tofu.json"]), .tofuFiles)
        let tofuLock = TerraformLockFile.Provider("registry.opentofu.org/hashicorp/random")!
        let terraformLock = TerraformLockFile.Provider("registry.terraform.io/hashicorp/random")!
        XCTAssertEqual(TerraformOpenTofu.sign(pinFile: nil, lockProviders: [terraformLock], fileNames: ["main.tf"]), nil)
        XCTAssertEqual(TerraformOpenTofu.sign(pinFile: nil, lockProviders: [terraformLock, tofuLock], fileNames: ["main.tf"]), .lockRegistry)
        XCTAssertEqual(TerraformOpenTofu.sign(pinFile: ".opentofu-version", lockProviders: [tofuLock], fileNames: []), .pin(file: ".opentofu-version"))
    }

    func testRefusalUnlessTheBinaryIsTofu() throws {
        let refusal = try XCTUnwrap(TerraformOpenTofu.refusal(.lockRegistry, binary: nil))
        XCTAssertTrue(refusal.contains("OpenTofu root") && refusal.contains("registry.opentofu.org"), refusal)
        XCTAssertNotNil(TerraformOpenTofu.refusal(.tofuFiles, binary: "/opt/homebrew/bin/terraform"))
        XCTAssertNil(TerraformOpenTofu.refusal(.tofuFiles, binary: "/opt/homebrew/bin/tofu"), "the person set terraform.path to a tofu")
        XCTAssertNil(TerraformOpenTofu.refusal(nil, binary: nil), "a Terraform root")
        XCTAssertTrue(TerraformOpenTofu.line(.tofuFiles, binary: nil).contains("Plan and Init are off"))
        XCTAssertTrue(TerraformOpenTofu.line(.tofuFiles, binary: "/x/tofu").contains("runs tofu"))
    }

    func testRootFactsRead() throws {
        try write("plain/main.tf", "resource \"terraform_data\" \"a\" {}\n")
        XCTAssertNil(facts("plain").openTofu)

        try write("tofu-files/main.tofu", "resource \"terraform_data\" \"a\" {}\n")
        XCTAssertEqual(facts("tofu-files").openTofu, .tofuFiles)

        try write("locked/main.tf", "resource \"random_id\" \"a\" {}\n")
        try write("locked/.terraform.lock.hcl", lockText)
        XCTAssertEqual(facts("locked").openTofu, .lockRegistry)

        // A pin above the root, inside the checkout: the nearest found.
        try write("envs/dev/main.tf", "resource \"terraform_data\" \"a\" {}\n")
        try write("envs/.opentofu-version", "1.8.3\n")
        XCTAssertEqual(facts("envs/dev").openTofu, .pin(file: ".opentofu-version"))
        XCTAssertEqual(facts("envs/dev").pins.pinFile, nil, "tofu's pin is no terraform pin: no version pill mismatch")
    }

    func testPinAboveTheCheckoutNotRead() throws {
        try write(".opentofu-version", "1.8.3\n")
        try write("repo/main.tf", "resource \"terraform_data\" \"a\" {}\n")
        let root = folder.appendingPathComponent("repo", isDirectory: true)
        XCTAssertNil(TerraformRootFacts.read(root: root, checkout: root).openTofu, "never above the checkout")
    }

    func testNewWorktreeInitSkipped() throws {
        try write("tofu/main.tofu", "resource \"terraform_data\" \"a\" {}\n")
        let root = folder.appendingPathComponent("tofu", isDirectory: true)
        let names = (try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []
        let card = TerraformRootCard.make(
            folder: TerraformRootFolder(path: "tofu", kind: .root, files: names), at: root, facts: TerraformRootFacts.read(root: root, checkout: folder),
            awsProfile: nil, terragruntTree: false, settings: TerraformClassSettings(), productionIdentities: [])
        guard case .skipped(let why) = TerraformWorktreeRoot.preparation(for: card, enabled: true) else {
            return XCTFail("an OpenTofu root's New Task init is terraform's: skipped")
        }
        XCTAssertTrue(why.contains("OpenTofu"), why)
    }

    @MainActor func testCardRefusalInAGuardedRun() throws {
        try write("tofu/main.tofu", "resource \"terraform_data\" \"a\" {}\n")
        let root = folder.appendingPathComponent("tofu", isDirectory: true)
        let card = TerraformRootCard.make(
            folder: TerraformRootFolder(path: "tofu", kind: .root, files: ["main.tofu"]), at: root,
            facts: TerraformRootFacts.read(root: root, checkout: folder), awsProfile: nil, terragruntTree: false, settings: TerraformClassSettings(),
            productionIdentities: [])
        XCTAssertNotNil(card.openTofuRefusal, "a unit test is a guarded run: terraform.path isn't read, the runs are terraform's")
    }
}
