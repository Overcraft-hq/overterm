import XCTest

@testable import OvertermCore

/// What a plan must not say less of than Terraform wrote: a change that
/// can't be read, an action nobody knows, and what is marked secret under
/// another shape, in another part or in another form.
final class TerraformPlanWholeTests: XCTestCase {
    private func plan(_ changes: String, rest: String = "") throws -> TerraformPlan {
        try TerraformPlan.decode(Data(#"{"format_version": "1.2", \#(rest) "resource_changes": [\#(changes)]}"#.utf8), scrub: TerraformPlan.scrub)
    }

    private func change(_ change: String, address: String = "a.b", rest: String = "") -> String {
        let address = address.replacingOccurrences(of: "\"", with: "\\\"")
        return #"{"address": "\#(address)", "mode": "managed", "type": "a", "name": "b", "provider_name": "p", \#(rest) "change": {\#(change)}}"#
    }

    private func after(_ json: String, marks: String, rest: String = "") throws -> String {
        let change = change(#""actions": ["update"], "before": null, "after": \#(json), "before_sensitive": false, "after_sensitive": \#(marks)"#)
        return try XCTUnwrap(plan(change, rest: rest).resourceChanges.first?.after).said()
    }

    func testAPartThatCantBeReadIsNoPlanWithoutChanges() throws {
        let delete = change(#""actions": ["delete"]"#)
        XCTAssertEqual(try plan(delete).counts.delete, 1)
        for changes in ["\(delete), 7", "\(delete), {\"address\": \"a.c\"}", change(#""actions": "delete""#), change(#""actions": ["delete", 1]"#)] {
            XCTAssertThrowsError(try plan(changes), changes) { XCTAssertEqual($0 as? TerraformPlan.DecodeError, .unreadable("resource_changes")) }
        }
        for part in ["resource_drift", "output_changes", "action_invocations"] {
            XCTAssertThrowsError(try plan(delete, rest: "\"\(part)\": 7,"), part) { XCTAssertEqual($0 as? TerraformPlan.DecodeError, .unreadable(part)) }
            XCTAssertNoThrow(try plan(delete, rest: "\"\(part)\": null,"), part)
        }
    }

    func testAnActionNobodyKnowsIsRisky() throws {
        for actions in [#"["obliterate"]"#, "[]", #"["delete", "obliterate"]"#] {
            let plan = try plan(change("\"actions\": \(actions)"))
            let change = try XCTUnwrap(plan.resourceChanges.first)
            XCTAssertEqual(change.action, .unknown)
            XCTAssertTrue(change.isRisky)
            XCTAssertTrue(plan.partlyUnderstood, "so it isn't applied from here")
            XCTAssertEqual(plan.counts.sentence, "Plan: 0 to add, 0 to change, 0 to destroy. 1 with an action Overterm doesn't know.")
            XCTAssertEqual(TerraformPlanRows.build(plan).first?.section, .risky)
        }
        let plan = try plan(change(#""actions": ["no-op"]"#))
        XCTAssertEqual(plan.resourceChanges.first?.action, .noop)
        XCTAssertFalse(plan.partlyUnderstood)
    }

    func testMoreChangesThanAreReadIsSaid() throws {
        let one = change(#""actions": ["create"]"#)
        let plan = try plan(Array(repeating: one, count: TerraformPlan.maxResources + 1).joined(separator: ","))
        XCTAssertEqual(plan.resourceChanges.count, TerraformPlan.maxResources)
        XCTAssertTrue(plan.partlyUnderstood)
    }

    func testTheNamesInASensitiveMapArentSaid() throws {
        let users = #""actions": ["update"], "before": {"users": {"alice": "x1"}, "tags": {"a": 1}}, "after": {"users": {"bob": "y"}, "tags": {"a": 2}}"#
        let whole = try plan(change(users + #", "before_sensitive": {"users": true}, "after_sensitive": {"users": true}"#))
        XCTAssertEqual(whole.resourceChanges.first?.changedPaths, ["tags.a", "users"])
        let once = try plan(change(users + #", "before_sensitive": {}, "after_sensitive": {"users": true}"#))
        XCTAssertEqual(once.resourceChanges.first?.changedPaths, ["tags.a", "users"], "one side's mark is enough")
        let part = try plan(change(users + #", "before_sensitive": {"users": {"alice": true}}, "after_sensitive": {"users": {}}"#))
        XCTAssertEqual(part.resourceChanges.first?.changedPaths, ["tags.a", "users.alice", "users.bob"])
    }

    func testWhatOnlyTheStateBeforeMarksIsMasked() throws {
        let secret = #"{"address": "data.a.b", "mode": "data", "type": "a", "name": "b", "values": {"s": "acme-hunter2-SECRET"}, "sensitive_values": {"s": true}}"#
        for module in [#"{"resources": [\#(secret)]}"#, #"{"child_modules": [{"address": "module.m", "resources": [7, \#(secret)]}]}"#] {
            let said = try after(#"{"user_data": "run --with acme-hunter2-SECRET"}"#, marks: "{}", rest: #""prior_state": {"values": {"root_module": \#(module)}},"#)
            XCTAssertEqual(said, "{user_data = (sensitive)}", module)
        }
    }

    func testAMarkOfAnotherShapeMarksAllOfItsValue() throws {
        XCTAssertEqual(try after(#"{"l": ["s3cr3t-one"], "n": "s3cr3t-one!"}"#, marks: #"{"l": {"0": true}}"#), "{l = (sensitive), n = (sensitive)}")
        XCTAssertEqual(try after(#"{"l": ["one"]}"#, marks: #"{"l": [false, true]}"#), "{l = (sensitive)}")
        XCTAssertEqual(try after(#"{"l": "one"}"#, marks: #"{"l": [true]}"#), "{l = (sensitive)}")
        // Nothing marked in it: nothing is hidden.
        XCTAssertEqual(try after(#"{"l": ["one"], "m": {"a": 1}}"#, marks: #"{"l": {}, "m": []}"#), #"{l = ["one"], m = {a = 1}}"#)
        XCTAssertEqual(try after(#"{"l": ["one", "two"]}"#, marks: #"{"l": [false, true]}"#), #"{l = ["one", (sensitive)]}"#)
    }

    func testAValueInAJSONTextIsMasked() throws {
        // jsonencode writes < as \u003c, others write it as it is.
        for written in [#"hun\\u003cter\\\"2-x"#, #"hun<ter\\\"2-x"#] {
            XCTAssertEqual(try after(#"{"pw": "hun<ter\"2-x", "doc": "{\"p\": \"\#(written)\"}"}"#, marks: #"{"pw": true}"#), "{doc = (sensitive), pw = (sensitive)}")
        }
        XCTAssertEqual(TerraformSensitiveValues.forms(of: "plain-one"), ["plain-one"])
    }

    func testValuesThatOverlapLeaveNothing() throws {
        let secrets = TerraformSensitiveValues(["abcd-ef", "ef-ghijkl", "aXaXa"])
        for (text, masked) in [
            ("a.b[\"abcd-ef-ghijkl\"]", "a.b[\"••••••\"]"), ("abcd-efef-ghijkl", "••••••••••••"), ("<aXaXaXa>", "<••••••>"), ("nothing", "nothing"),
        ] {
            XCTAssertEqual(secrets.redact(text), masked)
            XCTAssertEqual(TerraformHashedValues(secrets.exact).redact(text), masked, "what an apply found again masks by")
        }
        let quoted = TerraformHashedValues(["hun<ter\"2-x"])
        XCTAssertEqual(quoted.redact(#"p: "hun\u003cter\"2-x""#), #"p: "••••••""#)
    }

    func testAnInstancesKey() throws {
        let deletes = #""actions": ["delete"]"#
        let plan = try plan(
            [change(deletes, address: #"a.b["x]y"]"#, rest: #""index": "x]y","#), change(deletes, address: #"a.b["z"]"#, rest: #""index": "z","#)].joined(separator: ","))
        XCTAssertEqual(Set(plan.resourceChanges.map(\.foldKey)).count, 1)
        for (address, config) in [
            ("a.b", "a.b"), ("a.b[0]", "a.b"), (#"module.net[0].module.x["a.b[\"]"].a.b["]"]"#, "module.net.module.x.a.b"), ("a.b[0", "a.b[0"),
        ] {
            XCTAssertEqual(TerraformPlanText.configAddress(address), config)
        }
        XCTAssertEqual(TerraformPlanText.withoutLastKey("module.net[0].a.b[1]"), "module.net[0].a.b")
        XCTAssertEqual(TerraformPlanText.withoutLastKey("module.net[0].a.b"), "module.net[0].a.b")
    }

    func testWhatForcesAReplaceInAModuleWithCount() throws {
        let configuration = """
            "configuration": {"root_module": {"module_calls": {"net": {"module": {"resources": [
                {"address": "a.b", "expressions": {"x": {"references": ["var.y"]}}}]}}}}},
            """
        let plan = try plan(
            change(#""actions": ["delete", "create"], "replace_paths": [["x"]]"#, address: "module.net[0].a.b", rest: #""module_address": "module.net[0]","#),
            rest: configuration)
        let change = try XCTUnwrap(plan.resourceChanges.first)
        XCTAssertTrue(TerraformPlanText.riskyLine(change, plan: plan).hasSuffix("forced by x ← var.y"))
    }

    func testAnImportByIdentity() throws {
        let plan = try plan(
            [
                change(#""actions": ["no-op"], "importing": {"identity": {"bucket": "acme", "token": "t0k"}}"#),
                change(#""actions": ["no-op"], "importing": {"unknown": true}"#, address: "a.c"),
            ].joined(separator: ","))
        XCTAssertEqual(plan.counts.imported, 2)
        XCTAssertEqual(plan.resourceChanges.map(\.importingID), [#"{bucket = "acme", token = (sensitive)}"#, "(known after apply)"])
    }

    func testADeposedObjectHasARowOfItsOwn() throws {
        let plan = try plan(
            [change(#""actions": ["delete", "create"]"#), change(#""actions": ["delete"]"#, rest: #""deposed": "ab12cd34","#)].joined(separator: ","))
        let rows = TerraformPlanRows.build(plan)
        XCTAssertEqual(Set(rows.map(\.id)).count, 2)
        XCTAssertEqual(rows.last?.what, "delete its deposed object")
    }

    func testAReplaceThatForgetsDestroysNothing() throws {
        let plan = try plan(change(#""actions": ["create", "forget"]"#))
        XCTAssertEqual(plan.counts.sentence, "Plan: 1 to add, 0 to change, 0 to destroy. 1 to forget.")
        XCTAssertEqual(plan.resourceChanges.first?.isRisky, true)
    }

    func testAKubernetesSecretInAManifest() throws {
        let manifest = #"{"manifest": {"apiVersion": "v1", "kind": "%@", "data": {"k": "aHVudGVy"}, "type": "Opaque"}}"#
        XCTAssertEqual(
            try after(String(format: manifest, "Secret"), marks: "{}"), #"{manifest = {apiVersion = "v1", data = (sensitive), kind = "Secret", type = "Opaque"}}"#)
        XCTAssertTrue(try after(String(format: manifest, "ConfigMap"), marks: "{}").contains("aHVudGVy"))
    }

    func testNamesOfSecrets() {
        for name in [
            "datadog_api_key", "ssh_private_key", "administratorLoginPassword", "aws_secret_access_key", "tls_passphrase", "clientSecret", "api-key", "DB_PASSWORD",
            "primary_connection_string",
        ] {
            XCTAssertTrue(TerraformSecretNames.isSecret(name), name)
        }
        for name in ["secret_name", "password_length", "password_wo_version", "pem", "bypassword", "secret_id", "publicKey", ""] {
            XCTAssertFalse(TerraformSecretNames.isSecret(name), name)
        }
    }

    func testAStatesEntryThatCantBeReadIsLeftOutAlone() throws {
        let one = #"{"address": "a.b", "mode": "managed", "type": "a", "name": "b", "provider_name": "p", "values": {"x": "v"}}"#
        func state(_ resources: String) throws -> TerraformState {
            try TerraformState.decode(
                Data(#"{"format_version": "1.0", "values": {"root_module": {"resources": [\#(resources)], "child_modules": [{"address": "module.m", "resources": [\#(one)]}]}}}"#.utf8))
        }
        XCTAssertEqual(try state("\(one), 7").resources.count, 2)
        XCTAssertTrue(try state("\(one), 7").capped, "said")
        XCTAssertFalse(try state(one).capped)
    }
}
