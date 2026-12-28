import XCTest

@testable import OvertermCore

/// `NSNull()` for none.
private func or(_ value: Any?) -> Any { value ?? NSNull() }

/// The blocks Overterm writes for a person, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): `terraform query`'s lines read
/// and the `import` blocks made of them (TF-N5), a plan's renames and the
/// `moved` and `removed` blocks that say them (TF-N6), and a provider's
/// schema read as the editor's Docs show it (TF-N7). Every line, plan and
/// schema here is made up.
final class TerraformBlocksAnswerTests: XCTestCase {
    static func text(_ json: Any) throws -> String {
        String(decoding: try JSONSerialization.data(withJSONObject: json, options: [.sortedKeys, .withoutEscapingSlashes]), as: UTF8.self)
    }

    static let token = "ghp_" + String(repeating: "a1B2c3D4e5", count: 4)

    // MARK: Import blocks (TF-N5)

    static func found(
        _ id: Any, name: String = "acme-web", type: String = "aws_instance", list: String? = "list.aws_instance.all", identity: Any? = nil, config: String? = nil
    ) -> [String: Any] {
        var body: [String: Any] = [
            "display_name": name, "resource_type": type, "identity": identity ?? ["id": id, "region": "eu-west-1"], "identity_version": 0,
            "resource_object": ["password": "acme-hunter2-SECRET", "id": "\(id)"],
        ]
        if let list { body["address"] = list }
        if let config { body["config"] = config }
        return ["@level": "info", "@message": "found", "type": "list_resource_found", "list_resource_found": body]
    }

    static func value(_ value: TerraformValue) -> Any {
        switch value {
        case .string(let text): ["string": text]
        case .number(let number): ["number": number]
        case .bool(let flag): ["bool": flag]
        case .null: "null"
        case .sensitive: "sensitive"
        case .unknown: "unknown"
        case .list, .object: "other"
        }
    }

    static func said(_ message: TerraformImportBlocks.Message?) -> Any {
        switch message {
        case nil: return NSNull()
        case .start(let list, let type): return ["start": ["list": list, "type": type], "log": message!.logLine]
        case .complete(let list, let type, let total): return ["complete": ["list": list, "type": type, "total": total], "log": message!.logLine]
        case .found(let found):
            return [
                "found": [
                    "list": found.list, "type": found.type, "displayName": found.displayName, "identity": found.identity.mapValues(value),
                    "identityLine": found.identityLine, "suggestedName": found.suggestedName ?? NSNull(), "config": found.config ?? NSNull(),
                    "masked": found.masked, "refusal": found.refusal ?? NSNull(),
                ],
                "log": message!.logLine,
            ]
        }
    }

    static func decode(_ line: [String: Any]) -> TerraformImportBlocks.Message? {
        TerraformImportBlocks.decode(type: line["type"] as? String ?? "", object: line, scrub: TerraformPlan.scrub)
    }

    static func found(_ line: [String: Any]) -> TerraformImportBlocks.Found {
        guard case .found(let found) = decode(line) else { fatalError("not a found line") }
        return found
    }

    static let generated = """
        resource "aws_instance" "all_0" {
          ami           = "ami-0abc"
          instance_type = "t3.micro"
          user_data     = <<EOT
        echo acme
        EOT
          password = "acme-hunter2-SECRET"
          tags = {
            Name = "acme-web"
          }
        }
        """

