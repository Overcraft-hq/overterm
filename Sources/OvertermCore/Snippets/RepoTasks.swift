import Foundation

/// A repository's own entry point, as Run… on a file offers it (EDIT-N5):
/// a Makefile target, a package.json script, a justfile recipe. Read from
/// the checkout's files only — nothing is run to list them (no `make -p`,
/// no `just --list`), and an `include` or a `mod` is never followed.
package struct RepoTask: Equatable, Hashable, Sendable {
    package enum Tool: String, Sendable, CaseIterable {
        case make, npm, pnpm, yarn, bun, just

        /// The file it was read from, as the sheet names its group.
        package var label: String {
            switch self {
            case .make: "Makefile"
            case .npm, .pnpm, .yarn, .bun: "package.json (\(rawValue))"
            case .just: "justfile"
            }
        }
    }

    package var tool: Tool
    package var name: String
    /// What the list says beside it: a script's body, a recipe's
    /// parameters, a target's `##` comment; nil when there is nothing.
    package var detail: String?

    package init(tool: Tool, name: String, detail: String? = nil) {
        self.tool = tool
        self.name = name
        self.detail = detail
    }

    /// The line typed for it, relative to the checkout: the name quoted
    /// for the shell where it needs to be.
    package var command: String {
        let word = ShellPaths.shellQuoted(name)
        switch tool {
        case .make: return "make \(word)"
        case .npm, .pnpm, .yarn, .bun: return "\(tool.rawValue) run \(word)"
        case .just: return "just \(word)"
        }
    }
}

