import XCTest

@testable import OvertermCore

/// A rename the plan shows as delete + create (TF-N6): paired only on the
/// type and the masked values, "probably" otherwise; the `moved` and
/// `removed` blocks and where they go; nothing sensitive or unknown compared.
final class TerraformMovedBlocksTests: XCTestCase {
    static func plan(_ changes: [String]) throws -> TerraformPlan {
        let json = """
            {"format_version": "1.2", "terraform_version": "1.17.1", "applyable": true, "complete": true, "errored": false,
             "resource_changes": [\(changes.joined(separator: ","))]}
            """
        return try TerraformPlan.decode(Data(json.utf8), scrub: TerraformPlan.scrub)
    }

    static func delete(_ address: String, _ type: String, _ before: String, module: String? = nil, sensitive: String = "{}") -> String {
        let name = address.split(separator: ".").last.map(String.init) ?? address
        return """
            {"address": "\(address)", \(module.map { "\"module_address\": \"\($0)\"," } ?? "") "mode": "managed", "type": "\(type)", "name": "\(name)",
             "provider_name": "registry.terraform.io/hashicorp/aws", "action_reason": "delete_because_no_resource_config",
             "change": {"actions": ["delete"], "before": \(before), "after": null, "before_sensitive": \(sensitive), "after_sensitive": false}}
            """
    }

    static func create(_ address: String, _ type: String, _ after: String, unknown: String = "{}", module: String? = nil, sensitive: String = "{}") -> String {
        let name = address.split(separator: ".").last.map(String.init) ?? address
        return """
            {"address": "\(address)", \(module.map { "\"module_address\": \"\($0)\"," } ?? "") "mode": "managed", "type": "\(type)", "name": "\(name)",
             "provider_name": "registry.terraform.io/hashicorp/aws",
             "change": {"actions": ["create"], "before": null, "after": \(after), "after_unknown": \(unknown), "before_sensitive": false, "after_sensitive": \(sensitive)}}
            """
    }