    nonisolated(unsafe) static let lines: [[String: Any]] = [
        found("i-0abc", config: generated),
        found("i-0abc", name: "acme-heredoc", config: "resource \"aws_instance\" \"x\" {\n  user_data = <<EOT\nexport T=\(token)\nEOT\n  ami = \"ami-1\"\n}"),
        found("x", identity: ["id": ["a": 1]]),
        found("x", name: "empty", identity: [String: Any]()),
        found(token),
        found("q", name: "", identity: ["id": "a\"b${c}%{d}\\e", "n": 3, "b": true]),
        found("i-1", type: "aws instance"),
        found("i-1", name: "spaced", identity: ["the id": "i-1"]),
        found("i-1", name: "nulls", identity: ["id": "i-1", "zone": NSNull()]),
        found("i-1", name: "other type", config: "resource \"aws_s3_bucket\" \"b\" {\n  bucket = \"b\"\n}"),
        found("i-1", name: "odd header", config: "resource \"aws_instance\" {\n  ami = \"a\"\n}"),
        found("a\nb", name: "newline"),
        found("i-1", name: "no address", list: nil),
        found("i-1", name: "keys", config: "resource  \"aws_instance\"   \"web\"  {\n  api_key = \"abc\"\n  user = \"acme\" # a { comment\n  ingress = [\n    {\n      port = 443\n    },\n  ]\n}"),
        found("i-1", name: "templated name", config: "resource \"aws_instance\" \"${x}\" {\n}"),
        found(7, name: "a number"),
        found("i-1", name: "Acme Web #2 (eu)"),
        found("i-1", name: "a\tlong name, with ünïcode — and a dash"),
        ["type": "list_start", "list_start": ["address": "list.aws_instance.all", "resource_type": "aws_instance"]],
        ["type": "list_complete", "list_complete": ["address": "list.aws_instance.all", "resource_type": "aws_instance", "total": 3]],
        ["type": "list_complete", "list_complete": ["address": "list.aws_instance.none"]],
        ["type": "version", "terraform": "1.17.3", "ui": "1.2"],
    ]

    func testTheQuerysLines() throws {
        SharedAnswers.check("terraform", "import-lines", Self.lines.map { SharedAnswers.Case($0, Self.said(Self.decode($0))) })
    }

    func testTheGeneratedBlockMasked() {
        let texts = [
            "resource \"aws_instance\" \"x\" {\n  user_data = <<EOT\nexport T=\(Self.token)\nEOT\n  ami = \"ami-1\"\n}",
            "a == b\n  -x = 1\n{\n\tpassword\t= \"p\"\n\tname = \"n\"",
            "  user_data = <<-EOT\n    echo \(Self.token)\n    EOT\n  after = 1",
            "  secret_arn = \"arn:aws:x\"\n  arn = \"arn:aws:y\"",
            "  tags = {\n    Name = \"{not a brace}\"\n    \"quoted\\\" {\" = 1\n  }\n  next = 2",
            "  open = [\n    1,\n    2",
            "  url = \"https://acme:made-up-pw@db.example.com/x\"\n  plain = \"https://example.com\"",
            "# \(Self.token)\n  ok = true",
            "",
            "  token = <<EOT\nnever closed",
        ]
        SharedAnswers.check(
            "terraform", "import-mask",
            texts.map { text in
                let made = TerraformImportBlocks.mask(text, scrub: TerraformPlan.scrub)
                return SharedAnswers.Case(["hcl": text], ["text": made.text, "masked": made.masked])
            })
    }

    func testTheWords() {
        let words = [
            "Acme-Web 01", "42 things", "—", "", "___", "İstanbul Sunucu", "UPPER_case", String(repeating: "ab ", count: 40), "a_b", "-a", "_a", "a-b",
            String(repeating: "x", count: 129), "a\"b${c}%{d}\\e", "tab\there", "bidi\u{202E}x", "zero\u{200B}width", "line\u{2028}sep",
            "resource \"aws_s3_bucket\" \"logs\" {\n}", "resource \"aws_s3_bucket\" \"${x}\" {\n}", "\n\nresource   \"a\"  \"b\"   {", "resource \"a\" \"b\" {}",
            "resource \"a b\" \"c\" {", "data \"a\" \"b\" {",
        ]
        SharedAnswers.check(
            "terraform", "import-words",
            words.map { word in
                let header = TerraformImportBlocks.header(of: word)
                return SharedAnswers.Case(
                    word,
                    [
                        "name": or(TerraformImportBlocks.name(from: word)), "identifier": TerraformImportBlocks.isIdentifier(word),
                        "quoted": or(TerraformImportBlocks.quoted(word)), "header": or(header.map { [$0.type, $0.name] }),
                    ])
            })
    }

