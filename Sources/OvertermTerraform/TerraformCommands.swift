import Foundation

/// Every terraform command line Overterm builds (analysis 4.3), and the
/// forms it can never express (5.13 rule 1). Pure. Stage 1a has only the
/// editor's: format and validate, which change no state and take no lock;
/// stage 1b `version -json`, the version pill's; stage 1c the agents'
/// reads — `fmt -check -diff`, and `show -json` of a saved plan by its
/// descriptor; stage 1d Overterm's plan (`plan`, with its fixed flags),
/// `init` (`-lockfile=readonly`, never `-upgrade` — but for TF-G5's
/// lock-file writes, `LockFileWrite`), and the workspace
/// chip's `workspace list` and `workspace select`; stage 2a the apply —
/// one line, of a plan Overterm holds by its descriptor — and the plan's
/// modes: destroy, only some addresses (`-target`), some replaced; stage
/// 2b a new worktree's init without its backend; stage 2c the state's
/// reads — `state list`, and `show -json` of the state; stage 2d the drift
/// check (a `-refresh-only` plan, whose apply accepts it into state) and
/// `terraform test` (`test(file:)`); stage 2e the lock probe and the
/// force-unlock of one parsed, probed lock ID.
///
/// Every run's cwd is the root (or the checkout for `formatCheck`), never
/// `-chdir`, so a diagnostic's `range.filename` is relative to it.
package enum TerraformCommands {
    /// `terraform fmt -` over the buffer: the formatted text on stdout, a
    /// syntax error on stderr with exit 2. Writes no file.
    package static let formatStandardInput = ["fmt", "-no-color", "-"]
    /// Whether a checkout already passes `fmt` (format on save is on only
    /// where it does, 4.14): exit 0 when it does, 3 listing the files when
    /// not. Writes no file; hidden folders (`.terraform`) are skipped.
    package static let formatCheck = ["fmt", "-check", "-list=true", "-recursive", "-no-color"]
    /// The same over one folder, not below it: where the checkout is no
    /// git top, or one too wide to walk (`/`, a volume, the home folder —
    /// `TerraformEditorModel.formatScope`).
    package static let formatCheckFolder = ["fmt", "-check", "-list=true", "-no-color"]
    /// Diagnostics as JSON. Starts the providers (so its environment has no
    /// credential, `TerraformEnvironment.validate`); writes no file and
    /// takes no lock. Never an `init` before it here.
    package static let validate = ["validate", "-json", "-no-color"]

    /// The binary's version, as JSON (4.2): the version pill's, once per
    /// binary and root. Run with `CHECKPOINT_DISABLE=1` (its
    /// `terraform_outdated` is a call home), no credential; reads no state.
    package static let version = ["version", "-json"]

    /// `tf_fmt_check` (analysis 5.10, stage 1c): whether a root's files
    /// pass `fmt`, and the diff that would make them — exit 0 or 3. With
    /// `-check`, `fmt` writes nothing; one folder, not below it.
    package static let formatCheckDiff = ["fmt", "-check", "-diff", "-no-color"]

    /// A saved plan as JSON, read from the descriptor the run is handed as
    /// fd 3 (4.4, spike 18): `tf_plan_summary` over a plan an agent saved
    /// itself. Never a path terraform would open after the check — the file
    /// is opened, checked and handed over by Overterm. Starts the
    /// providers for their schemas, so its environment has no credential
    /// (`TerraformEnvironment.Purpose.agentRead`).
    package static let showPlanDescriptor = ["show", "-json", "-no-color", "/dev/fd/3"]

    /// The installed providers' schemas as JSON (TF-N7, analysis 5.3: a
    /// read that starts the providers): the editor's Docs, read when asked
    /// and only where the lock file lets them start
    /// (`TerraformMCP.providersRefusal`), validate's environment — no
    /// credential. Reads no state, takes no lock, writes nothing.
    package static let providersSchema = ["providers", "schema", "-json"]

    /// The state's addresses (2.4, stage 2c): one a line. Takes no lock
    /// (spike 27) and starts no provider. Run in the checked workspace.
    package static let stateList = ["state", "list", "-no-color"]

    /// The current workspace's state as JSON (2.4, stage 2c): what the
    /// state view, one resource and the outputs are read from — decoded
    /// through `TerraformState`'s allow-list, masked at decode; there is no
    /// `state show -json`, and `output -json`/`output NAME` (which print
    /// sensitive values) are never run. Starts the providers for their
    /// schemas; takes no lock. Never with a file: a plan is only ever read
    /// by its descriptor (`showPlanDescriptor`).
    package static let showState = ["show", "-json", "-no-color"]

    /// Init, the person's click (4.13): the lock file read, never
    /// rewritten (`-lockfile=readonly`); no `-upgrade`, `-reconfigure`,
    /// `-migrate-state`, `-force-copy`, ever. JSON (1.9+).
    package static let initialize = ["init", "-input=false", "-json", "-lockfile=readonly"]

    /// The lock file written (TF-G5): the only two inits without
    /// `-lockfile=readonly`, each the person's click on "Add Missing
    /// Providers…" or "Upgrade Providers…", asked every time with what
    /// will be fetched, never an agent's, never in an OpenTofu root
    /// (`TerraformProviderUpgrade`). `addMissing` locks the providers the
    /// file lacks and keeps the rest; `upgrade` (`-upgrade`, its one line)
    /// takes each provider and module to the newest its constraints allow.
    package enum LockFileWrite: String, Sendable, CaseIterable {
        case addMissing
        case upgrade

        package var arguments: [String] {
            switch self {
            case .addMissing: ["init", "-input=false", "-json"]
            case .upgrade: ["init", "-input=false", "-json", "-upgrade"]
            }
        }
    }

    /// New Task's init of a new worktree's root (stage 2b, 2.1): providers
    /// and modules for validate and the editor, the backend left alone —
    /// no state read, no workspace made, no credential (its environment is
    /// validate's) — and the lock file read, never written. Text: its
    /// first error is what the panel says.
    package static let initializeWithoutBackend = ["init", "-backend=false", "-input=false", "-lockfile=readonly", "-no-color"]

    /// The workspaces a backend has (4.9): the chip's list, and the check
    /// every run makes before it starts. Run with `TF_WORKSPACE` removed.
    package static let workspaceList = ["workspace", "list"]

    /// The chip's Select (4.9): writes the checkout's
    /// `.terraform/environment`. Never `-or-create`: an unknown name is
    /// refused by terraform. Run with `TF_WORKSPACE` removed. Nil for a
    /// name that isn't a workspace's.
    package static func workspaceSelect(_ name: String) -> [String]? {
        isWorkspaceName(name) ? ["workspace", "select", name] : nil
    }

    /// A workspace's name as Terraform allows it: letters, digits, `-`,
    /// `_`, `.`, at most 90, never a flag.
    package static func isWorkspaceName(_ name: String) -> Bool {
        guard (1...90).contains(name.count), !name.hasPrefix("-"), name != ".", name != ".." else { return false }
        return name.unicodeScalars.allSatisfy { CharacterSet.alphanumerics.contains($0) && $0.isASCII || "-_.".unicodeScalars.contains($0) }
    }

    /// How long a plan waits for the state's lock (4.10, D-6): a person's
    /// 10 s, an agent's 0 s (a held lock is reported, never queued behind
    /// CI), "Wait for it" 5 min. `-lock=false` is never built.
    package enum LockWait: String, Sendable, CaseIterable {
        case person = "10s"
        case agent = "0s"
        case wait = "5m"
    }

    /// The fixed head of every plan (4.3).
    package static let planHead = ["plan", "-input=false", "-json", "-detailed-exitcode", "-lock=true"]

    /// The only apply (4.3, 5.13 rule 1): of the plan Overterm holds, handed
    /// to the run as fd 3 — never a path, never without a plan, never
    /// `-auto-approve` (a saved plan asks nothing), never `-target` or
    /// `-var` (the plan decided), the lock taken for at most 60 s.
    package static let apply = ["apply", "-input=false", "-json", "-lock=true", "-lock-timeout=60s", "/dev/fd/3"]

    /// The lock probe (4.3, 4.10, stage 2e): `state rm -dry-run` of an
    /// address no configuration has, the lock taken for 0 s. It takes the
    /// state's lock — failing with the holder's lock info when another
    /// holds it — without refreshing or starting a provider, and removes
    /// nothing ("Would have removed nothing."). Never a `plan`: if the
    /// lock was released meanwhile, a plan would run in full. `-lock=true`
    /// written, as on every run that locks (5.13 rule 9).
    package static let lockProbe = ["state", "rm", "-dry-run", "-lock=true", "-lock-timeout=0s", "-no-color", lockProbeAddress]
    package static let lockProbeAddress = "terraform_data.overterm_lock_probe"

    /// Force unlock (2.5, 4.10, D-10): of one lock ID, parsed from
    /// Terraform's own diagnostic in this window and probed just before.
    /// `-force` skips terraform's own question: Overterm's sheet asked,
    /// the root's name typed. Nil for an ID that isn't one.
    package static func forceUnlock(id: String) -> [String]? {
        isLockID(id) ? ["force-unlock", "-force", "-no-color", id] : nil
    }

    /// A lock ID as backends write them (a UUID; an http backend's or
    /// GitLab's any short token): 1…256 printable ASCII characters, no
    /// space, never a flag.
    package static func isLockID(_ id: String) -> Bool {
        guard (1...256).contains(id.count), !id.hasPrefix("-") else { return false }
        return id.unicodeScalars.allSatisfy { $0.isASCII && $0.value > 0x20 && $0.value < 0x7f }
    }

    /// The most addresses a targeted or replacing plan names.
    package static let maxAddresses = 50

    /// Overterm's plan (4.3): cwd the root; `out` the plan file in the
    /// run's own folder (`TerraformRunFolder`); `mode` its flags (2a:
    /// destroy, targets, replaces — addresses only, `isAddress`);
    /// `varFiles` relative to the root, inside it; `parallelism` 1…256.
    /// Nil when an argument is none of those. `planArgs` is never free
    /// text (4.3).
    package static func plan(
        out: String, varFiles: [String] = [], lock: LockWait = .person, parallelism: Int? = nil, mode: TerraformPlanMode = .normal
    ) -> [String]? {
        guard isPlanFile(out), varFiles.allSatisfy(isVarFile), parallelism.map({ (1...256).contains($0) }) ?? true, let flags = mode.flags else {
            return nil
        }
        var arguments = planHead + ["-lock-timeout=" + lock.rawValue, "-out=" + out]
        arguments += flags
        arguments += varFiles.map { "-var-file=" + $0 }
        if let parallelism { arguments.append("-parallelism=\(parallelism)") }
        return arguments
    }

    /// A resource address a plan may name (`-target=`, `-replace=`):
    /// `module.acme["eu"].aws_instance.web["a b"]` — one argument, never a
    /// flag, no control or invisible character (a `for_each` key may hold
    /// bidi or zero-width ones), at most 512 characters, a `.` in it.
    package static func isAddress(_ address: String) -> Bool {
        guard (3...512).contains(address.count), !address.hasPrefix("-"), address.contains("."), !address.hasPrefix("."), !address.hasSuffix(".")
        else { return false }
        let refused: Set<Unicode.GeneralCategory> = [.control, .format, .unassigned, .privateUse, .surrogate, .lineSeparator, .paragraphSeparator]
        return address.unicodeScalars.allSatisfy { scalar in
            !refused.contains(scalar.properties.generalCategory) && (scalar == " " || !scalar.properties.isWhitespace)
        }
    }

    /// A plan's file: `<…>/ot-tf-<uid>-<pid>/<run>/plan`, an absolute path
    /// in a run folder of Overterm's (4.4), nothing that walks out.
    package static func isPlanFile(_ path: String) -> Bool {
        let parts = path.split(separator: "/", omittingEmptySubsequences: false).map(String.init)
        guard path.hasPrefix("/"), parts.last == "plan", parts.count >= 4, !parts.contains(".."), !parts.contains("."),
            parts[parts.count - 3].hasPrefix(TerraformRunFolder.prefix), !path.contains("\u{0}")
        else { return false }
        return true
    }

    /// A var file a plan may name: relative to the root and inside it, a
    /// `.tfvars` or `.tfvars.json` (4.3: "var files inside the root").
    package static func isVarFile(_ path: String) -> Bool {
        let parts = path.split(separator: "/", omittingEmptySubsequences: false)
        guard !path.isEmpty, !path.hasPrefix("/"), !path.hasPrefix("~"), !path.hasPrefix("-"), !parts.contains(".."), !parts.contains(""),
            !path.contains("\u{0}"), path.count <= 512
        else { return false }
        return path.hasSuffix(".tfvars") || path.hasSuffix(".tfvars.json")
    }

    /// Whether `arguments` is a plan `plan(…)` builds.
    package static func isPlan(_ arguments: [String]) -> Bool {
        guard arguments.count >= planHead.count + 2, Array(arguments.prefix(planHead.count)) == planHead else { return false }
        let timeout = arguments[planHead.count]
        guard let wait = LockWait.allCases.first(where: { "-lock-timeout=" + $0.rawValue == timeout }) else { return false }
        let out = arguments[planHead.count + 1]
        guard out.hasPrefix("-out=") else { return false }
        var varFiles: [String] = []
        var parallelism: Int?
        var destroy = false
        var refreshOnly = false
        var targets: [String] = []
        var replaces: [String] = []
        for (index, argument) in arguments.dropFirst(planHead.count + 2).enumerated() {
            if argument == "-destroy", varFiles.isEmpty, parallelism == nil {
                destroy = true
            } else if argument == "-refresh-only", varFiles.isEmpty, parallelism == nil {
                refreshOnly = true
            } else if argument.hasPrefix("-target="), varFiles.isEmpty, parallelism == nil {
                targets.append(String(argument.dropFirst("-target=".count)))
            } else if argument.hasPrefix("-replace="), varFiles.isEmpty, parallelism == nil {
                replaces.append(String(argument.dropFirst("-replace=".count)))
            } else if argument.hasPrefix("-var-file="), parallelism == nil {
                varFiles.append(String(argument.dropFirst("-var-file=".count)))
            } else if argument.hasPrefix("-parallelism="), index == arguments.count - planHead.count - 3,
                let count = Int(argument.dropFirst("-parallelism=".count))
            {
                parallelism = count
            } else {
                return false
            }
        }
        let modes = [destroy, refreshOnly, !targets.isEmpty, !replaces.isEmpty].filter { $0 }.count
        guard modes <= 1 else { return false }
        let mode: TerraformPlanMode = destroy ? .destroy : refreshOnly ? .refreshOnly : !targets.isEmpty ? .targets(targets) : !replaces.isEmpty ? .replace(replaces) : .normal
        return plan(out: String(out.dropFirst("-out=".count)), varFiles: varFiles, lock: wait, parallelism: parallelism, mode: mode) == arguments
    }

    /// Everything this file builds, as fixed lines (a plan's and a
    /// workspace select's are checked by `isBuilt`).
    package static let all: [[String]] = [
        formatStandardInput, formatCheck, formatCheckFolder, formatCheckDiff, validate, version, showPlanDescriptor, initialize, initializeWithoutBackend,
        workspaceList, apply, stateList, showState, lockProbe, providersSchema,
    ]

    /// Whether a builder of this file made `arguments`.
    package static func isBuilt(_ arguments: [String]) -> Bool {
        if all.contains(arguments) || isPlan(arguments) { return true }
        if LockFileWrite.allCases.contains(where: { $0.arguments == arguments }) { return true }
        if isTest(arguments) || isQuery(arguments) { return true }
        if arguments.count == 3, arguments[0] == "workspace", arguments[1] == "select" { return workspaceSelect(arguments[2]) == arguments }
        if arguments.count == 4, arguments[0] == "force-unlock" { return forceUnlock(id: arguments[3]) == arguments }
        return false
    }

    /// Subcommands never run: the ones that change state or
    /// infrastructure without a shown plan, and the reads that print
    /// secrets, which later stages build with their own guards. `apply`,
    /// `show`, `plan`, `init` and `workspace` run only as this file builds
    /// them, whole: any other line is no builder's — an apply only of
    /// `/dev/fd/3`, exactly `apply`. Two of these run only as built, whole
    /// (2e): `state` as the lock probe, `force-unlock` of one lock ID.
    package static let refusedSubcommands: Set<String> = [
        "destroy", "import", "taint", "untaint", "force-unlock", "refresh", "state", "login", "logout", "test", "console", "get",
        "providers", "output",
    ]

    /// Flags never built, for anything (4.3).
    package static let forbiddenFlags = ["-auto-approve", "-lock=false", "-refresh=false", "-minimal-refresh", "-upgrade", "-reconfigure", "-migrate-state", "-force-copy", "-backup", "-var="]

    /// Why `arguments` may not run, or nil. `TerraformRun` asks before it
    /// starts anything: a line no builder made is refused there too.
    package static func refusal(_ arguments: [String]) -> String? {
        guard let subcommand = arguments.first(where: { !$0.hasPrefix("-") }) else { return "no subcommand" }
        if arguments.contains(where: { $0.hasPrefix("-chdir") }) { return "-chdir is never passed: the run's folder is its root" }
        // `test` only as `test(file:)` builds it (2d): never `-verbose`, `-var`, `-cloud-run`.
        if subcommand == "test" { return isTest(arguments) ? nil : "terraform test is run only as Overterm builds it" }
        // `query` only as `query(generatedConfig:varFiles:)` builds it (TF-N5): never `-policies`, `-var`.
        if subcommand == "query" { return isQuery(arguments) ? nil : "terraform query is run only as Overterm builds it" }
        // `state` and `force-unlock` only exactly as built: `state list` (2c),
        // the lock probe and the force-unlock of one ID (2e).
        if refusedSubcommands.contains(subcommand), !isBuilt(arguments) { return "terraform \(subcommand) is not run by Overterm" }
        // `-upgrade` only as the one line `LockFileWrite.upgrade` builds, whole.
        let upgrade = arguments == LockFileWrite.upgrade.arguments
        for argument in arguments where !(upgrade && argument == "-upgrade") {
            let forbidden = forbiddenFlags.first { flag in
                flag.hasSuffix("=") ? argument.hasPrefix(flag) : argument == flag || argument.hasPrefix(flag + "=")
            }
            if let flag = forbidden {
                return "\(flag) is never passed"
            }
            if argument == "-var" { return "-var is never passed" }
        }
        guard isBuilt(arguments) else { return "not a command Overterm builds" }
        return nil
    }
}

