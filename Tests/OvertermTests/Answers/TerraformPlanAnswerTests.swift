import XCTest

@testable import OvertermCore
@testable import OvertermTerraform

/// A plan as its page shows it, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): its rows under every filter, chip and grouping,
/// what each says, the chains from a replace down to the line this branch
/// changed, and one resource's attributes before and after. Every plan here
/// is made up.
@MainActor
final class TerraformPlanAnswerTests: XCTestCase {
    // MARK: Plans

    static func text(_ json: Any) throws -> String {
        String(decoding: try JSONSerialization.data(withJSONObject: json, options: [.sortedKeys, .withoutEscapingSlashes]), as: UTF8.self)
    }

    static func plan(_ text: String) throws -> TerraformPlan { try TerraformPlan.decode(Data(text.utf8), scrub: TerraformPlan.scrub) }

    /// One of `resource_changes`, its address made of its parts.
    static func change(
        _ name: String, _ actions: [String], type: String = "acme_disk", module: String? = nil, index: Any? = nil, provider: String = "acme", data: Bool = false,
        before: Any = NSNull(), after: Any = NSNull(), reason: String? = nil, forcing: [[Any]] = [], previous: String? = nil, importing: Any? = nil,
        deposed: String? = nil, more: [String: Any] = [:]
    ) -> [String: Any] {
        let key = index.map { $0 is String ? "[\"\($0)\"]" : "[\($0)]" } ?? ""
        var change: [String: Any] = ["actions": actions, "before": before, "after": after]
        if !forcing.isEmpty { change["replace_paths"] = forcing }
        if let importing { change["importing"] = importing }
        change.merge(more) { $1 }
        var entry: [String: Any] = [
            "address": (module.map { $0 + "." } ?? "") + (data ? "data." : "") + type + "." + name + key, "mode": data ? "data" : "managed", "type": type, "name": name,
            "provider_name": "registry.terraform.io/hashicorp/" + provider, "change": change,
        ]
        if let module { entry["module_address"] = module }
        if let index { entry["index"] = index }
        if let reason { entry["action_reason"] = reason }
        if let previous { entry["previous_address"] = previous }
        if let deposed { entry["deposed"] = deposed }
        return entry
    }

    static func planned(_ changes: [[String: Any]], drift: [[String: Any]] = [], more: [String: Any] = [:]) -> [String: Any] {
        var plan: [String: Any] = ["format_version": "1.2", "terraform_version": "1.17.3", "applyable": true, "complete": true, "resource_changes": changes]
        if !drift.isEmpty { plan["resource_drift"] = drift }
        plan.merge(more) { $1 }
        return plan
    }

    /// Something of everything.
    static let many: [String: Any] = planned(
        [
            change("same", ["no-op"], before: ["size": 1], after: ["size": 1]),
            change("logs", ["update"], type: "aws_s3_bucket", index: "a", provider: "aws", before: ["tags": ["a": "1"]], after: ["tags": ["a": "2"]]),
            change("logs", ["update"], type: "aws_s3_bucket", index: "b", provider: "aws", before: ["tags": ["a": "1"]], after: ["tags": ["a": "2"]]),
            change("logs", ["update"], type: "aws_s3_bucket", index: "c", provider: "aws", before: ["acl": "x"], after: ["acl": "y"]),
            change("old", ["delete"], before: ["size": 1], reason: "delete_because_no_resource_config"),
            change("new", ["create"], after: ["size": 1]),
            change("api", ["delete", "create"], before: ["engine": "a"], after: ["engine": "b"], reason: "replace_because_cannot_update", forcing: [["engine"]]),
            change(
                "db", ["create", "delete"], module: "module.net", index: 0, before: ["a": 1, "d": [["size": 1]]], after: ["a": 2, "d": [["size": 2]]],
                reason: "replace_because_cannot_update", forcing: [["a"], ["d", 0, "size"]]),
            change("kept", ["create", "forget"], before: ["a": 1], after: ["a": 2]),
            change("left", ["forget"], module: "module.net[\"eu.1\"].module.inner", before: ["a": 1]),
            change("api", ["delete"], before: ["engine": "0"], deposed: "ab12cd34"),
            change("tainted", ["delete", "create"], reason: "replace_because_tainted"),
            change("odd", ["delete", "create"], reason: "replace_because_of_something_new"),
            change("moved", ["no-op"], previous: "acme_disk.before"),
            change("moved_too", ["update"], before: ["a": 1], after: ["a": 2], previous: "module.gone.acme_disk.moved_too"),
            change("taken", ["no-op"], importing: ["id": "disk-1"]),
            change("taken_and_moved", ["no-op"], previous: "acme_disk.elsewhere", importing: ["id": "disk-2"]),
            change("taken_and_changed", ["update"], before: ["a": 1], after: ["a": 2], importing: ["id": "disk-3"]),
            change("policy", ["read"], type: "aws_iam_policy_document", provider: "aws", data: true),
            change("other", ["read"], type: "aws_iam_policy_document", module: "module.net", provider: "aws", data: true),
        ],
        drift: [
            change("logs", ["update"], type: "aws_s3_bucket", index: "a", provider: "aws", before: ["tags": ["a": "0"], "b": 1], after: ["tags": ["a": "1"], "b": 2]),
            change("gone", ["delete"], module: "module.net", before: ["a": 1]),
        ],
        more: [
            "action_invocations": [
                ["address": "action.aws_lambda_invoke.acme", "type": "aws_lambda_invoke", "name": "acme", "provider_name": "aws"],
                [
                    "address": "module.net.action.local_command.globex", "type": "local_command", "name": "globex", "provider_name": "local",
                    "lifecycle_action_trigger": ["triggering_resource_address": "acme_disk.new", "action_trigger_event": "AfterCreate"],
                ],
            ]
        ])