    func testTheBlocksUnderNamesTheRootDoesntHave() throws {
        let config = "resource \"aws_instance\" \"all_0\" {\n  ami = \"ami-0abc\"\n}\n\n\n"
        let first = Self.found("i-1", config: config)
        let second = Self.found("i-2", name: "Acme Web #2 (eu)")
        let quoted = Self.found("i-3", name: "", identity: ["id": "a\"b${c}%{d}\\e", "n": 3, "b": true])
        let masked = Self.found("i-4", name: "masked", config: "resource \"aws_instance\" \"m\" {\n  password = \"p\"\n  ami = \"a\"\n}")
        let refused = Self.found(Self.token)
        let blank = Self.found("i-5", name: "!!!", list: "list.aws_instance")
        let nothing = Self.found("i-6", name: "", list: "")
        let cases: [([[String: Any]], [String])] = [
            ([first, second, quoted, first], ["aws_instance.all_0"]),
            ([first, second, quoted, masked, refused], []),
            ([blank, nothing], ["aws_instance.aws_instance", "aws_instance.imported", "aws_instance.imported_2"]),
            ([second, second], ["aws_instance.acme_web_2_eu", "aws_instance.acme_web_2_eu_2"]),
            ([refused], []),
            ([], ["aws_instance.x"]),
        ]
        SharedAnswers.check(
            "terraform", "import-text",
            cases.map { lines, taken in
                let found = lines.map(Self.found)
                let made = TerraformImportBlocks.text(found, taken: Set(taken))
                return SharedAnswers.Case(["found": lines, "taken": taken], ["text": made.text, "addresses": found.map { or(made.addresses[$0.id]) }])
            })
        let insertions: [(String, String, Bool)] = [("envs/dev", "X\n", false), ("", "X\n", true), ("", "", false), ("a/b", "import {}\n", true)]
        SharedAnswers.check(
            "terraform", "import-insertion",
            insertions.map { root, text, exists in
                let insertion = TerraformImportBlocks.insertion(root: root, text: text, fileExists: exists)
                return SharedAnswers.Case(
                    ["root": root, "text": text, "fileExists": exists], ["file": insertion.file, "line": or(insertion.line), "text": insertion.text])
            })
    }

    func testAlreadyManaged() throws {
        func resource(_ address: String, _ values: Any, mode: String = "managed") -> [String: Any] {
            let parts = address.split(separator: ".").map(String.init)
            return [
                "address": address, "mode": mode, "type": parts[parts.count - 2], "name": parts[parts.count - 1], "provider_name": "registry.terraform.io/hashicorp/aws",
                "values": values, "sensitive_values": [String: Any](),
            ]
        }
        let state: [String: Any] = [
            "format_version": "1.0",
            "values": [
                "root_module": [
                    "resources": [
                        resource("aws_instance.web", ["id": "i-1"]), resource("aws_instance.again", ["id": "i-1"]), resource("aws_instance.blank", ["id": ""]),
                        resource("data.aws_instance.read", ["id": "i-2"], mode: "data"), resource("aws_s3_bucket.b", ["id": "i-3"]),
                    ]
                ]
            ],
        ]
        let lines = [Self.found("i-1"), Self.found("i-2"), Self.found("i-3"), Self.found(""), Self.found("x", name: "number", identity: ["id": 1])]
        SharedAnswers.check(
            "terraform", "import-managed",
            [state, nil].map { (state: [String: Any]?) in
                let decoded = try! state.map { try TerraformState.decode($0) }
                let found = lines.map(Self.found)
                let managed = TerraformImportBlocks.managed(found, state: decoded)
                return SharedAnswers.Case(["found": lines, "state": or(state.map { try! Self.text($0) })], found.map { or(managed[$0.id]) })
            })
    }