extension TerraformCommands {
    /// `terraform test` (2.9, stage 2d): every test file of the root, or
    /// one (`-filter=`, relative to the root). Never `-verbose` (it prints
    /// each run's plan and state, values and all), never `-var` or
    /// `-var-file`, never `-cloud-run`. Takes no lock and touches no state
    /// of the root's: a test's state lives in memory. Nil for a file that
    /// isn't a test file inside the root.
    package static func test(file: String? = nil) -> [String]? {
        let head = ["test", "-json", "-no-color"]
        guard let file else { return head }
        return isTestFile(file) ? head + ["-filter=" + file] : nil
    }

    /// Whether `test(file:)` made `arguments`.
    package static func isTest(_ arguments: [String]) -> Bool {
        guard arguments.count == 3 || arguments.count == 4 else { return false }
        if arguments.count == 3 { return test() == arguments }
        let filter = arguments[3]
        guard filter.hasPrefix("-filter=") else { return false }
        return test(file: String(filter.dropFirst("-filter=".count))) == arguments
    }

    /// A test file a run may name: relative to the root and inside it, a
    /// `.tftest.hcl` or `.tftest.json`, one argument.
    package static func isTestFile(_ path: String) -> Bool {
        let parts = path.split(separator: "/", omittingEmptySubsequences: false)
        guard !path.isEmpty, !path.hasPrefix("/"), !path.hasPrefix("~"), !path.hasPrefix("-"), !parts.contains(".."), !parts.contains("."),
            !parts.contains(""), path.count <= 512,
            path.unicodeScalars.allSatisfy({ !CharacterSet.controlCharacters.contains($0) && $0 != "\u{0}" })
        else { return false }
        return path.hasSuffix(".tftest.hcl") || path.hasSuffix(".tftest.json")
    }
}

