import Foundation

/// A terraform-family command — `terraform`, `tofu`, `terragrunt` — as a
/// pane's title or a process's argv says it (analysis 3.2, 3.3): what it
/// does (`apply`, `state rm`, `run --all apply`), the folder `-chdir`
/// names, and the `TF_WORKSPACE` or `TF_DATA_DIR` assigned before it. A
/// line read through `ShellCommandLine`, as Kubernetes' and a tab's kind
/// are; never run. Pure.
package struct TerraformCommandLine: Equatable, Sendable {
    package static let tools: Set<String> = ["terraform", "tofu", "terragrunt"]
    /// What probably runs Terraform when a root is all the files settle (3.2).
    package static let probableTools: Set<String> = ["tf", "make", "just", "task", "atlantis"]
    package static let shells: Set<String> = ["sh", "bash", "zsh", "dash", "ksh"]

    package var tool: String
    /// `apply`, `plan`, `state rm`, `workspace select`, `run --all apply`; nil: none given.
    /// As written where the shell works it out: `$ACTION`.
    package var operation: String?
    /// `-chdir=…`'s folder, or Terragrunt's `--working-dir`.
    package var chdir: String?
    /// `TF_WORKSPACE=…` or `TF_DATA_DIR=…` before the command.
    package var workspace: String?
    package var dataDir: String?
    /// The var files the run names (`-var-file=prod.tfvars`, `-var-file
    /// prod.tfvars`) and its backend-config files (`-backend-config=
    /// backend/prod.s3.tfbackend`) — a file's path only, never a `-backend-config=key=value`
    /// pair, whose value may be a credential: 5.1's signal 4, by name.
    package var varFiles: [String] = []
    package var backendConfigFiles: [String] = []
    package var autoApprove = false
    /// `init -migrate-state` or `-force-copy`: state copied to a new backend.
    package var migratesState = false
    /// `make apply`, `./deploy-prod.sh`: not terraform's own word.
    package var probably = false

    package init(
        tool: String, operation: String? = nil, chdir: String? = nil, workspace: String? = nil, dataDir: String? = nil, varFiles: [String] = [], backendConfigFiles: [String] = [],
        autoApprove: Bool = false, migratesState: Bool = false, probably: Bool = false
    ) {
        self.tool = tool
        self.operation = operation
        self.chdir = chdir
        self.workspace = workspace
        self.dataDir = dataDir
        self.varFiles = varFiles
        self.backendConfigFiles = backendConfigFiles
        self.autoApprove = autoApprove
        self.migratesState = migratesState
        self.probably = probably
    }

    /// Subcommands whose next word is part of what they do.
    private static let grouped: Set<String> = ["state", "workspace", "providers", "metadata", "backend"]

    /// The words Terraform and OpenTofu take as a command.
    package static let subcommands: Set<String> = [
        "apply", "destroy", "import", "taint", "untaint", "force-unlock", "state", "workspace", "env", "refresh", "test", "init", "plan", "show", "output",
        "validate", "fmt", "console", "providers", "get", "graph", "login", "logout", "metadata", "modules", "version", "query",
    ]
    /// Terragrunt's own that another command may follow, and the rest of its own.
    private static let terragruntPrefixes: Set<String> = ["run", "run-all", "stack", "graph"]
    private static let terragruntCommands: Set<String> = [
        "exec", "backend", "find", "list", "hcl", "hclfmt", "hclvalidate", "validate-inputs", "dag", "graph-dependencies", "output-module-groups", "catalog",
        "scaffold", "render", "render-json", "info", "terragrunt-info",
    ]
    /// Terragrunt's flags that take the next word, with or without the older
    /// `terragrunt-` in front: that word is no command.
    private static let terragruntValued: Set<String> = [
        "config", "download-dir", "feature", "filter", "iam-assume-role", "json-out-dir", "log-format", "log-level", "out-dir", "parallelism",
        "queue-exclude-dir", "queue-include-dir", "queue-include-units-reading", "source", "tf-path", "working-dir",
    ]
    /// The same of `make`, `just` and `task`, whose other words are targets.
    private static let runnersValued: Set<String> = [
        "-C", "-I", "-W", "-d", "-f", "-l", "-o", "-t", "--concurrency", "--dir", "--directory", "--file", "--justfile", "--output", "--taskfile",
        "--working-directory",
    ]

    /// Terraform's own command in `operation`, without Terragrunt's words
    /// around it: `state rm` of `run --all state rm`, `apply` of `apply-all`.
    package var verb: String? {
        guard let operation else { return nil }
        var words = operation.split(separator: " ").map(String.init)
        while words.count > 1, Self.terragruntPrefixes.contains(words[0]) || words[0] == "--all" { words.removeFirst() }
        if let first = words.first, first.hasSuffix("-all"), first != "run-all" { words[0] = String(first.dropLast("-all".count)) }
        return words.joined(separator: " ")
    }

    /// Whether the shell puts something else there first: a variable, what a command prints.
    private static func isWorkedOut(_ text: String) -> Bool {
        text.unicodeScalars.contains { "$`<>".unicodeScalars.contains($0) }
    }

    /// What changes infrastructure, state or the workspaces (3.3's list) —
    /// and `terraform $ACTION`, of which nobody can say what it does.
    package var isWrite: Bool {
        if autoApprove || migratesState { return true }
        guard let verb else { return false }
        if Self.isWorkedOut(verb) { return !probably }
        // `refresh` writes state with no prompt; `test` with real providers
        // creates and destroys real infrastructure (2.9).
        return [
            "apply", "destroy", "import", "taint", "untaint", "force-unlock", "refresh", "test", "state rm", "state mv", "state push",
            "state replace-provider", "workspace delete", "backend bootstrap", "backend delete", "backend migrate",
        ].contains(verb)
    }

    /// The first terraform-family command of a line, else (`probable`) a
    /// command that probably runs one.
    package static func parse(_ line: String, probable: Bool = true) -> TerraformCommandLine? {
        let commands = ShellCommandLine.commands(in: line)
        if let first = all(in: commands).first { return first }
        guard probable else { return nil }
        for command in commands where isProbable(command.tool) {
            return TerraformCommandLine(tool: command.tool, operation: target(command.arguments), probably: true)
        }
        return nil
    }

    /// Every terraform-family command of a line, in order: `terraform plan
    /// && terraform apply` is a plan and an apply (3.3 reads them all).
    /// `comments`: as `ShellCommandLine.commands` has it.
    package static func all(in line: String, comments: Bool = false) -> [TerraformCommandLine] {
        all(in: ShellCommandLine.commands(in: line, comments: comments))
    }

    private static func all(in commands: [ShellCommandLine.Command]) -> [TerraformCommandLine] {
        commands.filter { tools.contains($0.tool) }.map { make($0) }
    }

    /// The target of `make`, `just` or `task`: past their flags' values,
    /// how many at once (`-j 4`) and settings (`TOKEN=…`, perhaps a secret).
    private static func target(_ arguments: [String]) -> String? {
        var index = 0
        while index < arguments.count {
            let word = arguments[index]
            index += 1
            if word.hasPrefix("-") {
                index += word == "--set" ? 2 : runnersValued.contains(word) ? 1 : 0
            } else if !word.unicodeScalars.contains("="), !word.allSatisfy(\.isNumber) {
                return word
            }
        }
        return nil
    }

    package static func isProbable(_ tool: String) -> Bool {
        probableTools.contains(tool) || (tool.hasPrefix("deploy") && tool.hasSuffix(".sh"))
    }

    /// A process's argv: `terraform apply`, `/opt/homebrew/bin/tofu plan`,
    /// or a script run by its shell (`bash /…/terraform plan`, the
    /// recording wrapper before it `exec`s).
    package static func parse(arguments argv: [String]) -> TerraformCommandLine? {
        guard var tool = argv.first.map({ ($0 as NSString).lastPathComponent }) else { return nil }
        var rest = Array(argv.dropFirst())
        if shells.contains(tool) {
            while let first = rest.first, first.hasPrefix("-") || first.hasPrefix("+") {
                rest.removeFirst(min(["-o", "+o", "-O", "+O", "--rcfile", "--init-file"].contains(first) ? 2 : 1, rest.count))
            }
            guard let script = rest.first else { return nil }
            tool = (script as NSString).lastPathComponent
            rest.removeFirst()
        }
        guard tools.contains(tool) else { return nil }
        return make(ShellCommandLine.Command(assignments: [], wrappers: [], executable: tool, tool: tool, arguments: rest))
    }

    /// A var file, or a backend-config that names a file: a `key=value`
    /// pair is a setting (perhaps a password), never kept.
    private mutating func addFile(_ flag: String, _ value: String) {
        let value = value.trimmingCharacters(in: .whitespaces)
        // `<(sops -d x)`, `$FILE`: no file's name.
        guard !value.isEmpty, value.count <= 1024, !Self.isWorkedOut(value) else { return }
        if flag == "-var-file" {
            varFiles.append(value)
        } else if !value.unicodeScalars.contains("=") {
            backendConfigFiles.append(value)
        }
    }

    /// Every file the run names, for the class's signals.
    package var namedFiles: [String] { varFiles + backendConfigFiles }

    /// `depth`: how many `terragrunt exec --` one in another are read.
    private static func make(_ command: ShellCommandLine.Command, depth: Int = 4) -> TerraformCommandLine {
        var line = TerraformCommandLine(tool: command.tool)
        let words = line.readFlags(command.arguments)
        line.operation = operation(words, tool: command.tool, all: command.arguments.contains { ["--all", "-a"].contains($0) })
        // `terragrunt exec -- terraform apply` is an apply.
        if command.tool == "terragrunt", line.operation == "exec", depth > 0, let dashes = command.arguments.firstIndex(of: "--"),
            var inner = ShellCommandLine.command(in: Array(command.arguments[(dashes + 1)...])), tools.contains(inner.tool)
        {
            inner.assignments = command.assignments + inner.assignments
            var run = make(inner, depth: depth - 1)
            run.chdir = run.chdir ?? line.chdir
            return run
        }
        line.workspace = command.assigned("TF_WORKSPACE").flatMap { $0.isEmpty ? nil : $0 }
        line.dataDir = command.assigned("TF_DATA_DIR").flatMap { $0.isEmpty ? nil : $0 }
        // Terraform adds these to what it is given.
        let own = (line.verb ?? "").replacingOccurrences(of: "-", with: "_").replacingOccurrences(of: " ", with: "_")
        for more in ["TF_CLI_ARGS", "TF_CLI_ARGS_" + own].compactMap(command.assigned) { _ = line.readFlags(ShellCommandLine.words(more)) }
        return line
    }

    /// What the flags say; the words that are none, nor a flag's value.
    private mutating func readFlags(_ arguments: [String]) -> [String] {
        var words: [String] = []
        var index = arguments.startIndex
        /// The flag's own value (`-x=value`), else the next word.
        func value(_ attached: String?) -> String? {
            if let attached { return attached }
            guard index < arguments.endIndex else { return nil }
            defer { index += 1 }
            return arguments[index]
        }
        while index < arguments.endIndex {
            let word = arguments[index]
            index += 1
            guard word.hasPrefix("-") else {
                // `plan>out.txt`, `providers > out.txt`, `2>/dev/null`: where the output goes is no word of the command's.
                let bare = word.prefix { $0 != ">" && $0 != "<" }
                let target = word.dropFirst(bare.count)
                if !bare.allSatisfy(\.isNumber) || target.isEmpty { words.append(String(bare)) }
                if !target.isEmpty, target.allSatisfy({ "<>".contains($0) }) { index += 1 }
                continue
            }
            // `-var-file X`, `-var-file=X`, `--var-file…`; terragrunt passes them on.
            let flag = word.hasPrefix("--") ? String(word.dropFirst()) : word
            let scalars = flag.unicodeScalars
            let separator = scalars.firstIndex(of: "=")
            let name = separator.map { String(scalars[..<$0]) } ?? flag
            let attached = separator.map { String(scalars[scalars.index(after: $0)...]) }
            // As Go reads one: what isn't a no is a yes.
            let isOn = !["0", "f", "F", "false", "False", "FALSE"].contains(attached ?? "")
            switch name {
            case "-chdir" where attached != nil && word.hasPrefix("-chdir"): chdir = attached
            case "-var-file", "-backend-config":
                if let file = value(attached) { addFile(name, file) }
            case "-var": _ = value(attached)
            case "-auto-approve": autoApprove = autoApprove || isOn
            case "-migrate-state", "-force-copy": migratesState = migratesState || isOn
            default:
                guard tool == "terragrunt" else { continue }
                let own = String(name.dropFirst(name.hasPrefix("-terragrunt-") ? "-terragrunt-".count : 1))
                guard Self.terragruntValued.contains(own) else { continue }
                let given = value(attached)
                if own == "working-dir" { chdir = given }
            }
        }
        return words
    }

    /// The first word, and the second in a group — behind Terragrunt's own,
    /// which stay in what is said (`run --all apply`).
    private static func operation(_ words: [String], tool: String, all: Bool) -> String? {
        var words = words[...]
        var said: [String] = []
        if tool == "terragrunt" {
            func isCommand(_ word: String) -> Bool {
                let bare = word.hasSuffix("-all") ? String(word.dropLast("-all".count)) : word
                return subcommands.contains(bare) || terragruntPrefixes.contains(bare) || terragruntCommands.contains(word)
            }
            for _ in 0..<4 {
                // A flag that isn't listed has left its value in front.
                if let known = words.firstIndex(where: isCommand) ?? words.firstIndex(where: isWorkedOut) { words = words[known...] }
                guard let first = words.first, terragruntPrefixes.contains(first), first != "graph" || words.dropFirst().contains(where: isCommand) else { break }
                said.append(first == "run" && all ? "run --all" : first)
                words.removeFirst()
            }
        }
        if var first = words.first {
            // What `workspace` was called, and is still taken for.
            if first == "env" { first = "workspace" }
            said.append(first)
            if grouped.contains(first), let second = words.dropFirst().first { said.append(second) }
        }
        return said.isEmpty ? nil : said.joined(separator: " ")
    }
}

extension TerraformCommandLine {
    /// What prints a value Terraform marks sensitive, or an output's, in
    /// clear (5.6 rule 6): a pane that ran one keeps no scrollback.
    package var printsSecrets: Bool {
        ["output", "show", "console", "state show", "state pull"].contains(verb ?? "")
    }
}