package enum RepoTasks {
    /// A file larger than this is not read: no build file is this big, and
    /// a generated one would only fill the list.
    package static let maxBytes = 512 * 1024

    /// GNU make's order: the first of these that is there.
    package static let makefileNames = ["GNUmakefile", "makefile", "Makefile"]
    package static let justfileNames = ["justfile", "Justfile", ".justfile", "JUSTFILE"]

    /// Everything the checkout at `root` declares, in the order Make,
    /// package.json, just. Reads at most three files of `maxBytes` each.
    package nonisolated static func read(in root: URL) -> [RepoTask] {
        var tasks: [RepoTask] = []
        if let text = firstText(of: makefileNames, in: root) {
            tasks += MakefileTargets.parse(text).map { RepoTask(tool: .make, name: $0.name, detail: $0.comment) }
        }
        if let data = contents(root.appendingPathComponent("package.json")) {
            let names = (try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []
            let tool = PackageScripts.runner(files: Set(names), packageJSON: data)
            tasks += PackageScripts.parse(data).map { RepoTask(tool: tool, name: $0.name, detail: $0.body) }
        }
        if let text = firstText(of: justfileNames, in: root) {
            tasks += JustRecipes.parse(text).map {
                RepoTask(tool: .just, name: $0.name, detail: [$0.parameters.joined(separator: " "), $0.comment ?? ""].filter { !$0.isEmpty }.joined(separator: " — ").nilIfEmpty)
            }
        }
        return tasks
    }

    private static func firstText(of names: [String], in root: URL) -> String? {
        for name in names {
            if let data = contents(root.appendingPathComponent(name)) { return String(decoding: data, as: UTF8.self) }
        }
        return nil
    }

    /// A regular file's bytes, nil when it isn't one or is over `maxBytes`.
    /// Opened without following a symlink at the last component: a link
    /// out of the checkout is not read.
    package nonisolated static func contents(_ url: URL) -> Data? {
        let fd = open(url.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
        guard fd >= 0 else { return nil }
        defer { close(fd) }
        var info = stat()
        guard fstat(fd, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG, info.st_size <= maxBytes else { return nil }
        var data = Data(count: Int(info.st_size))
        let read = data.withUnsafeMutableBytes { buffer in
            buffer.baseAddress.map { Darwin.read(fd, $0, buffer.count) } ?? 0
        }
        guard read >= 0 else { return nil }
        return data.prefix(read)
    }
}

/// A Makefile's targets a person would run, read from the text alone.
/// Left out: special targets (`.PHONY`, `.DEFAULT`, suffix rules — any
/// name starting with a dot), pattern rules (`%`), names made of a
/// variable (`$(BIN)`, which only make can expand), files in folders, and
/// a dotted file name unless `.PHONY` says it is no file. Variable
/// assignments, target-specific ones, `define` blocks, conditionals and
/// `include` lines are skipped; an included file is never read.
package enum MakefileTargets {
    package struct Target: Equatable, Sendable {
        package var name: String
        /// The rule line's trailing `## …`, the self-documenting Makefile's.
        package var comment: String?
        package var phony: Bool
    }

    package static func parse(_ text: String) -> [Target] {
        var rules: [(name: String, comment: String?)] = []
        var phony: Set<String> = []
        var inDefine = 0
        for line in logicalLines(text) {
            // A recipe line (or one of a `define`): never a rule.
            if line.hasPrefix("\t") { continue }
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            let firstWord = trimmed.prefix { !$0.isWhitespace }
            if inDefine > 0 {
                if firstWord == "endef" { inDefine -= 1 } else if isDefine(trimmed) { inDefine += 1 }
                continue
            }
            if trimmed.isEmpty || trimmed.hasPrefix("#") { continue }
            if isDefine(trimmed) {
                inDefine += 1
                continue
            }
            let directives: Set<Substring> = [
                "include", "-include", "sinclude", "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif", "export", "unexport", "override", "vpath",
                "undefine", "private",
            ]
            if directives.contains(firstWord) { continue }
            let (code, comment) = splitComment(trimmed)
            guard let colon = ruleColon(in: code) else { continue }
            let head = code[code.startIndex..<colon]
            // `NAME = value` / `NAME ?= value`: an assignment, its `=` before any colon.
            if head.contains("=") { continue }
            var rest = code[code.index(after: colon)...]
            if rest.hasPrefix(":") { rest = rest.dropFirst() }
            // `:=`, `::=`: an assignment; `target: VAR = x`: a target-specific variable.
            if rest.hasPrefix("=") || rest.contains("=") && !rest.contains(";") && !rest.contains("$") && isTargetVariable(rest) { continue }
            let names = head.split(whereSeparator: \.isWhitespace).map(String.init)
            if names.contains(".PHONY") {
                phony.formUnion(rest.split(whereSeparator: \.isWhitespace).map(String.init))
                continue
            }
            let doc = comment.flatMap { $0.hasPrefix("##") ? $0.dropFirst(2).trimmingCharacters(in: .whitespaces) : nil }
            for name in names where !rules.contains(where: { $0.name == name }) {
                rules.append((name, doc?.isEmpty == false ? doc : nil))
            }
        }
        return rules.compactMap { rule in
            let isPhony = phony.contains(rule.name)
            guard runnable(rule.name, phony: isPhony) else { return nil }
            return Target(name: rule.name, comment: rule.comment, phony: isPhony)
        }
    }

    private static func runnable(_ name: String, phony: Bool) -> Bool {
        if name.hasPrefix(".") || name.contains("%") || name.contains("$") || name.contains("/") { return false }
        if name.contains("=") || name.contains("(") || name.contains(")") { return false }
        // `index.html`, `main.o`: a file the rule makes, unless declared phony.
        if name.contains("."), !phony { return false }
        return true
    }

    private static func isDefine(_ line: String) -> Bool {
        let words = line.split(whereSeparator: \.isWhitespace)
        guard let first = words.first else { return false }
        if first == "define" { return true }
        // `override define`, `export define`.
        return (first == "override" || first == "export") && words.dropFirst().first == "define"
    }

    /// `target: VAR = value` (a target-specific variable): the first word
    /// after the colon followed by an assignment operator.
    private static func isTargetVariable(_ rest: Substring) -> Bool {
        let trimmed = rest.drop { $0.isWhitespace }
        guard let equal = trimmed.firstIndex(of: "=") else { return false }
        var before = trimmed[trimmed.startIndex..<equal]
        if let last = before.last, "?+:!".contains(last) { before = before.dropLast() }
        let words = before.split(whereSeparator: \.isWhitespace)
        if words.count == 1 { return true }
        return words.count == 2 && ["export", "override", "private"].contains(String(words[0]))
    }

    /// The colon that ends a rule's targets: the first outside `$(…)`/`${…}`.
    private static func ruleColon(in code: String) -> String.Index? {
        var depth = 0
        var index = code.startIndex
        while index < code.endIndex {
            let character = code[index]
            if character == "(" || character == "{" {
                depth += 1
            } else if character == ")" || character == "}" {
                depth = max(0, depth - 1)
            } else if character == ":" && depth == 0 {
                return index
            }
            index = code.index(after: index)
        }
        return nil
    }

    /// The line without its comment (a `#` not escaped by a backslash), and the comment.
    private static func splitComment(_ line: String) -> (String, String?) {
        var previous: Character?
        for index in line.indices {
            if line[index] == "#", previous != "\\" {
                return (String(line[line.startIndex..<index]), String(line[index...]))
            }
            previous = line[index]
        }
        return (line, nil)
    }

    /// Lines split on each `\n` as a scalar, a trailing `\r` dropped: with
    /// Windows' line endings `\r\n` is one Character, which a split on
    /// `"\n"` never meets, so the whole file came out as one line.
    static func scalarLines(_ text: String) -> [String] {
        text.unicodeScalars.split(separator: "\n", omittingEmptySubsequences: false).map { scalars in
            var line = String(String.UnicodeScalarView(scalars))
            if line.unicodeScalars.last == "\r" { line.unicodeScalars.removeLast() }
            return line
        }
    }

    /// Lines with their backslash continuations joined, as make reads them.
    static func logicalLines(_ text: String) -> [String] {
        var lines: [String] = []
        var pending: String?
        for raw in scalarLines(text) {
            var line = raw
            let continued = line.hasSuffix("\\") && !line.hasSuffix("\\\\")
            if continued { line.removeLast() }
            if let start = pending {
                pending = start + " " + line.trimmingCharacters(in: .whitespaces)
            } else {
                pending = line
            }
            if !continued, let whole = pending {
                lines.append(whole)
                pending = nil
            }
        }
        if let pending { lines.append(pending) }
        return lines
    }
}

/// package.json's `scripts`, and which package manager runs them.
package enum PackageScripts {
    /// Its scripts by name, sorted; a `preX`/`postX` hook of a script `X`
    /// left out — it runs with `X`. Nothing when the file doesn't decode.
    package static func parse(_ data: Data) -> [(name: String, body: String)] {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let scripts = object["scripts"] as? [String: Any]
        else { return [] }
        let all = scripts.compactMapValues { $0 as? String }
        func isHook(_ name: String) -> Bool {
            for prefix in ["pre", "post"] where name.hasPrefix(prefix) {
                if all[String(name.dropFirst(prefix.count))] != nil { return true }
            }
            return false
        }
        return all.keys.filter { !$0.isEmpty && !isHook($0) }.sorted().map { ($0, all[$0] ?? "") }
    }

    /// By the lockfile beside package.json — pnpm's, yarn's, bun's, npm's —
    /// else its `packageManager` field, else npm.
    package static func runner(files: Set<String>, packageJSON: Data?) -> RepoTask.Tool {
        if files.contains("pnpm-lock.yaml") { return .pnpm }
        if files.contains("yarn.lock") { return .yarn }
        if files.contains("bun.lockb") || files.contains("bun.lock") { return .bun }
        if files.contains("package-lock.json") || files.contains("npm-shrinkwrap.json") { return .npm }
        if let packageJSON, let object = try? JSONSerialization.jsonObject(with: packageJSON) as? [String: Any],
            let manager = object["packageManager"] as? String
        {
            let name = manager.prefix { $0 != "@" }
            if let tool = RepoTask.Tool(rawValue: String(name)), tool != .make, tool != .just { return tool }
        }
        return .npm
    }
}

/// A justfile's public recipes, read from the text alone. Private ones —
/// a name starting with `_`, or marked `[private]` — are left out, as
/// `just --list` leaves them; `import` and `mod` are never followed.
package enum JustRecipes {
    package struct Recipe: Equatable, Sendable {
        package var name: String
        /// As written: `env`, `target='debug'`, `+files`, `*args`.
        package var parameters: [String]
        /// The `#` comment right above it, its doc comment.
        package var comment: String?
    }

    package static func parse(_ text: String) -> [Recipe] {
        var recipes: [Recipe] = []
        var privateNext = false
        var comment: String?
        for raw in MakefileTargets.scalarLines(text) {
            let line = raw
            // A recipe's body, indented.
            if line.first == " " || line.first == "\t" { continue }
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty {
                comment = nil
                privateNext = false
                continue
            }
            if trimmed.hasPrefix("#") {
                comment = trimmed.hasPrefix("#!") ? nil : trimmed.dropFirst().trimmingCharacters(in: .whitespaces)
                continue
            }
            if trimmed.hasPrefix("[") {
                if attributes(trimmed).contains("private") { privateNext = true }
                continue
            }
            defer {
                comment = nil
                privateNext = false
            }
            guard let recipe = recipe(trimmed) else { continue }
            if privateNext || recipe.name.hasPrefix("_") || recipes.contains(where: { $0.name == recipe.name }) { continue }
            recipes.append(Recipe(name: recipe.name, parameters: recipe.parameters, comment: comment?.isEmpty == false ? comment : nil))
        }
        return recipes
    }

    /// `[private]`, `[group('x'), private]`: the attributes' names.
    private static func attributes(_ line: String) -> [String] {
        line.trimmingCharacters(in: CharacterSet(charactersIn: "[] "))
            .split(separator: ",")
            .map { $0.trimmingCharacters(in: .whitespaces).prefix { $0 != "(" && $0 != ":" }.trimmingCharacters(in: .whitespaces) }
    }

    private static let keywords: Set<String> = ["set", "alias", "export", "import", "mod", "unexport"]

    /// `[@]name params… : deps`, or nil for anything else (an assignment
    /// `name := value`, a setting, an alias).
    private static func recipe(_ line: String) -> (name: String, parameters: [String])? {
        var rest = Substring(line)
        if rest.hasPrefix("@") { rest = rest.dropFirst() }
        let name = rest.prefix { $0.isLetter || $0.isNumber || $0 == "_" || $0 == "-" }
        guard let first = name.first, first.isLetter || first == "_" else { return nil }
        if keywords.contains(String(name)), rest.dropFirst(name.count).first?.isWhitespace == true { return nil }
        rest = rest.dropFirst(name.count)
        // The header ends at a colon outside quotes and parentheses, not `:=`.
        var parameters: [String] = []
        var word = ""
        var quote: Character?
        var depth = 0
        var index = rest.startIndex
        while index < rest.endIndex {
            let character = rest[index]
            let next = rest.index(after: index)
            if let open = quote {
                word.append(character)
                if character == open { quote = nil }
            } else if character == "'" || character == "\"" {
                quote = character
                word.append(character)
            } else if character == "(" {
                depth += 1
                word.append(character)
            } else if character == ")" {
                depth = max(0, depth - 1)
                word.append(character)
            } else if character == ":" && depth == 0 {
                if next < rest.endIndex, rest[next] == "=" { return nil }
                if !word.isEmpty { parameters.append(word) }
                return (String(name), parameters)
            } else if character.isWhitespace && depth == 0 {
                if !word.isEmpty { parameters.append(word) }
                word = ""
            } else if character == "=" && depth == 0 && word.isEmpty && parameters.isEmpty {
                // `name = value`: an old-style assignment.
                return nil
            } else {
                word.append(character)
            }
            index = next
        }
        return nil
    }
}
