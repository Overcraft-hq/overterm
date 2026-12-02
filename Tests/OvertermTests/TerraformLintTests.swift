import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermTerraform

/// Lint (TF-N2): tflint's, trivy's and checkov's JSON read by the
/// allow-list and masked, their fixed lines and scrubbed environment, the
/// join to a plan's resources, and stand-in scanners run as Overterm runs
/// them — never a real one, never the network.
@MainActor
final class TerraformLintTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-tf-lint-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        TerraformScanBinaries.standIns = [:]
        TerraformScanResults.shared.reset()
        try? FileManager.default.removeItem(at: folder)
    }

    static let tflintJSON = """
        {"issues":[
          {"rule":{"name":"terraform_unused_declarations","severity":"warning","link":"https://example.test/r"},
           "message":"variable \\"acme_unused\\" is declared but not used",
           "range":{"filename":"main.tf","start":{"line":1,"column":1},"end":{"line":1,"column":22}},"callers":[]},
          {"rule":{"name":"aws_instance_invalid_type","severity":"error"},
           "message":"password = \\"acme-hunter2-SECRET\\" is not a valid type",
           "range":{"filename":"/elsewhere/../../etc/passwd","start":{"line":7,"column":3},"end":{"line":7,"column":9}}},
          {"rule":{"name":"bad rule; rm -rf","severity":"warning"},"message":"dropped","range":{"filename":"main.tf","start":{"line":2}}}
        ],"errors":[{"message":"Failed to load plugin acme","severity":"error"}]}
        """

    static let trivyJSON = """
        {"SchemaVersion":2,"Results":[{"Target":"main.tf","Class":"config","Type":"terraform","Misconfigurations":[
          {"ID":"AVD-AWS-0086","AVDID":"AVD-AWS-0086","Title":"S3 public access","Message":"Bucket https://u:tok-acme-123@acme.test has no block","Severity":"HIGH","Status":"FAIL",
           "CauseMetadata":{"Resource":"aws_s3_bucket.logs","StartLine":5,"EndLine":9,"Code":{"Lines":[{"Content":"SECRET-CODE"}]}}},
          {"ID":"AVD-AWS-0001","Message":"passed","Severity":"LOW","Status":"PASS","CauseMetadata":{"Resource":"aws_s3_bucket.logs","StartLine":5}}
        ]}]}
        """

    static let checkovJSON = """
        {"check_type":"terraform","results":{"passed_checks":[],"failed_checks":[
          {"check_id":"CKV_AWS_18","check_name":"Ensure the S3 bucket has access logging enabled","file_path":"/main.tf","file_abs_path":"/x/main.tf",
           "file_line_range":[5,9],"resource":"module.net.aws_s3_bucket.logs[0]","severity":null,"guideline":"https://example.test"},
          {"check_id":"CKV_AWS_19","check_name":"Ensure all data stored in the S3 bucket is securely encrypted","file_path":"/main.tf",
           "file_line_range":[12,14],"resource":"not an address!","severity":"LOW"}
        ]},"summary":{"failed":2}}
        """

    // MARK: Reading

    func testTflintIsReadByItsAllowList() throws {
        let parsed = try TerraformScanParse.findings(.tflint, Data(Self.tflintJSON.utf8), rootPath: "envs/dev", folder: "/x/acme/envs/dev").get()
        XCTAssertEqual(parsed.findings.map(\.rule), ["aws_instance_invalid_type", "terraform_unused_declarations"])
        let error = parsed.findings[0]
        XCTAssertEqual(error.severity, .error)
        XCTAssertNil(error.file, "a path walking out is left out")
        XCTAssertFalse(error.message.contains("acme-hunter2-SECRET"), error.message)
        XCTAssertTrue(error.message.contains("••••••"))
        let warning = parsed.findings[1]
        XCTAssertEqual(warning.file, "envs/dev/main.tf")
        XCTAssertEqual([warning.line, warning.column, warning.endLine, warning.endColumn], [1, 1, 1, 22])
        XCTAssertEqual(warning.level, "WARNING")
        XCTAssertEqual(TerraformScanParse.tflintFailure(Data(Self.tflintJSON.utf8)), "Failed to load plugin acme")
    }

    func testTrivyKeepsFailuresAndNeverTheCode() throws {
        let parsed = try TerraformScanParse.findings(.trivy, Data(Self.trivyJSON.utf8), rootPath: "", folder: "/x/acme").get()
        XCTAssertEqual(parsed.findings.count, 1)
        let finding = parsed.findings[0]
        XCTAssertEqual(finding.rule, "AVD-AWS-0086")
        XCTAssertEqual(finding.severity, .error)
        XCTAssertEqual(finding.file, "main.tf")
        XCTAssertEqual(finding.address, "aws_s3_bucket.logs")
        XCTAssertEqual([finding.line, finding.endLine], [5, 9])
        XCTAssertFalse(finding.message.contains("tok-acme-123"), finding.message)
        XCTAssertFalse("\(finding)".contains("SECRET-CODE"))
    }

    func testCheckovReadsItsReportAndASummaryAlone() throws {
        let parsed = try TerraformScanParse.findings(.checkov, Data(Self.checkovJSON.utf8), rootPath: "envs/dev", folder: "/x").get()
        XCTAssertEqual(parsed.findings.map(\.rule), ["CKV_AWS_18", "CKV_AWS_19"])
        XCTAssertEqual(parsed.findings[0].file, "envs/dev/main.tf")
        XCTAssertEqual(parsed.findings[0].address, "module.net.aws_s3_bucket.logs", "kept bare: an instance key may hold anything")
        XCTAssertEqual(parsed.findings[0].severity, .warning, "no severity without its platform: a warning")
        XCTAssertNil(parsed.findings[1].address)
        XCTAssertEqual(parsed.findings[1].severity, .info)
        let empty = try TerraformScanParse.findings(.checkov, Data(#"{"passed":0,"failed":0,"resource_count":0}"#.utf8), rootPath: "", folder: "/x").get()
        XCTAssertTrue(empty.findings.isEmpty)
        let list = try TerraformScanParse.findings(.checkov, Data("[\(Self.checkovJSON)]".utf8), rootPath: "", folder: "/x").get()
        XCTAssertEqual(list.findings.count, 2)
    }

    func testWhatIsNotJSONFails() {
        guard case .failure = TerraformScanParse.findings(.trivy, Data("panic: oops".utf8), rootPath: "", folder: "/x") else {
            return XCTFail("not JSON read")
        }
        let result = TerraformRun.Result(status: 1, stdout: Data("oops".utf8), stderr: "\nError: AWS_SECRET=postgres://u:pw@db/x broke\n")
        XCTAssertEqual(TerraformScan.outcome(.trivy, result, rootPath: "", folder: "/x"), .failed("Error: AWS_SECRET=postgres://u:••••••@db/x broke"))
        let timedOut = TerraformRun.Result(status: 143, stdout: Data(), stderr: "", timedOut: true)
        guard case .failed(let why) = TerraformScan.outcome(.checkov, timedOut, rootPath: "", folder: "/x") else { return XCTFail() }
        XCTAssertTrue(why.contains("120 s"))
    }

    /// What isn't the tool's report fails, never "no findings".
    func testOnlyAReportIsRead() {
        for (tool, text) in [(TerraformScanner.checkov, "{}"), (.trivy, "null"), (.tflint, #"{"errors":[]}"#), (.checkov, "[]")] {
            guard case .failure(.notReport) = TerraformScanParse.findings(tool, Data(text.utf8), rootPath: "", folder: "/x") else {
                return XCTFail("\(tool) \(text)")
            }
        }
        XCTAssertNoThrow(try TerraformScanParse.findings(.trivy, Data(#"{"SchemaVersion":2}"#.utf8), rootPath: "", folder: "/x").get())
    }

    func testFieldsByTheirShape() throws {
        let checkov = #"{"results":{"failed_checks":[{"check_id":"CKV_1","check_name":"n","file_path":"/main.tf","file_line_range":[null,14]}]}}"#
        let finding = try XCTUnwrap(try TerraformScanParse.findings(.checkov, Data(checkov.utf8), rootPath: "", folder: "/x").get().findings.first)
        XCTAssertNil(finding.line, "no start, no line")
        XCTAssertNil(finding.endLine)
        XCTAssertEqual(TerraformScanParse.address(#"aws_s3_bucket.logs["blue]green"]"#), "aws_s3_bucket.logs")
        XCTAssertEqual(TerraformScanParse.address(#"module.a["AKIAABCDEFGHIJKLMNOP"].aws_iam_user.u[0]"#), "module.a.aws_iam_user.u")
        XCTAssertNil(TerraformScanParse.address(#"aws_s3_bucket.logs["open"#))
        XCTAssertNil(TerraformScanParse.file("/other/main.tf", rootPath: "envs/dev", folder: "/work/envs/dev"), "outside the root")
        XCTAssertEqual(TerraformScanParse.file("/work/envs/dev/a.tf", rootPath: "envs/dev", folder: "/work/envs/dev"), "envs/dev/a.tf")
        XCTAssertEqual(TerraformScanParse.file("/main.tf", rootPath: "envs/dev", folder: "/work/envs/dev", rootRelative: true), "envs/dev/main.tf")
        // Two at one line, different columns: both kept.
        let tflint =
            #"{"issues":[{"rule":{"name":"r"},"message":"m","range":{"filename":"a.tf","start":{"line":1,"column":8}}},{"rule":{"name":"r"},"message":"m","range":{"filename":"a.tf","start":{"line":1,"column":34}}}]}"#
        XCTAssertEqual(try TerraformScanParse.findings(.tflint, Data(tflint.utf8), rootPath: "", folder: "/x").get().findings.count, 2)
    }

    /// An exit that says the run failed is a failure, whatever it printed.
    func testExitStatusesByTool() {
        let report = Data(Self.tflintJSON.utf8)
        func outcome(_ tool: TerraformScanner, _ status: Int32, _ data: Data) -> TerraformScanOutcome {
            TerraformScan.outcome(tool, TerraformRun.Result(status: status, stdout: data, stderr: "boom\n"), rootPath: "", folder: "/x")
        }
        XCTAssertEqual(outcome(.tflint, 1, report), .failed("Failed to load plugin acme"))
        XCTAssertEqual(outcome(.tflint, 2, report).findings.count, 2)
        XCTAssertEqual(outcome(.tflint, 3, report).findings.count, 2)
        XCTAssertEqual(outcome(.checkov, 1, Data(Self.checkovJSON.utf8)).findings.count, 2)
        XCTAssertEqual(outcome(.checkov, 2, Data(Self.checkovJSON.utf8)), .failed("boom"))
        XCTAssertEqual(outcome(.trivy, 1, Data(Self.trivyJSON.utf8)), .failed("boom"))
    }

    func testTheCapCountsTheRest() throws {
        let issues = (1...(TerraformScanParse.limit + 7)).map {
            #"{"rule":{"name":"r\#($0)","severity":"notice"},"message":"m","range":{"filename":"main.tf","start":{"line":\#($0)}}}"#
        }
        let parsed = try TerraformScanParse.findings(.tflint, Data(#"{"issues":[\#(issues.joined(separator: ","))]}"#.utf8), rootPath: "", folder: "/x").get()
        XCTAssertEqual(parsed.findings.count, TerraformScanParse.limit)
        XCTAssertEqual(parsed.more, 7)
    }

    func testMasking() {
        XCTAssertEqual(TerraformScanMask.text("a\n\tb  c"), "a b c")
        XCTAssertEqual(TerraformScanMask.text(#"db_password = "hunter2" region = "eu""#), #"db_password = "••••••" region = "eu""#)
        XCTAssertEqual(TerraformScanMask.text("key AKIAABCDEFGHIJKLMNOP here"), "key •••••• here")
        XCTAssertEqual(TerraformScanMask.text(#"password = "hun\"ter2" next"#), #"password = "••••••" next"#)
        XCTAssertEqual(TerraformScanMask.text("token: 'a\\'b'"), "token: '••••••'")
        XCTAssertEqual(TerraformScanMask.text(String(repeating: "x", count: 400)).count, TerraformScanMask.messageLimit)
    }

    // MARK: Lines and environments

    func testOnlyEachScannersOwnLine() async throws {
        for tool in TerraformScanner.allCases {
            XCTAssertNil(tool.refusal(tool.arguments))
            XCTAssertNotNil(tool.refusal(tool.arguments + ["--init"]))
        }
        XCTAssertNotNil(TerraformScanner.tflint.refusal(TerraformScanner.trivy.arguments))
        let marker = folder.appendingPathComponent("ran")
        let script = try standIn("tflint", "/usr/bin/touch \(marker.path)")
        do {
            _ = try await TerraformRun.short(script, ["--init"], in: folder, environment: [:], scanner: .tflint)
            XCTFail("refused")
        } catch TerraformRun.Failure.refused {}
        XCTAssertFalse(FileManager.default.fileExists(atPath: marker.path), "never started")
    }

    func testTheEnvironmentHasNoCredentialAndReachesNothing() {
        let base = [
            "PATH": "/usr/bin", "HOME": "/Users/acme", "AWS_PROFILE": "acme-prod", "AWS_SECRET_ACCESS_KEY": "x", "GITHUB_TOKEN": "t",
            "TRIVY_SERVER": "https://trivy.acme.test", "BC_API_KEY": "k", "TF_CLI_ARGS": "-x", "SSH_AUTH_SOCK": "/tmp/agent",
            "HTTPS_PROXY": "http://proxy.acme.test", "DOCKER_AUTH_CONFIG": "{}",
        ]
        let home = URL(fileURLWithPath: "/tmp/scratch/home")
        for tool in TerraformScanner.allCases {
            let environment = tool.environment(base: base, home: home)
            for name in ["AWS_PROFILE", "AWS_SECRET_ACCESS_KEY", "GITHUB_TOKEN", "TRIVY_SERVER", "BC_API_KEY", "TF_CLI_ARGS", "SSH_AUTH_SOCK", "DOCKER_AUTH_CONFIG"] {
                XCTAssertNil(environment[name], "\(tool) \(name)")
            }
            XCTAssertEqual(environment["HOME"], home.path)
            XCTAssertEqual(environment["HTTPS_PROXY"], TerraformGuards.deadProxy)
            XCTAssertEqual(environment["https_proxy"], TerraformGuards.deadProxy)
            XCTAssertEqual(environment["PATH"], "/usr/bin")
        }
        XCTAssertEqual(TerraformScanner.tflint.environment(base: base, home: home)["TFLINT_PLUGIN_DIR"], "/Users/acme/.tflint.d/plugins")
        let trivy = TerraformScanner.trivy.environment(base: base, home: home)
        XCTAssertEqual(trivy["TRIVY_SKIP_CHECK_UPDATE"], "true")
        XCTAssertEqual(trivy["TRIVY_OFFLINE_SCAN"], "true")
        XCTAssertTrue(TerraformScanner.checkov.arguments.contains("--skip-download"))
        // trivy's and checkov's configuration Overterm's own, never the checkout's.
        let scratch = URL(fileURLWithPath: "/tmp/scratch")
        XCTAssertEqual(TerraformScanner.trivy.arguments(scratch: scratch).prefix(3), ["config", "--config", "/tmp/scratch/lint-trivy.yaml"])
        XCTAssertTrue(TerraformScanner.checkov.arguments(scratch: scratch).contains("/tmp/scratch/lint-checkov.yaml"))
    }

    // MARK: The join

    func testFindingsJoinByAddressAndByLine() {
        let sources = TerraformCauseChain.Sources.make(
            config: [
                (
                    "envs/dev/main.tf",
                    "resource \"aws_s3_bucket\" \"logs\" {\n  bucket = \"acme\"\n}\n\nresource \"aws_iam_role\" \"ci\" {\n  name = \"ci\"\n  path = \"/\"\n}\n"
                )
            ], varFiles: [])
        XCTAssertEqual(sources.blocks["aws_iam_role.ci"]?.line, 5)
        XCTAssertEqual(sources.blockEnds["aws_iam_role.ci"], 8)
        XCTAssertEqual(sources.blockEnds["aws_s3_bucket.logs"], 3)
        let byLine = TerraformFinding(tool: .tflint, rule: "r1", severity: .warning, level: "WARNING", message: "m", file: "envs/dev/main.tf", line: 7)
        let byAddress = TerraformFinding(
            tool: .checkov, rule: "CKV_1", severity: .warning, level: "MEDIUM", message: "m", file: "elsewhere.tf", line: 1, address: "aws_s3_bucket.logs[0]")
        let between = TerraformFinding(tool: .trivy, rule: "AVD-1", severity: .info, level: "LOW", message: "m", file: "envs/dev/main.tf", line: 4)
        let joined = TerraformScanJoin.join([byLine, byAddress, between], blocks: sources.blocks, ends: sources.blockEnds)
        XCTAssertEqual(joined.byAddress["aws_iam_role.ci"], [byLine])
        XCTAssertEqual(joined.byAddress["aws_s3_bucket.logs"], [byAddress])
        XCTAssertNil(joined.byFinding[between.id], "a line between blocks belongs to none")
        XCTAssertEqual(TerraformScanJoin.bare("module.a[\"x\"].aws_s3_bucket.logs[0]"), "module.a.aws_s3_bucket.logs")
    }

    // MARK: Stand-ins, run as Overterm runs them

    private func standIn(_ name: String, _ body: String) throws -> URL {
        let url = folder.appendingPathComponent("bin/\(name)")
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("#!/bin/bash -p\n\(body)\n".utf8).write(to: url)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: url.path)
        return url
    }

    /// Writes `json` and exits as the tool does when it found something.
    private func jsonStandIn(_ name: String, _ json: String, exit: Int = 0) throws -> URL {
        try standIn(name, "/bin/cat <<'JSON'\n\(json)\nJSON\nexit \(exit)")
    }

    func testAScanRunsTheStandInsFoundAndSaysTheMissingOne() async throws {
        XCTAssertTrue(AppEnvironment.guardsTerraform, "a unit test is guarded")
        let root = folder.appendingPathComponent("acme/envs/dev", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try "variable \"acme_unused\" {}\n".write(to: root.appendingPathComponent("main.tf"), atomically: true, encoding: .utf8)
        let tflint = try jsonStandIn("tflint", Self.tflintJSON, exit: 2)
        let recorder = try TerraformRecorder.make(in: folder.appendingPathComponent("recorder"), target: tflint.path)
        TerraformScanBinaries.standIns = [.tflint: recorder.wrapper, .trivy: try jsonStandIn("trivy", Self.trivyJSON)]
        // A setting naming a real binary is never used in a guarded run.
        let outcome = await TerraformScan.scan(.checkov, folder: root, rootPath: "envs/dev", settingPath: "/bin/echo")
        XCTAssertEqual(outcome, .notInstalled)

        let card = TerraformRootCard(
            path: "envs/dev", name: "envs/dev", folder: root, kind: .root, facts: TerraformRootFacts(workspace: "default"), backendSummary: "local",
            identity: nil, verdict: .init(rootClass: .local, reason: "local"))
        let checkout = folder.appendingPathComponent("acme", isDirectory: true)
        let scan = TerraformScanResults.shared.begin(card: card, checkout: checkout, settingPaths: [:])
        XCTAssertTrue(TerraformScanResults.shared.begin(card: card, checkout: checkout, settingPaths: [:]) === scan, "never twice at once")
        for _ in 0..<200 where scan.isGoing { try await Task.sleep(nanoseconds: 50_000_000) }
        XCTAssertFalse(scan.isGoing)
        XCTAssertEqual(scan.outcomes[.checkov], .notInstalled)
        XCTAssertEqual(scan.outcomes[.tflint]?.findings.count, 2)
        XCTAssertEqual(scan.outcomes[.trivy]?.findings.map(\.file), ["envs/dev/main.tf"])
        XCTAssertTrue(scan.line.hasPrefix("3 findings · tflint 2 · trivy 1 · checkov not installed"), scan.line)
        let call = try XCTUnwrap(recorder.calls().first)
        XCTAssertEqual(call.arguments, TerraformScanner.tflint.arguments)
        XCTAssertEqual(call.cwd, realpath(root.path, nil).map { String(cString: $0) })
        XCTAssertTrue(call.names.contains("HTTPS_PROXY"))
        XCTAssertFalse(call.names.contains { TerraformGuards.isCredential($0) }, "\(call.names)")
        // The editor's: placed findings of the file, by its absolute path.
        let placed = TerraformScanResults.shared.findings(for: root.appendingPathComponent("main.tf"))
        XCTAssertEqual(Set(placed.map(\.rule)), ["terraform_unused_declarations", "AVD-AWS-0086"])
        // Written after the scan: its marks are stale, none shown.
        try "variable \"acme_unused\" {}\n\n".write(to: root.appendingPathComponent("main.tf"), atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(5)], ofItemAtPath: root.appendingPathComponent("main.tf").path)
        XCTAssertTrue(TerraformScanResults.shared.findings(for: root.appendingPathComponent("main.tf")).isEmpty)
    }
}