    func testMatchingValuesPairOneToOne() throws {
        let plan = try Self.plan([
            Self.delete("aws_s3_bucket.logs", "aws_s3_bucket", #"{"bucket": "acme-logs", "arn": "arn:x", "tags": {"team": "a"}}"#),
            Self.create("aws_s3_bucket.audit_logs", "aws_s3_bucket", #"{"bucket": "acme-logs", "tags": {"team": "a"}}"#, unknown: #"{"arn": true}"#),
            Self.create("aws_s3_bucket.other", "aws_s3_bucket", #"{"bucket": "acme-other", "tags": {"team": "a"}}"#, unknown: #"{"arn": true}"#),
        ])
        let pairs = TerraformMovedBlocks.pairs(plan)
        XCTAssertEqual(pairs.count, 1)
        XCTAssertEqual(pairs.first?.from, "aws_s3_bucket.logs")
        XCTAssertEqual(pairs.first?.to, "aws_s3_bucket.audit_logs")
        XCTAssertEqual(pairs.first?.confidence, .matches)
        XCTAssertEqual(pairs.first?.agreeing, ["bucket", "tags"], "arn unknown on the create's side: not compared")
        XCTAssertEqual(pairs.first?.said(from: "aws_s3_bucket.logs"), "renamed to aws_s3_bucket.audit_logs — type and 2 values match")
    }

    func testALonePairWithDifferentValuesIsProbably() throws {
        let plan = try Self.plan([
            Self.delete("aws_s3_bucket.logs", "aws_s3_bucket", #"{"bucket": "acme-logs"}"#),
            Self.create("aws_s3_bucket.audit", "aws_s3_bucket", #"{"bucket": "acme-audit"}"#),
        ])
        let pairs = TerraformMovedBlocks.pairs(plan)
        XCTAssertEqual(pairs.map(\.confidence), [.probably])
        XCTAssertEqual(pairs.first?.differing, ["bucket"])
        XCTAssertTrue(pairs.first?.said(from: "aws_s3_bucket.audit").hasPrefix("probably renamed from aws_s3_bucket.logs") == true)
    }

    func testNoPairAcrossTypesOrWhenAmbiguous() throws {
        XCTAssertEqual(
            TerraformMovedBlocks.pairs(
                try Self.plan([
                    Self.delete("aws_s3_bucket.logs", "aws_s3_bucket", #"{"bucket": "acme"}"#),
                    Self.create("aws_sqs_queue.logs", "aws_sqs_queue", #"{"bucket": "acme"}"#),
                ])), [], "a different type is never a rename")
        let two = try Self.plan([
            Self.delete("aws_s3_bucket.a", "aws_s3_bucket", #"{"bucket": "x"}"#),
            Self.delete("aws_s3_bucket.b", "aws_s3_bucket", #"{"bucket": "y"}"#),
            Self.create("aws_s3_bucket.c", "aws_s3_bucket", #"{"bucket": "z"}"#),
        ])
        XCTAssertEqual(TerraformMovedBlocks.pairs(two), [], "two deletes, one create, nothing agreeing: not guessed")
        let claimed = try Self.plan([
            Self.delete("aws_s3_bucket.a", "aws_s3_bucket", #"{"acl": "private"}"#),
            Self.create("aws_s3_bucket.b", "aws_s3_bucket", #"{"acl": "private"}"#),
            Self.create("aws_s3_bucket.c", "aws_s3_bucket", #"{"acl": "private"}"#),
        ])
        XCTAssertEqual(TerraformMovedBlocks.pairs(claimed), [], "a delete two creates match equally: left alone")
    }

    func testSensitiveValuesAreNeverCompared() throws {
        let plan = try Self.plan([
            Self.delete("aws_db_instance.old", "aws_db_instance", #"{"password": "acme-hunter2-SECRET", "name": "db"}"#, sensitive: #"{"password": true}"#),
            Self.create("aws_db_instance.new", "aws_db_instance", #"{"password": "other-SECRET", "name": "db"}"#, sensitive: #"{"password": true}"#),
        ])
        let pair = try XCTUnwrap(TerraformMovedBlocks.pairs(plan).first)
        XCTAssertEqual(pair.confidence, .matches, "the masked password is not a difference")
        XCTAssertEqual(pair.agreeing, ["name"])
        XCTAssertFalse(String(reflecting: pair).contains("SECRET"))
        let onlySensitive = try Self.plan([
            Self.delete("aws_db_instance.old", "aws_db_instance", #"{"password": "a"}"#, sensitive: #"{"password": true}"#),
            Self.create("aws_db_instance.new", "aws_db_instance", #"{"password": "a"}"#, sensitive: #"{"password": true}"#),
        ])
        XCTAssertEqual(TerraformMovedBlocks.pairs(onlySensitive).map(\.confidence), [.probably], "nothing known to compare: probably")
    }

    func testTheMovedBlockAndWhereItGoes() throws {
        let pair = TerraformMovedBlocks.Pairing(from: "aws_s3_bucket.logs", to: "aws_s3_bucket.audit", type: "aws_s3_bucket", confidence: .matches, agreeing: ["bucket"], differing: [])
        XCTAssertEqual(TerraformMovedBlocks.movedBlock(pair, module: nil), "moved {\n  from = aws_s3_bucket.logs\n  to   = aws_s3_bucket.audit\n}\n")
        let blocks: [String: TerraformCauseChain.Location] = [
            "aws_s3_bucket.audit": .init(file: "envs/dev/main.tf", line: 5),
            "module.net": .init(file: "envs/dev/net.tf", line: 1),
            "module.net.aws_vpc.main": .init(file: "modules/net/vpc.tf", line: 3),
        ]
        XCTAssertEqual(TerraformMovedBlocks.movedInsertion(pair, blocks: blocks)?.file, "envs/dev/main.tf")
        XCTAssertEqual(TerraformMovedBlocks.movedInsertion(pair, blocks: blocks)?.line, 5)
        // Inside one module: written in the module's code, addresses local to it.
        let inside = TerraformMovedBlocks.Pairing(
            from: "module.net.aws_vpc.old", to: "module.net.aws_vpc.main", type: "aws_vpc", confidence: .matches, agreeing: ["cidr_block"], differing: [])
        let insertion = try XCTUnwrap(TerraformMovedBlocks.movedInsertion(inside, blocks: blocks))
        XCTAssertEqual(insertion.file, "modules/net/vpc.tf")
        XCTAssertTrue(insertion.text.contains("from = aws_vpc.old") && insertion.text.contains("to   = aws_vpc.main"))
        // Into a module: the root's, above the module call, whole addresses.
        let into = TerraformMovedBlocks.Pairing(from: "aws_vpc.main", to: "module.net.aws_vpc.main", type: "aws_vpc", confidence: .matches, agreeing: ["x"], differing: [])
        let root = try XCTUnwrap(TerraformMovedBlocks.movedInsertion(into, blocks: blocks))
        XCTAssertEqual(root.file, "envs/dev/net.tf")
        XCTAssertTrue(root.text.contains("to   = module.net.aws_vpc.main"))
        XCTAssertNil(TerraformMovedBlocks.movedInsertion(pair, blocks: [:]), "the new block not found: nothing offered")
        let indexed = TerraformMovedBlocks.Pairing(from: #"aws_s3_bucket.a["x"]"#, to: #"aws_s3_bucket.b["x"]"#, type: "t", confidence: .matches, agreeing: [], differing: [])
        XCTAssertEqual(TerraformMovedBlocks.movedBlock(indexed, module: nil), "moved {\n  from = aws_s3_bucket.a[\"x\"]\n  to   = aws_s3_bucket.b[\"x\"]\n}\n")
    }

    func testTheRemovedBlock() throws {
        let plan = try Self.plan([
            Self.delete("aws_s3_bucket.gone", "aws_s3_bucket", #"{"bucket": "acme-gone"}"#),
            Self.delete("module.net.aws_vpc.gone", "aws_vpc", #"{"cidr": "10.0.0.0/16"}"#, module: "module.net"),
        ])
        let removable = TerraformMovedBlocks.removable(plan)
        XCTAssertEqual(removable, ["aws_s3_bucket.gone": "aws_s3_bucket.gone"], "a module's resource is not offered")
        XCTAssertEqual(
            TerraformMovedBlocks.removedBlock("aws_s3_bucket.gone"), "removed {\n  from = aws_s3_bucket.gone\n\n  lifecycle {\n    destroy = false\n  }\n}\n")
        XCTAssertNil(TerraformMovedBlocks.removedBlock("aws_s3_bucket.gone[0]"), "removed takes no instance key")
        let blocks: [String: TerraformCauseChain.Location] = [
            "aws_s3_bucket.x": .init(file: "envs/dev/buckets.tf", line: 1), "aws_s3_bucket.y": .init(file: "envs/dev/main.tf", line: 1),
            "module.net.aws_vpc.main": .init(file: "modules/net/main.tf", line: 1),
        ]
        XCTAssertEqual(TerraformMovedBlocks.removedInsertion("aws_s3_bucket.gone", root: "envs/dev", blocks: blocks)?.file, "envs/dev/main.tf")
        XCTAssertNil(TerraformMovedBlocks.removedInsertion("aws_s3_bucket.gone", root: "envs/dev", blocks: [:]).map(\.file))
    }

    func testInsertedAboveALineOrAtTheEnd() {
        let text = "variable \"a\" {}\n\nresource \"x\" \"y\" {\n}\n"
        let above = TerraformMovedBlocks.inserted(.init(file: "main.tf", line: 3, text: "moved {\n}\n\n"), into: text)
        XCTAssertEqual(above.text, "variable \"a\" {}\n\nmoved {\n}\n\nresource \"x\" \"y\" {\n}\n")
        XCTAssertEqual(above.line, 3)
        let end = TerraformMovedBlocks.inserted(.init(file: "main.tf", line: nil, text: "\nremoved {\n}\n"), into: "a {}")
        XCTAssertEqual(end.text, "a {}\n\nremoved {\n}\n")
        XCTAssertEqual(end.line, 3)
    }

    func testOnlyPlainAddressesAreWritten() {
        XCTAssertTrue(TerraformMovedBlocks.isWritable("aws_s3_bucket.logs"))
        XCTAssertTrue(TerraformMovedBlocks.isWritable(#"module.a["k"].aws_s3_bucket.logs[0]"#))
        XCTAssertFalse(TerraformMovedBlocks.isWritable(#"aws_s3_bucket.a["${file("x")}"]"#))
        XCTAssertFalse(TerraformMovedBlocks.isWritable("aws_s3_bucket.a\n}\nresource"))
        XCTAssertFalse(TerraformMovedBlocks.isWritable(#"aws_s3_bucket.a["x\"]"#))
        XCTAssertFalse(TerraformMovedBlocks.isWritable("logs"))
        XCTAssertFalse(TerraformMovedBlocks.isWritable("aws_s3_bucket..logs"))
    }
}
