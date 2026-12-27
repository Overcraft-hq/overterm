import Foundation
import XCTest

/// End-to-end: launches the built Overterm.app once per scenario
/// (OVERTERM_E2E=<name>, see Sources/Overterm/E2E/E2ERunner.swift) and
/// fails with whatever checks the app reported failing.
///
/// Opt-in — each scenario opens a real window for a few seconds:
///     make e2e      (= make app && OVERTERM_E2E_TESTS=1 swift test --filter OvertermE2ETests)
/// The runs are isolated from the real app's state (AppEnvironment): own
/// defaults suite, temp support dir, no notifications, never activated.
///
/// A scenario that says nothing for `quietLimit` is stopped before its
/// timeout, and one that can't even begin, twice, says the Mac is stuck:
/// the scenarios after it are skipped (`stuck`).
///
/// For a run away from the owner's Mac (the nightly in CI, docs/testing.md,
/// Nightly in CI), switches, all off by default:
/// - `OVERTERM_E2E_SKIP`: scenario names (`kubernetesPerf,throughput`),
///   skipped — the ones whose time budgets are a release build's on this
///   Mac, meaningless on a debug build on a 3-core VM;
/// - `OVERTERM_E2E_TIMEOUT_SCALE`: each scenario's timeout multiplied (≥ 1),
///   for an unoptimised build on a slower machine;
/// - `OVERTERM_E2E_LOGS`: a folder; each scenario's output and standard
///   error are written there as `<scenario>.out.log` / `.stderr.log`, and
///   where it stood when it was stopped as `<scenario>.sample.txt`;
/// - `OVERTERM_E2E_SAMPLE_WINDOW_SERVER=1`: the window server's stacks
///   beside them (`sudo -n`: the runner's user needs no password);
/// - `OVERTERM_E2E_QUIET`: `quietLimit`, in seconds;
/// - `OVERTERM_E2E_APP`: another executable in the app's place — a stand-in
///   that hangs, to try this harness itself.
final class E2ETests: XCTestCase {
    private static let app: URL = {
        if let path = ProcessInfo.processInfo.environment["OVERTERM_E2E_APP"], !path.isEmpty { return URL(fileURLWithPath: path) }
        return URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Overterm.app/Contents/MacOS/Overterm")
    }()

    /// The longest a scenario may go without a line: past it, it hangs.
    /// Two nights `kubernetes` stopped at a read of the window and waited
    /// out its 40 minutes.
    private static let quietLimit: TimeInterval = {
        guard let text = ProcessInfo.processInfo.environment["OVERTERM_E2E_QUIET"], let limit = Double(text), limit.isFinite, limit > 0 else { return 300 }
        return limit
    }()

    /// The longest until a scenario's first line (`E2E RUN`), printed as
    /// soon as the app has its window.
    private static var beginLimit: TimeInterval { min(60 * timeoutScale, quietLimit) }

    /// The scenario at which the app couldn't begin, twice: the Mac is
    /// stuck (its window server or its display's driver — no app opens),
    /// and every scenario after it would only wait out its timeout.
    nonisolated(unsafe) private static var stuck: String?

    /// `OVERTERM_E2E_SKIP`'s names, split at commas and white space.
    private static let skipped: Set<String> = {
        let named = ProcessInfo.processInfo.environment["OVERTERM_E2E_SKIP"] ?? ""
        return Set(named.split(whereSeparator: { $0 == "," || $0.isWhitespace }).map(String.init))
    }()

    /// `OVERTERM_E2E_TIMEOUT_SCALE`, never below 1.
    private static let timeoutScale: Double = {
        guard let text = ProcessInfo.processInfo.environment["OVERTERM_E2E_TIMEOUT_SCALE"], let scale = Double(text), scale.isFinite else { return 1 }
        return max(scale, 1)
    }()

