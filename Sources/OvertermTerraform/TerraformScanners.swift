import Foundation

/// The static scanners a root's Lint runs (TF-N2): tflint, trivy and
/// checkov, each only when it is already installed — never bundled, never
/// installed or downloaded by Overterm —, only on a press, never by
/// itself. Each has one fixed line (`arguments`, refused otherwise:
/// `refusal`), an environment with no credential, a scratch HOME and every
/// proxy at a dead port (`environment`): they read the files, nothing
/// else. What they print is read by an allow-list (`TerraformScanParse`),
/// every string masked (`TerraformScanMask`). Pure.
package enum TerraformScanner: String, CaseIterable, Sendable, Hashable, Comparable {
    case tflint, trivy, checkov

    package static func < (a: Self, b: Self) -> Bool { allCases.firstIndex(of: a)! < allCases.firstIndex(of: b)! }

    package var title: String { rawValue }

    /// Its one line, run in the root's folder: JSON out, nothing fetched —
    /// no `tflint --init`, trivy's checks and modules not updated (its
    /// environment), checkov's `--skip-download`. trivy and checkov read
    /// Overterm's own configuration (`configFile`, in `scratch`), never the
    /// checkout's `trivy.yaml` or `.checkov.yaml` — which could send the
    /// report to a file or load checks from elsewhere.
    package func arguments(scratch: URL = AppEnvironment.terraformScratchDirectory) -> [String] {
        switch self {
        case .tflint: ["--format=json", "--no-color"]
        case .trivy: ["config", "--config", configFile(scratch: scratch).path, "--format", "json", "--quiet", "."]
        case .checkov:
            [
                "-d", ".", "--config-file", configFile(scratch: scratch).path, "--framework", "terraform", "-o", "json", "--quiet", "--compact",
                "--skip-download",
            ]
        }
    }

    package var arguments: [String] { arguments() }

    /// Overterm's configuration file for it, in the scratch folder.
    package func configFile(scratch: URL) -> URL { scratch.appendingPathComponent("lint-\(rawValue).yaml") }

    /// What that file says: nothing but what the line says already.
    package var configText: String? {
        switch self {
        case .tflint: nil
        case .trivy: "# Overterm's Lint: the checkout's trivy.yaml is never read.\nformat: json\nquiet: true\n"
        case .checkov: "# Overterm's Lint: the checkout's .checkov.yaml is never read.\nframework:\n  - terraform\ncompact: true\nquiet: true\n"
        }
    }

    /// Writes `configText` (0600) beside the scratch HOME; blocking.
    package func writeConfig(scratch: URL) throws {
        guard let text = configText else { return }
        let url = configFile(scratch: scratch)
        try Data(text.utf8).write(to: url, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }

    /// Why `arguments` isn't this scanner's line; nil when it is.
    package func refusal(_ arguments: [String], scratch: URL = AppEnvironment.terraformScratchDirectory) -> String? {
        arguments == self.arguments(scratch: scratch) ? nil : "\(rawValue): only Overterm's own line runs"
    }

    /// The setting that names it by absolute path.
    package var settingKey: String { "terraform.\(rawValue)Path" }

    /// The prefixes of its own variables, and its vendor's: what a run never
    /// inherits from the shell (a server, a token, a policy URL), set again
    /// only as `environment` says.
    package static let inheritedPrefixesRemoved = ["TFLINT_", "TRIVY_", "CHECKOV_", "BC_", "PRISMA_", "CKV_"]

    /// Its environment, over `base` (the login shell's, or a guarded run's
    /// scratch one): every credential, what injects flags, the ssh agent
    /// and each scanner's own variables out; HOME `home` (a scratch one),
    /// so `~/.aws` and the like are out of reach; every proxy at a dead
    /// port, so nothing leaves the Mac. tflint keeps its installed plugins
    /// (`TFLINT_PLUGIN_DIR`, the shell's or `~/.tflint.d/plugins` of the
    /// base's HOME); trivy is told to update nothing, scan offline and
    /// check no version.
    package func environment(base: [String: String], home: URL) -> [String: String] {
        var environment = base.filter { name, _ in
            !TerraformEnvironment.isAlwaysRemoved(name) && !TerraformGuards.isCredential(name)
                && !TerraformEnvironment.worktreeInitRemoved.contains(name)
                && !Self.inheritedPrefixesRemoved.contains { name.uppercased().hasPrefix($0) }
        }
        environment["HOME"] = home.path
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] { environment[name] = TerraformGuards.deadProxy }
        environment["NO_PROXY"] = "127.0.0.1,localhost"
        environment["no_proxy"] = "127.0.0.1,localhost"
        environment["CHECKPOINT_DISABLE"] = "1"
        switch self {
        case .tflint:
            if let plugins = base["TFLINT_PLUGIN_DIR"], plugins.hasPrefix("/") {
                environment["TFLINT_PLUGIN_DIR"] = plugins
            } else if let userHome = base["HOME"], userHome.hasPrefix("/") {
                environment["TFLINT_PLUGIN_DIR"] = (userHome as NSString).appendingPathComponent(".tflint.d/plugins")
            }
        case .trivy:
            for name in ["TRIVY_SKIP_CHECK_UPDATE", "TRIVY_SKIP_POLICY_UPDATE", "TRIVY_OFFLINE_SCAN", "TRIVY_SKIP_VERSION_CHECK", "TRIVY_DISABLE_TELEMETRY"] {
                environment[name] = "true"
            }
        case .checkov:
            break
        }
        return environment
    }
}

