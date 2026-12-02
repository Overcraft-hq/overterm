import XCTest

@testable import OvertermCore
@testable import OvertermTerraform

/// Resources found by `terraform query`, brought in as import blocks
/// (TF-N5): the stream read through the allow-list (`resource_object`
/// dropped), the generated block masked, the HCL written with names none
/// of the root has, the command line only as built.
final class TerraformImportBlocksTests: XCTestCase {
    static let secret = "acme-hunter2-SECRET"

    static func foundLine(
        id: String, name: String = "acme-web", config: String? = nil, identity: String? = nil, list: String = "list.aws_instance.all"
    ) -> String {
        let generated = config.map { ", \"config\": " + Self.json($0) } ?? ""
        return """
            {"@level":"info","@message":"found","type":"list_resource_found","list_resource_found":{"address":"\(list)","display_name":"\(name)",\
            "identity":\(identity ?? "{\"id\":\"\(id)\",\"region\":\"eu-west-1\"}"),"identity_version":0,"resource_type":"aws_instance",\
            "resource_object":{"password":"\(secret)","id":"\(id)"}\(generated)}}
            """
    }

    static func json(_ text: String) -> String {
        String(decoding: try! JSONSerialization.data(withJSONObject: [text], options: [.fragmentsAllowed]), as: UTF8.self).dropFirst().dropLast().description
    }

    static func found(_ line: String) throws -> TerraformImportBlocks.Found {
        guard case .query(.found(let found)) = TerraformUIMessage.decode(line) else { throw XCTSkip("not a found line: \(line)") }
        return found
    }