    /// `OVERTERM_E2E_LOGS`' folder, made when first asked for.
    private static let logs: URL? = {
        guard let path = ProcessInfo.processInfo.environment["OVERTERM_E2E_LOGS"], !path.isEmpty else { return nil }
        let folder = URL(fileURLWithPath: path, isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }()

    /// The display kept awake for the whole run: a full run takes about 14
    /// minutes, and on a Mac whose display sleeps after 10 every scenario
    /// after that would read a black window. Released at the end; only
    /// while E2E runs (it is opt-in).
    nonisolated(unsafe) private static var awake: NSObjectProtocol?

    override class func setUp() {
        super.setUp()
        guard ProcessInfo.processInfo.environment["OVERTERM_E2E_TESTS"] == "1", awake == nil else { return }
        awake = ProcessInfo.processInfo.beginActivity(
            options: [.idleDisplaySleepDisabled, .userInitiated], reason: "Overterm's E2E scenarios read the window's pixels")
    }

    override class func tearDown() {
        if let awake { ProcessInfo.processInfo.endActivity(awake) }
        awake = nil
        super.tearDown()
    }

    override func setUpWithError() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["OVERTERM_E2E_TESTS"] == "1", "E2E is opt-in: make e2e")
        try XCTSkipUnless(FileManager.default.isExecutableFile(atPath: Self.app.path), "build the app first: make app")
    }

    /// Returns all the app printed (and, with `stderr`, its standard error
    /// is written to that file).
    @discardableResult
    private func run(_ scenario: String, env extra: [String: String] = [:], timeout: TimeInterval = 120, stderr: URL? = nil, attempt: Int = 0) throws
        -> String
    {
        if Self.skipped.contains(scenario) { throw XCTSkip("\(scenario): skipped by OVERTERM_E2E_SKIP") }
        if let stuck = Self.stuck { throw XCTSkip("\(scenario): not run — the Mac was stuck since \(stuck)") }
        let limit = timeout * Self.timeoutScale
        // Its standard error kept beside its output when the logs are asked for.
        let named = stderr
        let stderr = stderr ?? Self.logs?.appendingPathComponent("\(scenario).stderr.log")
        let process = Process()
        process.executableURL = Self.app
        var env = ProcessInfo.processInfo.environment
        env["OVERTERM_E2E"] = scenario
        env.removeValue(forKey: "OVERTERM_E2E_TESTS")
        // No credential of the shell's reaches a scenario's panes; the app
        // refuses to run with one (TerraformGuards.refusedCredentials).
        for name in env.keys where Self.carriesCredential(name) { env.removeValue(forKey: name) }
        // Nor any of git's: run from a git hook or `git bisect run`, a
        // scenario's shells and its own git worked in this checkout's .git
        // (GIT_DIR) — once setting core.bare there.
        for name in env.keys where name.hasPrefix("GIT_") { env.removeValue(forKey: name) }
        // Nor oh-my-zsh's update question: once its interval passes, every new
        // shell asks "Would you like to update? [Y/n]" and waits, so a
        // scenario's first typed key answered it — lost, or, were it Return,
        // a yes that updated the person's ~/.oh-my-zsh.
        env["DISABLE_AUTO_UPDATE"] = "true"
        // Nor the markers of an Overterm the harness runs in: the app is no
        // child of that one's (docs/design/activity/analysis.md, D-15).
        env.removeValue(forKey: "OVERTERM_RUN")
        env.removeValue(forKey: "OVERTERM_HELPER")
        extra.forEach { env[$0.key] = $0.value }
        process.environment = env
        let out = Pipe()
        process.standardOutput = out
        if let stderr {
            FileManager.default.createFile(atPath: stderr.path, contents: nil)
            process.standardError = try FileHandle(forWritingTo: stderr)
        } else {
            process.standardError = FileHandle.nullDevice
        }
        // Drained as it comes: a pipe holds 64 KB, and a scenario printing
        // more would block on its next line until it timed out.
        // An empty read is the end: the handler stops itself and says so, so
        // the last chunk is appended by the handler alone, in order — never
        // by a second read racing a handler block still running.
        let collected = Collected()
        let ended = DispatchSemaphore(value: 0)
        out.fileHandleForReading.readabilityHandler = { @Sendable handle in
            let data = handle.availableData
            guard !data.isEmpty else {
                handle.readabilityHandler = nil
                ended.signal()
                return
            }
            collected.append(data)
        }
        try process.run()
        // Its start, read while it runs: what the leftover check below
        // compares every process's with — never its pid alone.
        let started = E2ELeftovers.kinfo(process.processIdentifier)?.start ?? 0

        let deadline = Date().addingTimeInterval(limit)
        var hang: Hang?
        while process.isRunning, hang == nil {
            Thread.sleep(forTimeInterval: 0.1)
            let quiet = collected.quiet
            if collected.isEmpty, quiet >= Self.beginLimit {
                hang = .neverBegan
            } else if quiet >= Self.quietLimit {
                hang = .quiet
            } else if Date() >= deadline {
                hang = .timedOut
            }
        }
        var left: [pid_t] = []
        if let hang, process.isRunning {
            // Where it stands, before it is ended.
            Self.sample(process.processIdentifier, scenario: scenario, attempt: attempt)
            // What it started (each context's kubectl proxy, in a group of
            // its own) outlives a terminated app: found first, by parent.
            left = Self.descendants(of: process.processIdentifier)
            process.terminate()
            switch hang {
            case .timedOut: XCTFail("\(scenario): timed out after \(Int(limit)) s")
            case .quiet: XCTFail("\(scenario): hung — not a line for \(Int(Self.quietLimit)) s, after: \(collected.lastLine)")
            // Tried once more below before it is a failure.
            case .neverBegan: print("\(scenario): not a line \(Int(Self.beginLimit)) s after its launch")
            }
            // An app that doesn't end at SIGTERM (Ghostty's crash handler
            // catches it, and once hung there) held the whole nightly for two
            // hours: given 15 s, then killed — this pid, which is ours.
            let given = Date().addingTimeInterval(15)
            while process.isRunning, Date() < given { Thread.sleep(forTimeInterval: 0.1) }
            if process.isRunning {
                kill(process.processIdentifier, SIGKILL)
                XCTFail("\(scenario): didn't end at SIGTERM; killed")
            }
        }
        process.waitUntilExit()
        // Then ended, each by its exact pid — never by a pattern.
        for pid in left where kill(pid, 0) == 0 { kill(pid, SIGTERM) }
        // A child of the app still holding the pipe would keep it open: bounded.
        if ended.wait(timeout: .now() + 10) == .timedOut { out.fileHandleForReading.readabilityHandler = nil }
        let printed = String(decoding: collected.data, as: UTF8.self)
        if let logs = Self.logs {
            try? collected.data.write(to: logs.appendingPathComponent("\(scenario).out.log"))
            // A test's own file (kubernetes'), copied before its folder goes.
            if let named {
                let copy = logs.appendingPathComponent("\(scenario).stderr.log")
                try? FileManager.default.removeItem(at: copy)
                try? FileManager.default.copyItem(at: named, to: copy)
            }
        }
        // Once it has quit, nothing of its run is left running (10.5): what
        // is, is a failure, then ended by its exact identity.
        let identity = E2ERunIdentity.make(pid: process.processIdentifier, start: started, printed: printed)
        if identity.start > 0 {
            // A git call in flight when the app exited ends by itself:
            // given its moment, as the app gives its panes' shells theirs.
            var left = E2ELeftovers.find(identity)
            let settled = Date().addingTimeInterval(5)
            while !left.isEmpty, Date() < settled {
                Thread.sleep(forTimeInterval: 0.2)
                left = E2ELeftovers.find(identity)
            }
            for one in left { XCTFail("\(scenario): left running after the app quit — \(one.name) (pid \(one.pid)): \(one.why)") }
            E2ELeftovers.stop(left)
        }
        if hang == .neverBegan {
            if attempt == 0 { return try run(scenario, env: extra, timeout: timeout, stderr: named, attempt: 1) }
            Self.stuck = scenario
            XCTFail("\(scenario): the Mac is stuck — the app was launched twice and never began; no scenario after it is run")
            return printed
        }
        print("\(scenario): longest without a line \(Int(collected.longestQuiet)) s")
        let lines = printed.split(separator: "\n").map(String.init).filter { $0.hasPrefix("E2E ") }
        // Dead before a line, by a signal: launched in quick succession,
        // macOS's LaunchServices connection can trap in NSApplication's
        // own +initialize (_xpc_api_misuse) before any of the app runs.
        // Not a result: launched once more.
        if lines.isEmpty, process.terminationReason == .uncaughtSignal, attempt == 0 {
            Thread.sleep(forTimeInterval: 1)
            return try run(scenario, env: extra, timeout: timeout, stderr: named, attempt: 1)
        }
        let passed = lines.filter { $0.hasPrefix("E2E PASS") }
        let failed = lines.filter { $0.hasPrefix("E2E FAIL") }
        for failure in failed { XCTFail("\(scenario): \(failure.dropFirst("E2E FAIL ".count))") }
        // Checks a read couldn't verify on a Mac without Vision's accurate
        // model (CI's): said, not failed.
        for line in lines where line.hasPrefix("E2E UNVERIFIED") { print("\(scenario): \(line.dropFirst("E2E ".count))") }
        XCTAssertTrue(lines.contains { $0.hasPrefix("E2E DONE") }, "\(scenario): never finished — crashed? exit \(process.terminationStatus)")
        // A scenario that needs something this machine hasn't got (a test
        // server) says so, and is skipped rather than failed.
        if passed.isEmpty, failed.isEmpty, let skip = lines.first(where: { $0.hasPrefix("E2E SKIP") }) {
            throw XCTSkip(String(skip.dropFirst("E2E SKIP ".count)))
        }
        XCTAssertFalse(passed.isEmpty, "\(scenario): no checks ran")
        print("\(scenario): \(passed.count) checks passed")
        return printed
    }

    /// Why a scenario was stopped.
    private enum Hang { case neverBegan, quiet, timedOut }

    /// Where the app's threads stand (and the window server's, asked for),
    /// kept in the logs' folder: what a hang waited on is otherwise a guess.
    private static func sample(_ pid: pid_t, scenario: String, attempt: Int) {
        guard let logs else { return }
        let name = attempt == 0 ? scenario : "\(scenario)-again"
        bounded("/usr/bin/sample", ["\(pid)", "3", "-file", logs.appendingPathComponent("\(name).sample.txt").path])
        guard ProcessInfo.processInfo.environment["OVERTERM_E2E_SAMPLE_WINDOW_SERVER"] == "1" else { return }
        // To its output, not a file of root's: the artifact's upload reads it.
        bounded(
            "/usr/bin/sudo", ["-n", "/usr/bin/sample", "WindowServer", "3"],
            output: logs.appendingPathComponent("\(name).windowserver.sample.txt"))
    }

    /// A tool given 30 s: on a stuck Mac it may hang as well.
    private static func bounded(_ tool: String, _ arguments: [String], output: URL? = nil) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: tool)
        process.arguments = arguments
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        if let output {
            FileManager.default.createFile(atPath: output.path, contents: nil)
            if let handle = try? FileHandle(forWritingTo: output) {
                process.standardOutput = handle
                process.standardError = handle
            }
        }
        guard (try? process.run()) != nil else { return }
        let given = Date().addingTimeInterval(30)
        while process.isRunning, Date() < given { Thread.sleep(forTimeInterval: 0.1) }
        // Not waited for: sudo's is root's, which no signal of ours ends.
        if process.isRunning { kill(process.processIdentifier, SIGKILL) }
    }

    /// `TerraformGuards.isCredential`'s rule, by name (this target doesn't
    /// link the app): should the two drift, the app's refusal names what
    /// was missed.
    private static func carriesCredential(_ name: String) -> Bool {
        let upper = name.uppercased()
        let prefixes = [
            "AWS_", "GOOGLE_", "CLOUDSDK_", "ARM_", "AZURE_", "TF_TOKEN_", "TF_CLOUD_", "TF_VAR_", "TF_HTTP_", "VAULT_", "CONSUL_HTTP_", "TFE_",
            "OCI_", "ALICLOUD_", "CLOUDFLARE_", "DIGITALOCEAN_", "HCLOUD_", "LINODE_", "SCW_", "KUBE_", "HELM_",
        ]
        let names: Set<String> = [
            "KUBECONFIG", "TF_REATTACH_PROVIDERS", "GOOGLE_APPLICATION_CREDENTIALS", "TF_ENCRYPTION", "PG_CONN_STR", "PGPASSWORD", "PGPASSFILE",
            "PGSERVICEFILE",
        ]
        let suffixes = ["_TOKEN", "_PASSWORD", "_PASSWD", "_API_KEY", "_APIKEY", "_ACCESS_KEY", "_PRIVATE_KEY", "_CREDENTIALS"]
        return names.contains(upper) || prefixes.contains { upper.hasPrefix($0) } || suffixes.contains { upper.hasSuffix($0) }
            || upper.contains("_SECRET") || upper.hasPrefix("SECRET")
    }

    /// Every process under `root`, children before theirs.
    private static func descendants(of root: pid_t) -> [pid_t] {
        let ps = Process()
        ps.executableURL = URL(fileURLWithPath: "/bin/ps")
        ps.arguments = ["-axo", "pid=,ppid="]
        let out = Pipe()
        ps.standardOutput = out
        guard (try? ps.run()) != nil else { return [] }
        let data = out.fileHandleForReading.readDataToEndOfFile()
        ps.waitUntilExit()
        var children: [pid_t: [pid_t]] = [:]
        for line in String(decoding: data, as: UTF8.self).split(separator: "\n") {
            let fields = line.split(separator: " ").compactMap { pid_t($0) }
            if fields.count == 2 { children[fields[1], default: []].append(fields[0]) }
        }
        var found: [pid_t] = []
        var queue = [root]
        while let next = queue.first, found.count < 10_000 {
            queue.removeFirst()
            let under = children[next] ?? []
            found += under
            queue += under
        }
        return found
    }

    func testTerminal() throws { try run("terminal") }
    func testTabs() throws { try run("tabs") }
    func testRename() throws { try run("rename") }
    func testPin() throws { try run("pin") }
    func testClose() throws { try run("close") }
    func testEditor() throws { try run("editor") }
    /// Terraform's editor (stage 1a) with the installed terraform, offline,
    /// behind the recording wrapper, over checkouts the scenario writes:
    /// `OVERTERM_TF_TEST_TERRAFORM`, else Homebrew's. Skipped, loudly, without one.
    func testTerraform() throws {
        let candidates = [ProcessInfo.processInfo.environment["OVERTERM_TF_TEST_TERRAFORM"], "/opt/homebrew/bin/terraform", "/usr/local/bin/terraform"]
        guard let terraform = candidates.compactMap({ $0 }).first(where: { $0.hasPrefix("/") && FileManager.default.isExecutableFile(atPath: $0) }) else {
            throw XCTSkip("no terraform installed: the terraform scenario needs one (OVERTERM_TF_TEST_TERRAFORM names it)")
        }
        try run("terraform", env: ["OVERTERM_TERRAFORM": terraform])
    }
    /// Terraform's roots (stage 1b): the rail panel, the classes, the pane
    /// header over the real terraform (offline, a cleared environment).
    func testTerraformRoots() throws {
        try run("terraformRoots", env: ["OVERTERM_TERRAFORM": try Self.installedTerraform()])
    }

    /// Guarding agents (stage 1c): the deny rules on an agent's launch, a
    /// fake agent's ask for terraform apply marked and never answered, a
    /// saved plan read masked through tf_plan_summary.
    func testTerraformAgents() throws {
        try run("terraformAgents", env: ["OVERTERM_TERRAFORM": try Self.installedTerraform()])
    }

    /// The first line of a new tab runs whole, 9,000 characters of it, in a
    /// shell that takes a second to start; so do New Claude Tab, New Task
    /// and a restored session where a Terraform root is marked production.
    func testFirstLine() throws { try firstLine(shell: "/bin/zsh") }

    /// And in macOS's own bash, which has no shell integration to say that
    /// it is at its prompt.
    func testFirstLineInBash() throws { try firstLine(shell: "/bin/bash") }

    private func firstLine(shell: String) throws {
        let files = FileManager.default.temporaryDirectory.resolvingSymlinksInPath()
            .appendingPathComponent("overterm-shell-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: files) }
        for folder in ["bin", "got"] {
            try FileManager.default.createDirectory(at: files.appendingPathComponent(folder), withIntermediateDirectories: true)
        }
        // Writes down where it was started and what it was given, each with a zero after it.
        let stand = """
            #!/bin/bash
            f='\(files.path)/got/'"$$-$RANDOM"
            printf '%s\\0' "$PWD" "$@" > "$f.part" && /bin/mv "$f.part" "$f"

            """
        for name in ["claude", "opencode", "said"] {
            let file = files.appendingPathComponent("bin/\(name)")
            try stand.write(to: file, atomically: true, encoding: .utf8)
            try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: file.path)
        }
        // A program that reads keys for longer than it takes to believe that a shell says nothing
        // of itself (5 s), and writes down a ⌃C.
        let runs = """
            #!/bin/bash
            trap 'echo stopped > "\(files.path)/stopped"; exit' INT
            /bin/stty -icanon -echo -icrnl; /bin/sleep 7; /bin/stty sane; echo ran > '\(files.path)/ran'

            """
        try runs.write(to: files.appendingPathComponent("bin/runs"), atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: files.appendingPathComponent("bin/runs").path)
        let asks = "[[ -n $E2E_ASKS ]] && read -s 'answer?Passphrase: '\n[[ -n $E2E_RUNS ]] && '\(files.path)/bin/runs'\n"
        try (asks + "[[ -n $E2E_FAST ]] || sleep 1\nPATH='\(files.path)/bin':/usr/bin:/bin\n").write(to: files.appendingPathComponent(".zshrc"), atomically: true, encoding: .utf8)
        // TERM_PROGRAM: libghostty takes $SHELL only where a terminal seems to have started it.
        var env = ["SHELL": shell, "TERM_PROGRAM": "Overterm", "OVERTERM_E2E_SHELL_FILES": files.path]
        if shell.hasSuffix("zsh") { env["ZDOTDIR"] = files.path }
        try run("firstLine", env: env)
    }

    /// The plan in the right slot (stage 1d): Overterm's plan of a
    /// checkout's roots read as data, the sentinel never in it, a missing
    /// workspace refused, a lock on the fake backend named, a worktree's
    /// plan stale after another applies, an agent's tf_plan.
    func testTerraformPlan() throws {
        try run("terraformPlan", env: ["OVERTERM_TERRAFORM": try Self.installedTerraform()])
    }

    /// The apply (stage 2a): a local root's plan applied in the plan's
    /// environment, a hostile TF_CLI_ARGS_apply never reaching it; a destroy
    /// and production asking for the root's name, with no switch; closing a
    /// pane, the window or a tab where the real terraform applies asks,
    /// Interrupt leaving the resource tainted and the lock free; an apply
    /// whose record is lost found again by its pid.
    func testTerraformApply() throws {
        try run("terraformApply", env: ["OVERTERM_TERRAFORM": try Self.installedTerraform()])
    }

    /// A 2,000-resource plan at Section 10's budgets: decoded and masked
    /// in under 0.5 s, its rows shown and filtered in under 150 ms. No
    /// terraform runs.
    func testTerraformPerf() throws { try run("terraformPerf") }

    /// The installed terraform: `OVERTERM_TF_TEST_TERRAFORM`, else Homebrew's.
    private static func installedTerraform() throws -> String {
        let candidates = [ProcessInfo.processInfo.environment["OVERTERM_TF_TEST_TERRAFORM"], "/opt/homebrew/bin/terraform", "/usr/local/bin/terraform"]
        guard let terraform = candidates.compactMap({ $0 }).first(where: { $0.hasPrefix("/") && FileManager.default.isExecutableFile(atPath: $0) }) else {
            throw XCTSkip("no terraform installed: the terraform scenarios need one (OVERTERM_TF_TEST_TERRAFORM names it)")
        }
        return terraform
    }
    func testAPI() throws { try run("api") }
    func testAPIImport() throws { try run("apiImport") }
    func testNotes() throws { try run("notes") }
    func testDrawing() throws { try run("drawing") }
    func testReview() throws { try run("review") }
    func testPullRequestInbox() throws { try run("pullRequestInbox") }
    func testReviewPerf() throws { try run("reviewPerf") }
    func testDockerPerf() throws { try run("dockerPerf") }
    func testDatabase() throws { try run("database") }
    func testDatabaseOps() throws { try run("databaseOps") }
    func testDatabaseOpsClickHouse() throws { try run("databaseOpsClickHouse") }
    func testDatabaseOpsKinds() throws { try run("databaseOpsKinds") }
    func testStorage() throws { try run("storage") }
    func testRedis() throws { try run("redis") }
    func testObservability() throws { try run("observability") }
    func testMongoDB() throws { try run("mongodb") }
    func testMongoOps() throws { try run("mongoOps") }
    func testAPIGraphQL() throws { try run("apiGraphQL") }
    func testAPIMCP() throws { try run("apiMCP") }
    func testAPIGRPC() throws { try run("apiGRPC") }
    func testAPIWebSocket() throws { try run("apiWebSocket") }
    // The whole Docker page, end to end: 80–110 s on a busy machine.
    func testDocker() throws { try run("docker", timeout: 300) }
    /// The Kubernetes page against the fake API server: the run's only
    /// kubeconfig is this temporary file, which the scenario writes once
    /// the fake listens — never ~/.kube/config, whose current context is
    /// production. About 260 s; the charts are `kubernetesCharts`.
    func testKubernetes() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-kube-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let stderr = dir.appendingPathComponent("stderr.log")
        let printed = try run(
            "kubernetes", env: ["OVERTERM_KUBECONFIG": dir.appendingPathComponent("fake.kubeconfig").path], timeout: 1200, stderr: stderr)
        // The scenario's Secret value (E2ERunner.secretValue), shown and
        // revealed in the app: never in what it printed, nor its errors.
        // And the Secret's values the editor diffs (E2ERunner.applySecretOld, applySecretNew),
        // and the env values and Helm values a workload's timeline diffs,
        // and the env values Compare with… diffs across contexts.
        let values = [
            "acme-e2e-pw-Zq7Lm", "acme-e2e-apply-Hx4Wq", "acme-e2e-apply-Rt8Pz", "acme-e2e-timeline-pw-old-W2n", "acme-e2e-timeline-pw-new-P5k",
            "acme-e2e-compare-pw-dev-T8s", "acme-e2e-compare-pw-stage-K3d",
        ]
        let output = printed + ((try? String(contentsOf: stderr, encoding: .utf8)) ?? "")
        for needle in values + values.map({ Data($0.utf8).base64EncodedString() }) {
            XCTAssertFalse(output.contains(needle), "kubernetes: a Secret's value reached the app's output")
        }
    }
    /// The charts — a pod's, a workload's, a node's, a namespace's, then
    /// over Prometheus — against the fake API server, apart from
    /// `kubernetes` so each runs well inside its time (about 120 s). Its
    /// kubeconfig is this temporary file alone.
    func testKubernetesCharts() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-kch-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try run("kubernetesCharts", env: ["OVERTERM_KUBECONFIG": dir.appendingPathComponent("fake.kubeconfig").path], timeout: 600)
    }
    /// 5,000 pods on the fake API server: the first draw, a burst of 500
    /// events, the scroll; then GitOps' 1,000 Applications, and Argo CD's
    /// apps read from their marks on a spoke at the surveyed production
    /// cluster's size (its settle waits out a minute of GETs). Its
    /// kubeconfig is this temporary file alone.
    func testKubernetesPerf() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-kperf-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try run("kubernetesPerf", env: ["OVERTERM_KUBECONFIG": dir.appendingPathComponent("fake.kubeconfig").path], timeout: 480)
    }
    /// The Overview as cards, in a dark theme, a light one and a narrow
    /// window, against the fake: OVERTERM_DUMP_PNG captures each.
    func testKubernetesOverview() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-kov-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try run("kubernetesOverview", env: ["OVERTERM_KUBECONFIG": dir.appendingPathComponent("fake.kubeconfig").path], timeout: 180)
    }
    /// The GitOps section on a spoke (Argo CD's apps read from the marks on
    /// their objects), beside a hub's Applications and where they are
    /// refused, against three fakes: its kubeconfig is this temporary file
    /// alone, every context routed to a fake by name.
    func testKubernetesGitOpsMarks() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-kgm-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try run("kubernetesGitOpsMarks", env: ["OVERTERM_KUBECONFIG": dir.appendingPathComponent("fake.kubeconfig").path], timeout: 240)
    }
    /// 5,000 pods across 50 namespaces with their Deployments, ReplicaSets
    /// and Services: the first list, the scroll, a burst, the Overview's
    /// health checks, a 200-pod Deployment's tree, the footprint after.
    func testKubernetesScale() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-kscale-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try run("kubernetesScale", env: ["OVERTERM_KUBECONFIG": dir.appendingPathComponent("fake.kubeconfig").path], timeout: 480)
    }
    func testSuspend() throws { try run("suspend") }
    func testCopyMode() throws { try run("copyMode") }
    func testDatabaseAgent() throws { try run("databaseAgent") }
    func testDatabaseTunnel() throws { try run("databaseTunnel") }
    func testSessionGroups() throws { try run("sessionGroups") }
    func testFullScreen() throws { try run("fullScreen") }
    func testImagePaste() throws { try run("imagePaste") }
    func testAgents() throws { try run("agents") }
    func testOvertermCLI() throws { try run("overtermCLI") }
    func testSidebarPanels() throws { try run("sidebarPanels") }
    func testCloseKeys() throws { try run("closeKeys") }
    func testEditorZed() throws { try run("editorZed") }
    func testFileActions() throws { try run("fileActions") }
    func testBrowser() throws { try run("browser", timeout: 180) }
    func testBrowserHosts() throws { try run("browserHosts") }
    func testBrowserPage() throws { try run("browserPage") }
    func testDiff() throws { try run("diff") }
    func testBranchDiff() throws { try run("branchDiff") }
    func testWhy() throws { try run("why") }
    func testDiffStyle() throws { try run("diffStyle") }
    func testLayout() throws { try run("layout") }
    func testTask() throws { try run("task", timeout: 240) }
    /// `task_start`: an agent's proposal on a card, New Task filled in, Create the person's.
    func testAgentTask() throws { try run("agentTask", timeout: 240) }
    /// Onboarding's Start card: its five steps, and the keyboard after each press.
    func testOnboarding() throws { try run("onboarding") }
    /// A repository's own snippets too (EDIT-N6): a checkout, ⌘K, Run…, two writes asked.
    func testSnippets() throws { try run("snippets", timeout: 240) }
    func testRunOnFile() throws { try run("runOnFile") }
    func testAttention() throws { try run("attention") }
    /// What a tab says of itself: its question, progress, mute, program and card.
    func testTabSigns() throws { try run("tabSigns", timeout: 240) }
    func testMarks() throws { try run("marks") }
    /// The README's pictures, Kubernetes' against the fake: its
    /// kubeconfig is this temporary file alone.
    func testShowcase() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-show-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        try run("showcase", env: ["OVERTERM_KUBECONFIG": dir.appendingPathComponent("fake.kubeconfig").path], timeout: 300)
    }
    func testPalette() throws { try run("palette") }
    func testReorder() throws { try run("reorder") }
    func testInfo() throws { try run("info") }
    /// Its stage 2 verbs' checks (a Stop's five-second watches among them)
    /// take it past the default two minutes on a busy Mac.
    func testActivity() throws { try run("activity", timeout: 300) }
    /// The Activity page at this Mac's process count, from a fake of that
    /// size: the census's CPU a tick, rows made, shown, held and scrolled.
    func testActivityPerf() throws {
        let printed = try run("activityPerf")
        // Its numbers, counts and times only, in the test's output.
        for line in printed.split(separator: "\n") where line.hasPrefix("E2E INFO activityPerf") { print(line) }
    }
    func testClaudeInfo() throws { try run("claude") }
    func testDiskInfo() throws { try run("disk") }
    func testDiskPage() throws { try run("diskPage") }
    /// Move to Trash by rule (disk stage 3): a checkout's build output and
    /// dependencies, one at a time and reviewed together.
    func testDiskReclaim() throws { try run("diskReclaim") }
    /// Agents' disk reads and the Agents section (disk stage 4).
    func testDiskAgents() throws { try run("diskAgents") }
    /// A failed command marked when the disk is the reason, its label, and
    /// one notification a crossing (disk stage 4).
    func testDiskLow() throws { try run("diskLow") }
    /// What Grew (disk stage 5): a checkpoint when the page closes, a build
    /// folder grown, "+… of build output since today".
    func testDiskGrew() throws { try run("diskGrew") }
    /// The census at 7.5's size: 200,000 files read in under 2 s, the main
    /// thread never held over 16 ms.
    func testDiskPerf() throws {
        let printed = try run("diskPerf", timeout: 180)
        for line in printed.split(separator: "\n") where line.hasPrefix("E2E PERF diskPerf") { print(line) }
    }
    func testFollow() throws { try run("follow") }
    func testSpotlight() throws { try run("spotlight") }
    func testSearchResults() throws { try run("searchResults") }
    func testLink() throws { try run("link") }
    func testCleanup() throws { try run("cleanup") }
    func testSplits() throws { try run("splits") }
    func testPullRequest() throws { try run("pullRequest") }
    func testKeyboard() throws { try run("keyboard") }
    /// A11Y-N2: each page and panel's accessibility tree, labels first.
    func testAccessibilityAudit() throws { try run("accessibilityAudit") }
    /// Issue #31's editor beside an agent: Undo/Redo/Cut, a rewritten file
    /// reloaded or asked about, the tree's marks and following, Go to File, ⌘L.
    func testEditorBeside() throws { try run("editorBeside") }
    func testFilePreview() throws { try run("filePreview") }
    /// A 3D file of each format, drawn, turned, written again, light and dark.
    func testModel3D() throws { try run("model3D") }
    func testMCPApprovals() throws { try run("mcpApprovals") }
    func testOverview() throws { try run("overview") }
    func testPeek() throws { try run("peek") }
    func testPeekFilter() throws { try run("peekFilter") }
    func testQuitWhenDone() throws { try run("quitWhenDone") }
    func testCloseGrace() throws { try run("closeGrace") }
    func testScrollback() throws { try run("scrollback") }
    func testOpenFromFinder() throws { try run("openFromFinder") }
    func testSessions() throws { try run("sessions") }
    func testSettings() throws { try run("settings") }
    func testThemes() throws { try run("themes") }
    func testUsage() throws { try run("usage") }
    func testUpdates() throws { try run("updates") }
    func testPerformance() throws { try run("performance") }
    func testBigFiles() throws { try run("bigFiles") }
    func testClipboard() throws { try run("clipboard") }
    func testClipboardHistory() throws { try run("clipboardHistory") }
    func testOpenWith() throws { try run("openWith") }
    func testDropFiles() throws { try run("dropFiles") }
    func testGroups() throws { try run("groups") }
    func testGroupSwitcher() throws { try run("groupSwitcher") }
    func testBlocks() throws { try run("blocks") }
    func testInbox() throws { try run("inbox") }
    func testAskAgent() throws { try run("askAgent") }
    func testDropSplit() throws { try run("dropSplit") }
    func testOvergit() throws { try run("overgit") }
    func testOvergitWork() throws { try run("overgitWork") }
    func testGitFailures() throws { try run("gitFailures") }
    func testGitCommands() throws { try run("gitCommands") }
    func testStack() throws { try run("stack") }
    func testGitConflicts() throws { try run("gitConflicts") }
    func testOvergitGit() throws { try run("overgitGit") }
    func testAppearance() throws { try run("appearance") }
    func testChrome() throws { try run("chrome") }
    func testSimulator() throws { try run("simulator") }
    func testSimulatorAgent() throws { try run("simulatorAgent") }
    func testThroughput() throws { try run("throughput") }

    /// A prepared session.json comes back (pin, colour, names, selection,
    /// directories, a split tab's panes) and changes are autosaved to it.
    func testSession() throws {
        let support = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-session-\(UUID().uuidString)")
        let dir = support.appendingPathComponent("work")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: support) }
        let session = """
            {"selectedIndex":1,"tabs":[
              {"workingDirectory":"\(support.path)","customTitle":"pinned one","color":"green","isPinned":true},
              {"workingDirectory":"\(dir.path)","isPinned":false,"focusedPane":1,"panes":{"split":{"axis":"horizontal","ratio":0.3,
                "first":{"pane":{"directory":"\(support.path)"}},"second":{"pane":{"directory":"\(dir.path)"}}}}},
              {"workingDirectory":"\(dir.path)","isPinned":false,"agent":"claude",
                "paneAgents":[{"agent":"claude","session":"00000000-0000-4000-8000-0000000000a1"}]},
              {"workingDirectory":"\(dir.path)","isPinned":false,"agent":"claude",
                "paneAgents":[{"agent":"claude","session":"00000000-0000-4000-8000-0000000000b2"}]},
              {"workingDirectory":"\(dir.path)","isPinned":false,"agent":"claude",
                "paneAgents":[{"agent":"claude","session":"00000000-0000-4000-8000-0000000000c3"},{"agent":"codex"}],
                "panes":{"split":{"axis":"horizontal","ratio":0.5,
                "first":{"pane":{"directory":"\(dir.path)"}},"second":{"pane":{"directory":"\(dir.path)"}}}}},
              {"workingDirectory":"\(dir.path)","isPinned":false,"agent":"codex"}
            ]}
            """
        try Data(session.utf8).write(to: support.appendingPathComponent("session.json"))
        try run("session", env: ["OVERTERM_SUPPORT_DIR": support.path, "OVERTERM_E2E_CWD": dir.path])
    }

    /// TERM-G3: a session of two windows comes back as two; New Window
    /// opens a third; the Inbox, the counts and a notification reach a tab
    /// in another window; a closed window leaves the file.
    func testWindows() throws {
        let support = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-e2e-windows-\(UUID().uuidString)")
        let dir = support.appendingPathComponent("work")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: support) }
        let session = """
            {"selectedIndex":0,"tabs":[{"workingDirectory":"\(dir.path)","customTitle":"first window","isPinned":false}],
             "otherWindows":[{"selectedIndex":1,"tabs":[
               {"workingDirectory":"\(dir.path)","customTitle":"second a","isPinned":false},
               {"workingDirectory":"\(dir.path)","customTitle":"second b","isPinned":false}]}]}
            """
        try Data(session.utf8).write(to: support.appendingPathComponent("session.json"))
        try run("windows", env: ["OVERTERM_SUPPORT_DIR": support.path, "OVERTERM_E2E_CWD": dir.path])
    }
}