    static func rows(_ rows: [TerraformPlanRow]) -> [[String: Any]] {
        rows.map { row in
            [
                "section": row.section.rawValue, "sign": row.symbol, "address": row.address, "what": row.what, "count": row.count,
                "members": row.members.map(\.address),
            ]
        }
    }

    // MARK: Rows

    func testRows() throws {
        let one = Self.planned([Self.change("only", ["read"], data: true)])
        let empty = Self.planned([])
        let filters = [
            "", " ", "logs", "LOGS", "disk.before", "module.net", "type:aws_s3", "type:aws_iam|aws_s3", "TYPE:AWS_S3_BUCKET", "type:", "type:|", "module:root", "module:net",
            "module:eu.1", "module:root|inner", "provider:aws", "provider:hashicorp", "provider:local", "type:disk api", "type:disk type:x", "api type:disk module:root", "a  b",
            "a\tb", "type:disk a  b", "x:y", "line:", "[\"a\"]", "moved_too",
        ]
        let chips: [[TerraformPlanRows.Chip]] =
            TerraformPlanRows.Chip.allCases.map { [$0] } + [[.moved, .imported], [.drift, .create], [.replace, .delete], [.update, .imported]]
        var cases: [SharedAnswers.Case] = []
        let many = try Self.text(Self.many)
        func ask(_ text: String, _ filter: String, _ chips: [TerraformPlanRows.Chip]) throws {
            cases.append(
                .init(
                    ["plan": text, "filter": filter, "chips": chips.map(\.rawValue)],
                    Self.rows(TerraformPlanRows.build(try Self.plan(text), filter: filter, chips: Set(chips)))))
        }
        for text in [try Self.text(one), try Self.text(empty)] { try ask(text, "", []) }
        for filter in filters { try ask(many, filter, []) }
        for chips in chips { try ask(many, "", chips) }
        try ask(many, "type:disk", [.update, .moved])
        SharedAnswers.check("terraform", "plan-rows", cases)
    }

    func testGroups() throws {
        var cases: [SharedAnswers.Case] = []
        let text = try Self.text(Self.many)
        let plan = try Self.plan(text)
        for grouping in TerraformPlanRows.Grouping.allCases {
            for filter in ["", "logs", "nothing"] {
                let groups = TerraformPlanRows.groups(plan, filter: filter, grouping: grouping)
                cases.append(
                    .init(
                        ["plan": text, "filter": filter, "by": grouping.rawValue],
                        groups.map { ["title": $0.title ?? NSNull(), "resources": $0.resources, "rows": Self.rows($0.rows)] as [String: Any] }))
            }
        }
        SharedAnswers.check("terraform", "plan-groups", cases)
    }

    // MARK: Causes