    // MARK: Moved and removed blocks (TF-N6)

    static func change(
        _ address: String, _ actions: [String], before: Any = NSNull(), after: Any = NSNull(), reason: String? = nil, provider: String = "aws", data: Bool = false,
        importing: Any? = nil, sensitive: Any? = nil, unknown: Any? = nil
    ) -> [String: Any] {
        var module: String?
        var rest = address
        if let range = address.range(of: #"^(module\.[a-z_]+(\[[^\]]*\])?\.)+"#, options: .regularExpression) {
            module = String(address[range].dropLast())
            rest = String(address[range.upperBound...])
        }
        let parts = rest.replacingOccurrences(of: "data.", with: "").split(separator: ".", maxSplits: 1).map(String.init)
        var change: [String: Any] = ["actions": actions, "before": before, "after": after]
        if let importing { change["importing"] = importing }
        if let sensitive { change["after_sensitive"] = sensitive }
        if let unknown { change["after_unknown"] = unknown }
        var entry: [String: Any] = [
            "address": address, "mode": data ? "data" : "managed", "type": parts[0], "name": parts[1].split(separator: "[").first.map(String.init) ?? parts[1],
            "provider_name": "registry.terraform.io/hashicorp/" + provider, "change": change,
        ]
        if let module { entry["module_address"] = module }
        if let reason { entry["action_reason"] = reason }
        return entry
    }

    static func planned(_ changes: [[String: Any]]) -> [String: Any] {
        ["format_version": "1.2", "terraform_version": "1.17.3", "applyable": true, "complete": true, "resource_changes": changes]
    }

    nonisolated(unsafe) static let plans: [[String: Any]] = [
        // One delete, one create, every value alike.
        planned([
            change("aws_s3_bucket.old", ["delete"], before: ["bucket": "logs", "acl": "private", "tags": ["a": "1"]]),
            change("aws_s3_bucket.logs", ["create"], after: ["bucket": "logs", "acl": "private", "tags": ["a": "1"], "arn": NSNull()], unknown: ["arn": true]),
        ]),
        // The lone pair of its type, a value differing: probably.
        planned([
            change("aws_s3_bucket.old", ["delete"], before: ["bucket": "logs", "acl": "private"]),
            change("aws_s3_bucket.logs", ["create"], after: ["bucket": "logs-2", "acl": "private"]),
        ]),
        // Nothing to compare.
        planned([change("aws_s3_bucket.old", ["delete"], before: ["x": NSNull()]), change("aws_s3_bucket.logs", ["create"], after: ["bucket": "logs"])]),
        // Two deletes match one create equally: left alone.
        planned([
            change("aws_s3_bucket.a", ["delete"], before: ["bucket": "logs"]), change("aws_s3_bucket.b", ["delete"], before: ["bucket": "logs"]),
            change("aws_s3_bucket.c", ["create"], after: ["bucket": "logs"]),
        ]),
        // Two pairs by their values, one to one; another type's lone pair probably.
        planned([
            change("aws_s3_bucket.a", ["delete"], before: ["bucket": "one"]), change("aws_s3_bucket.b", ["delete"], before: ["bucket": "two"]),
            change("aws_s3_bucket.two", ["create"], after: ["bucket": "two"]), change("aws_s3_bucket.one", ["create"], after: ["bucket": "one"]),
            change("aws_instance.x", ["delete"], before: ["ami": "a", "size": 1, "on": true]),
            change("aws_instance.y", ["create"], after: ["ami": "b", "size": 1, "on": false, "extra": [1, 2]]),
        ]),
        // Into a module, keys, another provider, an import, data, sensitive.
        planned([
            change("module.net.aws_subnet.a[0]", ["delete"], before: ["cidr": "10.0.0.0/24"]),
            change("module.net.aws_subnet.b[\"eu\"]", ["create"], after: ["cidr": "10.0.0.0/24"]),
            change("aws_vpc.main", ["delete"], before: ["cidr": "10.0.0.0/16"]),
            change("module.vpc[\"x\"].aws_vpc.main", ["create"], after: ["cidr": "10.0.0.0/16"]),
            change("google_storage_bucket.a", ["delete"], before: ["name": "a"], provider: "google"),
            change("aws_s3_bucket.taken", ["create"], after: ["bucket": "a"], importing: ["id": "a"]),
            change("data.aws_iam_policy.p", ["read"], data: true),
            change("aws_db_instance.old", ["delete"], before: ["password": "made-up-pw", "engine": "pg"]),
            change("aws_db_instance.new", ["create"], after: ["password": "made-up-pw", "engine": "pg"], sensitive: ["password": true]),
        ]),
        // Keep in the cloud: a root block that is gone, not paired.
        planned([
            change("aws_s3_bucket.gone", ["delete"], before: ["bucket": "g"], reason: "delete_because_no_resource_config"),
            change("aws_s3_bucket.counted[1]", ["delete"], before: ["bucket": "c"], reason: "delete_because_no_resource_config"),
            change("module.m.aws_s3_bucket.inner", ["delete"], before: ["bucket": "i"], reason: "delete_because_no_resource_config"),
            change("aws_instance.kept", ["delete"], before: ["ami": "a"], reason: "delete_because_count_index"),
            change("aws_instance.moved_away", ["delete"], before: ["ami": "z"], reason: "delete_because_no_resource_config"),
            change("aws_instance.moved_here", ["create"], after: ["ami": "z"]),
        ]),
        // A replace is neither.
        planned([
            change("aws_s3_bucket.r", ["delete", "create"], before: ["bucket": "a"], after: ["bucket": "a"]),
            change("aws_s3_bucket.s", ["create"], after: ["bucket": "a"]),
        ]),
        planned([]),
    ]