/// What a plan is asked for (2.2, stage 2a): the root's whole change; a
/// destroy of everything in it; only some addresses (`-target`, labelled
/// partial — break-glass, refused on production at apply); some objects
/// replaced though unchanged. Addresses only, checked; nothing else is
/// ever passed.
package enum TerraformPlanMode: Equatable, Hashable, Sendable {
    case normal
    case destroy
    case targets([String])
    case replace([String])
    /// Drift (2.6, stage 2d): what the providers read now against the
    /// state, nothing of the configuration — its apply accepts it into
    /// the state and changes no infrastructure.
    case refreshOnly

    /// Its flags, or nil when an address isn't one.
    package var flags: [String]? {
        switch self {
        case .normal: return []
        case .destroy: return ["-destroy"]
        case .refreshOnly: return ["-refresh-only"]
        case .targets(let addresses), .replace(let addresses):
            guard !addresses.isEmpty, addresses.count <= TerraformCommands.maxAddresses, addresses.allSatisfy(TerraformCommands.isAddress),
                Set(addresses).count == addresses.count
            else { return nil }
            var flag = "-replace="
            if case .targets = self { flag = "-target=" }
            return addresses.map { flag + $0 }
        }
    }

    /// How the header says it: nil for a whole plan.
    package var label: String? {
        switch self {
        case .normal: nil
        case .destroy: "destroy"
        case .refreshOnly: "drift check (refresh-only)"
        case .targets(let addresses): "partial: only \(addresses.count == 1 ? addresses[0] : "\(addresses.count) addresses")"
        case .replace(let addresses): "replacing \(addresses.count == 1 ? addresses[0] : "\(addresses.count) addresses")"
        }
    }

    package var isDestroy: Bool { self == .destroy }
    package var isRefreshOnly: Bool { self == .refreshOnly }
    /// What an agent's plan may be (TF-G11): a whole plan (`tf_plan`) or
    /// a drift check (`tf_drift`) — never destroy, target or replace.
    package var agentMayRun: Bool { self == .normal || self == .refreshOnly }
}