/// One thing a scanner found, as Overterm keeps it: its rule, how bad,
/// its words masked, where — the file relative to the checkout, its
/// lines — and the resource it names, if any.
package struct TerraformFinding: Equatable, Hashable, Sendable, Identifiable {
    package enum Severity: Int, Comparable, Sendable {
        case info, warning, error
        package static func < (a: Self, b: Self) -> Bool { a.rawValue < b.rawValue }
    }

    package var tool: TerraformScanner
    /// `terraform_unused_declarations`, `AVD-AWS-0086`, `CKV_AWS_18`.
    package var rule: String
    package var severity: Severity
    /// The tool's own word for it, upper case: `ERROR`, `HIGH`, `NOTICE`.
    package var level: String
    package var message: String
    /// Relative to the checkout: `envs/dev/main.tf`.
    package var file: String?
    package var line: Int?
    package var endLine: Int?
    package var column: Int?
    package var endColumn: Int?
    /// The resource it names: `aws_s3_bucket.logs`, `module.net.aws_vpc.main`.
    package var address: String?

    package init(
        tool: TerraformScanner, rule: String, severity: Severity, level: String, message: String, file: String? = nil, line: Int? = nil,
        endLine: Int? = nil, column: Int? = nil, endColumn: Int? = nil, address: String? = nil
    ) {
        self.tool = tool
        self.rule = rule
        self.severity = severity
        self.level = level
        self.message = message
        self.file = file
        self.line = line
        self.endLine = endLine
        self.column = column
        self.endColumn = endColumn
        self.address = address
    }

    package var id: String {
        [tool.rawValue, rule, file ?? "", line.map(String.init) ?? "", column.map(String.init) ?? "", address ?? "", message].joined(separator: "\u{0}")
    }

    /// `envs/dev/main.tf:12`.
    package var place: String? { file.map { name in line.map { "\(name):\($0)" } ?? name } }

    /// Most severe first, then by file and line.
    package static func ordered(_ a: Self, _ b: Self) -> Bool {
        if a.severity != b.severity { return a.severity > b.severity }
        if (a.file ?? "") != (b.file ?? "") { return (a.file ?? "") < (b.file ?? "") }
        if (a.line ?? 0) != (b.line ?? 0) { return (a.line ?? 0) < (b.line ?? 0) }
        return a.tool < b.tool
    }
}