    func testRenamesAndWhatTheySay() throws {
        SharedAnswers.check(
            "terraform", "moved-pairs",
            try Self.plans.map { json in
                let plan = try TerraformPlan.decode(try JSONSerialization.data(withJSONObject: json), scrub: TerraformPlan.scrub)
                let pairs = TerraformMovedBlocks.pairs(plan)
                let said: [Any] = pairs.map { pair in
                    let module: String? = TerraformMovedBlocks.sharedModule(pair) ?? nil
                    return [
                        "from": pair.from, "to": pair.to, "type": pair.type, "confidence": pair.confidence.rawValue, "agreeing": pair.agreeing,
                        "differing": pair.differing, "saidFrom": pair.said(from: pair.from), "saidTo": pair.said(from: pair.to),
                        "shared": TerraformMovedBlocks.sharedModule(pair).map { $0 ?? "" } ?? NSNull(),
                        "block": TerraformMovedBlocks.movedBlock(pair, module: module) ?? NSNull(),
                    ]
                }
                let removable = TerraformMovedBlocks.removable(plan, paired: pairs)
                return SharedAnswers.Case(
                    ["plan": try Self.text(json)],
                    ["pairs": said, "removable": removable, "removed": removable.mapValues { TerraformMovedBlocks.removedBlock($0) ?? "" }])
            })
    }