    static let configuration: [String: Any] = [
        "configuration": [
            "root_module": [
                "resources": [
                    [
                        "address": "acme_disk.api", "mode": "managed", "type": "acme_disk", "name": "api",
                        "expressions": [
                            "engine": ["references": ["var.engine", "local.suffix", "acme_disk.new.id", "acme_disk.new", "var.late"]], "size": ["constant_value": 3],
                            "disk": [["size": ["references": ["var.sizes[\"api\"]", "var.sizes"]]]], "plain": ["references": ["var.plain"]],
                        ],
                    ]
                ]
            ]
        ]
    ]

    func testChains() throws {
        let main = """
            # What the disks need.
            variable "engine" {
              type    = string
              default = "a"
            }

            variable "sizes" {
              type = map(number)
            }
            variable "plain" { default = "x" }

            locals {
              prefix = "acme"
              suffix = "${local.prefix}-b"
            }

            resource "acme_disk" "api" {
              engine = "${var.engine}-${local.suffix}"
            }

            """
        func changed(_ forcing: [[Any]], reason: String? = nil, actions: [String] = ["delete", "create"]) -> [String: Any] {
            Self.change("api", actions, before: ["engine": "a"], after: ["engine": "b"], reason: reason, forcing: forcing)
        }
        let config = [["envs/prod/main.tf", main]]
        let values = [["envs/prod/terraform.tfvars", "engine = \"b\"\n"], ["envs/prod/prod.tfvars", "\n# later\nsizes = { api = 3 }\nengine = \"c\"\n"]]
        let lines: [String: [Int]] = ["envs/prod/prod.tfvars": [4], "envs/prod/main.tf": [11]]
        let asked: [(changes: [[String: Any]], config: [[String]], values: [[String]], lines: [String: [Int]])] = [
            ([changed([["engine"]])], config, values, lines),
            ([changed([["engine"]])], config, [], ["envs/prod/main.tf": [4]]),
            ([changed([["engine"]])], [], [], [:]),
            ([changed([["disk", 0, "size"], ["plain"], ["size"], ["engine"]])], config, values, lines),
            ([changed([["unread"]])], config, values, lines),
            ([changed([], reason: "replace_because_tainted")], config, values, lines),
            ([changed([], reason: "replace_because_of_something_new")], config, values, lines),
            ([changed([], reason: "delete_because_no_resource_config", actions: ["delete"])], config, values, lines),
            ([changed([["engine"]], actions: ["update"])], config, values, lines),
            ([changed([["engine"]])], config, [["envs/prod/x.auto.tfvars.json", "{\"engine\": \"z\"}"]], lines),
            ([changed([["engine"]]), Self.change("old", ["delete"], reason: "delete_because_count_index")], config, values, ["envs/prod/prod.tfvars": [1, 2, 3, 4]]),
        ]
        let cases = try asked.map { ask in
            let text = try Self.text(Self.planned(ask.changes, more: Self.configuration))
            let plan = try Self.plan(text)
            let sources = TerraformCauseChain.Sources.make(
                config: ask.config.map { (path: $0[0], text: $0[1]) }, varFiles: ask.values.map { (path: $0[0], text: $0[1]) })
            let chains = TerraformCauseChain.chains(plan: plan, sources: sources, changed: ask.lines.mapValues(Set.init))
            let led = TerraformCauseChain.causedByChangedLines(plan: plan, chains: chains)
            return SharedAnswers.Case(
                ["plan": text, "config": ask.config, "values": ask.values, "lines": ask.lines] as [String: Any],
                [
                    "chains": chains.mapValues(TerraformCauseChain.said),
                    "from": led.mapValues { lines in Dictionary(uniqueKeysWithValues: lines.map { ("\($0.key)", $0.value.map(\.address)) }) },
                ] as [String: Any])
        }
        SharedAnswers.check("terraform", "plan-causes", cases)
    }

    func testAtLine() {
        let words = [
            "", ":", ":3", "prod.tfvars", "PROD.tfvars", "prod.tfvars:4", "prod.tfvars:5", "prod.tfvars:3-4", "prod.tfvars:4-3", "prod.tfvars:3-", "prod.tfvars:x", "a:b:4", "main.tf",
            "envs/prod/prod.tfvars:4-4",
        ]
        let links = [TerraformCauseChain.Link(text: "", kind: .line, location: .init(file: "envs/prod/prod.tfvars", line: 4))]
        SharedAnswers.check(
            "terraform", "plan-at-line",
            words.map { word in .init(["word": word, "file": "envs/prod/prod.tfvars", "line": 4], TerraformCauseChain.LineQuery(word).map { $0.matches(links) } ?? NSNull()) })
    }