/// What a scenario printed, gathered on the pipe's queue.
private final class Collected: @unchecked Sendable {
    private let lock = NSLock()
    private var bytes = Data()
    /// Uptime, not the clock: a Mac put to sleep isn't a scenario hanging.
    private var last = ProcessInfo.processInfo.systemUptime
    private var longest: TimeInterval = 0

    func append(_ data: Data) {
        lock.lock()
        bytes.append(data)
        let now = ProcessInfo.processInfo.systemUptime
        longest = max(longest, now - last)
        last = now
        lock.unlock()
    }

    /// How long since the last output (or since the launch).
    var quiet: TimeInterval {
        lock.lock()
        defer { lock.unlock() }
        return ProcessInfo.processInfo.systemUptime - last
    }

    var longestQuiet: TimeInterval {
        lock.lock()
        defer { lock.unlock() }
        return longest
    }

    var isEmpty: Bool {
        lock.lock()
        defer { lock.unlock() }
        return bytes.isEmpty
    }

    /// The last line it printed, cut short.
    var lastLine: String {
        String(String(decoding: data.suffix(2000), as: UTF8.self).split(separator: "\n").last ?? "nothing").prefix(200).description
    }

    var data: Data {
        lock.lock()
        defer { lock.unlock() }
        return bytes
    }
}