    func testWhereTheBlocksGo() {
        let blocks: [String: (String, Int)] = [
            "aws_s3_bucket.logs": ("envs/dev/main.tf", 12), "module.net": ("envs/dev/net.tf", 3), "module.net.aws_subnet.b": ("modules/net/subnets.tf", 7),
            "aws_instance.web": ("envs/dev/web.tf", 1), "module.other.aws_x.y": ("modules/other/x.tf", 2),
        ]
        let json = blocks.mapValues { ["file": $0.0, "line": $0.1] }
        let located = blocks.mapValues { TerraformCauseChain.Location(file: $0.0, line: $0.1) }
        let pairings: [(String, String)] = [
            ("aws_s3_bucket.old", "aws_s3_bucket.logs"), ("module.net.aws_subnet.a[0]", "module.net.aws_subnet.b[\"eu\"]"),
            ("aws_subnet.a", "module.net.aws_subnet.b"), ("aws_subnet.a", "module.net[\"k\"].module.inner.aws_subnet.b"), ("aws_s3_bucket.old", "aws_s3_bucket.missing"),
            ("module.net.aws_subnet.a", "aws_s3_bucket.logs"), ("module.other.aws_x.z", "module.other.aws_x.y"), ("aws_x.a", "module.gone.aws_x.b"),
        ]
        SharedAnswers.check(
            "terraform", "moved-insertion",
            pairings.map { from, to in
                let pairing = TerraformMovedBlocks.Pairing(from: from, to: to, type: "t", confidence: .matches, agreeing: [], differing: [])
                let insertion = TerraformMovedBlocks.movedInsertion(pairing, blocks: located)
                return SharedAnswers.Case(
                    ["from": from, "to": to, "blocks": json],
                    or(insertion.map { ["file": $0.file, "line": or($0.line), "text": $0.text] }))
            })
        let removals: [(String, String, [String: (String, Int)])] = [
            ("aws_s3_bucket.gone", "envs/dev", blocks), ("aws_s3_bucket.gone", "", ["a.b": ("main.tf", 1), "c.d": ("b.tf", 1)]),
            ("aws_s3_bucket.gone", "", ["a.b": ("z.tf", 1), "c.d": ("b.tf", 1), "e.f": ("sub/main.tf", 1)]), ("aws_s3_bucket.gone", "nowhere", blocks),
            ("aws_s3_bucket.gone[0]", "envs/dev", blocks), ("aws_s3_bucket.gone", "envs", blocks),
        ]
        SharedAnswers.check(
            "terraform", "removed-insertion",
            removals.map { address, root, blocks in
                let insertion = TerraformMovedBlocks.removedInsertion(
                    address, root: root, blocks: blocks.mapValues { TerraformCauseChain.Location(file: $0.0, line: $0.1) })
                return SharedAnswers.Case(
                    ["address": address, "root": root, "blocks": blocks.mapValues { ["file": $0.0, "line": $0.1] }],
                    or(insertion.map { ["file": $0.file, "line": or($0.line), "text": $0.text] }))
            })
    }

    func testABlockPutIn() {
        let cases: [(String, Int?, String)] = [
            ("a\nb\nc\n", 2, "moved {}\n\n"), ("a\nb", 1, "x"), ("a\nb", 3, "x\n"), ("a\nb", 9, "x\n"), ("a\nb", 0, "x\n"), ("a\nb", nil, "\nremoved {}\n"),
            ("a\n", nil, "x"), ("", nil, "\nx\n"), ("", 1, "x\n"), ("  indented\n", 1, "moved {\n  from = a.b\n}\n"),
        ]
        SharedAnswers.check(
            "terraform", "moved-inserted",
            cases.map { text, line, insert in
                let made = TerraformMovedBlocks.inserted(.init(file: "f.tf", line: line, text: insert), into: text)
                return SharedAnswers.Case(["text": text, "line": or(line), "insert": insert], ["text": made.text, "line": made.line])
            })
    }

    func testWritableAddresses() {
        let addresses = [
            "aws_s3_bucket.logs", "a.b", "ab", "module.net.aws_subnet.a[0]", "module.net[\"eu-1\"].aws_subnet.a[\"x.y\"]", "a.b[\"c\\\"d\"]", "a.b[\"${x}\"]",
            "a.b[\"%{x}\"]", "a.b[\"\"]", "a.b[]", "a.b[-1]", "a.b[1", "a.b.", ".a.b", "a..b", "1a.b", "a.b[\"x\"]c", "a.b[\"x\u{202E}\"]", "a.b[\"tab\there\"]",
            "a-b.c_d", "ünï.code", "a.b[0][1]", "x." + String(repeating: "y", count: 510), "a.b[\"\"\"]", "a .b", "data.aws_x.y",
        ]
        SharedAnswers.check(
            "terraform", "moved-writable",
            addresses.map { address in
                SharedAnswers.Case(address, ["writable": TerraformMovedBlocks.isWritable(address), "removed": or(TerraformMovedBlocks.removedBlock(address))])
            })
    }