    func testChangedLines() {
        let head = "diff --git a/main.tf b/main.tf\nindex 1..2 100644\n--- a/main.tf\n+++ b/main.tf\n"
        let diffs = [
            "", head + "@@ -3 +3 @@\n-a\n+b\n", head + "@@ -3,0 +4,2 @@ resource \"x\" \"y\" {\n+a\n+b\n@@ -9,2 +11,0 @@\n-a\n-b\n@@ -20,2 +20 @@\n-a\n-b\n+c\n",
            "--- /dev/null\n+++ b/envs/new.tfvars\n@@ -0,0 +1,3 @@\n+a\n+b\n+c\n", "--- a/gone.tf\n+++ /dev/null\n@@ -1,3 +0,0 @@\n-a\n-b\n-c\n",
            "--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-a\n+b\n" + head + "@@ -1 +1 @@\n-a\n+b\n",
            "--- a/envs/prod.tfvars.json\n+++ b/envs/prod.tfvars.json\n@@ -2 +2 @@\n-a\n+b\n", head + "@@ -x +y @@\n", "@@ -1 +1 @@\n-a\n+b\n",
        ]
        SharedAnswers.check(
            "terraform", "plan-changed-lines", diffs.map { diff in .init(["diff": diff], TerraformChangedLines.parse(diff).mapValues { $0.sorted() }) })
    }

    // MARK: Attributes

    static let policy = #"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"arn:aws:s3:::acme/*"}]}"#

    func testAttributes() throws {
        let script = (1...30).map { "echo acme-\($0)" }.joined(separator: "\n")
        let asked: [[String: Any]] = [
            Self.change("a", ["update"], before: ["size": 1, "name": "a", "on": true], after: ["size": 2, "name": "a", "on": true]),
            Self.change("a", ["create"], after: ["size": 2, "tags": ["a": "1", "b": "2"], "list": [1, 2]]),
            Self.change("a", ["delete"], before: ["size": 2, "tags": ["a": "1"]]),
            Self.change(
                "a", ["delete", "create"], before: ["engine": "a", "disk": [["size": 1, "kind": "x"]]], after: ["engine": "b", "disk": [["size": 2, "kind": "x"]]],
                forcing: [["engine"], ["disk", 0, "size"]]),
            Self.change(
                "a", ["update"], before: ["password": "one", "size": 1], after: ["password": "two", "size": 1],
                more: ["before_sensitive": ["password": true], "after_sensitive": ["password": true]]),
            Self.change("a", ["update"], before: ["id": "x", "size": 1], after: ["size": 2], more: ["after_unknown": ["id": true]]),
            Self.change("a", ["update"], before: ["policy": Self.policy, "name": "a"], after: ["policy": Self.policy.replacingOccurrences(of: "GetObject", with: "*"), "name": "a"]),
            Self.change("a", ["update"], before: ["script": script], after: ["script": script.replacingOccurrences(of: "acme-15", with: "globex-15")]),
            Self.change("a", ["update"], before: ["script": script], after: ["script": script + "\necho last"]),
            Self.change("a", ["update"], before: ["script": "a\n" + script], after: ["script": script]),
            Self.change("a", ["update"], before: ["list": ["a", "b"]], after: ["list": ["a", "c", "d"]]),
            Self.change("a", ["update"], before: ["empty": [String: Any](), "list": [Any](), "none": NSNull()], after: ["empty": ["a": 1], "list": [1], "none": 1]),
            Self.change("a", ["update"], before: ["bidi": "a"], after: ["bidi": "a\u{202E}b"]),
            Self.change("a", ["update"], before: ["n": 1.5, "text": String(repeating: "x", count: 500)], after: ["n": 2, "text": String(repeating: "y", count: 500)]),
        ]
        let cases = try asked.map { change in
            let text = try Self.text(Self.planned([change]))
            let diff = TerraformAttributeDiff.lines(try Self.plan(text).resourceChanges[0])
            return SharedAnswers.Case(
                ["plan": text],
                [
                    "unchanged": diff.unchanged,
                    "changed": diff.lines.map { line in
                        [
                            "path": line.path, "before": line.before ?? NSNull(), "after": line.after ?? NSNull(), "forces": line.forces,
                            "lines": line.text.map { $0.map(\.said) } ?? NSNull(),
                        ] as [String: Any]
                    },
                ] as [String: Any])
        }
        SharedAnswers.check("terraform", "plan-attributes", cases)
    }
}