extension TerraformCommands {
    /// `terraform query` (TF-N5, Terraform 1.14+): the root's `list`
    /// blocks (its `.tfquery.hcl` files) run against the cloud with the
    /// person's credentials — a read: it changes no infrastructure, takes
    /// no lock and touches no state. `-json` with `-generate-config-out`
    /// puts each result's generated resource block on its line instead of
    /// in a file (`TerraformImportBlocks`); the path is in the run's own
    /// folder all the same, never the checkout. The root's var files, as a
    /// plan's. Never `-policies`, `-var`. Nil when an argument isn't one.
    package static func query(generatedConfig: String, varFiles: [String] = []) -> [String]? {
        guard isGeneratedConfigFile(generatedConfig), varFiles.allSatisfy(isVarFile) else { return nil }
        return ["query", "-json", "-no-color", "-generate-config-out=" + generatedConfig] + varFiles.map { "-var-file=" + $0 }
    }

    /// Whether `query(generatedConfig:varFiles:)` made `arguments`.
    package static func isQuery(_ arguments: [String]) -> Bool {
        guard arguments.count >= 4, arguments[3].hasPrefix("-generate-config-out=") else { return false }
        let out = String(arguments[3].dropFirst("-generate-config-out=".count))
        let varFiles = arguments.dropFirst(4).map { $0.hasPrefix("-var-file=") ? String($0.dropFirst("-var-file=".count)) : "" }
        return query(generatedConfig: out, varFiles: varFiles) == arguments
    }

    /// The generated config's path: `<…>/ot-tf-<uid>-<pid>/<run>/generated.tf`,
    /// in a run folder of Overterm's, nothing that walks out.
    package static func isGeneratedConfigFile(_ path: String) -> Bool {
        let parts = path.split(separator: "/", omittingEmptySubsequences: false).map(String.init)
        return path.hasPrefix("/") && parts.last == "generated.tf" && parts.count >= 4 && !parts.contains("..") && !parts.contains(".")
            && parts[parts.count - 3].hasPrefix(TerraformRunFolder.prefix) && !path.contains("\u{0}")
    }
}