    // MARK: A provider's schema (TF-N7)

    static func argument(_ argument: TerraformSchemaDoc.Argument) -> Any {
        [
            "name": argument.name, "type": argument.type, "required": argument.required, "optional": argument.optional, "computed": argument.computed,
            "sensitive": argument.sensitive, "deprecated": argument.deprecated, "description": argument.description, "attributeOnly": argument.isAttributeOnly,
        ]
    }

    static func block(_ block: TerraformSchemaDoc.Block) -> Any {
        [
            "name": block.name, "nesting": block.nesting, "minItems": block.minItems, "maxItems": block.maxItems, "description": block.description,
            "arguments": block.arguments.map(argument), "blocks": block.blocks.map(Self.block),
        ]
    }

    static func nested(_ depth: Int) -> [String: Any] {
        var block: [String: Any] = ["attributes": ["leaf": ["type": "string", "optional": true]]]
        if depth > 0 { block["block_types"] = ["inner": ["nesting_mode": "list", "block": nested(depth - 1)]] }
        return block
    }

    nonisolated(unsafe) static let schemas: [Any] = [
        [
            "format_version": "1.0",
            "provider_schemas": [
                "registry.terraform.io/hashicorp/aws": [
                    "provider": ["version": 0, "block": ["attributes": ["region": ["type": "string", "optional": true]]]],
                    "resource_schemas": [
                        "aws_s3_bucket": [
                            "version": 0,
                            "block": [
                                "description": "  Provides an S3 bucket.\n",
                                "attributes": [
                                    "bucket": ["type": "string", "optional": true, "computed": true, "description": "The bucket's name."],
                                    "arn": ["type": "string", "computed": true],
                                    "tags": ["type": ["map", "string"], "optional": true],
                                    "policy": ["type": "string", "optional": true, "deprecated": true, "description": String(repeating: "é", count: 700)],
                                    "secret": ["type": "string", "required": true, "sensitive": true],
                                    "rules": ["type": ["list", ["object", ["id": "string", "days": "number", "tags": ["set", "string"]]]], "optional": true],
                                    "pair": ["type": ["tuple", ["string", "bool"]], "optional": true],
                                    "anything": ["type": "dynamic", "optional": true],
                                    "untyped": ["optional": true],
                                    "nulltype": ["type": NSNull(), "optional": true],
                                    "wide": ["type": ["object", Dictionary(uniqueKeysWithValues: (0..<40).map { ("field_\($0)", "string") })], "optional": true],
                                ],
                                "block_types": [
                                    "versioning": [
                                        "nesting_mode": "list", "max_items": 1,
                                        "block": ["description": "Versioning.", "attributes": ["enabled": ["type": "bool", "optional": true]]],
                                    ],
                                    "deep": ["nesting_mode": "set", "min_items": 1, "block": nested(7)],
                                    "bare": ["nesting_mode": "single"],
                                    "defaulted": ["block": ["attributes": [String: Any]()]],
                                ],
                            ],
                        ],
                        "aws_broken": ["version": 0],
                        "aws_odd": "not an object",
                    ],
                    "data_source_schemas": [
                        "aws_s3_bucket": ["version": 0, "block": ["deprecated": true, "attributes": ["bucket": ["type": "string", "required": true]]]]
                    ],
                ],
                "registry.terraform.io/acme/cloud": [
                    "resource_schemas": [
                        "cloud_thing": [
                            "block": [
                                "attributes": [
                                    "settings": [
                                        "nested_type": [
                                            "nesting_mode": "list",
                                            "attributes": ["mode": ["type": "string"], "count": ["type": "number"], "odd": ["optional": true]],
                                        ],
                                        "optional": true,
                                    ],
                                    "single": ["nested_type": ["nesting_mode": "single", "attributes": ["a": ["type": "bool"]]], "optional": true],
                                    "mapped": ["nested_type": ["nesting_mode": "map", "attributes": [String: Any]()], "optional": true],
                                    "set": ["nested_type": ["nesting_mode": "set", "attributes": ["s": ["type": "string"]]], "optional": true],
                                ]
                            ]
                        ],
                        "thing": ["block": [String: Any]()],
                    ]
                ],
                "terraform.io/builtin/terraform": ["resource_schemas": ["terraform_data": ["block": ["attributes": ["input": ["type": "dynamic", "optional": true]]]]]],
                "registry.example.com/acme/aws": ["resource_schemas": ["other_aws": ["block": [String: Any]()]]],
                "not-a-provider": "nope",
            ],
        ],
        ["format_version": "1.0"],
        ["format_version": "1.0", "provider_schemas": [String: Any]()],
        "a string",
        ["provider_schemas": ["registry.terraform.io/acme/weird name": ["resource_schemas": ["weird name_x": ["block": [String: Any]()]]]]],
    ]