/// What one scanner's run came to.
package enum TerraformScanOutcome: Equatable, Sendable {
    case running
    /// Not found: no setting, not through mise, not on the shell's PATH.
    case notInstalled
    /// What it found (`more`: past the cap, counted, not kept).
    case found([TerraformFinding], more: Int)
    case failed(String)

    package var findings: [TerraformFinding] {
        if case .found(let findings, _) = self { return findings }
        return []
    }

    /// `tflint 3`, `trivy none`, `checkov not installed`.
    package func said(_ tool: TerraformScanner) -> String {
        switch self {
        case .running: "\(tool.rawValue) running…"
        case .notInstalled: "\(tool.rawValue) not installed"
        case .found(let findings, let more): findings.isEmpty ? "\(tool.rawValue) none" : "\(tool.rawValue) \(findings.count + more)"
        case .failed: "\(tool.rawValue) failed"
        }
    }

    /// One line for a scan's outcomes, in the scanners' order; said once
    /// when none is installed.
    package static func summary(_ outcomes: [TerraformScanner: TerraformScanOutcome]) -> String {
        if !outcomes.isEmpty, outcomes.values.allSatisfy({ $0 == .notInstalled }) {
            return "None of tflint, trivy or checkov is installed: Overterm runs them only when they are."
        }
        return TerraformScanner.allCases.compactMap { tool in outcomes[tool]?.said(tool) }.joined(separator: " · ")
    }
}