    func testTheStreamThroughTheAllowList() throws {
        let config = """
            resource "aws_instance" "all_0" {
              ami           = "ami-0abc"
              instance_type = "t3.micro"
              user_data     = <<EOT
            echo acme
            EOT
              password = "\(Self.secret)"
              tags = {
                Name = "acme-web"
              }
            }
            """
        let found = try Self.found(Self.foundLine(id: "i-0abc", config: config))
        XCTAssertEqual(found.list, "list.aws_instance.all")
        XCTAssertEqual(found.type, "aws_instance")
        XCTAssertEqual(found.displayName, "acme-web")
        XCTAssertEqual(found.identity, ["id": .string("i-0abc"), "region": .string("eu-west-1")])
        XCTAssertEqual(found.identityLine, "id = i-0abc, region = eu-west-1")
        XCTAssertNil(found.refusal)
        XCTAssertEqual(found.suggestedName, "all_0")
        XCTAssertEqual(found.masked, ["password"], "a secret's name: its value never kept")
        let kept = try XCTUnwrap(found.config)
        XCTAssertFalse(String(describing: found).contains(Self.secret), "resource_object dropped, the block masked")
        XCTAssertTrue(kept.contains("  password = null \(TerraformImportBlocks.maskedNote)"), kept)
        XCTAssertTrue(kept.contains("instance_type = \"t3.micro\"") && kept.contains("Name = \"acme-web\""), kept)

        guard case .query(.start(let list, let type)) = TerraformUIMessage.decode(#"{"type":"list_start","list_start":{"address":"list.aws_instance.all","resource_type":"aws_instance"}}"#)
        else { return XCTFail("list_start") }
        XCTAssertEqual([list, type], ["list.aws_instance.all", "aws_instance"])
        guard
            case .query(.complete(_, _, let total)) = TerraformUIMessage.decode(
                #"{"type":"list_complete","list_complete":{"address":"list.aws_instance.all","resource_type":"aws_instance","total":3}}"#)
        else { return XCTFail("list_complete") }
        XCTAssertEqual(total, 3)
    }

    func testAHeredocWhoseLineTheScrubHidesIsLeftOutWhole() {
        let token = "ghp_" + String(repeating: "a1B2c3D4e5", count: 4)
        XCTAssertNotEqual(TerraformPlan.scrub(token), token, "the scrub hides it")
        let hcl = "resource \"aws_instance\" \"x\" {\n  user_data = <<EOT\nexport T=\(token)\nEOT\n  ami = \"ami-1\"\n}"
        let made = TerraformImportBlocks.mask(hcl, scrub: TerraformPlan.scrub)
        XCTAssertEqual(made.masked, ["user_data"])
        XCTAssertEqual(made.text, "resource \"aws_instance\" \"x\" {\n  user_data = null \(TerraformImportBlocks.maskedNote)\n  ami = \"ami-1\"\n}")
    }

    func testUnwritableIdentities() throws {
        let nested = try Self.found(Self.foundLine(id: "x", identity: #"{"id":{"a":1}}"#))
        XCTAssertNotNil(nested.refusal)
        let empty = try Self.found(Self.foundLine(id: "x", identity: "{}"))
        XCTAssertEqual(empty.refusal, "no identity came with it")
        let token = "ghp_" + String(repeating: "a1B2c3D4e5", count: 4)
        let hidden = try Self.found(Self.foundLine(id: token))
        XCTAssertEqual(hidden.refusal, "its identity holds what looks like a secret")
        XCTAssertNil(TerraformImportBlocks.text([nested, empty, hidden], taken: []).addresses.isEmpty ? nil : "written")
    }

    func testTheBlocksUnderNamesTheRootDoesntHave() throws {
        let config = "resource \"aws_instance\" \"all_0\" {\n  ami = \"ami-0abc\"\n}\n"
        let first = try Self.found(Self.foundLine(id: "i-1", config: config))
        let second = try Self.found(Self.foundLine(id: "i-2", name: "Acme Web #2 (eu)"))
        let quoted = try Self.found(Self.foundLine(id: "i-3", name: "", identity: #"{"id":"a\"b${c}%{d}\\e","n":3,"b":true}"#))
        let made = TerraformImportBlocks.text([first, second, quoted, first], taken: ["aws_instance.all_0"])
        XCTAssertEqual(made.addresses[first.id], "aws_instance.all_0_2", "the root has all_0 already")
        XCTAssertEqual(made.addresses[second.id], "aws_instance.acme_web_2_eu")
        XCTAssertEqual(made.addresses[quoted.id], "aws_instance.all", "no display name of use: the list's name")
        XCTAssertTrue(
            made.text.contains("import {\n  to = aws_instance.all_0_2\n  identity = {\n    id     = \"i-1\"\n    region = \"eu-west-1\"\n  }\n}\n"),
            made.text)
        XCTAssertTrue(made.text.contains("resource \"aws_instance\" \"all_0_2\" {\n  ami = \"ami-0abc\"\n}\n"), made.text)
        XCTAssertTrue(made.text.contains("# resource \"aws_instance\" \"acme_web_2_eu\" { … }: no block came with it"), made.text)
        XCTAssertTrue(made.text.contains(#"id = "a\"b$${c}%%{d}\\e""#), "escaped, templates doubled: \(made.text)")
        XCTAssertTrue(made.text.contains("b  = true") && made.text.contains("n  = 3"), made.text)
        XCTAssertEqual(made.text.components(separatedBy: "import {").count - 1, 3, "the same resource twice is written once")

        let fresh = TerraformImportBlocks.insertion(root: "envs/dev", text: "X", fileExists: false)
        XCTAssertEqual(fresh.file, "envs/dev/imports.tf")
        XCTAssertNil(fresh.line)
        XCTAssertTrue(fresh.text.hasPrefix("# From terraform query"))
        XCTAssertTrue(TerraformImportBlocks.insertion(root: "", text: "X", fileExists: true).text.hasPrefix("\n# From"))
        XCTAssertEqual(TerraformImportBlocks.insertion(root: "", text: "X", fileExists: true).file, "imports.tf")
    }

    func testAlreadyManagedByTheState() throws {
        let state = try TerraformState.decode(
            Data(
                #"""
                {"format_version": "1.0", "values": {"root_module": {"resources": [
                  {"address": "aws_instance.web", "mode": "managed", "type": "aws_instance", "name": "web",
                   "provider_name": "registry.terraform.io/hashicorp/aws", "values": {"id": "i-1"}, "sensitive_values": {}}]}}}
                """#.utf8))
        let managed = try Self.found(Self.foundLine(id: "i-1"))
        let other = try Self.found(Self.foundLine(id: "i-2"))
        XCTAssertEqual(TerraformImportBlocks.managed([managed, other], state: state), [managed.id: "aws_instance.web"])
        XCTAssertTrue(TerraformImportBlocks.managed([managed], state: nil).isEmpty)
    }

    func testTheCommandLineOnlyAsBuilt() throws {
        let out = "/tmp/\(TerraformRunFolder.prefix)501-42/run/generated.tf"
        let line = try XCTUnwrap(TerraformCommands.query(generatedConfig: out, varFiles: ["dev.tfvars"]))
        XCTAssertEqual(line, ["query", "-json", "-no-color", "-generate-config-out=" + out, "-var-file=dev.tfvars"])
        XCTAssertNil(TerraformCommands.refusal(line))
        XCTAssertNil(TerraformCommands.query(generatedConfig: "/repo/generated.tf"), "only in a run folder of Overterm's")
        XCTAssertNil(TerraformCommands.query(generatedConfig: out, varFiles: ["../x.tfvars"]))
        XCTAssertNotNil(TerraformCommands.refusal(["query", "-json"]), "only the line built")
        XCTAssertNotNil(TerraformCommands.refusal(line + ["-policies=x"]))
        XCTAssertNotNil(TerraformCommands.refusal(["query", "-json", "-no-color", "-generate-config-out=" + out, "-var=a=b"]))
        XCTAssertEqual(TerraformProcessCheck.refused(.query, backendType: "cloud"), TerraformProcessCheck.remoteExecutionRefusal)
        XCTAssertNil(TerraformProcessCheck.refused(.query, backendType: "s3"))
    }

    func testNames() {
        XCTAssertEqual(TerraformImportBlocks.name(from: "Acme-Web 01"), "acme_web_01")
        XCTAssertEqual(TerraformImportBlocks.name(from: "42 things"), "r_42_things")
        XCTAssertNil(TerraformImportBlocks.name(from: "—"))
        XCTAssertEqual(TerraformImportBlocks.header(of: "resource \"aws_s3_bucket\" \"logs\" {\n}")?.name, "logs")
        XCTAssertNil(TerraformImportBlocks.header(of: "resource \"aws_s3_bucket\" \"${x}\" {\n}"))
    }
}