    func testSchemasAsDocsSayThem() throws {
        SharedAnswers.check(
            "terraform", "schema-docs",
            try Self.schemas.map { json in
                let data = try JSONSerialization.data(withJSONObject: json, options: [.fragmentsAllowed])
                let input = ["schema": String(decoding: try JSONSerialization.data(withJSONObject: json, options: [.sortedKeys, .fragmentsAllowed]), as: UTF8.self)]
                do {
                    let schemas = try TerraformProviderSchemas.decode(data)
                    let docs: [Any] = schemas.docs.keys.sorted().map { key in
                        let doc = schemas.docs[key]!
                        return [
                            "key": key, "kind": doc.kind.rawValue, "title": doc.kind.title, "type": doc.type, "provider": doc.provider, "description": doc.description,
                            "deprecated": doc.deprecated, "arguments": doc.arguments.map(Self.argument), "blocks": doc.blocks.map(Self.block),
                            "registry": doc.registryURL(version: "5.80.0")?.absoluteString ?? NSNull(),
                            "registryLatest": doc.registryURL(version: nil)?.absoluteString ?? NSNull(),
                            "registryOddVersion": doc.registryURL(version: "5.80.0/../x")?.absoluteString ?? NSNull(), "bytes": doc.approximateBytes,
                        ]
                    }
                    return SharedAnswers.Case(input, ["docs": docs, "count": schemas.count, "bytes": schemas.approximateBytes])
                } catch {
                    return SharedAnswers.Case(input, ["error": "\(error)"])
                }
            })
    }

    func testTypesAsHCLWritesThem() throws {
        var deep: Any = "string"
        for _ in 0..<10 { deep = ["list", deep] }
        let types: [Any] = [
            "string", ["list", "string"], ["set", ["map", "number"]], ["object", ["b": "bool", "a": ["list", "string"]]], ["tuple", ["string", ["list", "bool"]]],
            ["object", [String: Any]()], ["tuple", [Any]()], ["list"], ["list", "string", "extra"], ["weird", "string"], [1, "string"], 7, NSNull(), deep,
            ["object", Dictionary(uniqueKeysWithValues: (0..<30).map { ("f\($0)", "string") })], ["object", "not an object"], ["tuple", "not a list"],
        ]
        SharedAnswers.check(
            "terraform", "schema-type-name",
            try types.map { type in
                SharedAnswers.Case(
                    ["type": String(decoding: try JSONSerialization.data(withJSONObject: type, options: [.sortedKeys, .fragmentsAllowed]), as: UTF8.self)],
                    TerraformProviderSchemas.typeName(type))
            })
    }
}