/// A scanner's words made safe to show: one line, no control characters,
/// cut; a URL's password, a quoted value after a secret's name
/// (`password = "…"`) and an AWS access key masked. Pure.
package enum TerraformScanMask {
    package static let messageLimit = 300

    package static func text(_ raw: String, limit: Int = messageLimit) -> String {
        var text = String(String.UnicodeScalarView(raw.unicodeScalars.map { CharacterSet.controlCharacters.contains($0) ? " " : $0 }))
        text = text.replacingOccurrences(of: #"\s+"#, with: " ", options: .regularExpression).trimmingCharacters(in: .whitespaces)
        text = Secrets.maskURLs(in: text)
        text = maskAssignments(text)
        text = text.replacingOccurrences(of: #"\b(AKIA|ASIA)[0-9A-Z]{16}\b"#, with: "••••••", options: .regularExpression)
        if text.count > limit { text = String(text.prefix(limit - 1)) + "…" }
        return text
    }

    /// `name = "value"`, `name: 'value'`: the value masked when the name says a secret.
    private static func maskAssignments(_ text: String) -> String {
        guard
            let pattern = try? NSRegularExpression(
                pattern: #"([A-Za-z][A-Za-z0-9_\-]*)("?\s*[:=]\s*)(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)')"#)
        else { return text }
        let source = text as NSString
        var result = ""
        var last = 0
        for match in pattern.matches(in: text, range: NSRange(location: 0, length: source.length)) {
            let name = source.substring(with: match.range(at: 1))
            let value = match.range(at: 3).location != NSNotFound ? match.range(at: 3) : match.range(at: 4)
            guard Secrets.isSecret(name) || TerraformGuards.isCredential(name), value.location != NSNotFound, value.length > 0 else { continue }
            result += source.substring(with: NSRange(location: last, length: value.location - last)) + "••••••"
            last = NSMaxRange(value)
        }
        return last == 0 ? text : result + source.substring(from: last)
    }
}

/// A scanner's JSON read by an allow-list: only the fields named here,
/// each checked for its type and size; a rule's id, a file and an address
/// each by its own shape, else left out. Pure.
package enum TerraformScanParse {
    /// The most findings a scanner's run keeps; the rest counted.
    package static let limit = 500

    package enum Failure: Error, Equatable {
        case notJSON(String)
        /// JSON, but not the tool's report.
        case notReport(String)
    }

    /// `rootPath`: the root's path in the checkout (`envs/dev`, "" at its top);
    /// `folder`: the root's folder, an absolute path a tool may print.
    package static func findings(
        _ tool: TerraformScanner, _ data: Data, rootPath: String, folder: String
    ) -> Result<(findings: [TerraformFinding], more: Int), Failure> {
        guard let json = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]) else {
            return .failure(.notJSON("its output isn't JSON"))
        }
        guard isReport(tool, json) else { return .failure(.notReport("its output isn't \(tool.rawValue)'s report")) }
        var found: [TerraformFinding]
        switch tool {
        case .tflint: found = tflint(json, rootPath: rootPath, folder: folder)
        case .trivy: found = trivy(json, rootPath: rootPath, folder: folder)
        case .checkov: found = checkov(json, rootPath: rootPath, folder: folder)
        }
        var seen = Set<String>()
        found = found.filter { seen.insert($0.id).inserted }.sorted(by: TerraformFinding.ordered)
        let more = max(0, found.count - limit)
        return .success((Array(found.prefix(limit)), more))
    }

    /// The tool's report envelope: tflint's `issues`, trivy's `SchemaVersion`
    /// or `Results`, checkov's `results` or its summary alone (`passed`,
    /// `failed`), a list of them; `{}` or `null` is none.
    package static func isReport(_ tool: TerraformScanner, _ json: Any) -> Bool {
        switch tool {
        case .tflint:
            return (json as? [String: Any])?["issues"] is [Any]
        case .trivy:
            guard let object = json as? [String: Any] else { return false }
            return object["SchemaVersion"] is NSNumber || object["Results"] is [Any]
        case .checkov:
            func one(_ value: Any) -> Bool {
                guard let object = value as? [String: Any] else { return false }
                return object["results"] is [String: Any] || (object["passed"] is NSNumber && object["failed"] is NSNumber)
            }
            if let list = json as? [Any] { return !list.isEmpty && list.allSatisfy(one) }
            return one(json)
        }
    }

    // MARK: tflint

    /// `{"issues":[{"rule":{"name","severity"},"message","range":{"filename","start":{"line","column"},"end"}}],"errors":[…]}`.
    private static func tflint(_ json: Any, rootPath: String, folder: String) -> [TerraformFinding] {
        guard let object = json as? [String: Any] else { return [] }
        var found: [TerraformFinding] = []
        for issue in (object["issues"] as? [Any] ?? []) {
            guard let issue = issue as? [String: Any], let rule = issue["rule"] as? [String: Any], let name = ruleID(rule["name"]) else { continue }
            let level = (rule["severity"] as? String)?.uppercased() ?? "WARNING"
            let severity: TerraformFinding.Severity = level == "ERROR" ? .error : level == "NOTICE" || level == "INFO" ? .info : .warning
            var finding = TerraformFinding(
                tool: .tflint, rule: name, severity: severity, level: allowedLevel(level), message: TerraformScanMask.text(issue["message"] as? String ?? ""))
            place(&finding, range: issue["range"], rootPath: rootPath, folder: folder)
            found.append(finding)
        }
        // A file that doesn't parse, a rule that failed: an error at its place.
        for error in (object["errors"] as? [Any] ?? []) {
            guard let error = error as? [String: Any], let message = error["message"] as? String, error["range"] is [String: Any] else { continue }
            var finding = TerraformFinding(tool: .tflint, rule: "tflint", severity: .error, level: "ERROR", message: TerraformScanMask.text(message))
            place(&finding, range: error["range"], rootPath: rootPath, folder: folder)
            found.append(finding)
        }
        return found
    }

    /// What tflint said went wrong with no place — a plugin not installed,
    /// a config it can't read: the run's failure, masked; nil when none.
    package static func tflintFailure(_ data: Data) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        let messages = (object["errors"] as? [Any] ?? []).compactMap { error -> String? in
            guard let error = error as? [String: Any], !(error["range"] is [String: Any]) else { return nil }
            return (error["message"] as? String).map { TerraformScanMask.text($0) }
        }
        return messages.isEmpty ? nil : messages.prefix(2).joined(separator: "; ")
    }

    private static func place(_ finding: inout TerraformFinding, range: Any?, rootPath: String, folder: String) {
        guard let range = range as? [String: Any] else { return }
        finding.file = file(range["filename"], rootPath: rootPath, folder: folder)
        let start = range["start"] as? [String: Any]
        let end = range["end"] as? [String: Any]
        finding.line = positive(start?["line"])
        finding.column = positive(start?["column"])
        finding.endLine = positive(end?["line"])
        finding.endColumn = positive(end?["column"])
    }

    // MARK: trivy

    /// `{"Results":[{"Target","Misconfigurations":[{"ID","Message","Title","Severity","Status","CauseMetadata":{"Resource","StartLine","EndLine"}}]}]}`.
    private static func trivy(_ json: Any, rootPath: String, folder: String) -> [TerraformFinding] {
        guard let object = json as? [String: Any] else { return [] }
        var found: [TerraformFinding] = []
        for result in (object["Results"] as? [Any] ?? []) {
            guard let result = result as? [String: Any] else { continue }
            let target = file(result["Target"], rootPath: rootPath, folder: folder)
            for item in (result["Misconfigurations"] as? [Any] ?? []) {
                guard let item = item as? [String: Any], (item["Status"] as? String ?? "FAIL") == "FAIL",
                    let id = ruleID(item["AVDID"]) ?? ruleID(item["ID"])
                else { continue }
                let level = (item["Severity"] as? String)?.uppercased() ?? "UNKNOWN"
                let cause = item["CauseMetadata"] as? [String: Any]
                let words = (item["Message"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? item["Title"] as? String ?? ""
                found.append(
                    TerraformFinding(
                        tool: .trivy, rule: id, severity: severity(level), level: allowedLevel(level), message: TerraformScanMask.text(words), file: target,
                        line: positive(cause?["StartLine"]), endLine: positive(cause?["EndLine"]), address: address(cause?["Resource"])))
            }
        }
        return found
    }

    // MARK: checkov

    /// One framework's `{"check_type","results":{"failed_checks":[{"check_id","check_name","file_path","file_line_range","resource","severity"}]}}`,
    /// a list of them for several, or a bare summary when nothing was found.
    private static func checkov(_ json: Any, rootPath: String, folder: String) -> [TerraformFinding] {
        let reports = (json as? [Any]) ?? [json]
        var found: [TerraformFinding] = []
        for report in reports.prefix(8) {
            guard let report = report as? [String: Any], let results = report["results"] as? [String: Any] else { continue }
            for check in (results["failed_checks"] as? [Any] ?? []) {
                guard let check = check as? [String: Any], let id = ruleID(check["check_id"]) else { continue }
                let level = (check["severity"] as? String)?.uppercased() ?? "MEDIUM"
                // Each end on its own: `[null, 14]` has no start.
                let lines = check["file_line_range"] as? [Any] ?? []
                let start = lines.first.flatMap(positive)
                let end = start == nil ? nil : lines.dropFirst().first.flatMap(positive)
                found.append(
                    TerraformFinding(
                        tool: .checkov, rule: id, severity: severity(level), level: allowedLevel(level),
                        message: TerraformScanMask.text(check["check_name"] as? String ?? ""),
                        file: file(check["file_path"], rootPath: rootPath, folder: folder, rootRelative: true), line: start, endLine: end,
                        address: address(check["resource"])))
            }
        }
        return found
    }

    // MARK: Fields

    private static func severity(_ level: String) -> TerraformFinding.Severity {
        switch level {
        case "CRITICAL", "HIGH", "ERROR": .error
        case "LOW", "INFO", "NOTICE", "UNKNOWN": .info
        default: .warning
        }
    }

    private static let levels: Set<String> = ["CRITICAL", "HIGH", "MEDIUM", "LOW", "INFO", "UNKNOWN", "ERROR", "WARNING", "NOTICE"]
    private static func allowedLevel(_ level: String) -> String { levels.contains(level) ? level : "UNKNOWN" }

    /// A rule's id: letters, digits and `_ - . / :`, at most 80.
    package static func ruleID(_ value: Any?) -> String? {
        guard let text = value as? String, (1...80).contains(text.count),
            text.unicodeScalars.allSatisfy({ CharacterSet.alphanumerics.contains($0) && $0.isASCII || "_-./:".unicodeScalars.contains($0) })
        else { return nil }
        return text
    }

    private static func positive(_ value: Any?) -> Int? {
        guard let number = value as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID() else { return nil }
        let int = number.intValue
        return (1...10_000_000).contains(int) ? int : nil
    }

    /// A resource address as Terraform writes one — modules, `data.`, a
    /// type and a name — kept bare: its instance keys (`["…"]`, which may
    /// hold anything) dropped (`TerraformScanJoin.bare`); anything else left out.
    package static func address(_ value: Any?) -> String? {
        guard let text = value as? String, (3...1000).contains(text.count), let bare = TerraformScanJoin.bareIfWellFormed(text), bare.count <= 300,
            bare.range(
                of: #"^(module\.[A-Za-z0-9_-]+\.)*(data\.)?[A-Za-z_][A-Za-z0-9_-]*\.[A-Za-z_][A-Za-z0-9_-]*$"#, options: .regularExpression) != nil
        else { return nil }
        return bare
    }

    /// A file the tool names, relative to the checkout: relative to the root
    /// as it ran there (`main.tf`, `./main.tf`; checkov's `/main.tf` when
    /// `rootRelative`), or absolute inside the root's folder — an absolute
    /// path outside it is none. Nothing that walks out (`..`), a remote
    /// module's (`git::…`), or longer than 512.
    package static func file(_ value: Any?, rootPath: String, folder: String, rootRelative: Bool = false) -> String? {
        guard var path = value as? String, (1...512).contains(path.count), !path.contains("\u{0}"), !path.contains("://"), !path.contains("::")
        else { return nil }
        let base = (folder as NSString).standardizingPath
        if path.hasPrefix(base + "/") {
            path = String(path.dropFirst(base.count + 1))
        } else if path.hasPrefix("/"), !rootRelative {
            return nil
        } else {
            while path.hasPrefix("./") || path.hasPrefix("/") { path = String(path.dropFirst(path.hasPrefix("./") ? 2 : 1)) }
        }
        let parts = path.split(separator: "/").map(String.init)
        guard !parts.isEmpty, !parts.contains(".."), !parts.contains(".") else { return nil }
        let relative = parts.joined(separator: "/")
        return rootPath.isEmpty ? relative : rootPath + "/" + relative
    }
}

/// Findings joined to the plan (TF-N2): a finding belongs to a resource
/// when it names its address, or when its line falls inside the resource's
/// block in the root's files (`TerraformCauseChain.Sources`' blocks and
/// their last lines) — a module's block, called twice, both. Pure.
package enum TerraformScanJoin {
    package struct Joined: Equatable, Sendable {
        /// By bare address (no index): the findings of that resource.
        package var byAddress: [String: [TerraformFinding]] = [:]
        /// By finding id: the bare addresses it belongs to, sorted.
        package var byFinding: [String: [String]] = [:]

        package init() {}
    }

    /// An address without its indexes: `aws_s3_bucket.b["x"]` → `aws_s3_bucket.b`,
    /// a `]` inside a quoted key part of the key.
    package static func bare(_ address: String) -> String { bareIfWellFormed(address) ?? address }

    /// The same, nil when a bracket or a quote is never closed.
    package static func bareIfWellFormed(_ address: String) -> String? {
        var result = ""
        var depth = 0
        var quoted = false
        var escaped = false
        for character in address {
            if depth == 0 {
                if character == "[" { depth = 1 } else if character == "]" { return nil } else { result.append(character) }
                continue
            }
            if quoted {
                if escaped { escaped = false } else if character == "\\" { escaped = true } else if character == "\"" { quoted = false }
            } else if character == "\"" {
                quoted = true
            } else if character == "]" {
                depth = 0
            } else if character == "[" {
                return nil
            }
        }
        return depth == 0 ? result : nil
    }

    package static func join(_ findings: [TerraformFinding], blocks: [String: TerraformCauseChain.Location], ends: [String: Int]) -> Joined {
        // The blocks of each file, by their lines.
        var byFile: [String: [(address: String, start: Int, end: Int)]] = [:]
        for (address, location) in blocks {
            byFile[location.file, default: []].append((address, location.line, ends[address] ?? location.line))
        }
        var joined = Joined()
        for finding in findings {
            var addresses = Set<String>()
            if let address = finding.address { addresses.insert(bare(address)) }
            if let file = finding.file, let line = finding.line {
                for block in byFile[file] ?? [] where block.start <= line && line <= block.end { addresses.insert(block.address) }
            }
            guard !addresses.isEmpty else { continue }
            joined.byFinding[finding.id] = addresses.sorted()
            for address in addresses { joined.byAddress[address, default: []].append(finding) }
        }
        return joined
    }
}
